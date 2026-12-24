//! Unified Bancho `.osz` upload-size budget helper (Wave 2 Task 4).
//!
//! The limit is osu!lazer's: `checkPackageSize` in ppy/osu-server-beatmap-submission
//! (`BeatmapSubmissionController.cs`), and `ABSOLUTE_REQUEST_SIZE_LIMIT_BYTES` in its `Program.cs`
//! as the most at any length. osu!stable's wiki page names 100 MB as the most.
//!
//! Directory byte scans mirror `dawsu_osu_format::osz::collect` exclusions (symlinks and
//! dawsu! temporary/staging/backup files & folders) and always read live sizes via
//! `entry.file_type()` + `std::fs::metadata(&path)` (never `DirEntry::metadata()`).

use crate::Application;
use dawsu_hitsounding::{Moment, Place};
use std::fs;
use std::path::Path;

/// Bancho base upload allowance (5 MiB).
pub const BANCHO_BASE_BYTES: u64 = 5 * 1024 * 1024;
/// Additional Bancho allowance per second, up to the end of the last object (10 MB / min).
pub const BANCHO_BYTES_PER_SEC: u64 = 166_667;
/// The largest upload the osu!lazer submission server takes at any length (200 MB).
pub const BANCHO_MAX_BYTES: u64 = 200_000_000;
/// Conservative secondary target for bounced VST3 drum kits alone (10 MiB).
pub const DRUM_KIT_CEILING_BYTES: u64 = 10 * 1024 * 1024;

/// osu!lazer's `.osz` upload limit for a mapset whose last object, over all difficulties, ends at
/// `last_object_ms`.
pub fn bancho_osz_limit_bytes(last_object_ms: f64) -> u64 {
    if !last_object_ms.is_finite() || last_object_ms <= 0.0 {
        return BANCHO_BASE_BYTES;
    }
    // Float to integer drops the fraction, as the server's cast does, and saturates.
    let for_length = (last_object_ms / 1000.0 * BANCHO_BYTES_PER_SEC as f64) as u64;
    BANCHO_BASE_BYTES.saturating_add(for_length).min(BANCHO_MAX_BYTES)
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
    /// Where the last object of the mapset ends, over all difficulties. The open one comes from
    /// memory, the others from the background scan, so nothing is read from disk here.
    pub fn last_object_end_ms(&self) -> f64 {
        let Some(document) = self.doc_session.document.as_ref() else {
            return 0.0;
        };
        // Save gives loose hits a circle in a hitsound difficulty.
        let on_object = |m: &&Moment| m.place() != Place::NoObject || (document.hs_mode && m.hits().next().is_some());
        let open = document.composer.hitsounds().moments().iter().filter(on_object).map(|m| m.time().ms());
        // The list can still be of the mapset before, until its scan ends.
        let scanned = &self.jobs.async_jobs.shared_base_scan.sibling_cache;
        let of_this_mapset = scanned.mapset_root.as_deref() == document.path.parent();
        let others = scanned.entries.values().filter(|_| of_this_mapset).map(|entry| entry.last_object_ms);
        open.chain(others).fold(0.0, f64::max)
    }

    /// The `.osz` upload limit of osu!lazer for the open mapset.
    pub fn bancho_osz_limit_bytes(&self) -> u64 {
        bancho_osz_limit_bytes(self.last_object_end_ms())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    const MB: u64 = 1024 * 1024;

    #[test]
    fn bancho_osz_limit_matches_the_submission_server() {
        for no_length in [0.0, -5000.0, f64::NAN, f64::INFINITY] {
            assert_eq!(bancho_osz_limit_bytes(no_length), 5 * MB);
        }
        assert_eq!(bancho_osz_limit_bytes(60_000.0), 5 * MB + 10_000_020);
        assert_eq!(bancho_osz_limit_bytes(90_000.0), 5 * MB + 15_000_030);
        // Past the 100 MB that osu!stable's wiki page names.
        assert_eq!(bancho_osz_limit_bytes(720_000.0), 5 * MB + 120_000_240);
        assert_eq!(bancho_osz_limit_bytes(1_200_000.0), 200_000_000);
        assert_eq!(bancho_osz_limit_bytes(f64::MAX), 200_000_000);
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
