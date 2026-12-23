//! Exposes installed and library Hitsound Pack folders as read-only [`SamplePresetItem`] entries
//! (`id = "pack:<folder>"`) so Drum Map Setup's "Include samples from preset" picker, Save/Export,
//! and Apply can load samples directly from a matching Hitsound Pack (e.g. `midorijeon [BASIC]
//! Metal Expanded`) in one click.

use crate::drum_sample_presets::SamplePresetItem;
use crate::media_pool;
use dawsu_foundation::{SampleIdentity, Sound};
use dawsu_hitsounding::drums::{DrumAudio, DrumKind, DrumMap, DrumRow, MAX_DAWSUDRUM_BYTES};
use dawsu_hitsounding::rules::read_sample_file_name;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Prefix distinguishing a read-only Hitsound Pack folder from a saved `.dawsudrum` sample preset GUID.
pub const PACK_ID_PREFIX: &str = "pack:";

/// Maximum individual sample file size when packing a Hitsound Pack (32 MB, matching `.dawsudrum`).
const MAX_SAMPLE_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum total audio payload when reading a Hitsound Pack (64 MB, matching `.dawsudrum`).
const MAX_PACK_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
/// Cap the number of pack folders scanned per refresh to stay responsive.
const MAX_PACKS: usize = 256;

/// Returns `true` when `id` refers to a Hitsound Pack folder rather than a saved sample preset GUID.
pub fn is_pack_preset_id(id: &str) -> bool {
    id.starts_with(PACK_ID_PREFIX)
}

/// Normalizes a drum map or pack display name for matching (`midorijeon [BASIC] Metal Expanded`).
fn normalize_name(name: &str) -> String {
    let trimmed = name.trim();
    let without_ext = trimmed.strip_suffix(".dawsudrum").or_else(|| trimmed.strip_suffix(".DAWSUDRUM")).unwrap_or(trimmed);
    without_ext.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase()
}

/// Returns `true` when a Hitsound Pack folder name corresponds to the active drum map name.
pub fn pack_matches_drum_map_name(pack_name: &str, map_name: &str) -> bool {
    let pack = normalize_name(pack_name);
    let map = normalize_name(map_name);
    if pack.is_empty() || map.is_empty() {
        return false;
    }
    pack == map
}

fn is_audio_ext(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "wav" | "ogg" | "mp3" | "flac"))
}

fn is_non_slider_osu_slot(file_name: &str) -> bool {
    matches!(read_sample_file_name(file_name), Some(SampleIdentity::Standard { sound: Sound::Hit(_), .. }))
}

fn is_excluded_bundled_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("ggd") || lower.contains("getgood") || lower.contains("get good") || lower.contains("garstka") || lower.contains("gartska")
}

/// Collects candidate pack directories from installed `Sample Packs` (`Hitsounds` and `Drums`)
/// and user-configured `media_folders` (both direct pack folders and immediate subfolders).
fn candidate_pack_dirs(data_root: &Path, media_folders: &[PathBuf]) -> Vec<(PathBuf, bool)> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push_dir = |dir: PathBuf, bundled: bool| {
        if !dir.is_dir() {
            return;
        }
        let key = dir.canonicalize().unwrap_or_else(|_| dir.clone()).to_string_lossy().to_ascii_lowercase();
        if seen.insert(key) {
            dirs.push((dir, bundled));
        }
    };

    // 1. Installed Sample Packs\Hitsounds and Sample Packs\Drums (including custom pointer targets).
    for pack_dir in media_pool::installed_sample_packs_dirs_for(Some(data_root)) {
        for sub in ["Hitsounds", "Drums"] {
            let group_dir = pack_dir.join(sub);
            if let Ok(entries) = fs::read_dir(&group_dir) {
                for entry in entries.flatten() {
                    if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                        push_dir(entry.path(), true);
                    }
                }
            }
        }
    }

    // 2. User-configured Hitsound Library folders (either the folder itself or its immediate child pack folders).
    for root in media_folders {
        if !root.is_dir() {
            continue;
        }
        push_dir(root.clone(), false);
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                    push_dir(entry.path(), false);
                }
            }
        }
    }
    dirs
}

