//! Drum kit sample presets (issue #129): `<data_root>/drum-maps/sample-presets/<guid>.dawsudrum`.
//! A preset is a `.dawsudrum` file whose rows name the slots (`lane = None`) and whose audio holds
//! the samples. An imported map keeps its samples here, never in the library or the session file.

use crate::drum_library::{parse_drum_file_with_audio, truncate_utf16, unique_name_in};
use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write;
use dawsu_hitsounding::drums::{DrumAudio, DrumMap, DrumRow, MAX_DAWSUDRUM_BYTES, is_valid_drum_name, is_valid_guid, read_dawsudrum, write_dawsudrum};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_PRESETS: usize = 256;

/// One preset in the light index: read without decoding its audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SamplePresetItem {
    pub id: String,
    pub name: String,
    /// The `SlotKey` of each row, in file order.
    pub slots: Vec<String>,
    pub size_bytes: u64,
}

// Only `Name` and `Rows[].SlotKey`; serde skips `Audio` unread, so no base64 is decoded.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LightPreset {
    name: String,
    rows: Vec<LightRow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LightRow {
    slot_key: Option<String>,
}

fn presets_dir(data_root: &Path) -> PathBuf {
    data_root.join("drum-maps").join("sample-presets")
}

fn preset_file(data_root: &Path, id: &str) -> Result<PathBuf, String> {
    if !is_valid_guid(id) {
        return Err("Invalid sample preset id.".into());
    }
    Ok(presets_dir(data_root).join(format!("{id}.dawsudrum")))
}

fn read_bounded(path: &Path) -> Option<String> {
    let mut text = String::new();
    File::open(path).ok()?.take(MAX_DAWSUDRUM_BYTES as u64 + 1).read_to_string(&mut text).ok()?;
    Some(text)
}

/// SHA-256 over the sorted `(slot, sha256(bytes))` list, length-framed so no two lists collide.
fn content_hash(audio: &[DrumAudio]) -> String {
    let mut entries: Vec<(&str, String)> = audio.iter().map(|a| (a.slot.as_str(), sha256_hex(&a.bytes))).collect();
    entries.sort();
    let mut framed = String::new();
    for (slot, digest) in entries {
        framed.push_str(&format!("{}:{slot}:{digest}\n", slot.len()));
    }
    sha256_hex(framed.as_bytes())
}

fn guid_from_hex(hex: &str) -> String {
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// Lists the presets by name, skipping unreadable files. Reads `Name`, `Rows[].SlotKey` and the
/// file size only; the audio is never decoded.
pub(crate) fn list(data_root: &Path) -> Vec<SamplePresetItem> {
    let Ok(entries) = fs::read_dir(presets_dir(data_root)) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        if items.len() >= MAX_PRESETS {
            break;
        }
        // NTFS-safe: use `entry.file_type()`, never `entry.metadata()`.
        if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        if !path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dawsudrum")) {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()).filter(|s| is_valid_guid(s)) else {
            continue;
        };
        let Ok(size_bytes) = fs::metadata(&path).map(|m| m.len()) else {
            continue;
        };
        if size_bytes > MAX_DAWSUDRUM_BYTES as u64 {
            continue;
        }
        let Some(text) = read_bounded(&path) else {
            continue;
        };
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let Ok(light) = serde_json::from_str::<LightPreset>(text) else {
            continue;
        };
        if !is_valid_drum_name(&light.name) {
            continue;
        }
        items.push(SamplePresetItem {
            id: id.to_ascii_lowercase(),
            name: light.name,
            slots: light.rows.into_iter().filter_map(|r| r.slot_key).collect(),
            size_bytes,
        });
    }
    items.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()).then_with(|| a.id.cmp(&b.id)));
    items
}

