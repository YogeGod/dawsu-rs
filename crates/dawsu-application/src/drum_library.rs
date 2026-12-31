//! Persistent multi-map Drum Map library (`<data_root>/drum-maps/<guid>.dawsudrum`),
//! atomic `.dawsudrum` export, and row-editing helpers for [`crate::drum_view`].

use crate::drum_view::lane_plan::{LanePlan, is_virtual as is_virtual_lane};
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome};
use dawsu_foundation::{SampleIdentity, SampleSet};
use dawsu_hitsounding::{
    Lane, LaneSource,
    drums::{
        BUILTIN_DRUM_MAPS, DEFAULT_OSU_KIT_NAME, DrumAudio, DrumFileRefusal, DrumMap, DrumRow, INSTRUMENT_KIT_PRESETS, MAX_DAWSUDRUM_BYTES,
        VALID_SNAP_DIVISORS, is_valid_drum_name, is_valid_guid, read_dawsudrum, write_dawsudrum,
    },
};
use serde::Serialize;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_LIBRARY_MAPS: usize = 64;
const BUILTIN_PREFIX: &str = "builtin:";

/// One entry in the Cubase 2-pane Drum Map Setup left sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrumMapListItem {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pack: bool,
    pub active: bool,
    pub row_count: usize,
}

/// Cached user Drum Map library rooted at `<data_root>/drum-maps/`, plus installed/community pack maps.
#[derive(Default)]
pub(crate) struct DrumMapLibrary {
    loaded_root: Option<PathBuf>,
    /// The [`LIBRARY_GENERATION`] the maps were read at.
    loaded_generation: u64,
    maps: Vec<DrumMap>,
    pack_maps: Vec<DrumMap>,
    seq: u64,
}

/// Bumped when "Apply to all drum maps" writes the library's files, so every cached library
/// reads them again on its next use.
static LIBRARY_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl DrumMapLibrary {
    /// Lazily loads `<data_root>/drum-maps/*.dawsudrum` and installed/community pack `.dawsudrum`
    /// maps once per `data_root` (zero per-frame disk I/O), and again after "Apply to all drum maps".
    pub(crate) fn ensure_loaded(&mut self, data_root: &Path) {
        self.ensure_discovered(data_root, default_pack_drum_maps_dir);
    }

    fn ensure_discovered(&mut self, data_root: &Path, discover: impl FnOnce(&Path) -> Option<PathBuf>) {
        let generation = LIBRARY_GENERATION.load(std::sync::atomic::Ordering::Relaxed);
        if self.loaded_root.as_deref() == Some(data_root) && self.loaded_generation == generation {
            return;
        }
        // An empty discovery is cached too, so the disk is not searched again every frame.
        let pack_dir = discover(data_root);
        self.loaded_root = Some(data_root.to_path_buf());
        self.loaded_generation = generation;
        self.maps.clear();
        self.pack_maps = crate::media_pool::load_pack_drum_maps(pack_dir.as_deref());
        let dir = library_dir(data_root);
        let Ok(entries) = fs::read_dir(&dir) else {
            return;
        };
        let mut seen = HashSet::new();
        for entry in entries.flatten() {
            if self.maps.len() >= MAX_LIBRARY_MAPS {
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
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_valid_guid(stem) {
                continue;
            }
            let Ok(file) = File::open(&path) else {
                continue;
            };
            let mut text = String::new();
            if file.take(MAX_DAWSUDRUM_BYTES as u64 + 1).read_to_string(&mut text).is_err() {
                continue;
            }
            let Ok(mut map) = read_dawsudrum(&text) else {
                continue;
            };
            map.audio = Vec::new();
            if map.id.eq_ignore_ascii_case(stem) && seen.insert(map.id.to_ascii_lowercase()) {
                self.maps.push(map);
            }
        }
        sort_library(&mut self.maps);
    }

    pub(crate) fn contains_id(&self, id: &str) -> bool {
        self.maps.iter().any(|m| m.id == id)
    }

    pub(crate) fn is_installed_pack(&self, id: &str) -> bool {
        self.pack_maps.iter().any(|m| m.id == id)
    }

    pub(crate) fn get(&self, id: &str) -> Option<&DrumMap> {
        self.maps.iter().find(|m| m.id == id).or_else(|| self.pack_maps.iter().find(|m| m.id == id))
    }

    pub(crate) fn find_by_name_ci(&self, name: &str) -> Option<&DrumMap> {
        let needle = name.trim();
        self.maps.iter().find(|m| m.name.trim().eq_ignore_ascii_case(needle))
    }

    pub(crate) fn first_id(&self) -> Option<&str> {
        self.maps.first().map(|m| m.id.as_str())
    }

    pub(crate) fn next_guid(&mut self, avoid: &HashSet<String>) -> String {
        let salt = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1u64, |d| d.as_nanos() as u64);
        loop {
            self.seq = self.seq.wrapping_add(1);
            let hi = (((salt ^ (self.seq.wrapping_mul(0x9e37_79b9_7f4a_7c15))) as u32) & 0x00ff_ffff) | 1;
            let lo = (self.seq ^ (salt >> 16)) & 0x0000_ffff_ffff_ffff;
            let id = format!("d1{hi:06x}-0000-4000-8000-{lo:012x}");
            let taken = avoid.contains(&id) || self.maps.iter().chain(&self.pack_maps).any(|m| m.id == id || m.rows.iter().any(|r| r.id == id));
            if !taken && is_valid_guid(&id) {
                return id;
            }
        }
    }

    fn unique_name(&self, base: &str) -> String {
        let mut taken: HashSet<String> = self.maps.iter().chain(&self.pack_maps).map(|m| m.name.to_ascii_lowercase()).collect();
        for &(name, _) in BUILTIN_DRUM_MAPS {
            taken.insert(name.to_ascii_lowercase());
        }
        for &name in INSTRUMENT_KIT_PRESETS {
            taken.insert(name.to_ascii_lowercase());
        }
        unique_name_in(&taken, base, "Custom Drum Map")
    }
}

