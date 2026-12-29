//! Save a local difficulty beside its source. No source path is ever opened for writing.
#[cfg(test)]
mod tests;
mod timing;

use crate::Source;
use dawsu_foundation::{digest::sha256_hex, safe_write};
use dawsu_osu_format::{OsuFile, check_map_path, path_on_disk};
use dawsu_timing::Line;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

const CHANGED: &str = "The song or difficulty changed on disk. Open it again before saving.";
const FOLDER: &str = "Choose a new .osu file in the same folder as the original.";
const UNSAFE: &str = "Choose a plain .osu file name without special characters.";
const INVALID: &str = "This difficulty could not be copied safely. Check its timing points and metadata.";

#[cfg(test)]
fn stamp() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
}

fn destination(root: &Path, target: &Path) -> Result<PathBuf, String> {
    if target.components().any(|c| c == Component::ParentDir) || target.parent().and_then(|p| p.canonicalize().ok()).as_deref() != Some(root) {
        return Err(FOLDER.into());
    }
    let name = target.file_name().and_then(|s| s.to_str()).ok_or(UNSAFE)?;
    check_map_path(name).map_err(|_| UNSAFE)?;
    let base = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    if base.is_empty()
        || name.trim() != name
        || !target.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu"))
        || name.contains(['/', '\\', '<', '>', '"', '|', '?', '*', '\u{2028}', '\u{2029}'])
        || name.chars().any(char::is_control)
        || matches!(base.as_str(), "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$")
        || base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT")).is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    {
        return Err(UNSAFE.into());
    }
    if path_on_disk(root, name).symlink_metadata().is_ok() {
        return Err("That file already exists. Choose a new name.".into());
    }
    Ok(root.join(name))
}

fn read_map(path: &Path, expected: &str) -> Result<Vec<u8>, String> {
    if path.canonicalize().map_err(|_| CHANGED)? != path || !path.is_file() {
        return Err(CHANGED.into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path).map_err(|_| CHANGED)?.take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|_| CHANGED)?;
    if bytes.len() > 16 * 1024 * 1024 || sha256_hex(&bytes) != expected {
        return Err(CHANGED.into());
    }
    Ok(bytes)
}

fn check_song(source: &Source, root: &Path, file: &OsuFile) -> Result<(), String> {
    let name = file.general("AudioFilename").ok_or(INVALID)?;
    check_map_path(&name).map_err(|_| INVALID)?;
    if name.split(['/', '\\']).any(|s| s == ".." || (s != "." && s.ends_with(['.', ' '])))
        || !source.audio_path.starts_with(root)
        || path_on_disk(root, &name).canonicalize().map_err(|_| CHANGED)? != source.audio_path
        || !source.audio_path.is_file()
    {
        return Err(CHANGED.into());
    }
    let mut audio = fs::File::open(&source.audio_path).map_err(|_| CHANGED)?.take(1024 * 1024 * 1024 + 1);
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let n = audio.read(&mut buffer).map_err(|_| CHANGED)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    if format!("{:x}", hash.finalize()) != source.audio_hash {
        return Err(CHANGED.into());
    }
    Ok(())
}

fn read(bytes: Vec<u8>) -> Result<OsuFile, String> {
    let parsed = OsuFile::read(bytes);
    if !parsed.warnings.is_empty() {
        return Err(INVALID.into());
    }
    Ok(parsed.file)
}

// Best effort only. Version is a display name. Publication still requires a new file.
fn sibling_version(entry: fs::DirEntry) -> Option<String> {
    let path = entry.path();
    if !path.extension()?.eq_ignore_ascii_case("osu") || !entry.file_type().ok()?.is_file() {
        return None;
    }
    let mut header = Vec::new();
    fs::File::open(path).ok()?.take(64 * 1024).read_to_end(&mut header).ok()?;
    OsuFile::read(header).file.value("Metadata", "Version")
}

fn version_name(root: &Path, target: &Path, original: Option<String>) -> String {
    let base = original.filter(|v| {
        !v.trim().is_empty()
            && v.chars().count() <= 96
            && !v.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*', '\u{2028}', '\u{2029}'])
            && !v.chars().any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    });
    let stem = target.file_stem().and_then(|v| v.to_str()).unwrap_or_default();
    let mut number = stem
        .strip_suffix(']')
        .and_then(|s| s.rsplit_once("[Timing "))
        .or_else(|| stem.strip_suffix(')').and_then(|s| s.rsplit_once("(Timing ")))
        .and_then(|(_, n)| n.parse::<u32>().ok())
        .filter(|n| (2..=10000).contains(n))
        .unwrap_or(1);
    let used: std::collections::HashSet<_> =
        fs::read_dir(root).into_iter().flatten().flatten().take(4096).filter_map(sibling_version).take(512).map(|name| name.trim().to_lowercase()).collect();
    loop {
        let label = if number == 1 { "Timing".to_owned() } else { format!("Timing {number}") };
        let name = if let Some(v) = &base { format!("{} ({label})", v.trim()) } else { label };
        if !used.contains(&name.to_lowercase()) {
            return name;
        }
        number += 1;
    }
}

#[derive(Clone, Debug)]
pub struct CopyImpact {
    /// Red lines in effective osu! time, including the legacy format offset.
    pub lines: Vec<Line>,
    pub changed_sliders: usize,
    pub total_sliders: usize,
    pub extended: bool,
}

fn beat_at(lines: &[Line], time: f64) -> f64 {
    // Like lazer, use the first red before its start and 60 BPM for an empty grid.
    let index = lines.partition_point(|line| line.time_ms <= time).saturating_sub(1);
    lines.get(index).map_or(1000., |line| line.beat_ms)
}

