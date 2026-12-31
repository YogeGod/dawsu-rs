//! Resolves Media Pool locations and import requests for the current editor session.

use crate::Application;
use dawsu_hitsounding::drums::{DrumMap, MAX_DAWSUDRUM_BYTES, is_valid_guid, read_dawsudrum};
use dawsu_media_pool::normalize_root_key;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

pub use dawsu_media_pool::{
    AudioCodec, AudioFileMetadata, FolderWatch, MAX_MEDIA_POOL_FILES, MediaPoolCache, MediaPoolIndex, MediaPoolSnapshot, MediaSampleEntry, resolve_media_path,
};

/// Maximum persisted user custom media folders in [`crate::Preferences`].
pub const MAX_CUSTOM_MEDIA_FOLDERS: usize = 16;
/// Maximum installed/community pack drum maps loaded alongside built-in presets.
const MAX_PACK_DRUM_MAPS: usize = 128;
/// Pointer file written beside `dawsu.exe` by the Windows installer when Sample Packs are installed.
pub const SAMPLE_PACKS_POINTER_FILE: &str = "sample-packs-dir.txt";
/// Maximum byte length accepted for [`SAMPLE_PACKS_POINTER_FILE`].
const MAX_SAMPLE_PACKS_POINTER_BYTES: usize = 4096;
/// What importing a FLAC does (P2-04 S6): osu! does not play FLAC, so it becomes a WAV file.
pub const FLAC_IMPORT_NOTICE: &str = "FLAC is converted to a WAV file on import (osu! does not play FLAC).";

/// Optional sample pack folders installed alongside `dawsu.exe` (`<app_dir>/Sample Packs/...`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstalledSamplePacks {
    /// `<app_dir>/Sample Packs` when `Hitsounds` and/or `Drums` exists as a non-empty directory.
    pub audio_root: Option<PathBuf>,
    /// `<app_dir>/Sample Packs/Hitsounds` when it exists as a non-empty directory.
    pub hitsounds_dir: Option<PathBuf>,
    /// `<app_dir>/Sample Packs/Drums` when it exists as a non-empty directory.
    pub drums_dir: Option<PathBuf>,
    /// `<app_dir>/Sample Packs/Drum Maps` when it contains at least one `.dawsudrum` file.
    pub drum_maps_dir: Option<PathBuf>,
}

/// Returns the directory containing the current executable (`{app}` in the Windows installer).
pub(crate) fn current_app_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

fn push_unique_dir(out: &mut Vec<PathBuf>, seen: &mut HashSet<String>, dir: PathBuf) {
    if dir.as_os_str().is_empty() {
        return;
    }
    if seen.insert(normalize_root_key(&dir)) {
        out.push(dir);
    }
}

/// Builds prioritized candidate directories that may contain a `Sample Packs` folder:
/// 1. `<exe_dir>` (portable / installed executable directory)
/// 2. Windows per-user Inno Setup (`%LOCALAPPDATA%\Programs\dawsu!` / `dawsu`)
/// 3. Windows all-users Inno Setup (`%ProgramFiles%\dawsu!` / `dawsu`)
/// 4. `<data_root>` (`%LOCALAPPDATA%\dawsu-rs`)
fn installed_app_dir_candidates_from(
    exe_dir: Option<PathBuf>,
    local_app_data: Option<PathBuf>,
    program_files: Option<PathBuf>,
    data_roots: &[PathBuf],
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(dir) = exe_dir {
        push_unique_dir(&mut out, &mut seen, dir);
    }
    if let Some(local) = local_app_data {
        let programs = local.join("Programs");
        push_unique_dir(&mut out, &mut seen, programs.join("dawsu!"));
        push_unique_dir(&mut out, &mut seen, programs.join("dawsu"));
    }
    if let Some(pf) = program_files {
        push_unique_dir(&mut out, &mut seen, pf.join("dawsu!"));
        push_unique_dir(&mut out, &mut seen, pf.join("dawsu"));
    }
    for root in data_roots {
        push_unique_dir(&mut out, &mut seen, root.clone());
    }
    out
}

