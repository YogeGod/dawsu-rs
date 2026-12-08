//! VST3 kit to hitsound pack (R-VST3-PACK-MAKER): the user picks which osu! sample file each
//! instrument of the loaded Drum VST3 becomes; each file is rendered once offline (rows that pick
//! the same file are layered at their own velocities), capped at 3 s, peak-normalized to -1 dBFS,
//! written as 16-bit WAV to a folder the user picked and saved as a sample preset, so the kit
//! works later without the VST3. It makes sample files only; it never places hits (osu! RC).

use crate::Application;
use crate::bounce_plan;
use crate::drum_preset_jobs::lane_slot_identity;
use crate::drum_sample_presets;
use dawsu_audio_instruments::host::MidiEvent;
use dawsu_foundation::{CustomIndex, SampleIdentity, safe_write};
use dawsu_hitsounding::drums::{DrumAudio, DrumFamily, DrumMap, DrumRow};
use dawsu_hitsounding::rules::sample_file_name;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The rate packs render at (the drum bounce's rate).
pub const PACK_SAMPLE_RATE: u32 = 44_100;
/// The longest a pack sample may be; longer tails are cut with a short fade.
pub const PACK_MAX_MS: u32 = 3_000;
/// The peak every pack file is normalized to.
pub const PACK_PEAK_DBFS: f32 = -1.0;
/// The velocity a row renders at unless the user picks another.
pub const DEFAULT_VELOCITY: u8 = 100;
/// How long each rendered note is held before its note-off.
const NOTE_MS: u64 = 100;

/// One instrument row of the kit in the pack dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRow {
    /// The instrument's name.
    pub name: String,
    /// The note it renders with; `None` cannot be rendered and is always skipped.
    pub note: Option<u8>,
    /// The MIDI channel, zero-based (GM drums: 9).
    pub channel: u8,
    /// The osu! sample it becomes (`index` 1 or more); `None` is Skip.
    pub target: Option<SampleIdentity>,
    /// The velocity it renders at, `1..=127`.
    pub velocity: u8,
}

/// One file of the pack: the rows layered into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackFile {
    /// `drum-hitnormal.wav`.
    pub file_name: String,
    /// The preset slot key, `BeatmapFile|drum-hitnormal.wav`.
    pub slot_key: String,
    /// `(channel, note, velocity)` of each layer.
    pub layers: Vec<(u8, u8, u8)>,
    /// The instrument names layered into it.
    pub names: Vec<String>,
}

/// What the worker makes: the files, the folder they go to and the preset name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRequest {
    pub preset_name: String,
    pub folder: PathBuf,
    pub files: Vec<PackFile>,
    /// The user chose Replace all for the files already in `folder`.
    pub replace: bool,
}

/// The file an osu! sample target is saved as: index 0 (the skin's sound) is saved as index 1,
/// the file osu! plays for it. `None` for a target that is not a standard osu! sample.
pub fn target_file_name(target: &SampleIdentity) -> Option<String> {
    match lane_slot_identity(target) {
        SampleIdentity::Standard { set, sound, index } => sample_file_name(set, sound, index),
        SampleIdentity::File(_) => None,
    }
}

/// A target as the pack writes it: a standard sample on index 1 or more.
fn pack_target(target: SampleIdentity) -> Option<SampleIdentity> {
    let slot = lane_slot_identity(&target);
    matches!(slot, SampleIdentity::Standard { .. }).then_some(slot)
}