/// `base` cut to 128 UTF-16 units and made unique against the lower-case names in `taken`.
pub(crate) fn unique_name_in(taken: &HashSet<String>, base: &str, fallback: &str) -> String {
    let clean = truncate_utf16(base.trim(), 128);
    let seed = if clean.is_empty() { fallback.to_string() } else { clean };
    if !taken.contains(&seed.to_ascii_lowercase()) && is_valid_drum_name(&seed) {
        return seed;
    }
    for n in 2..=999 {
        let suffix = format!(" {n}");
        let prefix = truncate_utf16(&seed, 128 - suffix.len());
        let candidate = format!("{prefix}{suffix}");
        if !taken.contains(&candidate.to_ascii_lowercase()) && is_valid_drum_name(&candidate) {
            return candidate;
        }
    }
    let prefix = truncate_utf16(&seed, 128 - 7);
    format!("{prefix} Custom")
}

impl DrumMapLibrary {
    /// Saves a reusable user map to `<data_root>/drum-maps/<id>.dawsudrum` atomically via `safe_write`.
    pub(crate) fn save_map(&mut self, data_root: &Path, map: &DrumMap) -> Result<(), String> {
        self.ensure_loaded(data_root);
        if !is_valid_guid(&map.id) {
            return Err("Drum map id is not a valid GUID.".into());
        }
        if !self.contains_id(&map.id) && self.maps.len() >= MAX_LIBRARY_MAPS {
            return Err("Drum map library reached the 64-map limit.".into());
        }
        let mut sanitized = map.clone();
        sanitized.audio = Vec::new();
        // Never leak synthetic per-diff `vst-drum-*` virtual lane keys into shared library templates.
        for row in &mut sanitized.rows {
            if row.lane.as_deref().and_then(|k| k.strip_prefix("BeatmapFile|")).is_some_and(|f| f.starts_with("vst-drum-")) {
                row.lane = None;
            }
        }
        let json = write_dawsudrum(&sanitized).map_err(|e| e.to_string())?;
        let dir = library_dir(data_root);
        fs::create_dir_all(&dir).map_err(|e| format!("Creating drum maps folder: {e}"))?;
        let path = library_file(data_root, &sanitized.id)?;
        safe_write::write_new(&path, json.as_bytes()).map_err(|e| format!("Saving drum map: {e}"))?;
        if let Some(existing) = self.maps.iter_mut().find(|m| m.id == sanitized.id) {
            *existing = sanitized;
        } else {
            self.maps.push(sanitized);
        }
        sort_library(&mut self.maps);
        Ok(())
    }

