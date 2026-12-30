use super::{Application, Clips, DrumView, KitEntry, Token, destination::Destination};
use crate::{drum_view::visible_lanes, drum_view_snapshot::resolve_row_lane_index, pending};
use dawsu_foundation::{SampleIdentity, digest::sha256_hex, safe_write};
use dawsu_hitsounding::{
    LaneSource,
    drum_kit::{self, DrumKit, KitLane, MAX_KIT_BYTES},
    drums::{MAX_AUDIO_BYTES, MAX_AUDIO_TOTAL},
};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub(super) fn capture(app: &Application, drums: &DrumView, name: String, token: &Token) -> Result<DrumKit, String> {
    let doc = app.document().ok_or("Open a difficulty first.")?;
    let mut map = drums.kit_for(doc).ok_or("Open Drum Map Setup first.")?.preset.clone();
    map.audio.clear();
    let visible = visible_lanes(app);
    let hits = doc.composer.hitsounds();
    let mut lanes = BTreeMap::new();
    for row in &map.rows {
        let Some(key) = &row.lane else { continue };
        let missing = || format!("{} needs a sample. Render or assign a sound first.", row.name);
        let index = resolve_row_lane_index(&visible, hits, key).ok_or_else(missing)?;
        let lane = &visible[index];
        let identity = lane.identity.clone();
        let slot = hits.lane_slot(&identity).filter(|id| *id != &identity).cloned();
        if app.sample_editor_live_lane_clip(hits, &lane.plays_as()).is_some() {
            return Err(format!("Apply or discard the Sample Editor preview for {} first.", row.name));
        }
        let file = match &lane.source {
            LaneSource::Skin
                if key.starts_with("Skin|")
                    && matches!(identity, SampleIdentity::Standard { .. })
                    && dawsu_hitsounding::drums::DrumFamily::osu_lane_of_key(key).is_some_and(|id| id == identity || slot.as_ref() == Some(&id)) =>
            {
                None
            }
            LaneSource::File(name) if !name.to_ascii_lowercase().starts_with(crate::app_drum_vst::VST_DRUM_LANE_PREFIX) => {
                pending::bare_name(name).map_err(|_| missing())?;
                Some(name.clone())
            }
            _ => return Err(missing()),
        };
        lanes.insert(row.id.clone(), KitLane { identity, slot, file });
    }
    let silent = app.silent_drums(drums);
    Ok(DrumKit {
        name,
        map,
        lanes,
        audio: BTreeMap::new(),
        defaults: token.defaults.clone(),
        silent_by_drum: silent.selected,
        silent_rows: silent.drums.iter().filter(|d| d.on).map(|d| d.id.clone()).collect(),
    })
}

pub(super) fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let info = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > limit as u64 {
        return Err("Expected a regular file within the size limit.".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path).and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("File exceeds the size limit.".into());
    }
    Ok(bytes)
}

fn check_path(path: &Path) -> Result<(), String> {
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dawsukit")) {
        return Err("Choose a .dawsukit file.".into());
    }
    Ok(())
}

pub(super) fn load(path: &Path) -> Result<(DrumKit, String), String> {
    check_path(path)?;
    let bytes = read(path, MAX_KIT_BYTES)?;
    Ok((drum_kit::decode(&bytes)?, sha256_hex(&bytes)))
}

pub(super) fn clips(kit: &DrumKit) -> Result<Clips, String> {
    // At most 64 MiB decoded per sound and 256 MiB in total, including every channel.
    let mut remaining = 64 * 1024 * 1024;
    let mut clips = Clips::new();
    for (name, bytes) in &kit.audio {
        let ext = name.rsplit_once('.').ok_or("Missing sample extension.")?.1.to_ascii_lowercase();
        let valid = match ext.as_str() {
            "wav" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE"),
            "ogg" => bytes.starts_with(b"OggS"),
            "mp3" => bytes.starts_with(b"ID3") || matches!(bytes.as_slice(),[0xff,next,..] if next & 0xe6 == 0xe2),
            _ => false,
        };
        if !valid {
            return Err(format!("{name} is not a supported WAV, OGG or MP3 sample."));
        }
        let clip = dawsu_audio::decode_bytes_bounded(bytes.clone(), Some(&ext), remaining.min(16 * 1024 * 1024)).map_err(|e| format!("{name}: {e}"))?;
        if clip.samples.iter().any(|s| !s.is_finite()) {
            return Err(format!("{name} contains invalid audio."));
        }
        remaining -= clip.samples.len();
        clips.insert(name.clone(), clip);
    }
    Ok(clips)
}

pub(super) fn encode(mut kit: DrumKit, dest: &Destination) -> Result<(String, Vec<u8>), String> {
    let songs = dest.songs()?;
    let mut remaining = MAX_AUDIO_TOTAL;
    for row in &kit.map.rows {
        let Some(name) = kit.lanes.get(&row.id).and_then(|l| l.file.as_ref()) else { continue };
        if kit.audio.contains_key(name) {
            continue;
        }
        if songs.contains(&name.to_lowercase()) {
            return Err(format!("{} uses the song. Assign a drum sample first.", row.name));
        }
        let bytes = dest.sample(name, remaining.min(MAX_AUDIO_BYTES)).map_err(|e| format!("{}: cannot read {name}. {e}", row.name))?;
        remaining -= bytes.len();
        kit.audio.insert(name.clone(), bytes);
    }
    let bytes = drum_kit::encode(&kit)?;
    clips(&kit)?;
    Ok((kit.name, bytes))
}

fn library_path(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{}.dawsukit", sha256_hex(name.to_lowercase().as_bytes())))
}

pub(super) fn list(folder: &Path) -> Result<Vec<KitEntry>, String> {
    let dir = match fs::read_dir(folder) {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut entries = Vec::new();
    for entry in dir {
        let path = entry.map_err(|e| e.to_string())?.path();
        if let Ok((kit, _)) = load(&path)
            && path == library_path(folder, &kit.name)
        {
            entries.push(KitEntry { name: kit.name, path });
        }
    }
    entries.sort_by_cached_key(|e| e.name.to_lowercase());
    Ok(entries)
}

pub(super) fn save(
    folder: &Path,
    portable: Option<PathBuf>,
    name: &str,
    bytes: &[u8],
    authorize: impl FnOnce() -> Result<(), String>,
) -> Result<(String, Option<Vec<KitEntry>>), String> {
    let local = portable.is_none();
    let path = portable.unwrap_or_else(|| library_path(folder, name));
    check_path(&path)?;
    authorize()?;
    if local {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    safe_write::create(&path, bytes).map_err(|e| format!("Could not save {name}. Choose an unused name. {e}"))?;
    let entries = if local { Some(list(folder)?) } else { None };
    Ok((format!("Saved Drum Kit {name}."), entries))
}