/// The kit's rows, pre-filled: a row keeps the osu! sample its slot (else its lane) already is, as
/// the sample preset list matches presets to rows; a row without one
/// gets the user's drum sound defaults (`choices`, Preferences). A row on a lane an earlier row
/// already took (an alias) starts on Skip, so one file is not layered by accident; a row
/// without a note is always Skip.
pub fn pack_rows(map: &DrumMap, choices: &std::collections::BTreeMap<String, String>) -> Vec<PackRow> {
    let lanes: Vec<Option<SampleIdentity>> =
        map.rows.iter().map(|row| row.slot.as_deref().or(row.lane.as_deref()).map(crate::drum_preset_jobs::slot_identity).and_then(pack_target)).collect();
    let mut taken: HashSet<SampleIdentity> = HashSet::new();
    for lane in lanes.iter().flatten() {
        // A lane on index 1 is the same file as the skin's sound (index 0) the defaults give out.
        if let SampleIdentity::Standard { set, sound, index } = lane
            && index.get() == 1
        {
            taken.insert(SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(0) });
        }
        taken.insert(lane.clone());
    }
    let without: Vec<usize> = (0..map.rows.len()).filter(|&i| lanes[i].is_none() && map.rows[i].midi_note.is_some()).collect();
    let names: Vec<&str> = without.iter().map(|&i| map.rows[i].name.as_str()).collect();
    let table = DrumFamily::sound_table(choices);
    let defaults = DrumFamily::osu_lanes_with(&names, &taken, &table);
    let mut seen: HashSet<SampleIdentity> = HashSet::new();
    map.rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let target = match (&lanes[i], row.midi_note) {
                (_, None) => None,
                (Some(lane), Some(_)) => seen.insert(lane.clone()).then(|| lane.clone()),
                (None, Some(_)) => without.iter().position(|&w| w == i).and_then(|k| defaults.get(k).cloned()).and_then(pack_target),
            };
            PackRow { name: row.name.clone(), note: row.midi_note, channel: row_channel(row), target, velocity: DEFAULT_VELOCITY }
        })
        .collect()
}

/// A row's zero-based MIDI channel; `None` is the GM drum channel 10.
fn row_channel(row: &DrumRow) -> u8 {
    row.midi_channel.filter(|c| (1..=16).contains(c)).map_or(9, |c| c - 1)
}

/// The files the rows make, in the order their first row comes: rows that pick the same file
/// are its layers; Skip rows and rows without a note are left out.
pub fn plan_pack(rows: &[PackRow]) -> Vec<PackFile> {
    let mut files: Vec<PackFile> = Vec::new();
    for row in rows {
        let (Some(note), Some(file_name)) = (row.note, row.target.as_ref().and_then(target_file_name)) else { continue };
        let layer = (row.channel & 0x0F, note & 0x7F, row.velocity.clamp(1, 127));
        if let Some(file) = files.iter_mut().find(|f| f.file_name == file_name) {
            file.layers.push(layer);
            file.names.push(row.name.clone());
        } else {
            files.push(PackFile { slot_key: format!("BeatmapFile|{file_name}"), file_name, layers: vec![layer], names: vec![row.name.clone()] });
        }
    }
    files
}

/// The pack files already in `folder` (live metadata, never a cached directory entry).
pub fn existing_files(folder: &Path, files: &[PackFile]) -> Vec<String> {
    files.iter().filter(|f| std::fs::metadata(folder.join(&f.file_name)).is_ok_and(|m| m.is_file())).map(|f| f.file_name.clone()).collect()
}

/// The MIDI of one file: every layer's note-on at frame 0, its note-off after [`NOTE_MS`].
pub fn file_events(file: &PackFile, sample_rate: u32) -> Vec<MidiEvent> {
    let off = (NOTE_MS * u64::from(sample_rate.max(1)) / 1000).max(1);
    let mut events: Vec<MidiEvent> = file.layers.iter().map(|&(ch, note, vel)| MidiEvent { frame: 0, status: 0x90 | ch, data1: note, data2: vel }).collect();
    events.extend(file.layers.iter().map(|&(ch, note, _)| MidiEvent { frame: off, status: 0x80 | ch, data1: note, data2: 0 }));
    events
}

