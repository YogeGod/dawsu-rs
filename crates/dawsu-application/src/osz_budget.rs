//! Unified Bancho `.osz` upload-size budget helper (Wave 2 Task 4).
//!
//! Formula: `5 MB + 10 MB * (longest_difficulty_ms / 60_000.0)`, capped at `100 MB`.
//! Directory byte scans mirror `dawsu_osu_format::osz::collect` exclusions (symlinks and
//! dawsu! temporary/staging/backup files & folders) and always read live sizes via
//! `entry.file_type()` + `std::fs::metadata(&path)` (never `DirEntry::metadata()`).

use crate::Application;
use std::fs;
use std::path::Path;

/// Bancho base upload allowance (5 MiB).
pub const BANCHO_BASE_BYTES: u64 = 5 * 1024 * 1024;
/// Additional Bancho allowance per minute of longest difficulty length (10 MiB / min).
pub const BANCHO_PER_MIN_BYTES: u64 = 10 * 1024 * 1024;
/// Hard Bancho upload cap (100 MiB).
pub const BANCHO_MAX_BYTES: u64 = 100 * 1024 * 1024;
/// Conservative secondary target for bounced VST3 drum kits alone (10 MiB).
pub const DRUM_KIT_CEILING_BYTES: u64 = 10 * 1024 * 1024;

/// Computes Bancho's length-scaled `.osz` upload limit: `5 MB + 10 MB/min`, capped at `100 MB`.
pub fn bancho_osz_limit_bytes(longest_diff_ms: f64) -> u64 {
    if !longest_diff_ms.is_finite() || longest_diff_ms <= 0.0 {
        return BANCHO_BASE_BYTES;
    }
    let minutes = longest_diff_ms / 60_000.0;
    let scaled = BANCHO_BASE_BYTES as f64 + (BANCHO_PER_MIN_BYTES as f64) * minutes;
    if !scaled.is_finite() || scaled >= BANCHO_MAX_BYTES as f64 { BANCHO_MAX_BYTES } else { (scaled.round() as u64).clamp(BANCHO_BASE_BYTES, BANCHO_MAX_BYTES) }
}

/// Mirrors `dawsu_osu_format::osz::is_internal_staging` so budget scans count the exact same
/// files that `Export .osz…` packs into the archive.
fn is_internal_staging(name: &str, is_dir: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    if is_dir {
        lower.starts_with(".importing-") || lower.starts_with(".dawsu-") || lower.starts_with("dawsu-backup")
    } else {
        lower.ends_with(".dawsu-moving")
            || lower.starts_with(".dawsu-")
            || lower.starts_with("dawsu-backup")
            || (lower.starts_with('.') && (lower.contains(".partial-") || lower.ends_with(".tmp") || lower.contains(".tmp.")))
    }
}