    /// Creates a new editable 4-piece GM starter drum map on the user's drum sound defaults
    /// (`choices`, the preferences), persists it, and returns it.
    pub(crate) fn create_new(&mut self, data_root: &Path, choices: &std::collections::BTreeMap<String, String>) -> Result<DrumMap, String> {
        self.ensure_loaded(data_root);
        let mut used = HashSet::new();
        let map_id = self.next_guid(&used);
        used.insert(map_id.clone());
        struct StarterRow {
            name: &'static str,
            note: u8,
            choke_group: Option<u8>,
            snap_divisor: Option<u32>,
        }
        let starter = [
            StarterRow { name: "Acoustic Bass Drum", note: 36, choke_group: None, snap_divisor: Some(4) },
            StarterRow { name: "Acoustic Snare", note: 38, choke_group: None, snap_divisor: Some(4) },
            StarterRow { name: "Closed Hi-Hat", note: 42, choke_group: Some(1), snap_divisor: Some(8) },
            StarterRow { name: "Crash Cymbal 1", note: 49, choke_group: None, snap_divisor: Some(2) },
        ];
        let mut rows = Vec::with_capacity(starter.len());
        for s in starter {
            let id = self.next_guid(&used);
            used.insert(id.clone());
            rows.push(DrumRow {
                id,
                kind: dawsu_hitsounding::drums::DrumKind::from_name(s.name),
                color: None,
                name: s.name.into(),
                lane: None,
                slot: None,
                midi_note: Some(s.note),
                choke_group: s.choke_group,
                input_note: Some(s.note),
                midi_channel: Some(10),
                strength: None,
                input_velocity: None,
                snap_divisor: s.snap_divisor,
                muted: false,
                piece: None,
            });
        }
        let mut map = DrumMap { id: map_id, name: self.unique_name("Custom Drum Map"), rows, audio: Vec::new() };
        dawsu_hitsounding::drums::DrumFamily::apply_sound_defaults(&mut map, true, &dawsu_hitsounding::drums::DrumFamily::sound_table(choices));
        self.save_map(data_root, &map)?;
        Ok(map)
    }

    /// Clones `source` with fresh GUIDs and a unique `"<name> (Copy)"` name and persists it.
    pub(crate) fn duplicate(&mut self, data_root: &Path, source: &DrumMap) -> Result<DrumMap, String> {
        self.ensure_loaded(data_root);
        let mut used = HashSet::new();
        let map_id = self.next_guid(&used);
        used.insert(map_id.clone());
        let rows = source
            .rows
            .iter()
            .map(|r| {
                let id = self.next_guid(&used);
                used.insert(id.clone());
                let mut cloned = r.clone();
                cloned.id = id;
                cloned
            })
            .collect();
        let prefix = truncate_utf16(source.name.trim(), 128 - " (Copy)".len());
        let base_copy = if prefix.is_empty() { "Custom Drum Map (Copy)".to_string() } else { format!("{prefix} (Copy)") };
        let map = DrumMap { id: map_id, name: self.unique_name(&base_copy), rows, audio: Vec::new() };
        self.save_map(data_root, &map)?;
        Ok(map)
    }

    /// Imports an external map into the persistent user library under a fresh GUID so imported
    /// files never collide with built-in preset GUIDs or previously imported entries.
    pub(crate) fn import_and_save(&mut self, data_root: &Path, mut map: DrumMap) -> Result<DrumMap, String> {
        self.ensure_loaded(data_root);
        // The same file again: its saved map, not a numbered copy of it.
        if let Some(saved) = self.find_by_name_ci(&map.name).filter(|saved| saved.rows == map.rows) {
            return Ok(saved.clone());
        }
        let used: HashSet<String> = map.rows.iter().map(|r| r.id.clone()).collect();
        map.id = self.next_guid(&used);
        map.name = self.unique_name(&map.name);
        map.audio = Vec::new();
        self.save_map(data_root, &map)?;
        Ok(map)
    }