/// Scans a single folder for osu! hitsound slot audio files (`normal-hitnormal.wav`, `drum-hitclap2.wav`, ...).
fn scan_pack_folder(dir: &Path, bundled: bool) -> Option<SamplePresetItem> {
    let name = dir.file_name()?.to_str()?.trim().to_owned();
    if name.is_empty() || (bundled && is_excluded_bundled_name(&name)) {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    let mut files: Vec<(String, u64)> = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        if !is_audio_ext(&path) {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if bundled && is_excluded_bundled_name(file_name) {
            continue;
        }
        if !is_non_slider_osu_slot(file_name) {
            continue;
        }
        let Ok(len) = fs::metadata(&path).map(|m| m.len()) else {
            continue;
        };
        if len == 0 || len > MAX_SAMPLE_BYTES {
            continue;
        }
        files.push((file_name.to_owned(), len));
    }
    if files.is_empty() {
        return None;
    }
    files.sort_by_key(|a| a.0.to_ascii_lowercase());
    let size_bytes: u64 = files.iter().map(|(_, len)| *len).sum();
    let slots = files.into_iter().map(|(fname, _)| format!("BeatmapFile|{fname}")).collect();
    Some(SamplePresetItem { id: format!("{PACK_ID_PREFIX}{}", dir.to_string_lossy()), name, slots, size_bytes })
}

/// Lists all discovered Hitsound Pack folders that contain at least one osu! hitsound slot file.
/// Deduplicates identical packs across multiple installed or library roots so the same pack
/// never appears twice in Drum Map Setup's Sample presets list or export picker.
pub(crate) fn list_pack_presets(data_root: &Path, media_folders: &[PathBuf]) -> Vec<SamplePresetItem> {
    let mut out = Vec::new();
    let mut seen_bundled_names: HashSet<String> = HashSet::new();
    let mut seen_fingerprints: HashSet<(String, u64, Vec<String>)> = HashSet::new();
    for (dir, bundled) in candidate_pack_dirs(data_root, media_folders) {
        if out.len() >= MAX_PACKS {
            break;
        }
        if let Some(item) = scan_pack_folder(&dir, bundled) {
            let norm = normalize_name(&item.name);
            if bundled && !seen_bundled_names.insert(norm.clone()) {
                continue;
            }
            if !seen_fingerprints.insert((norm, item.size_bytes, item.slots.clone())) {
                continue;
            }
            out.push(item);
        }
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Reads all osu! hitsound slot audio files from a `pack:<folder>` Hitsound Pack into a [`DrumMap`]
/// compatible with `drum_preset_jobs::stage_preset` and `drum_view_presets::export_with_samples`.
pub(crate) fn read_pack_preset(id: &str) -> Result<DrumMap, String> {
    let raw_dir = id.strip_prefix(PACK_ID_PREFIX).ok_or_else(|| "Invalid hitsound pack id.".to_string())?;
    let dir = Path::new(raw_dir);
    if !dir.is_dir() {
        return Err(format!("Hitsound pack folder was not found: {}", dir.display()));
    }
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("Hitsound pack").to_owned();
    let entries = fs::read_dir(dir).map_err(|e| format!("Could not read hitsound pack \"{}\": {e}", dir.display()))?;
    let mut paths: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        if !is_audio_ext(&path) {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_non_slider_osu_slot(file_name) {
            continue;
        }
        paths.push((file_name.to_owned(), path));
    }
    paths.sort_by_key(|a| a.0.to_ascii_lowercase());

    let mut audio = Vec::new();
    let mut rows = Vec::new();
    let mut total_bytes = 0u64;
    for (file_name, path) in paths {
        let len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if len == 0 || len > MAX_SAMPLE_BYTES || len > MAX_DAWSUDRUM_BYTES as u64 {
            continue;
        }
        total_bytes = total_bytes.saturating_add(len);
        if total_bytes > MAX_PACK_TOTAL_BYTES {
            return Err("This hitsound pack is over 64 MB in all. Choose a smaller pack or preset.".into());
        }
        let bytes = fs::read(&path).map_err(|e| format!("Could not read {file_name}: {e}"))?;
        let slot = format!("BeatmapFile|{file_name}");
        rows.push(DrumRow {
            id: format!("pack-row-{}", rows.len()),
            name: file_name,
            kind: DrumKind::Other,
            lane: None,
            slot: Some(slot.clone()),
            midi_note: None,
            input_note: None,
            midi_channel: None,
            choke_group: None,
            strength: None,
            input_velocity: None,
            snap_divisor: None,
            muted: false,
            piece: None,
            color: None,
        });
        audio.push(DrumAudio { lane: String::new(), slot, bytes });
    }
    if audio.is_empty() {
        return Err(format!("Hitsound pack \"{name}\" has no osu! hitsound slot audio files."));
    }
    Ok(DrumMap { id: id.to_owned(), name, rows, audio })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn lists_and_reads_hitsound_pack_folders_and_matches_drum_map_name() {
        let scratch = Scratch::new("hitsound-pack-presets");
        let pack_dir = scratch.path("Sample Packs/Hitsounds/midorijeon [BASIC] Metal Expanded");
        fs::create_dir_all(&pack_dir).unwrap();
        let wav = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x44\xac\x00\x00\x88\x58\x01\x00\x02\x00\x10\x00data\x00\x00\x00\x00";
        fs::write(pack_dir.join("drum-hitnormal.wav"), wav).unwrap();
        fs::write(pack_dir.join("normal-hitclap2.wav"), wav).unwrap();
        fs::write(pack_dir.join("CREDITS.md"), "credits").unwrap();

        let items = list_pack_presets(&scratch.path("."), &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "midorijeon [BASIC] Metal Expanded");
        assert!(is_pack_preset_id(&items[0].id));
        assert!(pack_matches_drum_map_name(&items[0].name, "midorijeon [BASIC] Metal Expanded"));
        assert!(pack_matches_drum_map_name(&items[0].name, "midorijeon [BASIC] Metal Expanded.dawsudrum"));
        assert!(!pack_matches_drum_map_name(&items[0].name, "midorijeon [BASIC] Anime"));
        assert_eq!(items[0].slots, vec!["BeatmapFile|drum-hitnormal.wav", "BeatmapFile|normal-hitclap2.wav"]);

        let loaded = read_pack_preset(&items[0].id).expect("read pack preset");
        assert_eq!(loaded.audio.len(), 2);
        assert_eq!(loaded.audio[0].slot, "BeatmapFile|drum-hitnormal.wav");
    }

    #[test]
    fn sample_packs_pointer_discovers_hitsound_and_drum_packs_in_custom_dir() {
        let scratch = Scratch::new("hitsound-pack-presets-pointer");
        let data_root = scratch.path("data");
        let custom_packs = scratch.path("custom-packs");
        let hs_pack = custom_packs.join("Hitsounds").join("Custom HS Pack");
        let drum_pack = custom_packs.join("Drums").join("Custom Drum Pack");
        fs::create_dir_all(&data_root).unwrap();
        fs::create_dir_all(&hs_pack).unwrap();
        fs::create_dir_all(&drum_pack).unwrap();
        let wav = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x44\xac\x00\x00\x88\x58\x01\x00\x02\x00\x10\x00data\x00\x00\x00\x00";
        fs::write(hs_pack.join("drum-hitnormal.wav"), wav).unwrap();
        fs::write(drum_pack.join("soft-hitclap.wav"), wav).unwrap();
        fs::write(data_root.join(media_pool::SAMPLE_PACKS_POINTER_FILE), format!("{}\r\n", custom_packs.display())).unwrap();

        let items = list_pack_presets(&data_root, &[]);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Custom Drum Pack", "Custom HS Pack"]);
    }

    #[test]
    fn deduplicates_identical_packs_across_installed_and_library_roots() {
        let scratch = Scratch::new("hitsound-pack-presets-dedup");
        let data_root = scratch.path("data");
        let bundled_hs = data_root.join("Sample Packs").join("Hitsounds").join("midorijeon [BASIC] Anime Expanded");
        let bundled_drums = data_root.join("Sample Packs").join("Drums").join("midorijeon [BASIC] Anime Expanded");
        let user_copy = scratch.path("user-lib").join("midorijeon [BASIC] Anime Expanded");
        for dir in [&bundled_hs, &bundled_drums, &user_copy] {
            fs::create_dir_all(dir).unwrap();
            let wav = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x44\xac\x00\x00\x88\x58\x01\x00\x02\x00\x10\x00data\x00\x00\x00\x00";
            fs::write(dir.join("drum-hitnormal.wav"), wav).unwrap();
            fs::write(dir.join("soft-hitclap.wav"), wav).unwrap();
        }
        let items = list_pack_presets(&data_root, &[scratch.path("user-lib")]);
        assert_eq!(items.len(), 1, "identical pack across installed & user library roots must only appear once: {items:?}");
        assert_eq!(items[0].name, "midorijeon [BASIC] Anime Expanded");
    }
}