/// Saves `audio` as a sample preset named after `name`, one row per sample named after the
/// `rows` entry on its lane. Returns the preset id and whether a file was written: `false` when
/// the same samples (by slot and bytes) already are a preset.
pub(crate) fn save_preset(data_root: &Path, name: &str, rows: &[DrumRow], audio: Vec<DrumAudio>) -> Result<(String, bool), String> {
    if audio.is_empty() {
        return Err("No custom samples to save.".into());
    }
    let hash = content_hash(&audio);
    let preset_rows: Vec<DrumRow> = audio
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let source = rows.iter().find(|r| r.lane.as_deref() == Some(&a.lane)).or_else(|| rows.iter().find(|r| r.slot.as_deref() == Some(&a.slot)));
            let name = row_name(source, a);
            DrumRow {
                id: guid_from_hex(&sha256_hex(format!("{hash}:{i}").as_bytes())),
                kind: dawsu_hitsounding::drums::DrumKind::from_name(&name),
                color: source.and_then(|r| r.color.clone()),
                name,
                lane: None,
                slot: Some(a.slot.clone()),
                midi_note: source.and_then(|r| r.midi_note),
                choke_group: source.and_then(|r| r.choke_group),
                input_note: source.and_then(|r| r.input_note),
                midi_channel: source.and_then(|r| r.midi_channel),
                strength: source.and_then(|r| r.strength),
                input_velocity: source.and_then(|r| r.input_velocity),
                snap_divisor: source.and_then(|r| r.snap_divisor),
                muted: false,
                piece: source.and_then(|r| r.piece.clone()),
            }
        })
        .collect();
    // Keep existing audio-only identities when possible. An older preset
    // missing the requested routing must not silently win a new export.
    let mut id = guid_from_hex(&hash);
    if preset_rows.iter().any(|r| r.midi_note.is_some() || r.input_note.is_some()) {
        let routes = |rows: &[DrumRow]| {
            let mut keys: Vec<_> = rows.iter().map(|r| (r.slot.clone(), r.midi_note, r.input_note, r.midi_channel, r.choke_group)).collect();
            keys.sort();
            keys
        };
        let wanted = routes(&preset_rows);
        let key = serde_json::to_vec(&(&hash, &wanted)).map_err(|e| e.to_string())?;
        let routed = guid_from_hex(&sha256_hex(&key));
        // The preset that `id` stood for may be deleted while the one with these notes is still there.
        if read_preset(data_root, &routed).is_ok() || read_preset(data_root, &id).is_ok_and(|previous| routes(&previous.rows) != wanted) {
            id = routed;
        }
    }
    let path = preset_file(data_root, &id)?;
    let existing = list(data_root);
    if existing.iter().any(|p| p.id == id) {
        return Ok((id, false));
    }
    if existing.len() >= MAX_PRESETS {
        return Err("There are 256 sample presets already. Delete one first.".into());
    }
    let taken: HashSet<String> = existing.iter().map(|p| p.name.to_ascii_lowercase()).collect();
    let name = unique_name_in(&taken, &truncate_utf16(name.trim(), 128), "Sample preset");
    let preset = DrumMap { id: id.clone(), name, rows: preset_rows, audio };
    let json = write_dawsudrum(&preset).map_err(|e| e.to_string())?;
    fs::create_dir_all(presets_dir(data_root)).map_err(|e| format!("Creating sample presets folder: {e}"))?;
    safe_write::create(&path, json.as_bytes()).map_err(|e| format!("Saving sample preset: {e}"))?;
    Ok((id, true))
}

fn row_name(source: Option<&DrumRow>, audio: &DrumAudio) -> String {
    source.map(|r| r.name.clone()).filter(|n| is_valid_drum_name(n)).unwrap_or_else(|| {
        let tail = audio.slot.rsplit('|').next().unwrap_or(&audio.slot);
        let name = truncate_utf16(tail.trim(), 128);
        if name.is_empty() { "Sample".into() } else { name }
    })
}