    /// Removes a user library map by GUID. Refuses built-in and installed pack presets.
    pub(crate) fn remove(&mut self, data_root: &Path, id: &str) -> Result<bool, String> {
        self.ensure_loaded(data_root);
        if id.starts_with(BUILTIN_PREFIX) || (!self.contains_id(id) && self.is_installed_pack(id)) {
            return Err("Built-in drum map presets cannot be removed.".into());
        }
        if !is_valid_guid(id) {
            return Err("Select a saved custom drum map to remove.".into());
        }
        let path = library_file(data_root, id)?;
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("Removing drum map: {e}"))?;
        }
        let before = self.maps.len();
        self.maps.retain(|m| m.id != id);
        Ok(self.maps.len() != before)
    }

    /// Builds the left-sidebar `Drum maps` list: user maps, built-in presets, then pack drum maps.
    pub(crate) fn list_items(&self, active_id: &str, active_name: &str, active_rows: usize) -> Vec<DrumMapListItem> {
        let mut items = Vec::new();
        let mut active_matched = false;
        for map in &self.maps {
            let is_active = map.id == active_id;
            active_matched |= is_active;
            let row_count = if is_active { active_rows } else { map.rows.len() };
            items.push(DrumMapListItem { id: map.id.clone(), name: map.name.clone(), builtin: false, pack: false, active: is_active, row_count });
        }
        let mut builtin_names: Vec<&'static str> = vec!["General MIDI", DEFAULT_OSU_KIT_NAME];
        for name in INSTRUMENT_KIT_PRESETS.iter().copied().chain(BUILTIN_DRUM_MAPS.iter().map(|(n, _)| *n)) {
            if !builtin_names.contains(&name) {
                builtin_names.push(name);
            }
        }
        for name in builtin_names {
            let id = builtin_id(name);
            let is_active = !active_matched && (active_id == id || !active_id.starts_with("da57") && active_name == name);
            active_matched |= is_active;
            let row_count = if is_active { active_rows } else { 0 };
            items.push(DrumMapListItem { id, name: name.to_string(), builtin: true, pack: false, active: is_active, row_count });
        }
        for map in &self.pack_maps {
            if self.maps.iter().any(|u| u.id.eq_ignore_ascii_case(&map.id)) {
                continue;
            }
            let is_active = !active_matched && map.id == active_id;
            active_matched |= is_active;
            let row_count = if is_active { active_rows } else { map.rows.len() };
            items.push(DrumMapListItem { id: map.id.clone(), name: map.name.clone(), builtin: true, pack: true, active: is_active, row_count });
        }
        if !active_matched && !active_name.is_empty() {
            let (id, name, row_count) = (active_id.to_string(), active_name.to_string(), active_rows);
            items.insert(0, DrumMapListItem { id, name, builtin: false, pack: false, active: true, row_count });
        }
        items
    }
}

pub(crate) fn builtin_id(name: &str) -> String {
    format!("{BUILTIN_PREFIX}{name}")
}

pub(crate) fn parse_builtin_id(id: &str) -> Option<&str> {
    id.strip_prefix(BUILTIN_PREFIX)
}

pub(crate) fn default_pack_drum_maps_dir(data_root: &Path) -> Option<PathBuf> {
    crate::media_pool::installed_drum_maps_dir_for(data_root)
}

fn library_dir(data_root: &Path) -> PathBuf {
    data_root.join("drum-maps")
}

fn library_file(data_root: &Path, id: &str) -> Result<PathBuf, String> {
    if !is_valid_guid(id) {
        return Err("Invalid drum map id.".into());
    }
    Ok(library_dir(data_root).join(format!("{id}.dawsudrum")))
}

fn sort_library(maps: &mut [DrumMap]) {
    maps.sort_by(|a, b| dawsu_foundation::natural_cmp(&a.name, &b.name).then_with(|| a.id.cmp(&b.id)));
}

// ---------------------------------------------------------------- Row edit & export helpers

pub(crate) fn add_row(preset: &mut DrumMap, library: &mut DrumMapLibrary) -> Result<(), String> {
    let used: HashSet<String> = preset.rows.iter().map(|r| r.id.clone()).collect();
    let id = library.next_guid(&used);
    let next_note = preset.rows.iter().filter_map(|r| r.midi_note).max().map_or(36, |n| n.saturating_add(1).min(127));
    let name = format!("Sound {}", preset.rows.len() + 1);
    preset.rows.push(DrumRow {
        id,
        kind: dawsu_hitsounding::drums::DrumKind::from_name(&name),
        color: None,
        name,
        lane: None,
        slot: None,
        midi_note: Some(next_note),
        choke_group: None,
        input_note: Some(next_note),
        midi_channel: Some(10),
        strength: None,
        input_velocity: None,
        snap_divisor: Some(4),
        muted: false,
        piece: None,
    });
    preset.validate().map_err(|e| e.to_string())
}

