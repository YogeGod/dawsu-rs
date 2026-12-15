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

/// Returns prioritized existing Sample Packs directories across known app/data candidates.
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

/// Discovers optional sample packs installed for `app_dir` (checking `sample-packs-dir.txt`
/// first, then `<app_dir>/Sample Packs`).
pub fn discover_installed_sample_packs(app_dir: &Path) -> InstalledSamplePacks {
    discover_sample_packs_in_roots(&sample_packs_dirs_from_app_dirs(&[app_dir.to_path_buf()]))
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

/// Single-directory convenience wrapper around [`apply_installed_sample_packs_in`].
pub fn apply_installed_sample_packs(preferences: &mut crate::Preferences, app_dir: Option<&Path>) {
    let Some(app_dir) = app_dir else {
        return;
    };
    apply_installed_sample_packs_in(preferences, &[app_dir.to_path_buf()]);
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
mod tests {
    use super::*;

    fn write_wav(path: &Path, rate: u32, channels: u16, frames: usize) {
        let samples = vec![0.25f32; frames * usize::from(channels)];
        let bytes = crate::sample_checks::encode_pcm16_wav(&samples, rate, usize::from(channels)).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn path_containment_and_flac_import_gate_enforce_safety() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-safety");
        let lib = scratch.path("lib");
        let outside = scratch.path("outside");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        write_wav(&lib.join("ok.wav"), 44_100, 1, 441);
        write_wav(&outside.join("secret.wav"), 44_100, 1, 441);
        std::fs::write(lib.join("loop.flac"), b"fLaC").unwrap();

        assert!(resolve_media_path(&lib, "ok.wav").is_ok());
        assert!(resolve_media_path(&lib, "loop.flac").is_ok());
        assert!(resolve_media_path(&lib, "../outside/secret.wav").is_err());
        assert!(resolve_media_path(&lib, "").is_err());

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.update_preferences(|p| p.hitsound_library = Some(lib.clone()));
        assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "ok.wav").is_ok());
        // FLAC resolves; the import converts it to WAV (P2-04 S6).
        assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "loop.flac").is_ok());
        assert!(
            resolve_importable_sample(&app, &MediaLocation::Custom { path: outside.clone() }, "secret.wav").is_err(),
            "unconfigured custom folder must be rejected"
        );
    }

    #[test]
    fn probes_and_indexes_real_ogg_vorbis_with_lossy_bit_depth_none() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-ogg");
        let lib = scratch.path("lib");
        let cache_dir = scratch.path("cache");
        std::fs::create_dir_all(&lib).unwrap();
        let stereo: Vec<f32> = (0..(44_100 / 2) * 2).map(|i| (i as f32 * 0.03).sin() * 0.4).collect();
        let ogg_bytes = crate::bounce_plan::encode_vorbis_ogg(&stereo, 44_100).unwrap();
        std::fs::write(lib.join("snare_room.ogg"), ogg_bytes).unwrap();

        let idx = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
        let entry = idx.entry("snare_room.ogg").expect("ogg should be indexed");
        assert_eq!(entry.codec, AudioCodec::Ogg);
        assert_eq!(entry.sample_rate, 44_100);
        assert_eq!(entry.channels, 2);
        assert_eq!(entry.bit_depth, None);
        assert!((entry.duration_ms - 500.0).abs() < 40.0, "expected ~500 ms OGG duration, got {}", entry.duration_ms);
    }

    #[test]
    fn installed_sample_packs_auto_default_hitsound_library_and_resolve_audio() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-installed-packs-default");
        let app_dir = scratch.path("app");
        let hitsounds = app_dir.join("Sample Packs").join("Hitsounds");
        let drums = app_dir.join("Sample Packs").join("Drums");
        std::fs::create_dir_all(&hitsounds).unwrap();
        std::fs::create_dir_all(&drums).unwrap();
        write_wav(&hitsounds.join("kick.wav"), 44_100, 1, 441);
        write_wav(&drums.join("snare.wav"), 44_100, 1, 441);

        let discovered = discover_installed_sample_packs(&app_dir);
        assert_eq!(discovered.audio_root, Some(app_dir.join("Sample Packs")));
        assert_eq!(discovered.hitsounds_dir, Some(hitsounds.clone()));
        assert_eq!(discovered.drums_dir, Some(drums.clone()));
        assert_eq!(discovered.drum_maps_dir, None);

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.update_preferences(|p| apply_installed_sample_packs(p, Some(&app_dir)));
        assert_eq!(app.preferences().hitsound_library, Some(app_dir.join("Sample Packs")));
        assert!(app.preferences().custom_media_folders.is_empty());

        assert_eq!(resolve_location_root(&app, &MediaLocation::HitsoundLibrary).unwrap(), app_dir.join("Sample Packs"));
        assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "Hitsounds/kick.wav").is_ok());
        assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "Drums/snare.wav").is_ok());
        assert_eq!(resolve_library_or_custom_location(&app, &app_dir.join("Sample Packs")).unwrap(), MediaLocation::HitsoundLibrary);

        // Re-applying after preferences already point at Sample Packs must not duplicate folders.
        app.update_preferences(|p| apply_installed_sample_packs(p, Some(&app_dir)));
        assert!(app.preferences().custom_media_folders.is_empty());
    }

    #[test]
    fn installed_sample_packs_append_custom_folders_without_overwriting_existing_library() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-installed-packs-existing");
        let app_dir = scratch.path("app");
        let hitsounds = app_dir.join("Sample Packs").join("Hitsounds");
        let drums = app_dir.join("Sample Packs").join("Drums");
        let user_lib = scratch.path("user-lib");
        std::fs::create_dir_all(&hitsounds).unwrap();
        std::fs::create_dir_all(&drums).unwrap();
        std::fs::create_dir_all(&user_lib).unwrap();
        write_wav(&hitsounds.join("clap.wav"), 44_100, 1, 441);
        write_wav(&drums.join("tom.wav"), 44_100, 1, 441);

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.update_preferences(|p| {
            p.hitsound_library = Some(user_lib.clone());
            apply_installed_sample_packs(p, Some(&app_dir));
            apply_installed_sample_packs(p, Some(&app_dir)); // idempotent deduplication
        });

        assert_eq!(app.preferences().hitsound_library, Some(user_lib));
        assert_eq!(app.preferences().custom_media_folders, vec![hitsounds.clone(), drums.clone()]);
        assert!(resolve_importable_sample(&app, &MediaLocation::Custom { path: hitsounds.clone() }, "clap.wav").is_ok());
        assert!(resolve_importable_sample(&app, &MediaLocation::Custom { path: drums.clone() }, "tom.wav").is_ok());
        assert_eq!(resolve_library_or_custom_location(&app, &hitsounds).unwrap(), MediaLocation::Custom { path: hitsounds });
        assert_eq!(resolve_library_or_custom_location(&app, &drums).unwrap(), MediaLocation::Custom { path: drums });
    }

    #[test]
    fn missing_sample_packs_leaves_hitsound_library_none() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-no-packs");
        let app_dir = scratch.path("app");
        std::fs::create_dir_all(&app_dir).unwrap();
        assert_eq!(discover_installed_sample_packs(&app_dir), InstalledSamplePacks::default());

        // Only Drum Maps (no audio packs) must not set hitsound_library either.
        let maps_dir = app_dir.join("Sample Packs").join("Drum Maps");
        std::fs::create_dir_all(&maps_dir).unwrap();
        std::fs::write(maps_dir.join("kit.dawsudrum"), "{}").unwrap();
        let discovered = discover_installed_sample_packs(&app_dir);
        assert_eq!(discovered.audio_root, None);
        assert_eq!(discovered.drum_maps_dir, Some(maps_dir));

        let mut prefs = crate::Preferences::default();
        apply_installed_sample_packs(&mut prefs, Some(&app_dir));
        assert_eq!(prefs.hitsound_library, None);
        assert!(prefs.custom_media_folders.is_empty());
    }

    #[test]
    fn fallback_search_discovers_hitsounds_and_drums_when_exe_dir_has_no_sample_packs() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-fallback-candidates");
        let exe_dir = scratch.path("test-build-exe");
        let installed_dir = scratch.path("local-programs-dawsu");
        let data_dir = scratch.path("data-root");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let hitsounds = installed_dir.join("Sample Packs").join("Hitsounds");
        let drums = installed_dir.join("Sample Packs").join("Drums");
        let maps_dir = data_dir.join("Sample Packs").join("Drum Maps");
        std::fs::create_dir_all(&hitsounds).unwrap();
        std::fs::create_dir_all(&drums).unwrap();
        std::fs::create_dir_all(&maps_dir).unwrap();
        write_wav(&hitsounds.join("kick.wav"), 44_100, 1, 441);
        write_wav(&drums.join("snare.wav"), 44_100, 1, 441);
        std::fs::write(maps_dir.join("kit.dawsudrum"), "{}").unwrap();

        let candidates = vec![exe_dir, installed_dir.clone(), data_dir];
        let discovered = discover_installed_sample_packs_in(&candidates);
        assert_eq!(discovered.audio_root, Some(installed_dir.join("Sample Packs")));
        assert_eq!(discovered.hitsounds_dir, Some(hitsounds.clone()));
        assert_eq!(discovered.drums_dir, Some(drums.clone()));
        assert_eq!(discovered.drum_maps_dir, Some(maps_dir), "drum maps found in a later candidate must merge cleanly");

        let mut prefs = crate::Preferences::default();
        apply_installed_sample_packs_in(&mut prefs, &candidates);
        assert_eq!(prefs.hitsound_library, Some(installed_dir.join("Sample Packs")));
        assert!(prefs.custom_media_folders.is_empty());

        // Candidate priority helper orders exe_dir -> per-user Programs -> Program Files -> data_root without duplicates.
        let ordered = installed_app_dir_candidates_from(
            Some(PathBuf::from(r"E:\build")),
            Some(PathBuf::from(r"C:\Users\me\AppData\Local")),
            Some(PathBuf::from(r"C:\Program Files")),
            &[PathBuf::from(r"C:\Users\me\AppData\Local\dawsu-rs"), PathBuf::from(r"E:\build")],
        );
        assert_eq!(
            ordered,
            vec![
                PathBuf::from(r"E:\build"),
                PathBuf::from(r"C:\Users\me\AppData\Local").join("Programs").join("dawsu!"),
                PathBuf::from(r"C:\Users\me\AppData\Local").join("Programs").join("dawsu"),
                PathBuf::from(r"C:\Program Files").join("dawsu!"),
                PathBuf::from(r"C:\Program Files").join("dawsu"),
                PathBuf::from(r"C:\Users\me\AppData\Local\dawsu-rs"),
            ]
        );
    }

    #[test]
    fn sample_packs_pointer_file_redirects_discovery_and_ignores_invalid_pointers() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-pointer-redirect");
        let app_dir = scratch.path("app");
        let custom_packs = scratch.path("custom-packs");
        let hitsounds = custom_packs.join("Hitsounds");
        let drums = custom_packs.join("Drums");
        let drum_maps = custom_packs.join("Drum Maps");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(&hitsounds).unwrap();
        std::fs::create_dir_all(&drums).unwrap();
        std::fs::create_dir_all(&drum_maps).unwrap();
        write_wav(&hitsounds.join("kick.wav"), 44_100, 1, 441);
        write_wav(&drums.join("snare.wav"), 44_100, 1, 441);
        std::fs::write(drum_maps.join("kit.dawsudrum"), "{}").unwrap();

        // Pointer file with UTF-8 BOM and CRLF redirects discovery to the custom folder.
        let pointer = app_dir.join(SAMPLE_PACKS_POINTER_FILE);
        std::fs::write(&pointer, format!("\u{feff}  {}  \r\n", custom_packs.display())).unwrap();

        assert_eq!(sample_packs_dirs_from_app_dirs(std::slice::from_ref(&app_dir)), vec![custom_packs.clone()]);
        let discovered = discover_installed_sample_packs(&app_dir);
        assert_eq!(discovered.audio_root, Some(custom_packs.clone()));
        assert_eq!(discovered.hitsounds_dir, Some(hitsounds));
        assert_eq!(discovered.drums_dir, Some(drums));
        assert_eq!(discovered.drum_maps_dir, Some(drum_maps));

        let mut prefs = crate::Preferences::default();
        apply_installed_sample_packs(&mut prefs, Some(&app_dir));
        assert_eq!(prefs.hitsound_library, Some(custom_packs));
        assert!(prefs.custom_media_folders.is_empty());

        // Relative, missing, and oversized pointer files are ignored cleanly and fall back to <app_dir>/Sample Packs.
        let default_packs = app_dir.join("Sample Packs");
        std::fs::create_dir_all(&default_packs).unwrap();
        for bad in ["relative/packs".to_string(), scratch.path("does-not-exist").display().to_string(), "a".repeat(MAX_SAMPLE_PACKS_POINTER_BYTES + 1)] {
            std::fs::write(&pointer, bad).unwrap();
            assert_eq!(sample_packs_dirs_from_app_dirs(std::slice::from_ref(&app_dir)), vec![default_packs.clone()]);
        }

        // Pointer equal to <app_dir>/Sample Packs is deduplicated.
        std::fs::write(&pointer, format!("{}\r\n", default_packs.display())).unwrap();
        assert_eq!(sample_packs_dirs_from_app_dirs(std::slice::from_ref(&app_dir)), vec![default_packs]);
    }
}