/// Reads a whole preset, audio included.
pub(crate) fn read_preset(data_root: &Path, id: &str) -> Result<DrumMap, String> {
    let path = preset_file(data_root, id)?;
    let text = read_bounded(&path).ok_or("The sample preset could not be read.")?;
    read_dawsudrum(&text).map_err(|e| format!("The sample preset could not be read: {e}"))
}

/// Where Save as preset reads one lane's sample: a pending file's kept copy, or a file in the
/// mapset folder (joined through `safe_child` on the worker).
#[derive(Clone, Debug)]
pub(crate) enum SourceFile {
    Pending(PathBuf),
    Mapset { folder: PathBuf, name: String },
}

/// One lane Save as preset keeps: the drum row's name, the slot key the preset stores the sample
/// under, and where its bytes are.
#[derive(Clone, Debug)]
pub(crate) struct SaveSource {
    pub name: String,
    pub key: String,
    pub file: SourceFile,
}

/// The sha256 of every default osu! sample: dawsu!'s own copies and the files in the configured
/// default samples folder whose size is one of `sizes` (so a large folder is not read whole).
fn default_hashes(defaults: &Path, sizes: &HashSet<u64>) -> HashSet<String> {
    use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SliderSound, Sound};
    let mut hashes = HashSet::new();
    let sounds = [
        Sound::Hit(Hitsound::Normal),
        Sound::Hit(Hitsound::Whistle),
        Sound::Hit(Hitsound::Finish),
        Sound::Hit(Hitsound::Clap),
        Sound::Slider(SliderSound::Slide),
        Sound::Slider(SliderSound::Whistle),
        Sound::Slider(SliderSound::Tick),
    ];
    for set in [SampleSet::Normal, SampleSet::Soft, SampleSet::Drum] {
        for sound in sounds {
            let lane = SampleIdentity::Standard { set, sound, index: dawsu_foundation::CustomIndex::new(0) };
            if let Some(bytes) = crate::default_sounds::path(&format!("{}.wav", crate::lane_name(&lane))).and_then(|path| fs::read(path).ok()) {
                hashes.insert(sha256_hex(&bytes));
            }
        }
    }
    if !defaults.as_os_str().is_empty() {
        for name in crate::pending::sample_folder(defaults) {
            let path = defaults.join(&name);
            // NTFS-safe: the live size, never a cached directory entry.
            if fs::metadata(&path).is_ok_and(|m| m.is_file() && sizes.contains(&m.len()))
                && let Ok(bytes) = fs::read(&path)
            {
                hashes.insert(sha256_hex(&bytes));
            }
        }
    }
    hashes
}

/// Save as preset, on the worker: reads each source, skips the default osu! samples and names
/// them, and saves the rest as preset `name`. `skipped` names the rows already left out (skin
/// sounds). Returns the status line.
pub(crate) fn save_kit_as_preset(data_root: &Path, defaults: &Path, name: &str, sources: Vec<SaveSource>, mut skipped: Vec<String>) -> Result<String, String> {
    let mut read = Vec::with_capacity(sources.len());
    for source in sources {
        let bytes = match &source.file {
            SourceFile::Pending(path) => fs::read(path).ok(),
            SourceFile::Mapset { folder, name } => crate::safe_child(folder, name).ok().and_then(|path| fs::read(path).ok()),
        };
        match bytes {
            Some(bytes) if !bytes.is_empty() => read.push((source, bytes)),
            _ => skipped.push(source.name),
        }
    }
    let sizes: HashSet<u64> = read.iter().map(|(_, bytes)| bytes.len() as u64).collect();
    let defaults = if read.is_empty() { HashSet::new() } else { default_hashes(defaults, &sizes) };
    let mut rows = Vec::new();
    let mut audio = Vec::new();
    for (source, bytes) in read {
        if defaults.contains(&sha256_hex(&bytes)) {
            skipped.push(source.name);
            continue;
        }
        rows.push(DrumRow {
            id: guid_from_hex(&sha256_hex(source.key.as_bytes())),
            kind: dawsu_hitsounding::drums::DrumKind::from_name(&source.name),
            color: None,
            name: source.name,
            lane: Some(source.key.clone()),
            slot: None,
            midi_note: None,
            choke_group: None,
            input_note: None,
            midi_channel: None,
            strength: None,
            input_velocity: None,
            snap_divisor: None,
            muted: false,
            piece: None,
        });
        audio.push(DrumAudio { lane: source.key.clone(), slot: source.key, bytes });
    }
    if audio.is_empty() {
        return Err("No custom samples to save.".into());
    }
    let count = audio.len();
    let (id, created) = save_preset(data_root, name, &rows, audio)?;
    let saved_as = list(data_root).into_iter().find(|p| p.id == id).map(|p| p.name).unwrap_or_default();
    let mut status = if created {
        let samples = if count == 1 { "sample" } else { "samples" };
        format!("Saved {count} {samples} as sample preset \"{saved_as}\".")
    } else {
        format!("These samples are already saved as sample preset \"{saved_as}\".")
    };
    if !skipped.is_empty() {
        status.push_str(&format!(" Skipped (osu! default or skin sounds): {}.", skipped.join(", ")));
    }
    Ok(status)
}