pub(crate) fn remove_rows(preset: &mut DrumMap, row_indexes: &[usize]) -> Result<(), String> {
    if row_indexes.iter().any(|&i| i >= preset.rows.len()) {
        return Err("That drum row does not exist.".into());
    }
    let mut index = 0..;
    preset.rows.retain(|_| index.next().is_some_and(|i| !row_indexes.contains(&i)));
    // A drum left alone in its unfolding lane is a lane of its own again.
    let alone = |i: &usize| preset.rows[*i].piece.as_ref().is_some_and(|piece| preset.piece_rows(piece).len() == 1);
    let alone: Vec<usize> = (0..preset.rows.len()).filter(alone).collect();
    alone.into_iter().for_each(|i| preset.rows[i].piece = None);
    Ok(())
}

pub(crate) fn rename_row(preset: &mut DrumMap, row_index: usize, name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if !is_valid_drum_name(trimmed) {
        return Err("Instrument name must be 1 to 128 characters.".into());
    }
    let row = preset.rows.get_mut(row_index).ok_or("That drum row does not exist.")?;
    // A kind the old name gave follows the new name; a kind set on its own stays.
    if row.kind == dawsu_hitsounding::drums::DrumKind::from_name(&row.name) {
        row.kind = dawsu_hitsounding::drums::DrumKind::from_name(trimmed);
    }
    row.name = trimmed.to_string();
    Ok(())
}

pub(crate) fn set_input_note(preset: &mut DrumMap, row_index: usize, note: Option<u8>) -> Result<(), String> {
    let row = preset.rows.get_mut(row_index).ok_or("That drum row does not exist.")?;
    row.input_note = note.map(|n| n.min(127));
    Ok(())
}

pub(crate) fn set_midi_channel(preset: &mut DrumMap, row_index: usize, channel: Option<u8>) -> Result<(), String> {
    if let Some(ch) = channel
        && !(1..=16).contains(&ch)
    {
        return Err("MIDI channel must be between 1 and 16.".into());
    }
    let row = preset.rows.get_mut(row_index).ok_or("That drum row does not exist.")?;
    row.midi_channel = channel;
    Ok(())
}

pub(crate) fn set_snap_divisor(preset: &mut DrumMap, row_index: usize, divisor: Option<u32>) -> Result<(), String> {
    if let Some(d) = divisor
        && !VALID_SNAP_DIVISORS.contains(&d)
    {
        return Err("Unsupported snap divisor.".into());
    }
    let row = preset.rows.get_mut(row_index).ok_or("That drum row does not exist.")?;
    row.snap_divisor = divisor;
    Ok(())
}

