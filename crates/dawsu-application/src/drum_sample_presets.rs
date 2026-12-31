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
#[path = "../../../tests/crates/dawsu-application/unit/drum_sample_presets.rs"]
mod tests;
