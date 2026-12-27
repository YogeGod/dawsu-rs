//! Reads a mapset folder's difficulties as `DiffSummary` rows, from their saved files. Shared by
//! the Mapset Overview's job (the open mapset) and `mapset_peek` (closed mapsets). Read-only.

use super::lanes::hits_and_lanes_of;
use super::sounds::DiffSounds;
use super::{DiffSummary, RowSource, RowStatus, is_hs_row};
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_osu_format::{OsuFile, list_folder};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Same limit as `preview_diff::MAX_SIBLING_OSU_BYTES`: larger `.osu` files get no row.
const MAX_SIBLING_OSU_BYTES: u64 = 32 * 1024 * 1024;

pub(crate) enum RowRead<'a> {
    /// The file is as it was: the caller's previous row still holds.
    Unchanged(&'a DiffSummary),
    Read(Box<DiffSummary>),
}

/// A previous good disk read: reused when its stamp is unchanged, kept (stale) on a failed read.
pub(crate) fn reusable(row: &DiffSummary) -> bool {
    row.source == RowSource::Disk && !matches!(row.status, RowStatus::Unreadable { .. })
}

/// Gives `each` every `.osu` file in the folder except `skip`, one by one; `false` when cancelled.
/// Difficulties are read as they are on disk, so their folder listing is the disk alone
/// (pending samples belong to the open document's session).
#[allow(clippy::disallowed_methods)]
pub(crate) fn read_rows<'a>(
    folder: &Path,
    skip: Option<&Path>,
    previous: &dyn Fn(&Path) -> Option<&'a DiffSummary>,
    cancel: &AtomicBool,
    each: &mut dyn FnMut(RowRead<'a>),
) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else { return true };
    let mut files: Option<Vec<String>> = None;
    for entry in entries.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_file()) || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) || skip == Some(path.as_path()) {
            continue;
        }
        // Live metadata: `DirEntry::metadata` can be stale on NTFS.
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        if meta.len() > MAX_SIBLING_OSU_BYTES {
            continue;
        }
        let stamp = meta.modified().ok().map(|m| (meta.len(), m));
        let previous = previous(&path);
        if let Some(prev) = previous.filter(|p| !p.stale && p.stamp.is_some() && p.stamp == stamp) {
            each(RowRead::Unchanged(prev));
            continue;
        }
        let files = files.get_or_insert_with(|| list_folder(folder).unwrap_or_default());
        let row = match read_row(&path, files, cancel) {
            Ok(Some(mut row)) => {
                row.stamp = stamp;
                row
            }
            Ok(None) => return false,
            // Keep the previous good read (with its old stamp, so the next refresh retries).
            Err(msg) => match previous {
                Some(prev) => DiffSummary { stale: true, ..prev.clone() },
                None => DiffSummary { status: RowStatus::Unreadable { msg }, ..summary(&path, &OsuFile::read(Vec::new()).file, RowStatus::Ready, None) },
            },
        };
        each(RowRead::Read(Box::new(row)));
    }
    true
}

/// `Ok(None)` when cancelled.
fn read_row(path: &Path, files: &[String], cancel: &AtomicBool) -> Result<Option<DiffSummary>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file = OsuFile::read(bytes).file;
    if file.format_version().is_none() {
        return Err("This is not an osu! difficulty".into());
    }
    let cancelled = || cancel.load(Ordering::Relaxed);
    Ok(match decompile(&file, files, &cancelled, &mut |_, _| {}) {
        Decompiled::Done(h) => Some(summary(path, &file, RowStatus::Ready, Some(&h))),
        Decompiled::UnsupportedMode { mode } => Some(summary(path, &file, RowStatus::UnsupportedMode { mode }, None)),
        Decompiled::Cancelled => None,
    })
}

/// `hitsounds` is `None` for a difficulty whose hits cannot be read.
pub(super) fn summary(path: &Path, file: &OsuFile, status: RowStatus, hitsounds: Option<&Hitsounds>) -> DiffSummary {
    let stem = || path.file_stem().and_then(|s| s.to_str()).unwrap_or("Difficulty").to_string();
    let version = file.value("Metadata", "Version").filter(|s| !s.is_empty()).unwrap_or_else(stem);
    let mode = match status {
        RowStatus::UnsupportedMode { mode } => mode,
        _ => file.general("Mode").and_then(|v| v.trim().parse().ok()).unwrap_or(0),
    };
    let (hits, lanes) = hitsounds.map(hits_and_lanes_of).unwrap_or_default();
    DiffSummary {
        path: path.to_path_buf(),
        // Removing the last sound doesn't turn a gameplay difficulty into a Hitsounds starter.
        is_hs: is_hs_row(&version, hitsounds.map_or(0, |h| h.moments().len())),
        creator: file.value("Metadata", "Creator").unwrap_or_default(),
        version,
        mode,
        status,
        hits,
        sounds: hitsounds.map(|h| DiffSounds::of(h, file, lanes)).unwrap_or_default(),
        stamp: None,
        revision: 0,
        source: RowSource::Disk,
        stale: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{SampleIdentity, SongTime};

    #[test]
    fn overview_counts_nonempty_moments_without_merging_equal_times_or_changing_the_difficulty_kind() {
        let text = "osu file format v14\n[Metadata]\nVersion:Normal\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,500,1,0,0:0:0:0:\n";
        let file = OsuFile::read(text.as_bytes().to_vec()).file;
        let Decompiled::Done(mut h) = decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!("standard map") };
        let row = |h: &Hitsounds| summary(Path::new("Normal.osu"), &file, RowStatus::Ready, Some(h));
        let id = dawsu_hitsounding::MomentId(0);
        for lane in h.moment(id).hits().cloned().collect::<Vec<_>>() {
            h.remove_hit(id, &lane);
        }
        assert!(row(&h).hits.is_empty(), "the empty object has nothing to export");
        assert!(!row(&h).is_hs, "the gameplay object is still there");
        for time in [1000.0, 1000.0, 1000.25] {
            let id = h.add_moment(SongTime::from_ms(time), 70);
            for name in ["kick.wav", "hat.wav"] {
                h.add_hit(id, SampleIdentity::File(name.into()));
            }
        }
        let row = row(&h);
        assert_eq!(row.hits.iter().map(|hit| hit.0).collect::<Vec<_>>(), [1000.0, 1000.0, 1000.25]);
        assert!(row.hits.iter().all(|hit| hit.lanes().count() == 2));
        assert_eq!(h.moments().len(), 4, "Overview leaves every source moment intact");
    }
}