/// Atomically exports `kit` as `.dawsudrum` using `safe_write::replace` (with backups if overwriting)
/// or `safe_write::create` when creating a new file.
pub(crate) fn export_map_to_path(kit: &DrumMap, data_root: &Path, path: &Path) -> Result<(), String> {
    // The limits of `DrumMap::validate`, said plainly before its own wording can show.
    use dawsu_hitsounding::drums::{MAX_AUDIO, MAX_AUDIO_BYTES, MAX_AUDIO_TOTAL};
    let total: usize = kit.audio.iter().map(|a| a.bytes.len()).sum();
    if kit.audio.iter().any(|a| a.bytes.len() > MAX_AUDIO_BYTES) {
        return Err("A sample is over 32 MB. Choose a sample preset with smaller samples.".into());
    }
    if total > MAX_AUDIO_TOTAL || kit.audio.len() > MAX_AUDIO {
        return Err("The samples are over 64 MB or 512 files in all. Choose a smaller sample preset.".into());
    }
    let text = write_dawsudrum(kit).map_err(|e| match e {
        DrumFileRefusal::TooLarge { .. } => "The drum map with its samples is over 96 MB.".to_string(),
        other => format!("This drum map cannot be saved: {other}."),
    })?;
    let bytes = text.as_bytes();
    match fs::read(path) {
        Ok(expected) => {
            let backups = BackupPolicy::new(data_root.join("backups"), 5);
            match safe_write::replace(path, &expected, bytes, &backups).map_err(|e| e.to_string())? {
                WriteOutcome::Saved { .. } => Ok(()),
                WriteOutcome::ChangedOnDisk => Err("The drum map file changed while saving. Choose a new file or try again.".into()),
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => safe_write::create(path, bytes).map_err(|e| e.to_string()),
        Err(err) => Err(err.to_string()),
    }
}

/// Sample display filename and osu! sample-set pill tag for a matched lane.
pub(crate) fn lane_display_meta(lane: &Lane) -> (Option<String>, Option<String>) {
    let sample = match &lane.source {
        LaneSource::File(name) => Some(name.clone()),
        LaneSource::Skin => Some(format!("{}.wav", crate::lane_name(&lane.identity))),
    };
    let set = match &lane.identity {
        SampleIdentity::Standard { set, .. } => Some(
            match set {
                SampleSet::Normal => "Normal",
                SampleSet::Soft => "Soft",
                SampleSet::Drum => "Drum",
            }
            .to_string(),
        ),
        SampleIdentity::File(_) => Some("File".to_string()),
    };
    (sample, set)
}

/// Parses a `.dawsudrum`, Cubase `.drm`, or GGD `.nka` file from disk with bounded reads. The map
/// comes back without audio; a `.dawsudrum` file's samples come back split off beside it.
pub(crate) fn parse_drum_file_with_audio(path: &Path) -> Result<(DrumMap, Vec<DrumAudio>), String> {
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("").to_ascii_lowercase();
    let limit = match ext.as_str() {
        "dawsudrum" => MAX_DAWSUDRUM_BYTES,
        "drm" => 16 * 1024 * 1024,
        "nka" => 65_536,
        _ => return Err("Choose a .dawsudrum, Cubase .drm, or GGD .nka file.".into()),
    };
    let file = File::open(path).map_err(|error| format!("Opening drum map: {error}"))?;
    let mut limited = file.take(limit as u64 + 1);
    let mut text = String::new();
    limited.read_to_string(&mut text).map_err(|error| format!("Reading drum map: {error}"))?;
    let mut preset = if ext == "drm" {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Drum map");
        let mut n = 0u64;
        let mut new_id = || {
            n += 1;
            format!("d0000002-0000-4000-8000-{n:012x}")
        };
        dawsu_hitsounding::drums::read_drm(&text, stem, &mut new_id).map_err(|error| error.to_string())?
    } else if ext == "nka" {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("GGD Kit");
        let art = dawsu_hitsounding::drums::ggd_kit(&text).map_err(|error| error.to_string())?;
        let mut n = 0u64;
        let mut new_id = || {
            n += 1;
            format!("d0000003-0000-4000-8000-{n:012x}")
        };
        dawsu_hitsounding::drums::drum_map_from_kit(stem, &art, false, &mut new_id)
    } else {
        read_dawsudrum(&text).map_err(|error| error.to_string())?
    };
    let audio = std::mem::take(&mut preset.audio);
    Ok((preset, audio))
}

pub(crate) fn read_and_bind_builtin(name: &str, lanes: &[Lane]) -> Result<DrumMap, String> {
    let (_, json_text) = BUILTIN_DRUM_MAPS.iter().find(|(preset_name, _)| *preset_name == name).ok_or_else(|| format!("Unknown drum map preset: {name}"))?;
    let mut preset = read_dawsudrum(json_text).map_err(|error| error.to_string())?;
    preset.audio = Vec::new();
    bind_preset_lanes(&mut preset, lanes);
    Ok(preset)
}

pub(crate) fn bind_preset_lanes(preset: &mut DrumMap, lanes: &[Lane]) {
    use dawsu_hitsounding::drums::{lane_for_key, lane_key};
    for row in &mut preset.rows {
        let Some(key) = row.lane.as_deref() else {
            continue;
        };
        // A missing file is not a request for a skin sound or a higher index.
        // Keep the unresolved key so Setup can offer an explicit relink.
        if let Some(index) = lane_for_key(key, lanes) {
            row.lane = Some(lane_key(&lanes[index]));
        }
    }
}

pub(crate) fn truncate_utf16(text: &str, max_units: usize) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for ch in text.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            break;
        }
        out.push(ch);
        units += len;
    }
    out.trim_end().to_string()
}

/// Resolves each drum row's owned lane indices (its primary lane plus unclaimed merged audio-group
/// siblings, excluding lanes explicitly assigned to other rows), matching `build_decorated_view`.
pub(crate) fn row_member_lane_indices(app: &crate::Application, preset: &DrumMap, lanes: &[Lane]) -> Vec<Vec<usize>> {
    row_members_with(preset, lanes, &|id| app.lane_clip(id))
}