/// Worker side: renders every file with `render` (one interleaved stereo clip per batch at
/// [`PACK_SAMPLE_RATE`]), caps, normalizes and encodes each, refuses a silent one before
/// anything is written, then writes the folder and saves the preset. Returns the status line.
pub fn run_pack(data_root: &Path, req: &PackRequest, render: impl FnOnce(&[Vec<MidiEvent>], u32) -> Result<Vec<Vec<f32>>, String>) -> Result<String, String> {
    if req.files.is_empty() {
        return Err("Pick an osu! sound for at least one instrument.".into());
    }
    let batches: Vec<Vec<MidiEvent>> = req.files.iter().map(|f| file_events(f, PACK_SAMPLE_RATE)).collect();
    let clips = render(&batches, PACK_SAMPLE_RATE)?;
    if clips.len() != req.files.len() {
        return Err("The VST3 rendered fewer sounds than asked for.".into());
    }
    let mut wavs = Vec::with_capacity(clips.len());
    for (file, mut clip) in req.files.iter().zip(clips) {
        bounce_plan::apply_choke_fade(&mut clip, PACK_SAMPLE_RATE, PACK_MAX_MS);
        let report = bounce_plan::uniform_batch_normalize(std::slice::from_mut(&mut clip), PACK_PEAK_DBFS);
        if !report.silent_clip_indices.is_empty() || clip.is_empty() {
            return Err(format!("{} rendered silent ({}); nothing was saved.", file.names.join(" + "), file.file_name));
        }
        wavs.push(bounce_plan::encode_wav16_stereo(&clip, PACK_SAMPLE_RATE));
    }
    std::fs::create_dir_all(&req.folder).map_err(|e| format!("Could not make the folder: {e}"))?;
    for (file, wav) in req.files.iter().zip(&wavs) {
        let path = req.folder.join(&file.file_name);
        let written = if req.replace { safe_write::write_new(&path, wav) } else { safe_write::create(&path, wav) };
        written.map_err(|e| format!("Could not write {}: {e}", file.file_name))?;
    }
    let rows: Vec<DrumRow> = req.files.iter().map(preset_row).collect();
    let audio = req.files.iter().zip(wavs).map(|(f, bytes)| DrumAudio { lane: f.slot_key.clone(), slot: f.slot_key.clone(), bytes }).collect();
    let count = req.files.len();
    let files = if count == 1 { "file" } else { "files" };
    let folder = dawsu_foundation::display_path(&req.folder);
    let (id, created) = drum_sample_presets::save_preset(data_root, &req.preset_name, &rows, audio)
        .map_err(|e| format!("Saved {count} {files} to {folder}, but the sample preset was not saved: {e}"))?;
    let saved_as = drum_sample_presets::list(data_root).into_iter().find(|p| p.id == id).map(|p| p.name).unwrap_or_else(|| req.preset_name.clone());
    Ok(if created {
        format!("Saved {count} {files} to {folder} and as sample preset \"{saved_as}\".")
    } else {
        format!("Saved {count} {files} to {folder}; these sounds already are sample preset \"{saved_as}\".")
    })
}

/// The preset row of one pack file, named after the instruments in it.
fn preset_row(file: &PackFile) -> DrumRow {
    let hex = dawsu_foundation::digest::sha256_hex(file.slot_key.as_bytes());
    DrumRow {
        // A GUID from the slot key, as Save samples as preset… makes its row ids.
        id: format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]),
        name: file.names.join(" + "),
        lane: Some(file.slot_key.clone()),
        slot: None,
        midi_note: None,
        choke_group: None,
        input_note: None,
        midi_channel: None,
        snap_divisor: None,
        muted: false,
    }
}

/// Whether `folder` is the open mapset's folder or inside it (opening a mapset never edits it).
fn inside_mapset(app: &Application, folder: &Path) -> bool {
    let Some(mapset) = app.document().and_then(|d| d.path.parent()).and_then(|p| std::fs::canonicalize(p).ok()) else { return false };
    std::fs::canonicalize(folder).is_ok_and(|f| f.starts_with(&mapset))
}