/// Returns prioritized candidate app directories for installed `Sample Packs`.
/// Unit tests (`cfg!(test)`) and isolated `Application::with_data_root(...)` instances (whose
/// `extra_data_root` differs from the process's default `data_folder()` / `base_data_folder()`)
/// skip host system install folders so tests stay isolated from whatever is installed on the PC.
pub(crate) fn installed_app_dir_candidates_for(extra_data_root: Option<&Path>) -> Vec<PathBuf> {
    let exe_dir = current_app_dir();
    let default_data = crate::data_folder();
    let base_data = crate::base_data_folder();
    let isolated_root = extra_data_root.is_some_and(|root| {
        let key = normalize_root_key(root);
        key != normalize_root_key(&default_data) && key != normalize_root_key(&base_data)
    });
    if cfg!(test) || isolated_root {
        let data_roots: Vec<PathBuf> = extra_data_root.map(Path::to_path_buf).into_iter().collect();
        return installed_app_dir_candidates_from(exe_dir, None, None, &data_roots);
    }
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from).or_else(|| cfg!(windows).then(|| PathBuf::from(r"C:\Program Files")));
    let mut data_roots = Vec::new();
    if let Some(root) = extra_data_root {
        data_roots.push(root.to_path_buf());
    }
    data_roots.push(default_data);
    data_roots.push(base_data);
    installed_app_dir_candidates_from(exe_dir, local_app_data, program_files, &data_roots)
}

/// Returns prioritized candidate app directories using the active process data folder.
pub(crate) fn installed_app_dir_candidates() -> Vec<PathBuf> {
    installed_app_dir_candidates_for(None)
}

fn read_sample_packs_pointer(app_dir: &Path) -> Option<PathBuf> {
    let path = app_dir.join(SAMPLE_PACKS_POINTER_FILE);
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_SAMPLE_PACKS_POINTER_BYTES as u64 {
        return None;
    }
    let file = File::open(&path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_SAMPLE_PACKS_POINTER_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > MAX_SAMPLE_PACKS_POINTER_BYTES {
        return None;
    }
    let text = std::str::from_utf8(&bytes).ok()?;
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return None;
    }
    let dir = PathBuf::from(trimmed);
    (dir.is_absolute() && dir.is_dir()).then_some(dir)
}

/// Resolves existing Sample Packs root directories from prioritized `app_dirs`:
/// for each `app_dir`, checks `sample-packs-dir.txt` first, then `<app_dir>/Sample Packs`,
/// deduplicated case-insensitively.
pub(crate) fn sample_packs_dirs_from_app_dirs(app_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push_ci = |dir: PathBuf| {
        if dir.as_os_str().is_empty() {
            return;
        }
        if seen.insert(normalize_root_key(&dir).to_ascii_lowercase()) {
            out.push(dir);
        }
    };
    for app_dir in app_dirs {
        if let Some(pointed) = read_sample_packs_pointer(app_dir) {
            push_ci(pointed);
        }
        let default_dir = app_dir.join("Sample Packs");
        if default_dir.is_dir() {
            push_ci(default_dir);
        }
    }
    out
}

pub(crate) fn installed_sample_packs_dirs_for(extra_data_root: Option<&Path>) -> Vec<PathBuf> {
    sample_packs_dirs_from_app_dirs(&installed_app_dir_candidates_for(extra_data_root))
}

/// Returns `<pack_dir>/Drum Maps` when installed with `.dawsudrum` files across known app/data
/// candidate directories (including custom `sample-packs-dir.txt` targets).
pub(crate) fn installed_drum_maps_dir_for(data_root: &Path) -> Option<PathBuf> {
    discover_sample_packs_in_roots(&installed_sample_packs_dirs_for(Some(data_root))).drum_maps_dir
}

fn dir_is_non_empty(path: &Path) -> bool {
    let Ok(entries) = fs::read_dir(path) else {
        return false;
    };
    entries.flatten().any(|entry| entry.file_type().is_ok_and(|ft| ft.is_file() || ft.is_dir()))
}

fn dir_has_dawsudrum(path: &Path) -> bool {
    let Ok(entries) = fs::read_dir(path) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_type().is_ok_and(|ft| ft.is_file()) && entry.path().extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dawsudrum"))
    })
}