pub(crate) fn row_members_with(
    preset: &DrumMap,
    lanes: &[Lane],
    clip: &impl Fn(&SampleIdentity) -> Option<std::sync::Arc<dawsu_audio::AudioClip>>,
) -> Vec<Vec<usize>> {
    use dawsu_hitsounding::drums::lane_for_key;
    use std::collections::HashMap;
    let lane_refs: Vec<&Lane> = lanes.iter().collect();
    // Hit counts choose the group's primary, but membership alone is used here.
    let (groups, group_of) = crate::sound_groups::group_lanes_by_sound(&lane_refs, clip, &HashMap::new(), true);
    let explicit_idxs: HashSet<usize> = preset.rows.iter().filter_map(|row| row.lane.as_deref().and_then(|key| lane_for_key(key, lanes))).collect();
    let mut claimed = explicit_idxs;
    let mut merged_by_primary: HashMap<usize, Vec<usize>> = HashMap::new();
    preset
        .rows
        .iter()
        .map(|row| {
            let Some(primary) = row.lane.as_deref().and_then(|key| lane_for_key(key, lanes)) else {
                return Vec::new();
            };
            merged_by_primary
                .entry(primary)
                .or_insert_with(|| {
                    let mut members = vec![primary];
                    if let Some(g) = group_of[primary] {
                        for &sibling in &groups[g].member_indices {
                            if sibling != primary && claimed.insert(sibling) {
                                members.push(sibling);
                            }
                        }
                    }
                    members
                })
                .clone()
        })
        .collect()
}

/// Applies persisted `row.muted == true` flags to mapped lanes (and their merged audio-group
/// siblings) on open or map switch.
pub(crate) fn apply_persisted_mutes(app: &mut crate::Application, preset: &DrumMap, lanes: &[Lane]) {
    let members_by_row = row_member_lane_indices(app, preset, lanes);
    for (row, members) in preset.rows.iter().zip(members_by_row) {
        if !row.muted {
            continue;
        }
        for idx in members {
            app.set_lane_muted(&lanes[idx].identity, true);
        }
    }
}

/// The osu! hitsound a drum row can write to in Drum Map Setup: each sampleset's hitnormal,
/// whistle, finish and clap (index 0 is the skin's sound; 1 and up a custom index).
pub fn drum_osu_target(set: SampleSet, sound: dawsu_foundation::Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: dawsu_foundation::Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(index) }
}

impl crate::Application {
    /// Makes the osu! hitsound lane `target` a shown lane of this difficulty, so a drum row can
    /// be assigned to it even when only Drum VST3 kit lanes are shown, and gives back the lane
    /// key to assign (`DrumMapAction::AssignRow`). It adds no hit and writes no file.
    pub fn ensure_drum_target_lane(&mut self, target: &SampleIdentity) -> Option<String> {
        let doc = self.doc_session.document.as_mut()?;
        let shown = doc.composer.lanes.contains(target) && !doc.composer.hitsounds().is_lane_hidden(target);
        if !shown {
            doc.composer.history.update_external(|hits| hits.ensure_virtual_lane(target));
            if !doc.composer.lanes.contains(target) {
                doc.composer.lanes.push(target.clone());
            }
        }
        let key = doc.composer.hitsounds().lane(target).map(dawsu_hitsounding::drums::lane_key);
        if !shown {
            self.bump_view_revision();
        }
        key
    }

    /// Puts each Drum VST3 kit row on its default osu! hitsound lane (the user's drum sound
    /// defaults over [`dawsu_hitsounding::drums::DRUM_FAMILY_SOUNDS`]): every row on an old
    /// `vst-drum-*` lane, and with `include_unassigned` every unassigned row with a note. The notes
    /// on an old `vst-drum-*` lane move with their row in one Undo step, and the emptied lane is
    /// hidden. A hitsound another row already plays is never given out. It writes no file.
    pub fn move_drum_rows_to_osu_lanes(&mut self, kit: &mut DrumMap, include_unassigned: bool) {
        self.reroute_drum_rows(kit, "Move drum rows to osu! hitsounds", |row, is_virtual| match row.lane.as_deref() {
            Some(key) => is_virtual(key),
            None => include_unassigned && row.midi_note.is_some(),
        });
    }

    /// "Apply to all drum maps" on the open difficulty's drum map: puts its rows on the user's
    /// drum sound defaults, with `replace` every row, else only the rows without a lane or on a
    /// `vst-drum-*` lane. The notes of a moved row move with it in one Undo step. It writes no
    /// file. The rows whose lane changed.
    pub fn apply_drum_sound_defaults(&mut self, kit: &mut DrumMap, replace: bool) -> Vec<usize> {
        let before: Vec<Option<String>> = kit.rows.iter().map(|r| r.lane.clone()).collect();
        self.reroute_drum_rows(kit, "Apply drum sound defaults", |row, is_virtual| replace || row.lane.as_deref().is_none_or(is_virtual));
        (0..kit.rows.len()).filter(|&i| kit.rows[i].lane != before[i]).collect()
    }