impl Application {
    /// The active drum map's name and its rows for the pack dialog, pre-filled from the map and
    /// the drum sound defaults; whether or not the Drums view is on (Drum Map Setup works from
    /// Hitsounds mode too).
    pub fn vst3_pack_rows(&self, drums: &crate::drum_view::DrumView) -> Option<(String, Vec<PackRow>)> {
        let (map, _) = drums.rows_even_when_off(self)?;
        Some((map.name.clone(), pack_rows(map, &self.preferences.drum_sound_defaults)))
    }

    /// Renders the pack on the sample preset worker through the loaded Drum VST3; the outcome is
    /// [`Self::take_sample_preset_result`]. Refuses a folder inside the open mapset.
    pub fn start_vst3_pack(&mut self, req: PackRequest) -> Result<(), String> {
        if req.files.is_empty() {
            return Err("Pick an osu! sound for at least one instrument.".into());
        }
        if req.preset_name.trim().is_empty() {
            return Err("Type a preset name first.".into());
        }
        if inside_mapset(self, &req.folder) {
            return Err("Pick a folder outside the open mapset: making a pack never changes the mapset.".into());
        }
        let instance_id = self.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let (plugin_path, plugin_uid) = self.vst3.instance_info(&instance_id).ok_or_else(|| format!("VST3 plug-in instance '{instance_id}' is not loaded."))?;
        let state_b64 = self.vst3.get_plugin_state(&instance_id).ok().filter(|s| !s.is_empty());
        let host_exe = self.vst3.host_executable().map_err(|e| e.to_string())?;
        let shm_name = self.vst3.next_shm_name();
        let tmp_dir = std::env::temp_dir().join(format!("dawsu-pack-vst3-{}-{}", std::process::id(), shm_name));
        self.request_preset_write(move |data_root| {
            run_pack(data_root, &req, |batches, rate| {
                crate::vst3::render_midi_batches_standalone(host_exe, shm_name, tmp_dir, plugin_path, plugin_uid, state_b64, batches, rate, None)
                    .map_err(|e| e.to_string())
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{Hitsound, SampleSet, Sound};
    use dawsu_test_support::Scratch;
    use std::collections::BTreeMap;

    fn sound(set: SampleSet, hit: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(hit), index: CustomIndex::new(index) }
    }

    fn row(name: &str, lane: Option<&str>, note: Option<u8>) -> DrumRow {
        DrumRow {
            id: name.into(),
            name: name.into(),
            lane: lane.map(Into::into),
            slot: None,
            midi_note: note,
            choke_group: None,
            input_note: None,
            midi_channel: None,
            snap_divisor: None,
            muted: false,
        }
    }

    fn map(rows: Vec<DrumRow>) -> DrumMap {
        DrumMap { id: "map".into(), name: "Kit".into(), rows, audio: Vec::new() }
    }

    fn pack_row(name: &str, note: u8, target: Option<SampleIdentity>, velocity: u8) -> PackRow {
        PackRow { name: name.into(), note: Some(note), channel: 9, target, velocity }
    }

    #[test]
    fn rows_keep_their_lane_and_take_the_defaults_otherwise() {
        let kit = map(vec![
            row("Kick", Some("Skin|drum-hitnormal"), Some(36)),
            row("Kick Alt", Some("BeatmapFile|drum-hitnormal.wav"), Some(35)),
            row("Snare", None, Some(38)),
            row("FX", None, None),
        ]);
        let rows = pack_rows(&kit, &BTreeMap::new());
        assert_eq!(rows.len(), 4, "every instrument is listed");
        assert_eq!(rows[0].target, Some(sound(SampleSet::Drum, Hitsound::Normal, 1)), "a skin lane is saved as its index-1 file");
        assert_eq!(rows[1].target, None, "an alias of an earlier row's lane starts on Skip");
        let snare = rows[2].target.clone().expect("the snare gets a default sound");
        assert!(target_file_name(&snare).is_some());
        assert_ne!(target_file_name(&snare), target_file_name(&rows[0].target.clone().unwrap()), "a default never takes a lane in use");
        assert_eq!(rows[3].target, None, "a row without a note cannot be rendered");
        assert!(rows.iter().all(|r| r.velocity == DEFAULT_VELOCITY));
    }

    #[test]
    fn a_kit_without_lanes_is_pre_filled_from_the_drum_sound_defaults() {
        let kit = map(vec![row("Kick", None, Some(36)), row("Snare", None, Some(38)), row("Closed Hi-Hat", None, Some(42))]);
        let table = DrumFamily::sound_table(&BTreeMap::new());
        let names = ["Kick", "Snare", "Closed Hi-Hat"];
        let expected: Vec<Option<SampleIdentity>> = DrumFamily::osu_lanes_with(&names, &HashSet::new(), &table).into_iter().map(pack_target).collect();
        let rows = pack_rows(&kit, &BTreeMap::new());
        assert_eq!(rows.iter().map(|r| r.target.clone()).collect::<Vec<_>>(), expected);
        assert!(rows.iter().all(|r| r.target.is_some()));
    }

    #[test]
    fn the_plan_layers_rows_on_one_file_and_leaves_skips_out() {
        let rows = vec![
            pack_row("Kick", 36, Some(sound(SampleSet::Drum, Hitsound::Normal, 0)), 100),
            pack_row("Snare", 38, Some(sound(SampleSet::Soft, Hitsound::Clap, 1)), 90),
            pack_row("Sub", 35, Some(sound(SampleSet::Drum, Hitsound::Normal, 1)), 64),
            pack_row("Ride", 51, None, 100),
            pack_row("Crash", 49, Some(sound(SampleSet::Drum, Hitsound::Clap, 2)), 127),
        ];
        let plan = plan_pack(&rows);
        let names: Vec<&str> = plan.iter().map(|f| f.file_name.as_str()).collect();
        assert_eq!(names, ["drum-hitnormal.wav", "soft-hitclap.wav", "drum-hitclap2.wav"]);
        assert_eq!(plan[0].layers, vec![(9, 36, 100), (9, 35, 64)], "index 0 and 1 are one file; each layer keeps its velocity");
        assert_eq!(plan[0].names, ["Kick", "Sub"]);
        assert_eq!(plan[0].slot_key, "BeatmapFile|drum-hitnormal.wav");
        let skin_lane = lane_slot_identity(&crate::drum_preset_jobs::slot_identity("Skin|drum-hitnormal"));
        assert_eq!(crate::drum_preset_jobs::slot_identity(&plan[0].slot_key), skin_lane, "the preset fits a row on the skin's drum-hitnormal");
        let events = file_events(&plan[0], 1000);
        assert_eq!(events.iter().filter(|e| e.frame == 0 && e.status == 0x99).count(), 2, "layers start together");
    }

    fn tone(len: usize, amp: f32) -> Vec<f32> {
        (0..len).map(|i| if i % 4 < 2 { amp } else { -amp }).collect()
    }

    fn request(folder: PathBuf) -> PackRequest {
        let rows = vec![
            pack_row("Kick", 36, Some(sound(SampleSet::Drum, Hitsound::Normal, 1)), 100),
            pack_row("Snare", 38, Some(sound(SampleSet::Drum, Hitsound::Clap, 1)), 100),
        ];
        PackRequest { preset_name: "My Kit".into(), folder, files: plan_pack(&rows), replace: false }
    }

    #[test]
    fn a_pack_writes_the_named_files_and_a_preset_with_their_audio() {
        let scratch = Scratch::new("vst3-pack-run");
        let data_root = scratch.path("data");
        let folder = scratch.path("pack");
        let req = request(folder.clone());
        // Ten seconds of tone: the 3 s cap must cut it.
        let status = run_pack(&data_root, &req, |batches, rate| {
            assert_eq!(batches.len(), 2);
            Ok(batches.iter().map(|_| tone(rate as usize * 2 * 10, 0.25)).collect())
        })
        .unwrap();
        assert!(status.contains("sample preset \"My Kit\""), "{status}");
        for name in ["drum-hitnormal.wav", "drum-hitclap.wav"] {
            let bytes = std::fs::read(folder.join(name)).unwrap();
            assert_eq!(&bytes[..4], b"RIFF");
            let frames = (bytes.len() - 44) / 4;
            assert!(frames <= (PACK_SAMPLE_RATE as usize * PACK_MAX_MS as usize) / 1000, "capped at 3 s");
            let peak = bytes[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
            let want = (10f32.powf(PACK_PEAK_DBFS / 20.0) * 32767.0) as u16;
            assert!(peak.abs_diff(want) <= 2, "peak {peak} at -1 dBFS ({want})");
        }
        let item = drum_sample_presets::list(&data_root).into_iter().find(|p| p.name == "My Kit").expect("preset saved");
        let preset = drum_sample_presets::read_preset(&data_root, &item.id).unwrap();
        let mut slots: Vec<&str> = preset.audio.iter().map(|a| a.slot.as_str()).collect();
        slots.sort_unstable();
        assert_eq!(slots, ["BeatmapFile|drum-hitclap.wav", "BeatmapFile|drum-hitnormal.wav"]);
        assert_eq!(preset.audio.iter().find(|a| a.slot.ends_with("hitnormal.wav")).unwrap().bytes, std::fs::read(folder.join("drum-hitnormal.wav")).unwrap());
    }

    #[test]
    fn a_folder_inside_the_open_mapset_is_refused() {
        let scratch = Scratch::new("vst3-pack-mapset");
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(mapset.join("pack")).unwrap();
        let osu = mapset.join("Map.osu");
        std::fs::write(
            &osu,
            b"osu file format v14
[General]
Mode:0
[TimingPoints]
0,500,4,1,0,100,1,0
[HitObjects]
256,192,1000,1,0,0:0:0:0:
",
        )
        .unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(osu);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "open job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
        for folder in [mapset.clone(), mapset.join("pack")] {
            let error = app.start_vst3_pack(request(folder)).unwrap_err();
            assert!(error.contains("outside the open mapset"), "{error}");
        }
        assert!(!app.sample_preset_job_running(), "nothing was started");
    }

    #[test]
    fn existing_files_are_kept_unless_replace_all_and_a_silent_render_writes_nothing() {
        let scratch = Scratch::new("vst3-pack-replace");
        let data_root = scratch.path("data");
        let folder = scratch.path("pack");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("drum-hitnormal.wav"), b"old").unwrap();
        let mut req = request(folder.clone());
        assert_eq!(existing_files(&folder, &req.files), ["drum-hitnormal.wav"]);
        let loud = |batches: &[Vec<MidiEvent>], _rate: u32| Ok(batches.iter().map(|_| tone(4_000, 0.5)).collect());
        assert!(run_pack(&data_root, &req, loud).is_err(), "never overwrites without Replace all");
        assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), b"old");

        let silent =
            |batches: &[Vec<MidiEvent>], _rate: u32| Ok(batches.iter().enumerate().map(|(i, _)| tone(4_000, if i == 1 { 0.0 } else { 0.5 })).collect());
        req.replace = true;
        let error = run_pack(&data_root, &req, silent).unwrap_err();
        assert!(error.contains("Snare") && error.contains("silent"), "{error}");
        assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), b"old", "a silent sound stops the pack before any write");

        run_pack(&data_root, &req, loud).unwrap();
        assert_ne!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), b"old", "Replace all replaces");
    }
}
