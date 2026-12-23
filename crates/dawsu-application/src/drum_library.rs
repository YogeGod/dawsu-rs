//! Persistent multi-map Drum Map library (`<data_root>/drum-maps/<guid>.dawsudrum`),
//! atomic `.dawsudrum` export, and row-editing helpers for [`crate::drum_view`].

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
        // An empty discovery is cached too. Probing the filesystem before the
        // generation check used to repeat the search on every pointer frame.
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
        let before = self.maps.len();
        self.maps.retain(|m| m.id != id);
        let path = library_file(data_root, id)?;
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("Removing drum map: {e}"))?;
        }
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
            let is_active = !active_matched && (active_id == id || active_name == name);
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
    use dawsu_hitsounding::drums::lane_for_key;
    use std::collections::HashMap;
    let hit_counts = app.document().map(crate::drum_view::hit_counts_for).unwrap_or_default();
    let lane_refs: Vec<&Lane> = lanes.iter().collect();
    let (groups, group_of) = crate::sound_groups::group_lanes_by_sound(&lane_refs, &|id| app.lane_clip(id), &hit_counts, true);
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
        let table = dawsu_hitsounding::drums::DrumFamily::sound_table(&self.shell.preferences.drum_sound_defaults);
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
    /// Undo step called `step`. All notes are lifted before any is put down, so two rows that
    /// swap hitsounds keep their own notes. Emptied `vst-drum-*` lanes are hidden.
    pub(crate) fn reroute_drum_rows(&mut self, kit: &mut DrumMap, step: &str, pick: impl Fn(&DrumRow, &dyn Fn(&str) -> bool) -> bool) {
        let Some(doc) = self.doc_session.document.as_ref() else {
            return;
        };
        let lanes = doc.composer.hitsounds().lanes();
        let is_virtual = |key: &str| key.strip_prefix("BeatmapFile|").is_some_and(|file| file.starts_with(crate::app_drum_vst::VST_DRUM_LANE_PREFIX));
        let identity_of = |key: &str| {
            // The lane Drum Map Setup shows for the key (other case or file ending included).
            let found = dawsu_hitsounding::drums::lane_for_key(key, lanes).map(|i| lanes[i].identity.clone());
            found.or_else(|| key.strip_prefix("BeatmapFile|").filter(|_| is_virtual(key)).map(|file| SampleIdentity::File(file.to_string())))
        };
        let mut taken = HashSet::new();
        let mut moving = Vec::new();
        for (i, row) in kit.rows.iter().enumerate() {
            if pick(row, &is_virtual) {
                moving.push(i);
            } else if let Some(key) = row.lane.as_deref() {
                taken.extend(identity_of(key));
            }
        }
        let olds: Vec<Option<SampleIdentity>> = moving.iter().map(|&i| kit.rows[i].lane.as_deref().and_then(identity_of)).collect();
        let names: Vec<_> = moving.iter().map(|&i| kit.rows[i].drum_name()).collect();
        let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
        let table = dawsu_hitsounding::drums::DrumFamily::sound_table(&self.shell.preferences.drum_sound_defaults);
        let targets = dawsu_hitsounding::drums::DrumFamily::osu_lanes_with(&names, &taken, &table);
        let mut moves: Vec<(SampleIdentity, SampleIdentity)> = Vec::new();
        for ((&i, target), old) in moving.iter().zip(targets).zip(olds) {
            let Some(key) = self.ensure_drum_target_lane(&target) else { continue };
            kit.rows[i].lane = Some(key);
            moves.extend(old.filter(|old| *old != target).map(|old| (old, target)));
        }
        let Some(doc) = self.doc_session.document.as_mut() else {
            return;
        };
        let composer = &mut doc.composer;
        let has_hits = |hits: &dawsu_hitsounding::Hitsounds, lane: &SampleIdentity| hits.moments().iter().any(|m| m.has_hit(lane));
        let virtual_lane = |lane: &SampleIdentity| matches!(lane, SampleIdentity::File(name) if name.starts_with(crate::app_drum_vst::VST_DRUM_LANE_PREFIX));
        if moves.iter().any(|(old, _)| has_hits(composer.hitsounds(), old)) {
            composer.history.begin(step);
            let _ = composer.history.edit(true, |hits| {
                for at in 0..hits.moments().len() {
                    let moment = dawsu_hitsounding::MomentId(at);
                    let lifted: Vec<_> = moves
                        .iter()
                        .filter(|(old, _)| hits.moment(moment).has_hit(old))
                        .map(|(old, new)| (old.clone(), new.clone(), hits.moment(moment).hit_volume(old), hits.hit_color(moment, old).map(str::to_owned)))
                        .collect();
                    for (old, ..) in &lifted {
                        hits.remove_hit(moment, old);
                    }
                    for (_, new, volume, color) in lifted {
                        if !hits.moment(moment).has_hit(&new) {
                            hits.add_hit_with_volume_and_color(moment, new, volume, color.as_deref());
                        }
                    }
                }
                // Hidden in the same Undo step, so Undo shows the lane with its notes again.
                for (old, _) in moves.iter().filter(|(old, _)| virtual_lane(old)) {
                    hits.set_lane_hidden(old, true);
                }
                Ok::<_, std::convert::Infallible>(())
            });
            composer.history.commit();
        }
        // Old vst-drum-* lanes without notes are hidden (a lane that still holds notes stays).
        let hits = composer.hitsounds();
        let empty: Vec<SampleIdentity> = hits
            .lanes()
            .iter()
            .filter(|lane| virtual_lane(&lane.identity))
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
mod osu_target_tests {
    use crate::drum_view::{DrumMapAction, DrumView};
    use crate::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_test_support::Scratch;

    struct SilentDrumProcessor;
    impl drum_vst::DrumBlockProcessor for SilentDrumProcessor {
        fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_audio_instruments::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            left.fill(0.0);
            right.fill(0.0);
            true
        }
    }

    const MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nMode: 0\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nTitle: Song\r\nArtist: Artist\r\nVersion: Insane\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";

    fn settle(app: &mut Application) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn missing_numbered_sample_never_binds_to_a_longer_index_or_skin() {
        use dawsu_hitsounding::{Lane, LaneSource};
        let scratch = Scratch::new("missing-ghost");
        let mut kit = super::DrumMapLibrary::default().create_new(&scratch.path("data"), &Default::default()).unwrap();
        let key = "BeatmapFile|drum-hitnormal3.wav";
        kit.rows[0].lane = Some(key.into());
        let lane = |index, source| Lane { identity: super::drum_osu_target(SampleSet::Drum, Hitsound::Normal, index), source };
        let lanes = [lane(36, LaneSource::File("drum-hitnormal36.wav".into())), lane(25, LaneSource::File("drum-hitnormal25.wav".into()))];
        super::bind_preset_lanes(&mut kit, &lanes);
        assert_eq!(kit.rows[0].lane.as_deref(), Some(key));
        super::bind_preset_lanes(&mut kit, &[lane(3, LaneSource::Skin)]);
        assert_eq!(kit.rows[0].lane.as_deref(), Some(key));
        assert_eq!(dawsu_hitsounding::drums::lane_for_key(key, &lanes), None);
    }

    fn drum_hitnormal() -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) }
    }

    /// Owner 2026-12-08 (R-DRUM-DEFAULTS-FOLLOWUP 1): "+ New Map" starter rows take the drum sound
    /// defaults, the dawsu! table and the user's changes, and the saved file has them too.
    #[test]
    fn new_map_starter_rows_use_the_drum_sound_defaults() {
        let scratch = Scratch::new("drum-defaults-new-map");
        let lanes = |map: &dawsu_hitsounding::drums::DrumMap| map.rows.iter().map(|r| r.lane.clone().unwrap_or_default()).collect::<Vec<_>>();
        let mut library = super::DrumMapLibrary::default();
        let map = library.create_new(&scratch.path("data"), &Default::default()).unwrap();
        assert_eq!(lanes(&map), ["Skin|drum-hitnormal", "Skin|soft-hitclap", "Skin|drum-hitwhistle", "Skin|soft-hitfinish"]);
        let choices = [("kick".to_string(), "normal-hitnormal".to_string())].into_iter().collect();
        let map = library.create_new(&scratch.path("data"), &choices).unwrap();
        assert_eq!(lanes(&map)[0], "Skin|normal-hitnormal", "the user's Kick default");
        let saved = std::fs::read_to_string(scratch.path("data").join("drum-maps").join(format!("{}.dawsudrum", map.id))).unwrap();
        assert_eq!(lanes(&dawsu_hitsounding::drums::read_dawsudrum(&saved).unwrap())[0], "Skin|normal-hitnormal");
    }

    fn wave(frames: u16) -> Vec<u8> {
        let data = frames as u32 * 2;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + data).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data");
        bytes.extend(data.to_le_bytes());
        bytes.extend((0..frames).flat_map(|i| ((i % 300) as i16 * 100).to_le_bytes()));
        bytes
    }

    /// A Vst3Kit hitsound difficulty with the GGD P5 kit and a live Drum VST3, and the index of
    /// its Kick row. The default sounds folder holds a 700-frame `drum-hitnormal.wav`.
    fn vst_kit(scratch: &Scratch) -> (Application, DrumView, std::path::PathBuf, usize) {
        let folder = scratch.path("mapset");
        let defaults = scratch.path("defaults");
        std::fs::create_dir(&folder).unwrap();
        std::fs::create_dir(&defaults).unwrap();
        std::fs::write(defaults.join("drum-hitnormal.wav"), wave(700)).unwrap();
        let insane = folder.join("Song [Insane].osu");
        std::fs::write(&insane, MAP).unwrap();
        let mut app = Application::headless();
        app.doc_session.project_root = Some(scratch.path("projects"));
        app.shell.preferences.default_samples = defaults;
        let hs = app.create_hitsound_diff(&insane, false, Some(crate::HsStarterMode::Vst3Kit)).unwrap();
        app.request_open(hs.clone());
        settle(&mut app);
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        drums.build_from_instrument(&mut app, &hs, Some("GGD P5"), false, None, false).unwrap();
        let (handle, _source) =
            drum_vst::DrumVstLiveHandle::new("vst-t".into(), "GGD P5".into(), "GGD P5.vst3".into(), None, true, Box::new(SilentDrumProcessor));
        app.install_drum_vst_for_test(handle);
        drums.sync_on_document_open(&mut app);
        let view = drums.build_view(&app, true).unwrap();
        let kick = view.drum_view.rows.iter().find(|r| r.name.eq_ignore_ascii_case("kick")).expect("a Kick row").index;
        (app, drums, hs, kick)
    }

    /// Picks drum-hitnormal for the Kick row the way Drum Map Setup's osu! lane picker does.
    fn pick_drum_hitnormal(app: &mut Application, drums: &mut DrumView, hs: &std::path::Path, kick: usize) {
        let key = app.ensure_drum_target_lane(&drum_hitnormal()).expect("the drum-hitnormal lane");
        drums.apply_action_and_sync(app, hs, DrumMapAction::AssignRow { row_index: kick, lane_key: Some(key) }).unwrap();
    }

    fn drum_hitnormal_row(app: &Application) -> usize {
        app.document().unwrap().composer.lanes.iter().position(|l| *l == drum_hitnormal()).expect("drum-hitnormal is a timeline row")
    }

    #[test]
    fn a_kick_note_with_the_drum_vst_live_lands_on_drum_hitnormal() {
        let scratch = Scratch::new("drum-osu-target-kick");
        let (mut app, mut drums, hs, kick) = vst_kit(&scratch);
        let offered = drums.build_view(&app, true).unwrap().drum_view.lanes;
        // Owner 2026-12-08: the kit makes no vst-drum-* lane; the Kick row starts on drum-hitnormal.
        assert!(!offered.iter().any(|l| l.key.contains("vst-drum-")), "no VST kit lane is made");
        assert_eq!(drums.build_view(&app, true).unwrap().drum_view.rows[kick].lane_key.as_deref(), Some("Skin|drum-hitnormal"));

        pick_drum_hitnormal(&mut app, &mut drums, &hs, kick);
        let view = drums.build_view(&app, true).unwrap();
        let row = &view.drum_view.rows[kick];
        assert!(row.assigned, "the Kick row is assigned to drum-hitnormal: {:?}", row.lane_key);
        assert_eq!(row.lane_key.as_deref(), Some("Skin|drum-hitnormal"));
        assert!(view.drum_view.lanes.iter().any(|l| l.key == "Skin|drum-hitnormal"), "the picker offers it");

        let placed = app.paint_hits_on_lane(drum_hitnormal_row(&app), 1000.0, 1000.0);
        assert_eq!(placed, 1);
        let hits = app.document().unwrap().composer.hitsounds();
        let moment = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).expect("a moment at 1000 ms");
        assert!(moment.hits().any(|l| *l == drum_hitnormal()), "the note is on drum-hitnormal in the Hitsounds model");
        assert!(!moment.hits().any(|l| matches!(l, SampleIdentity::File(f) if f.starts_with("vst-drum-"))), "not on a VST kit lane");
        // The drum view still plays it on the VST3 (goal 4).
        assert_eq!(app.drum_vst().unwrap().routed_note_for(&drum_hitnormal()), Some(24));
    }

    #[test]
    fn skin_sounds_only_plays_the_kick_note_as_the_skin_drum_hitnormal() {
        let scratch = Scratch::new("drum-osu-target-skin");
        let (mut app, mut drums, hs, kick) = vst_kit(&scratch);
        pick_drum_hitnormal(&mut app, &mut drums, &hs, kick);
        app.paint_hits_on_lane(drum_hitnormal_row(&app), 1000.0, 1000.0);
        let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
        assert!(midi.iter().any(|c| c.note == 24), "skin sounds only off: the VST3 plays the kick");
        assert!(!sounds.iter().any(|s| (s.at_ms - 1000.0).abs() < 1.0 && s.clip.samples.len() == 700));

        app.set_skin_sounds_only(true);
        let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
        assert!(!midi.iter().any(|c| (c.at_ms - 1000.0).abs() < 1.0), "skin sounds only on: no VST3 note for the kick");
        assert!(
            sounds.iter().any(|s| (s.at_ms - 1000.0).abs() < 1.0 && s.clip.samples.len() / s.clip.channels == 700),
            "skin sounds only on: the kick plays the skin drum-hitnormal"
        );
    }

    fn has_virtual_lane(app: &Application) -> bool {
        let hits = app.document().unwrap().composer.hitsounds();
        hits.lanes().iter().any(|l| matches!(&l.identity, SampleIdentity::File(f) if f.starts_with("vst-drum-")) && !hits.is_lane_hidden(&l.identity))
    }

    #[test]
    fn every_built_in_instrument_kit_with_a_drum_vst_makes_no_vst_drum_lane() {
        use dawsu_hitsounding::drums::INSTRUMENT_KIT_PRESETS;
        for (n, &kit_name) in INSTRUMENT_KIT_PRESETS.iter().enumerate() {
            let scratch = Scratch::new(&format!("drum-osu-target-preset-{n}"));
            let (mut app, mut drums, hs, _) = vst_kit(&scratch);
            drums.build_from_instrument(&mut app, &hs, Some(kit_name), true, Some(true), false).unwrap();
            assert!(!has_virtual_lane(&app), "{kit_name}: a vst-drum-* lane was made");
            let view = drums.build_view(&app, true).unwrap();
            let lane_of_family = |family: dawsu_hitsounding::drums::DrumFamily| {
                view.drum_view.rows.iter().find(|r| dawsu_hitsounding::drums::drum_family(&r.name) == family).and_then(|r| r.lane_key.clone())
            };
            let lane_of = |name: &str| view.drum_view.rows.iter().find(|r| r.name.eq_ignore_ascii_case(name)).and_then(|r| r.lane_key.clone());
            assert_eq!(lane_of_family(dawsu_hitsounding::drums::DrumFamily::Kick).as_deref(), Some("Skin|drum-hitnormal"), "{kit_name}: kick");
            assert_eq!(lane_of("Snare").as_deref(), Some("Skin|soft-hitclap"), "{kit_name}: snare");
            assert_eq!(lane_of_family(dawsu_hitsounding::drums::DrumFamily::Tom).as_deref(), Some("Skin|drum-hitclap"), "{kit_name}: first tom");
            assert!(
                view.drum_view.rows.iter().all(|r| r.lane_key.as_deref().is_some_and(|k| k.starts_with("Skin|"))),
                "{kit_name}: every row on an osu! hitsound"
            );
        }
    }

    fn std_lane(set: SampleSet, sound: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
    }

    fn row_lane(drums: &DrumView, app: &Application, name: &str) -> Option<String> {
        drums.build_view(app, true).unwrap().drum_view.rows.iter().find(|r| r.name.eq_ignore_ascii_case(name)).and_then(|r| r.lane_key.clone())
    }

    /// R-DRUM-DEFAULTS-SETUP acceptance 1: a changed Kick default is what Rebuild from instrument
    /// gives the Kick row.
    #[test]
    fn rebuild_from_instrument_takes_the_users_kick_default() {
        let scratch = Scratch::new("drum-defaults-rebuild");
        let (mut app, mut drums, hs, _) = vst_kit(&scratch);
        assert_eq!(row_lane(&drums, &app, "Kick").as_deref(), Some("Skin|drum-hitnormal"));
        app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
        drums.build_from_instrument(&mut app, &hs, Some("GGD P5"), false, Some(true), false).unwrap();
        assert_eq!(row_lane(&drums, &app, "Kick").as_deref(), Some("Skin|normal-hitnormal"));
        assert_eq!(row_lane(&drums, &app, "Snare").as_deref(), Some("Skin|soft-hitclap"), "other rows keep the owner's table");
    }

    #[test]
    fn changed_default_never_retargets_occupied_or_manually_confirmed_rows() {
        for occupied in [true, false] {
            let scratch = Scratch::new("rebuild-keep-kick");
            let (mut app, mut drums, hs, kick) = vst_kit(&scratch);
            if occupied {
                note(&mut app, &drum_hitnormal(), 1000.);
            } else {
                drums.assign_row(&app, &hs, kick, Some("Skin|drum-hitnormal")).unwrap();
            }
            app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
            drums.build_from_instrument(&mut app, &hs, Some("GGD P5"), false, Some(true), false).unwrap();
            assert_eq!(row_lane(&drums, &app, "Kick").as_deref(), Some("Skin|drum-hitnormal"));
        }
    }

    /// Puts one note on `lane` at `ms`.
    fn note(app: &mut Application, lane: &SampleIdentity, ms: f64) {
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.composer.history.update_external(|hits| {
            hits.ensure_virtual_lane(lane);
            let moment = hits.add_moment(dawsu_foundation::SongTime::from_ms(ms), 60);
            hits.add_hit_with_volume(moment, lane.clone(), 60);
        });
    }

    fn lanes_at(app: &Application, ms: f64) -> Vec<SampleIdentity> {
        let hits = app.document().unwrap().composer.hitsounds();
        hits.moments().iter().find(|m| (m.time().ms() - ms).abs() < 1.0).map(|m| m.hits().cloned().collect()).unwrap_or_default()
    }

    /// R-DRUM-DEFAULTS-SETUP acceptance 2 on the open difficulty: Replace off keeps a row the user
    /// chose; Replace on overwrites it and moves its notes in one Undo step. Two rows that swap
    /// hitsounds keep their own notes.
    #[test]
    fn apply_keeps_a_chosen_row_unless_replace_is_on_and_notes_move_with_rows() {
        let scratch = Scratch::new("drum-defaults-apply");
        let (mut app, mut drums, hs, kick) = vst_kit(&scratch);
        let snare = drums.build_view(&app, true).unwrap().drum_view.rows.iter().find(|r| r.name.eq_ignore_ascii_case("snare")).unwrap().index;
        // The user swaps the Kick and the Snare.
        let (clap, hitnormal) = (std_lane(SampleSet::Soft, Hitsound::Clap), drum_hitnormal());
        for (row, lane) in [(kick, &clap), (snare, &hitnormal)] {
            let key = app.ensure_drum_target_lane(lane).unwrap();
            drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::AssignRow { row_index: row, lane_key: Some(key) }).unwrap();
        }
        note(&mut app, &clap, 1000.0);
        note(&mut app, &hitnormal, 1500.0);

        let mut kit = drums.active_map(&app).unwrap().clone();
        assert!(app.apply_drum_sound_defaults(&mut kit, false).is_empty(), "Replace off keeps the user's rows");
        assert_eq!(lanes_at(&app, 1000.0), std::slice::from_ref(&clap));

        let before = app.document().unwrap().composer.history.position();
        let changed = app.apply_drum_sound_defaults(&mut kit, true);
        assert!(changed.contains(&kick) && changed.contains(&snare), "Replace on overwrites them: {changed:?}");
        assert_eq!(kit.rows[kick].lane.as_deref(), Some("Skin|drum-hitnormal"));
        assert_eq!(kit.rows[snare].lane.as_deref(), Some("Skin|soft-hitclap"));
        assert_eq!(lanes_at(&app, 1000.0), std::slice::from_ref(&hitnormal), "the Kick's note moved with it");
        assert_eq!(lanes_at(&app, 1500.0), std::slice::from_ref(&clap), "the Snare's note moved with it");
        assert_eq!(app.document().unwrap().composer.history.position(), before + 1, "one Undo step");
        assert!(app.doc_session.document.as_mut().unwrap().composer.history.undo());
        assert_eq!(lanes_at(&app, 1000.0), [clap], "Undo puts the notes back");
    }

    /// R-DRUM-DEFAULTS-SETUP acceptance 2 on a saved drum map: the file is written (with a backup),
    /// and the cached library reads it again.
    #[test]
    fn apply_to_saved_drum_maps_keeps_or_replaces_chosen_rows() {
        use dawsu_hitsounding::drums::{DrumMap, DrumRow, read_dawsudrum};
        let scratch = Scratch::new("drum-defaults-library");
        let (mut app, mut drums, hs, _) = vst_kit(&scratch);
        let row = |name: &str, lane: Option<&str>| DrumRow {
            id: format!("d1000000-0000-4000-8000-00000000000{}", name.len()),
            name: name.into(),
            lane: lane.map(str::to_string),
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
        };
        let id = "d1000000-0000-4000-8000-0000000000aa";
        let map = DrumMap { id: id.into(), name: "Mine".into(), rows: vec![row("Kick", Some("Skin|soft-hitwhistle")), row("Snare", None)], audio: Vec::new() };
        super::DrumMapLibrary::default().save_map(app.data_root(), &map).unwrap();
        // Saved past the drum view's cached library, as another window's save would be.
        super::LIBRARY_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::SelectMap { id: id.into() }).unwrap();
        let file = app.data_root().join("drum-maps").join(format!("{id}.dawsudrum"));
        let saved = || read_dawsudrum(&std::fs::read_to_string(&file).unwrap()).unwrap().rows.into_iter().map(|r| r.lane).collect::<Vec<_>>();

        assert_eq!(app.apply_drum_sound_defaults_to_library(false), Ok(1));
        assert_eq!(saved(), [Some("Skin|soft-hitwhistle".to_string()), Some("Skin|soft-hitclap".to_string())], "Replace off keeps the Kick");
        assert!(std::fs::read_dir(app.data_root().join("backups")).is_ok_and(|mut d| d.next().is_some()), "a backup first");
        app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
        assert_eq!(app.apply_drum_sound_defaults_to_library(true), Ok(1));
        assert_eq!(saved()[0].as_deref(), Some("Skin|normal-hitnormal"), "Replace on overwrites it");
        // Selecting the map again reads the new file, not the cached rows.
        drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::SelectMap { id: id.into() }).unwrap();
        assert_eq!(row_lane(&drums, &app, "Kick").as_deref(), Some("Skin|normal-hitnormal"));
    }

    #[test]
    fn notes_on_an_old_vst_drum_lane_move_to_drum_hitnormal_in_one_undo_step() {
        let scratch = Scratch::new("drum-osu-target-migrate");
        let (mut app, _, _, _) = vst_kit(&scratch);
        let old = SampleIdentity::File("vst-drum-036-kick.wav".into());
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.composer.history.update_external(|hits| hits.ensure_virtual_lane(&old));
        doc.composer.lanes.push(old.clone());
        doc.composer.history.update_external(|hits| {
            let moment = hits.add_moment(dawsu_foundation::SongTime::from_ms(1000.0), 60);
            hits.add_hit_with_volume(moment, old.clone(), 60);
        });
        let mut kit = dawsu_hitsounding::drums::DrumMap {
            id: "k".into(),
            name: "Saved".into(),
            rows: vec![dawsu_hitsounding::drums::DrumRow {
                id: "r".into(),
                name: "Kick".into(),
                lane: Some("BeatmapFile|vst-drum-036-kick.wav".into()),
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
                kind: dawsu_hitsounding::drums::DrumKind::Kick,
                color: None,
            }],
            audio: Vec::new(),
        };
        let skin_hitnormal_taken = app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.has_hit(&drum_hitnormal()));
        app.ensure_virtual_lanes_for_existing_rows(&kit);
        let before = app.document().unwrap().composer.history.position();
        app.move_drum_rows_to_osu_lanes(&mut kit, false);
        assert_eq!(kit.rows[0].lane.as_deref(), Some("Skin|drum-hitnormal"));
        let doc = app.document().unwrap();
        assert_eq!(doc.composer.history.position(), before + 1, "one Undo step");
        let at =
            |app: &Application| app.document().unwrap().composer.hitsounds().moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).cloned().unwrap();
        let m0 = at(&app);
        assert!(m0.has_hit(&drum_hitnormal()) && !m0.has_hit(&old), "the note moved with its row");
        assert_eq!(m0.hit_volume(&drum_hitnormal()), 60);
        assert!(!has_virtual_lane(&app), "the emptied vst-drum lane is hidden");
        assert!(!skin_hitnormal_taken);

        assert!(app.doc_session.document.as_mut().unwrap().composer.history.undo());
        let m0 = at(&app);
        assert!(m0.has_hit(&old) && !m0.has_hit(&drum_hitnormal()), "Undo puts the note back");
        assert!(!app.document().unwrap().composer.hitsounds().is_lane_hidden(&old), "Undo shows the old lane again");
    }

    /// A kind the old name gave follows the new name; a kind set apart from the name stays; the
    /// row's standard color follows its kind.
    #[test]
    fn a_renamed_row_takes_its_new_names_kind_unless_its_kind_was_set_apart() {
        use dawsu_hitsounding::colors::drum_kind_color;
        use dawsu_hitsounding::drums::{DrumKind, DrumMap, DrumRow};
        let row = |name: &str, kind: DrumKind| DrumRow {
            id: format!("r-{name}"),
            name: name.into(),
            lane: None,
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
            kind,
            color: None,
        };
        // "Sound 5" gives no kind (Other); "Low Drum" gives none either, so FloorTom was set apart.
        let mut kit =
            DrumMap { id: "k".into(), name: "Kit".into(), rows: vec![row("Sound 5", DrumKind::Other), row("Low Drum", DrumKind::FloorTom)], audio: Vec::new() };
        assert_ne!(drum_kind_color(DrumKind::Crash), drum_kind_color(DrumKind::Other), "the test needs two different colors");

        super::rename_row(&mut kit, 0, "Crash").unwrap();
        assert_eq!(kit.rows[0].kind, DrumKind::Crash, "a name-given kind follows the new name");
        assert_eq!(kit.rows[0].shown_color(), drum_kind_color(DrumKind::Crash), "the new kind decides the standard color");

        super::rename_row(&mut kit, 1, "Tom X").unwrap();
        assert_eq!(kit.rows[1].kind, DrumKind::FloorTom, "a kind set apart from the name stays");
        assert_eq!(kit.rows[1].shown_color(), drum_kind_color(DrumKind::FloorTom));
        assert_eq!(kit.rows[1].name, "Tom X");
    }

    #[test]
    fn installed_and_community_pack_drum_maps_load_select_override_and_exclude_ggd() {
        use dawsu_hitsounding::drums::{DrumKind, DrumMap, DrumRow, write_dawsudrum};
        let scratch = Scratch::new("drum-library-pack-maps");
        let data_root = scratch.path("data");
        let pack_dir = scratch.path("app").join("Sample Packs").join("Drum Maps");
        std::fs::create_dir_all(&pack_dir).unwrap();

        let make_map = |id: &str, name: &str, row_name: &str| DrumMap {
            id: id.into(),
            name: name.into(),
            rows: vec![DrumRow {
                id: "f1000000-0000-4000-8000-000000000001".into(),
                name: row_name.into(),
                lane: Some("BeatmapFile|drum-hitnormal.wav".into()),
                slot: Some("BeatmapFile|drum-hitnormal.wav".into()),
                midi_note: Some(36),
                choke_group: None,
                input_note: None,
                midi_channel: None,
                strength: None,
                input_velocity: None,
                snap_divisor: None,
                muted: false,
                piece: None,
                kind: DrumKind::Kick,
                color: None,
            }],
            audio: Vec::new(),
        };

        let installed_id = "f2000000-0000-4000-8000-000000000001";
        let installed = make_map(installed_id, "Custom Pack Setup", "Pack Kick");
        // Human filename (not GUID) as installed by installer/dawsu.iss.
        std::fs::write(pack_dir.join("Custom Pack Setup (Human Name).dawsudrum"), write_dawsudrum(&installed).unwrap()).unwrap();

        // GGD-named files must be excluded by filename or internal map name.
        for (file, map_name, id) in [
            ("GGD P5.dawsudrum", "P5 Kit", "f2000000-0000-4000-8000-000000000002"),
            ("GetGood Modern.dawsudrum", "Modern Kit", "f2000000-0000-4000-8000-000000000003"),
            ("Matt Garstka.dawsudrum", "Signature Kit", "f2000000-0000-4000-8000-000000000004"),
            ("Plain.dawsudrum", "Gartska Kit", "f2000000-0000-4000-8000-000000000005"),
        ] {
            let map = make_map(id, map_name, "Kick");
            std::fs::write(pack_dir.join(file), write_dawsudrum(&map).unwrap()).unwrap();
        }

        let mut lib = super::DrumMapLibrary::default();
        lib.ensure_discovered(&data_root, |_| Some(pack_dir.clone()));

        // 1. Human-named installed map loads and is selectable by id.
        let loaded = lib.get(installed_id).expect("installed pack drum map must load");
        assert_eq!(loaded.name, "Custom Pack Setup");
        assert!(lib.is_installed_pack(installed_id));
        assert!(!lib.contains_id(installed_id));

        // 2. Compiled-in community pack drum maps from dawsu-sound-sets are also present.
        let community_id = "1eab6f37-1ed7-b424-3e7e-e6583308c627"; // midorijeon [BASIC] Metal
        let community = lib.get(community_id).expect("community pack drum map must load");
        assert_eq!(community.name, "midorijeon [BASIC] Metal");

        // 3. GGD maps are excluded.
        for excluded_id in [
            "f2000000-0000-4000-8000-000000000002",
            "f2000000-0000-4000-8000-000000000003",
            "f2000000-0000-4000-8000-000000000004",
            "f2000000-0000-4000-8000-000000000005",
        ] {
            assert!(lib.get(excluded_id).is_none(), "GGD map {excluded_id} must be excluded");
        }

        // 4. List items mark pack maps with builtin=true, pack=true and protect them from removal.
        let items = lib.list_items(installed_id, "Custom Pack Setup", 1);
        let item = items.iter().find(|i| i.id == installed_id).expect("installed map in list_items");
        assert!(item.builtin && item.pack && item.active);
        assert_eq!(items.iter().filter(|i| !i.builtin).count(), 0, "pack maps must not inflate custom user map count");
        assert!(lib.remove(&data_root, installed_id).unwrap_err().contains("cannot be removed"));

        // 5. A user-saved map with the same id overrides the pack map without duplication and stays removable.
        let user_override = make_map(installed_id, "My Override Setup", "User Kick");
        lib.save_map(&data_root, &user_override).unwrap();
        assert_eq!(lib.get(installed_id).unwrap().name, "My Override Setup");
        let after_override = lib.list_items(installed_id, "My Override Setup", 1);
        assert_eq!(after_override.iter().filter(|i| i.id == installed_id).count(), 1, "override must not duplicate pack entry");
        let custom_item = after_override.iter().find(|i| i.id == installed_id).unwrap();
        assert!(!custom_item.builtin && !custom_item.pack);
        assert_eq!(lib.remove(&data_root, installed_id), Ok(true));
        assert_eq!(lib.get(installed_id).unwrap().name, "Custom Pack Setup", "removing user override reveals pack map again");
        assert!(lib.remove(&data_root, installed_id).unwrap_err().contains("cannot be removed"));

        // 6. End-to-end DrumMapAction::SelectMap selects a community pack map cleanly.
        let (mut app, mut drums, hs, _) = vst_kit(&scratch);
        drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::SelectMap { id: community_id.into() }).unwrap();
        let view = drums.build_view(&app, true).unwrap().drum_view;
        assert_eq!(view.active_id, community_id);
        assert_eq!(view.name, "midorijeon [BASIC] Metal");
        assert!(view.maps.iter().any(|m| m.id == community_id && m.active && m.pack && m.builtin));
    }

    #[test]
    fn missing_pack_is_not_rediscovered_during_mouse_frames() {
        let scratch = Scratch::new("cached-empty-pack");
        let mut library = super::DrumMapLibrary::default();
        let data = scratch.path("data");
        let mut calls = 0;
        for _ in 0..120 {
            library.ensure_discovered(&data, |_| {
                calls += 1;
                None
            });
        }
        assert_eq!(calls, 1);
        library.ensure_discovered(&scratch.path("another"), |_| {
            calls += 1;
            None
        });
        assert_eq!(calls, 2);
    }

    #[test]
    fn sample_packs_pointer_discovers_custom_drum_maps_folder() {
        use dawsu_hitsounding::drums::{DrumKind, DrumMap, DrumRow, write_dawsudrum};
        let scratch = Scratch::new("drum-library-pointer-maps");
        let data_root = scratch.path("data");
        let custom_packs = scratch.path("custom-packs");
        let maps_dir = custom_packs.join("Drum Maps");
        std::fs::create_dir_all(&data_root).unwrap();
        std::fs::create_dir_all(&maps_dir).unwrap();

        let id = "f3000000-0000-4000-8000-000000000001";
        let map = DrumMap {
            id: id.into(),
            name: "Pointer Pack Kit".into(),
            rows: vec![DrumRow {
                id: "f3000000-0000-4000-8000-000000000002".into(),
                name: "Kick".into(),
                lane: Some("BeatmapFile|drum-hitnormal.wav".into()),
                slot: Some("BeatmapFile|drum-hitnormal.wav".into()),
                midi_note: Some(36),
                choke_group: None,
                input_note: None,
                midi_channel: None,
                strength: None,
                input_velocity: None,
                snap_divisor: None,
                muted: false,
                piece: None,
                kind: DrumKind::Kick,
                color: None,
            }],
            audio: Vec::new(),
        };
        std::fs::write(maps_dir.join("Pointer Pack Kit.dawsudrum"), write_dawsudrum(&map).unwrap()).unwrap();
        std::fs::write(data_root.join(crate::media_pool::SAMPLE_PACKS_POINTER_FILE), format!("{}\r\n", custom_packs.display())).unwrap();

        assert_eq!(super::default_pack_drum_maps_dir(&data_root), Some(maps_dir));
        let mut lib = super::DrumMapLibrary::default();
        lib.ensure_loaded(&data_root);
        let loaded = lib.get(id).expect("drum map from sample-packs-dir.txt target must load");
        assert_eq!(loaded.name, "Pointer Pack Kit");
        assert!(lib.is_installed_pack(id));
    }
}