    /// "Apply to all drum maps" on the user's saved drum maps (`<data_root>/drum-maps`): each file
    /// whose rows change is backed up and written again. The number of maps changed.
    pub fn apply_drum_sound_defaults_to_library(&mut self, replace: bool) -> Result<usize, String> {
        let table = self.drum_sound_table();
        let mut library = DrumMapLibrary::default();
        library.ensure_loaded(&self.shell.data_root);
        let backups = BackupPolicy::new(self.shell.data_root.join("backups"), 5);
        let mut changed = 0;
        for map in &library.maps {
            let mut map = map.clone();
            if dawsu_hitsounding::drums::DrumFamily::apply_sound_defaults(&mut map, replace, &table) == 0 {
                continue;
            }
            let path = library_file(&self.shell.data_root, &map.id)?;
            let read = fs::read(&path).map_err(|e| format!("Reading drum map {}: {e}", map.name))?;
            let text = write_dawsudrum(&map).map_err(|e| e.to_string())?;
            let outcome = safe_write::replace(&path, &read, text.as_bytes(), &backups).map_err(|e| e.to_string());
            // A file written before an error is new on disk too: every cached library reads again.
            LIBRARY_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            match outcome? {
                WriteOutcome::Saved { .. } => changed += 1,
                WriteOutcome::ChangedOnDisk => return Err(format!("The drum map \"{}\" changed while saving. Try again.", map.name)),
            }
        }
        Ok(changed)
    }

    /// Gives the rows `pick` names their default osu! hitsound lanes and moves their notes in one
    /// Undo step called `step`, as [`LanePlan`] works out. Emptied `vst-drum-*` lanes are hidden.
    pub(crate) fn reroute_drum_rows(&mut self, kit: &mut DrumMap, step: &str, pick: impl Fn(&DrumRow, &dyn Fn(&str) -> bool) -> bool) {
        let table = self.drum_sound_table();
        let Some(doc) = self.doc_session.document.as_ref() else {
            return;
        };
        let is_virtual = |key: &str| key.strip_prefix("BeatmapFile|").is_some_and(|file| file.starts_with(crate::app_drum_vst::VST_DRUM_LANE_PREFIX));
        let plan = LanePlan::new(doc.composer.hitsounds(), kit, &table, |row| pick(row, &is_virtual));
        // Tried on a copy, so a refusal leaves the drum map and the hits as they were.
        let mut moved = doc.composer.hitsounds().clone();
        if let Err(error) = plan.apply(&mut moved) {
            self.set_error(Some(error));
            return;
        }
        plan.assign(kit, &moved);
        for lane in plan.new_lanes() {
            self.ensure_drum_target_lane(&lane);
        }
        let Some(doc) = self.doc_session.document.as_mut() else {
            return;
        };
        if plan.changes_hits() {
            // The emptied lanes are hidden in the same Undo step, so Undo shows them with their notes again.
            let _ = doc.composer.history.apply(step, true, |hits| plan.apply(hits));
            self.drop_moved_selection();
        }
        let Some(doc) = self.doc_session.document.as_mut() else {
            return;
        };
        let composer = &mut doc.composer;
        let has_hits = |hits: &dawsu_hitsounding::Hitsounds, lane: &SampleIdentity| hits.moments().iter().any(|m| m.has_hit(lane));
        // Old vst-drum-* lanes without notes are hidden (a lane that still holds notes stays).
        let hits = composer.hitsounds();
        let empty: Vec<SampleIdentity> = hits
            .lanes()
            .iter()
            .filter(|lane| is_virtual_lane(&lane.identity))
            .filter(|lane| !hits.is_lane_hidden(&lane.identity) && !has_hits(hits, &lane.identity))
            .map(|lane| lane.identity.clone())
            .collect();
        if !empty.is_empty() {
            composer.history.update_external(|hits| {
                for lane in &empty {
                    hits.set_lane_hidden(lane, true);
                }
            });
        }
        self.bump_view_revision();
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/drum_library_osu_target_tests.rs"]
mod osu_target_tests;