/// Deletes a preset; `Ok(false)` when it was already gone.
pub(crate) fn delete_preset(data_root: &Path, id: &str) -> Result<bool, String> {
    let path = preset_file(data_root, id)?;
    match fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("Deleting sample preset: {e}")),
    }
}

/// Reads a drum file for import. A `.dawsudrum` file's samples are kept as a sample preset
/// (deduplicated); the map comes back without audio, so none reaches the session file.
pub(crate) fn import_drum_file(data_root: &Path, path: &Path) -> Result<DrumMap, String> {
    let (map, audio) = parse_drum_file_with_audio(path)?;
    if !audio.is_empty() {
        save_preset(data_root, &map.name, &map.rows, audio).map_err(|e| format!("Keeping the drum map's samples: {e}"))?;
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Application;
    use crate::drum_view::{DrumMapAction, DrumView};
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Drums\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,3:0:0:0:\n256,192,1500,1,8,1:1:0:0:\n";

    /// A fresh data root under `%TEMP%/dawsu-headless/<pid>/<name>`.
    fn data_root(name: &str) -> PathBuf {
        // `headless()` wipes `<pid>/` on its first call in the process: trigger it before seeding.
        drop(Application::headless());
        let root = std::env::temp_dir().join("dawsu-headless").join(std::process::id().to_string()).join(format!("sample-presets-{name}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn open_fixture(name: &str) -> (Scratch, PathBuf, Application) {
        let scratch = Scratch::new(name);
        let folder = scratch.path("mapset");
        fs::create_dir_all(&folder).unwrap();
        let map = folder.join("Test - Drums (Me) [Hard].osu");
        fs::write(&map, MAP).unwrap();
        let mut app = Application::headless_with_projects(data_root(name));
        app.request_open(map);
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        let canonical = app.document().unwrap().path.clone();
        (scratch, canonical, app)
    }

    fn guid(n: u64) -> String {
        format!("d1000000-0000-4000-8000-{n:012x}")
    }

    fn row(n: u64, name: &str, lane: &str) -> DrumRow {
        DrumRow {
            id: guid(n),
            name: name.into(),
            lane: Some(lane.into()),
            slot: None,
            midi_note: Some(36),
            choke_group: None,
            input_note: None,
            midi_channel: None,
            strength: None,
            input_velocity: None,
            snap_divisor: None,
            muted: false,
            piece: None,
            kind: dawsu_hitsounding::drums::DrumKind::from_name(name),
            color: None,
        }
    }

    fn two_audio(seed: u8) -> Vec<DrumAudio> {
        vec![
            DrumAudio { lane: "Skin|drum-hitnormal".into(), slot: "Skin|drum-hitnormal".into(), bytes: vec![b'R', b'I', b'F', b'F', seed, 1, 2, 3] },
            DrumAudio { lane: "Skin|normal-hitclap".into(), slot: "Skin|normal-hitclap".into(), bytes: vec![b'O', b'g', b'g', b'S', seed, 9, 8, 7, 6] },
        ]
    }

    /// Writes a `.dawsudrum` with two rows and `audio` to `path`.
    fn write_fixture(path: &Path, name: &str, audio: Vec<DrumAudio>) {
        let map =
            DrumMap { id: guid(100), name: name.into(), rows: vec![row(1, "Kick", "Skin|drum-hitnormal"), row(2, "Snare", "Skin|normal-hitclap")], audio };
        fs::write(path, write_dawsudrum(&map).unwrap()).unwrap();
    }

    fn assert_session_has_no_audio(app: &Application) {
        let json = app.saved_drum_map().0.expect("the drum map is saved in the session");
        assert!(!json.contains("\"Bytes\""), "session file holds audio");
        assert!(read_dawsudrum(json).unwrap().audio.is_empty());
    }

    #[test]
    fn a_import_through_load_keeps_samples_as_one_preset_and_none_in_the_session() {
        let (scratch, map, mut app) = open_fixture("load");
        let file = scratch.path("kit.dawsudrum");
        write_fixture(&file, "My kit", two_audio(1));
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        drums.import_and_wait(&mut app, &map, &file, false).unwrap();
        // `load` keeps the map per mapset; an edit writes it into the session file.
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::RenameRow { row_index: 0, name: "Kick 2".into() }).unwrap();
        assert_session_has_no_audio(&app);
        let presets = list(app.data_root());
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].name, "My kit");
        assert_eq!(presets[0].slots, ["Skin|drum-hitnormal", "Skin|normal-hitclap"]);
    }

    #[test]
    fn b_import_into_library_keeps_samples_as_one_preset_and_none_in_the_session() {
        let (scratch, map, mut app) = open_fixture("library");
        let file = scratch.path("kit.dawsudrum");
        write_fixture(&file, "My kit", two_audio(1));
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        drums.import_and_wait(&mut app, &map, &file, true).unwrap();
        assert_session_has_no_audio(&app);
        assert_eq!(list(app.data_root()).len(), 1);
    }

    #[test]
    fn c_read_preset_returns_the_samples_byte_for_byte() {
        let root = data_root("read");
        let audio = two_audio(7);
        let (id, created) = save_preset(&root, "Kit", &[], audio.clone()).unwrap();
        assert!(created);
        let preset = read_preset(&root, &id).unwrap();
        assert_eq!(preset.audio, audio);
        assert!(preset.rows.iter().all(|r| r.lane.is_none()));
        assert!(read_preset(&root, "../evil").is_err());
        assert!(delete_preset(&root, &id).unwrap());
        assert!(!delete_preset(&root, &id).unwrap());
        assert!(delete_preset(&root, "..\\..\\x").is_err());
    }

    #[test]
    fn d_a_file_without_audio_creates_no_preset() {
        let scratch = Scratch::new("presets-no-audio");
        let root = data_root("no-audio");
        let file = scratch.path("kit.dawsudrum");
        write_fixture(&file, "Plain", Vec::new());
        let map = import_drum_file(&root, &file).unwrap();
        assert_eq!(map.rows.len(), 2);
        assert!(list(&root).is_empty());
        assert!(!presets_dir(&root).exists());
    }

    #[test]
    fn e_a_corrupt_preset_file_is_skipped() {
        let root = data_root("corrupt");
        save_preset(&root, "Good", &[], two_audio(1)).unwrap();
        fs::write(presets_dir(&root).join(format!("{}.dawsudrum", guid(5))), "not json").unwrap();
        fs::write(presets_dir(&root).join(format!("{}.dawsudrum", guid(6))), "{\"Name\":\"\",\"Rows\":[]}").unwrap();
        let presets = list(&root);
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].name, "Good");
    }

    #[test]
    fn f_a_128_character_map_name_imports() {
        let scratch = Scratch::new("presets-long-name");
        let root = data_root("long-name");
        let long = "x".repeat(128);
        let first = scratch.path("a.dawsudrum");
        write_fixture(&first, &long, two_audio(1));
        import_drum_file(&root, &first).unwrap();
        let second = scratch.path("b.dawsudrum");
        write_fixture(&second, &long, two_audio(2));
        import_drum_file(&root, &second).unwrap();
        let names: Vec<String> = list(&root).into_iter().map(|p| p.name).collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&long));
        assert!(names.iter().all(|n| n.encode_utf16().count() <= 128));
        assert_ne!(names[0], names[1]);
    }

    #[test]
    fn g_reimporting_the_same_file_creates_no_second_preset() {
        let (scratch, map, mut app) = open_fixture("reimport");
        let file = scratch.path("kit.dawsudrum");
        write_fixture(&file, "My kit", two_audio(1));
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        drums.import_and_wait(&mut app, &map, &file, true).unwrap();
        drums.import_and_wait(&mut app, &map, &file, true).unwrap();
        drums.import_and_wait(&mut app, &map, &file, false).unwrap();
        // Same samples in another order and under another name are still the same preset.
        let mut reversed = two_audio(1);
        reversed.reverse();
        let other = scratch.path("other.dawsudrum");
        write_fixture(&other, "Renamed kit", reversed);
        drums.import_and_wait(&mut app, &map, &other, false).unwrap();
        assert_eq!(list(app.data_root()).len(), 1);
    }

    #[test]
    fn h_list_over_20_large_presets_decodes_no_audio() {
        let root = data_root("light-list");
        let dir = presets_dir(&root);
        fs::create_dir_all(&dir).unwrap();
        // Bytes that are not base64: decoding any of them would refuse the file.
        let junk = "!".repeat(5 * 1024 * 1024);
        for n in 0..20u64 {
            let text = format!(
                "{{\"Id\":\"{id}\",\"Name\":\"P{n}\",\"Rows\":[{{\"Id\":\"{row}\",\"Name\":\"Kick\",\"LaneKey\":null,\"SlotKey\":\"Skin|drum-hitnormal\"}}],\"Audio\":[{{\"LaneKey\":\"Skin|drum-hitnormal\",\"SlotKey\":\"Skin|drum-hitnormal\",\"Bytes\":\"{junk}\"}}]}}",
                id = guid(n + 1),
                row = guid(n + 1000),
            );
            fs::write(dir.join(format!("{}.dawsudrum", guid(n + 1))), text).unwrap();
        }
        let presets = list(&root);
        assert_eq!(presets.len(), 20);
        assert!(presets.iter().all(|p| p.slots == ["Skin|drum-hitnormal"] && p.size_bytes > 5_000_000));
        assert!(read_preset(&root, &guid(1)).is_err(), "a full read decodes, and refuses");
    }

    #[test]
    fn i_the_257th_preset_is_refused_and_an_import_with_samples_fails_plainly() {
        let scratch = Scratch::new("presets-cap");
        let root = data_root("cap");
        let dir = presets_dir(&root);
        fs::create_dir_all(&dir).unwrap();
        for n in 0..MAX_PRESETS as u64 {
            let text = format!("{{\"Id\":\"{id}\",\"Name\":\"P{n}\",\"Rows\":[],\"Audio\":[]}}", id = guid(n + 1),);
            fs::write(dir.join(format!("{}.dawsudrum", guid(n + 1))), text).unwrap();
        }
        assert_eq!(list(&root).len(), MAX_PRESETS);
        let err = save_preset(&root, "One more", &[], two_audio(1)).unwrap_err();
        assert_eq!(err, "There are 256 sample presets already. Delete one first.");
        // An import whose samples cannot be kept fails whole, naming why; nothing is written.
        let file = scratch.path("kit.dawsudrum");
        write_fixture(&file, "My kit", two_audio(2));
        let err = import_drum_file(&root, &file).unwrap_err();
        assert_eq!(err, "Keeping the drum map's samples: There are 256 sample presets already. Delete one first.");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), MAX_PRESETS);
        // A map without samples still imports.
        let plain = scratch.path("plain.dawsudrum");
        write_fixture(&plain, "Plain", Vec::new());
        assert_eq!(import_drum_file(&root, &plain).unwrap().rows.len(), 2);
        // Samples that already are a preset are not refused by the cap.
        fs::remove_file(dir.join(format!("{}.dawsudrum", guid(1)))).unwrap();
        let (id, created) = save_preset(&root, "Last", &[], two_audio(3)).unwrap();
        assert!(created);
        assert_eq!(save_preset(&root, "Again", &[], two_audio(3)).unwrap(), (id, false));
    }

    #[test]
    fn j_a_sample_matching_a_file_in_the_default_samples_folder_is_skipped() {
        let scratch = Scratch::new("presets-defaults-folder");
        let root = data_root("defaults-folder");
        let (defaults, mapset) = (scratch.path("defaults"), scratch.path("mapset"));
        fs::create_dir_all(&defaults).unwrap();
        fs::create_dir_all(&mapset).unwrap();
        let skin_kick = vec![b'R', b'I', b'F', b'F', 42, 0, 1, 2, 3, 4];
        let own_clap = vec![b'R', b'I', b'F', b'F', 43, 9, 8, 7];
        fs::write(defaults.join("drum-hitnormal.wav"), &skin_kick).unwrap();
        fs::write(mapset.join("drum-hitnormal.wav"), &skin_kick).unwrap();
        fs::write(mapset.join("normal-hitclap.wav"), &own_clap).unwrap();
        let source = |name: &str, file: &str| SaveSource {
            name: name.into(),
            key: format!("BeatmapFile|{file}"),
            file: SourceFile::Mapset { folder: mapset.clone(), name: file.into() },
        };
        let sources = vec![source("Kick", "drum-hitnormal.wav"), source("Clap", "normal-hitclap.wav")];
        let status = save_kit_as_preset(&root, &defaults, "Mine", sources.clone(), Vec::new()).unwrap();
        assert!(status.ends_with("Skipped (osu! default or skin sounds): Kick."), "{status}");
        let presets = list(&root);
        assert_eq!(presets.len(), 1);
        let preset = read_preset(&root, &presets[0].id).unwrap();
        assert_eq!(preset.audio.len(), 1);
        assert_eq!(preset.audio[0].bytes, own_clap);
        // Without the folder configured, the same kick is kept.
        let other = data_root("defaults-folder-off");
        save_kit_as_preset(&other, Path::new(""), "Mine", sources, Vec::new()).unwrap();
        assert_eq!(read_preset(&other, &list(&other)[0].id).unwrap().audio.len(), 2);
    }

    #[test]
    fn k_a_kit_is_found_again_after_the_one_with_the_same_sounds_was_deleted() {
        let scratch = Scratch::new("presets-same-sounds");
        let root = data_root("same-sounds");
        let import = |name: &str, note: u8| {
            let mut kick = row(1, "Kick", "Skin|drum-hitnormal");
            kick.midi_note = Some(note);
            let map = DrumMap { id: guid(100), name: name.into(), rows: vec![kick, row(2, "Snare", "Skin|normal-hitclap")], audio: two_audio(1) };
            let file = scratch.path(&format!("{name}.dawsudrum"));
            fs::write(&file, write_dawsudrum(&map).unwrap()).unwrap();
            import_drum_file(&root, &file).unwrap();
        };
        import("Kit A", 36);
        import("Kit B", 38);
        let presets = list(&root);
        assert_eq!(presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Kit A", "Kit B"]);
        assert!(delete_preset(&root, &presets[0].id).unwrap());
        import("Kit B", 38);
        assert_eq!(list(&root).iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Kit B"], "Kit B is there once");
    }
}