/// Recursively sums uncompressed file sizes under `root`, mirroring `osz::collect` exclusions.
///
/// Intended for background worker threads — never call synchronously on the 60 Hz UI thread.
pub fn mapset_osz_uncompressed_bytes(root: &Path) -> u64 {
    let mut total = 0u64;
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_symlink() || is_internal_staging(&name, kind.is_dir()) {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            total = total.saturating_add(mapset_osz_uncompressed_bytes(&path));
        } else if kind.is_file()
            && let Ok(meta) = fs::metadata(&path)
        {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

/// Projected uncompressed mapset size after adding `added_bytes` of newly staged samples and
/// archiving `archived_bytes` of stale samples.
pub fn projected_export_bytes(current_mapset_bytes: u64, added_bytes: u64, archived_bytes: u64) -> u64 {
    current_mapset_bytes.saturating_add(added_bytes).saturating_sub(archived_bytes)
}

/// Conservative uncompressed 16-bit stereo WAV upper bound for `"Make hitsound pack from kit"`.
///
/// Each file contributes `44 + round(sample_rate * max_length_ms / 1000.0) * 4` bytes (2 channels
/// × 2 bytes/sample + 44-byte RIFF/WAV header).
pub fn pack_wav_upper_bound_bytes(file_max_lengths_ms: &[u32], sample_rate: u32) -> u64 {
    let sr = f64::from(sample_rate.max(1));
    file_max_lengths_ms.iter().fold(0u64, |acc, &ms| {
        let frames = (sr * f64::from(ms) / 1000.0).round() as u64;
        acc.saturating_add(44u64.saturating_add(frames.saturating_mul(4)))
    })
}

/// Sums live file sizes for a list of filenames inside `root` (background worker use only).
pub(crate) fn sum_named_files_bytes<'a>(root: &Path, names: impl IntoIterator<Item = &'a str>) -> u64 {
    names.into_iter().filter_map(|name| fs::metadata(root.join(name)).ok()).map(|m| m.len()).fold(0u64, u64::saturating_add)
}

/// Formats `bytes` cleanly in megabytes (e.g. `"14.2 MB"`).
pub fn format_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

impl Application {
    /// Best in-memory estimate of the mapset's longest difficulty length in milliseconds
    /// (zero disk I/O — safe to call on the 60 Hz UI thread).
    pub fn longest_difficulty_ms(&self) -> f64 {
        let open_last_ms =
            self.doc_session.document.as_ref().map(|d| d.composer.hitsounds().moments().iter().map(|m| m.time().ms()).fold(0.0f64, f64::max)).unwrap_or(0.0);
        let song_ms = self.playback.song.as_ref().map(|s| s.duration_ms()).unwrap_or(0.0);
        open_last_ms.max(song_ms).max(0.0)
    }

    /// Length-scaled Bancho `.osz` size limit (`5 MB + 10 MB/min`, cap `100 MB`) for the open mapset.
    pub fn bancho_osz_limit_bytes(&self) -> u64 {
        bancho_osz_limit_bytes(self.longest_difficulty_ms())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    const MB: u64 = 1024 * 1024;

    #[test]
    fn bancho_osz_limit_scales_with_length_and_clamps_5_to_100_mb() {
        assert_eq!(bancho_osz_limit_bytes(0.0), 5 * MB);
        assert_eq!(bancho_osz_limit_bytes(-5000.0), 5 * MB);
        assert_eq!(bancho_osz_limit_bytes(f64::NAN), 5 * MB);
        assert_eq!(bancho_osz_limit_bytes(60_000.0), 15 * MB);
        assert_eq!(bancho_osz_limit_bytes(90_000.0), 20 * MB);
        assert_eq!(bancho_osz_limit_bytes(570_000.0), 100 * MB);
        assert_eq!(bancho_osz_limit_bytes(600_000.0), 100 * MB);
        assert_eq!(bancho_osz_limit_bytes(f64::INFINITY), 5 * MB);
    }

    #[test]
    fn mapset_osz_uncompressed_bytes_recurses_and_excludes_internal_staging() {
        let scratch = Scratch::new("osz-budget-scan");
        let root = scratch.path("mapset");
        std::fs::create_dir_all(root.join("SB")).unwrap();
        std::fs::create_dir_all(root.join("dawsu-backup-001")).unwrap();
        std::fs::create_dir_all(root.join(".dawsu-tmp")).unwrap();
        std::fs::create_dir_all(root.join(".importing-abc")).unwrap();

        std::fs::write(root.join("audio.mp3"), vec![1u8; 1000]).unwrap();
        std::fs::write(root.join("SB/bg.png"), vec![2u8; 250]).unwrap();
        // Excluded internal staging/backups:
        std::fs::write(root.join("dawsu-backup-001/old.osu"), vec![9u8; 9999]).unwrap();
        std::fs::write(root.join(".dawsu-tmp/cache.bin"), vec![9u8; 9999]).unwrap();
        std::fs::write(root.join(".importing-abc/x.osu"), vec![9u8; 9999]).unwrap();
        std::fs::write(root.join("sample.wav.dawsu-moving"), vec![9u8; 9999]).unwrap();
        std::fs::write(root.join(".foo.partial-1"), vec![9u8; 9999]).unwrap();
        std::fs::write(root.join(".foo.tmp"), vec![9u8; 9999]).unwrap();

        assert_eq!(mapset_osz_uncompressed_bytes(&root), 1250);
    }

    #[test]
    fn projected_export_and_pack_wav_estimates_are_accurate() {
        assert_eq!(projected_export_bytes(10 * MB, 2 * MB, 512 * 1024), 10 * MB + 2 * MB - 512 * 1024);
        assert_eq!(projected_export_bytes(100, 50, 500), 0);

        // One 1000 ms 48 kHz 16-bit stereo WAV = 44 + 48000 * 4 = 192,044 bytes.
        assert_eq!(pack_wav_upper_bound_bytes(&[1000], 48_000), 192_044);
        // Three 3000 ms files at 44.1 kHz = 3 * (44 + 132300 * 4) = 1,587,732 bytes (~1.51 MB).
        assert_eq!(pack_wav_upper_bound_bytes(&[3000, 3000, 3000], 44_100), 3 * (44 + 132_300 * 4));
    }
}