fn discover_sample_packs_at_root(packs_root: &Path) -> InstalledSamplePacks {
    if !packs_root.is_dir() {
        return InstalledSamplePacks::default();
    }
    let hitsounds = packs_root.join("Hitsounds");
    let hitsounds_dir = dir_is_non_empty(&hitsounds).then_some(hitsounds);
    let drums = packs_root.join("Drums");
    let drums_dir = dir_is_non_empty(&drums).then_some(drums);
    let audio_root = (hitsounds_dir.is_some() || drums_dir.is_some()).then_some(packs_root.to_path_buf());
    let drum_maps = packs_root.join("Drum Maps");
    let drum_maps_dir = dir_has_dawsudrum(&drum_maps).then_some(drum_maps);
    InstalledSamplePacks { audio_root, hitsounds_dir, drums_dir, drum_maps_dir }
}

fn discover_sample_packs_in_roots(pack_roots: &[PathBuf]) -> InstalledSamplePacks {
    let mut found = InstalledSamplePacks::default();
    for packs_root in pack_roots {
        let packs = discover_sample_packs_at_root(packs_root);
        if found.audio_root.is_none() && packs.audio_root.is_some() {
            found.audio_root = packs.audio_root;
            found.hitsounds_dir = packs.hitsounds_dir;
            found.drums_dir = packs.drums_dir;
        }
        if found.drum_maps_dir.is_none() && packs.drum_maps_dir.is_some() {
            found.drum_maps_dir = packs.drum_maps_dir;
        }
        if found.audio_root.is_some() && found.drum_maps_dir.is_some() {
            break;
        }
    }
    found
}

/// Discovers installed sample packs across `candidates` in priority order (checking each
/// candidate's `sample-packs-dir.txt` before `<candidate>/Sample Packs`), stopping once both
/// audio packs (`Hitsounds`/`Drums`) and `Drum Maps` are found.
pub fn discover_installed_sample_packs_in(candidates: &[PathBuf]) -> InstalledSamplePacks {
    discover_sample_packs_in_roots(&sample_packs_dirs_from_app_dirs(candidates))
}

/// Wires installed sample packs from the first matching candidate directory into `preferences`
/// without clobbering a user-chosen library:
/// - If `hitsound_library` is unset, defaults it to `<app_dir>/Sample Packs` so installed
///   `Hitsounds/` and `Drums/` folders appear under Hitsound Library in the Sample Browser.
/// - If `hitsound_library` is already set to another folder, appends any installed `Hitsounds` /
///   `Drums` pack folders into `custom_media_folders` (deduplicated and capped).
pub fn apply_installed_sample_packs_in(preferences: &mut crate::Preferences, candidates: &[PathBuf]) {
    let packs = discover_installed_sample_packs_in(candidates);
    let Some(audio_root) = packs.audio_root else {
        return;
    };
    let existing_lib = preferences.hitsound_library.as_deref().filter(|p| !p.as_os_str().is_empty());
    match existing_lib {
        None => {
            preferences.hitsound_library = Some(audio_root);
        }
        Some(lib) => {
            let lib_key = normalize_root_key(lib);
            if lib_key == normalize_root_key(&audio_root) {
                return;
            }
            for pack_dir in [packs.hitsounds_dir, packs.drums_dir].into_iter().flatten() {
                if normalize_root_key(&pack_dir) != lib_key {
                    preferences.custom_media_folders.push(pack_dir);
                }
            }
            preferences.custom_media_folders = normalize_custom_folders(std::mem::take(&mut preferences.custom_media_folders));
        }
    }
}

/// Excludes proprietary GGD/GetGood/Garstka drum map names (mirrors `installer/dawsu.iss`).
pub(crate) fn is_excluded_ggd_drum_map_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["ggd", "getgood", "garstka", "gartska"].iter().any(|needle| lower.contains(needle))
}

