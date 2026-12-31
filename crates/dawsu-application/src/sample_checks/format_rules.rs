//! osu! Ranking Criteria file-format rules for active hitsounds: the container must be WAV or OGG
//! (never MP3) and the sample rate must be at most 48 kHz. Song audio is never passed through here
//! (`audit_folder` skips it before any check runs).

use super::SampleHealthIssue;
use std::path::Path;

/// Highest sample rate osu! Ranking Criteria allow for an active hitsound.
pub const MAX_SAMPLE_RATE_HZ: u32 = 48_000;

/// `SampleRateTooHigh` when `sample_rate` is above 48 kHz; 44.1 and 48 kHz pass.
pub(super) fn sample_rate_issue(sample_rate: u32) -> Option<SampleHealthIssue> {
    (sample_rate > MAX_SAMPLE_RATE_HZ).then_some(SampleHealthIssue::SampleRateTooHigh { hz: sample_rate })
}

/// `Mp3ActiveHitsound` when `path` has an `.mp3` extension (any case). Based on the file name only,
/// so an MP3 is flagged even when it cannot be decoded.
pub(super) fn container_issue(path: &Path) -> Option<SampleHealthIssue> {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mp3")).then_some(SampleHealthIssue::Mp3ActiveHitsound)
}

/// Lower-case, forward-slash form of a mapset-relative path, for case-insensitive comparison.
pub(super) fn normalize_relative(relative: &str) -> String {
    relative.trim().replace('\\', "/").to_ascii_lowercase()
}

/// Song audio of every `.osu` difficulty in `files` (their `[General] AudioFilename`), normalized
/// with `normalize_relative`. Reads only the `[General]` section; unreadable files are skipped. A
/// name osu! reads as a hitsound (`soft-hitclap.wav`) is never song audio, so a difficulty that
/// names one as its song cannot hide that hitsound from the audit.
pub(super) fn song_audio_files(root: &Path, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|relative| relative.to_ascii_lowercase().ends_with(".osu"))
        .filter_map(|relative| crate::safe_child(root, &relative.replace('\\', "/")).ok())
        .filter_map(|path| audio_filename(&path))
        .map(|song| normalize_relative(&song))
        .filter(|song| !is_hitsound_name(song))
        .collect()
}

/// True for a file osu! loads as a hitsound sample: `<normal|soft|drum>-<hit…|slider…><index>.<ext>`,
/// such as `soft-hitclap.wav` or `drum-sliderslide2.ogg` (any case, any folder).
pub(super) fn is_hitsound_name(relative: &str) -> bool {
    const SOUNDS: [&str; 7] = ["hitnormal", "hitclap", "hitwhistle", "hitfinish", "slidertick", "sliderslide", "sliderwhistle"];
    let lower = normalize_relative(relative);
    let file = lower.rsplit('/').next().unwrap_or(&lower);
    let Some((stem, _)) = file.rsplit_once('.') else {
        return false;
    };
    let Some((bank, rest)) = stem.split_once('-') else {
        return false;
    };
    ["normal", "soft", "drum"].contains(&bank)
        && SOUNDS.iter().any(|sound| rest.strip_prefix(sound).is_some_and(|index| index.bytes().all(|b| b.is_ascii_digit())))
}

/// Longest `.osu` line read while looking for `AudioFilename`; a longer line ends the search, so a
/// file with one huge line is never read whole into memory.
const MAX_LINE_BYTES: u64 = 64 * 1024;

fn audio_filename(path: &Path) -> Option<String> {
    use std::io::{BufRead, Read};
    let mut reader = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut raw = Vec::new();
    let mut in_general = false;
    loop {
        raw.clear();
        let read = reader.by_ref().take(MAX_LINE_BYTES).read_until(b'\n', &mut raw).ok()?;
        if read == 0 || (read as u64 == MAX_LINE_BYTES && raw.last() != Some(&b'\n')) {
            return None;
        }
        let line = String::from_utf8_lossy(&raw);
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.starts_with('[') {
            if in_general {
                return None;
            }
            in_general = line.eq_ignore_ascii_case("[General]");
            continue;
        }
        if in_general
            && let Some((key, value)) = line.split_once(':')
            && key.trim() == "AudioFilename"
        {
            let value = value.trim();
            return (!value.is_empty()).then(|| value.to_owned());
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/sample_checks/format_rules.rs"]
mod tests;