/// Run on a worker. Counts sliders whose start uses a different beat length.
pub fn preview_copy(source: &Source, lines: &[Line], shift_ms: f64) -> Result<CopyImpact, String> {
    let Some(path) = &source.map_path else {
        crate::source::timing_text(lines, shift_ms)?;
        let lines = lines.iter().map(|line| Line { time_ms: (line.time_ms - shift_ms).round(), ..*line }).collect();
        return Ok(CopyImpact { lines, changed_sliders: 0, total_sliders: 0, extended: false });
    };
    let file = read(read_map(path, &source.map_hash)?)?;
    // The destination-dependent difficulty name is chosen only at save time.
    let (file, mut lines, extended) = prepare(file, lines, shift_ms, "Timing", true)?;
    let offset = timing::offset(&file);
    for line in &mut lines {
        line.time_ms += offset;
    }
    let mut impact = CopyImpact { lines, changed_sliders: 0, total_sliders: 0, extended };
    for slider in file.hit_objects_shared().iter().filter(|o| o.slider().is_some()) {
        let start = slider.time() + offset;
        impact.total_sliders += 1;
        if (beat_at(&source.map_lines, start) - beat_at(&impact.lines, start)).abs() > 1e-8 {
            impact.changed_sliders += 1;
        }
    }
    Ok(impact)
}

// Explicit names must not silently miss a sibling beyond the automatic header scan.
fn check_available(root: &Path, version: &str) -> Result<(), String> {
    const CHECK: &str = "Could not check the other difficulties. Leave the difficulty name blank to use automatic naming.";
    let desired = version.to_lowercase();
    for entry in fs::read_dir(root).map_err(|_| CHECK)? {
        let entry = entry.map_err(|_| CHECK)?;
        let path = entry.path();
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu")) || !entry.file_type().map_err(|_| CHECK)?.is_file() {
            continue;
        }
        let mut bytes = Vec::new();
        fs::File::open(path).map_err(|_| CHECK)?.take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|_| CHECK)?;
        if bytes.len() > 16 * 1024 * 1024 || bytes.iter().filter(|&&b| matches!(b, b'\r' | b'\n')).count() > 400_000 {
            return Err(CHECK.into());
        }
        if OsuFile::read(bytes)
            .file
            .section_values("Metadata")
            .iter()
            .any(|(key, value)| key.eq_ignore_ascii_case("Version") && value.trim().to_lowercase() == desired)
        {
            return Err("That difficulty name already exists in this folder. Choose another name.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn save_as_osu(source: &Source, lines: &[Line], shift_ms: f64, artist: &str, title: &str, target: &Path) -> Result<(), String> {
    save_as_osu_named(source, lines, shift_ms, artist, title, "", target)
}

pub(crate) fn save_as_osu_named(
    source: &Source,
    lines: &[Line],
    shift_ms: f64,
    artist: &str,
    title: &str,
    difficulty: &str,
    target: &Path,
) -> Result<(), String> {
    crate::Session::validate_difficulty(difficulty)?;
    let root = source.map_path.as_deref().unwrap_or(&source.audio_path).parent().ok_or(FOLDER)?;
    let target = destination(root, target)?;
    let file = if let Some(path) = &source.map_path {
        read(read_map(path, &source.map_hash)?)?
    } else {
        let name = source.audio_path.file_name().and_then(|s| s.to_str()).ok_or(UNSAFE)?;
        read(crate::source::new_map_bytes(name, lines, shift_ms, artist, title)?)?
    };
    let version = match difficulty.trim() {
        "" => version_name(root, &target, source.map_path.as_ref().and_then(|_| file.value("Metadata", "Version"))),
        name => {
            check_available(root, name)?;
            name.to_owned()
        }
    };
    let (copy, _, _) = prepare(file, lines, shift_ms, &version, source.map_path.is_some())?;
    publish(source, root, &target, &copy)
}

fn prepare(mut file: OsuFile, lines: &[Line], shift_ms: f64, version: &str, existing: bool) -> Result<(OsuFile, Vec<Line>, bool), String> {
    for (section, key) in [("General", "AudioFilename"), ("Metadata", "Version"), ("Metadata", "BeatmapID")] {
        if file.section_values(section).iter().filter(|(k, _)| k.eq_ignore_ascii_case(key)).count() > 1 {
            return Err(INVALID.into());
        }
    }
    file.set_value("Metadata", "Version", version).map_err(|_| INVALID)?;
    file.set_value("Metadata", "BeatmapID", "0").map_err(|_| INVALID)?;
    let (expected, extended) = timing::grid(&file, lines, shift_ms)?;
    let bytes = if existing { timing::rewrite(&file, &expected)? } else { file.bytes_to_write() };
    let copy = read(bytes)?;
    if copy.value("Metadata", "Version").as_deref() != Some(version)
        || copy.value("Metadata", "BeatmapID").as_deref() != Some("0")
        || copy.general("AudioFilename") != file.general("AudioFilename")
        || copy.hit_objects_shared().len() != file.hit_objects_shared().len()
    {
        return Err(INVALID.into());
    }
    timing::verify(&file, &copy, &expected)?;
    Ok((copy, expected, extended))
}

fn publish(source: &Source, root: &Path, target: &Path, copy: &OsuFile) -> Result<(), String> {
    check_song(source, root, copy)?;
    if let Some(path) = &source.map_path {
        read_map(path, &source.map_hash)?;
    }
    // Stages and flushes before hard-link publication. Even its fallback uses create_new.
    safe_write::create(target, copy.original_bytes()).map_err(|_| "Could not create the .osu file. Choose a new name in a writable folder.".into())
}