/// Loads installed non-GGD `*.dawsudrum` files from `<app_dir>/Sample Packs/Drum Maps` (accepting
/// human filenames) plus compiled-in community pack drum maps, deduplicated by GUID.
pub(crate) fn load_pack_drum_maps(pack_drum_maps_dir: Option<&Path>) -> Vec<DrumMap> {
    let mut maps = Vec::new();
    let mut seen = HashSet::new();
    if let Some(dir) = pack_drum_maps_dir
        && let Ok(entries) = fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            if maps.len() >= MAX_PACK_DRUM_MAPS {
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
            if path.file_name().and_then(|n| n.to_str()).is_some_and(is_excluded_ggd_drum_map_name) {
                continue;
            }
            let Ok(file) = File::open(&path) else {
                continue;
            };
            let mut text = String::new();
            if file.take(MAX_DAWSUDRUM_BYTES as u64 + 1).read_to_string(&mut text).is_err() || text.len() > MAX_DAWSUDRUM_BYTES {
                continue;
            }
            let Ok(mut map) = read_dawsudrum(&text) else {
                continue;
            };
            map.audio = Vec::new();
            if is_valid_guid(&map.id) && !is_excluded_ggd_drum_map_name(&map.name) && seen.insert(map.id.to_ascii_lowercase()) {
                maps.push(map);
            }
        }
    }
    for &(file_name, text) in dawsu_sound_sets::pack_presets::BUILT_IN_PACK_DRUM_MAPS {
        if maps.len() >= MAX_PACK_DRUM_MAPS {
            break;
        }
        if is_excluded_ggd_drum_map_name(file_name) {
            continue;
        }
        let Ok(mut map) = read_dawsudrum(text) else {
            continue;
        };
        map.audio = Vec::new();
        if is_valid_guid(&map.id) && !is_excluded_ggd_drum_map_name(&map.name) && seen.insert(map.id.to_ascii_lowercase()) {
            maps.push(map);
        }
    }
    maps.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()).then_with(|| a.id.cmp(&b.id)));
    maps
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MediaLocation {
    #[default]
    Mapset,
    HitsoundLibrary,
    Custom {
        path: PathBuf,
    },
}

/// Resolves an allowlisted media root from `app`'s open mapset, configured hitsound library, or
/// persisted custom media folders.
pub fn resolve_location_root(app: &Application, location: &MediaLocation) -> Result<PathBuf, String> {
    match location {
        MediaLocation::Mapset => app.document().and_then(|d| d.path.parent().map(Path::to_path_buf)).ok_or_else(|| "Open a difficulty first.".into()),
        MediaLocation::HitsoundLibrary => app.preferences().hitsound_library.clone().ok_or_else(|| "Choose a hitsound library folder first.".into()),
        MediaLocation::Custom { path } => {
            let wanted = normalize_root_key(path);
            app.preferences()
                .custom_media_folders
                .iter()
                .find(|candidate| normalize_root_key(candidate) == wanted)
                .cloned()
                .ok_or_else(|| "That custom media folder is no longer configured. Choose the sample again.".into())
        }
    }
}

/// Resolves a sample for `Select` (assign to lane), `+ Import` (add lane), or drag-and-drop:
/// verifies root allowlist, canonical containment, and osu! hitsound format (`WAV`/`OGG`/`MP3`).
pub fn resolve_importable_sample(app: &Application, location: &MediaLocation, rel_path: &str) -> Result<PathBuf, String> {
    let root = resolve_location_root(app, location)?;
    let canonical = resolve_media_path(&root, rel_path)?;
    // FLAC (and MP3 from outside the map) is converted to WAV on import (`stage_sample_source`).
    AudioCodec::from_path(&canonical).ok_or_else(|| "Choose a WAV, OGG, MP3 or FLAC sample.".to_string())?;
    Ok(canonical)
}

/// Resolves an allowlisted custom or library root matching `root_path` (used when validating
/// `SampleDrag` payloads whose `library == true`).
pub fn resolve_library_or_custom_location(app: &Application, root_path: &Path) -> Result<MediaLocation, String> {
    let wanted = normalize_root_key(root_path);
    if app.preferences().hitsound_library.as_deref().is_some_and(|lib| normalize_root_key(lib) == wanted) {
        return Ok(MediaLocation::HitsoundLibrary);
    }
    if let Some(found) = app.preferences().custom_media_folders.iter().find(|dir| normalize_root_key(dir) == wanted) {
        return Ok(MediaLocation::Custom { path: found.clone() });
    }
    Err("The media folder changed. Choose the sample again.".into())
}

/// Deduplicates and caps persisted custom media folders to [`MAX_CUSTOM_MEDIA_FOLDERS`].
pub fn normalize_custom_folders(folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for folder in folders {
        if folder.as_os_str().is_empty() {
            continue;
        }
        let key = normalize_root_key(&folder);
        if seen.insert(key) {
            out.push(folder);
            if out.len() >= MAX_CUSTOM_MEDIA_FOLDERS {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/media_pool.rs"]
mod tests;
