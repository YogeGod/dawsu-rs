//! P3-05 S5a: the reviewed "Write volume curves" path
//! (`docs/plans/2026-12-04-p3-05-volume-automation.md` § 3.5 "Write" and § 8.1 M4, M5, M8).
//!
//! Curves reach the `.osu` files only here, through the existing output review: the plan is built
//! on the review worker (`Application::review_job`), shown in the change review, and written by
//! `apply_output`, which re-checks every file against the disk, runs the pre-write verification
//! and makes backups first. Encoder only: the rasterizer never adds, moves or removes a hit object.
//!
//! The open difficulty is written like any other when it has a curve: a dirty one is refused
//! before planning, and `apply_output` refuses the plan when the document changed since. After
//! the write, the `.osu` watcher reloads the (clean) open difficulty from disk.

use super::volume_curves::{CurveLoad, Curves, curve_key};
use crate::Application;
use crate::output::{Source, WritePlan};
use dawsu_hitsounding::volume_envelope::VolumeEnvelope;
use dawsu_hitsounding::volume_raster::{Raster, RasterError, rasterize};
use dawsu_osu_format::OsuFile;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

/// The review line every Write shows.
pub const ONE_WAY: &str = "A Write is one-way. Clearing a curve does not restore earlier volumes; restore from the backup this Write makes, or use Revert.";
/// The answer when no difficulty would change.
pub const NOTHING_TO_WRITE: &str = "Nothing to write";
/// The answer when the open difficulty has unsaved edits.
pub const SAVE_FIRST: &str = "Save or discard changes first";

/// The rasterizer the plan runs (a seam so a test can make the self-check fail).
pub(crate) type RasterFn = fn(&OsuFile, &VolumeEnvelope, &[String]) -> Result<Raster, RasterError>;

impl Application {
    /// Plans writing every non-empty volume curve into its difficulty, off the UI thread, and
    /// shows the result in the output review. Nothing is written until the review is applied.
    pub fn write_volume_curves(&mut self) {
        self.write_volume_curves_with(rasterize);
    }

    pub(crate) fn write_volume_curves_with(&mut self, raster: RasterFn) {
        if self.busy {
            return;
        }
        let refusal = match self.document.as_ref() {
            None => Some("Open a difficulty first.".to_string()),
            Some(_) if self.is_dirty() => Some(format!("{SAVE_FIRST}.")),
            Some(d) => {
                let vc = self.volume_curves();
                (vc.load_state() == CurveLoad::Loading || d.path.parent() != Some(vc.folder()))
                    .then(|| "Volume curves are still loading.".to_string())
            }
        };
        if let Some(refusal) = refusal {
            self.error = Some(refusal);
            self.bump_view_revision();
            return;
        }
        let curves: Curves =
            self.volume_curves().curves().iter().filter(|(_, c)| !c.is_empty()).map(|(k, c)| (k.clone(), c.clone())).collect();
        if curves.is_empty() {
            self.error = Some(format!("{NOTHING_TO_WRITE}."));
            self.bump_view_revision();
            return;
        }
        let clean = self.preferences.clean_redundant_greenlines;
        self.review_job(move |source, cancel, _diagnostics, progress| {
            plan_volume_write(&source, &curves, clean, &|| cancel.load(Ordering::Relaxed), progress, raster)
        });
    }
}

/// The `.osu` files of a folder listing (each entry: its path and whether it is a file). An
/// entry the listing cannot read, or an `.osu` entry whose type cannot be read, stops the plan:
/// a difficulty with a curve is never skipped without a word.
pub(crate) fn osu_paths(
    entries: impl IntoIterator<Item = std::io::Result<(PathBuf, std::io::Result<bool>)>>,
) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    for entry in entries {
        let (path, is_file) =
            entry.map_err(|e| format!("Could not read an entry of the mapset folder: {e}. Nothing was written."))?;
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) {
            continue;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if is_file.map_err(|e| format!("Could not read {name}: {e}. Nothing was written."))? {
            paths.push(path);
        }
    }
    Ok(paths)
}

/// Reads each difficulty of the open mapset that has a non-empty curve from disk, rasterizes it
/// and builds the volume-only plan. Any rasterizer failure stops the whole plan. Runs on the
/// review worker.
pub(crate) fn plan_volume_write(
    source: &Source,
    curves: &Curves,
    clean_redundant_greenlines: bool,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
    raster: RasterFn,
) -> Result<WritePlan, String> {
    let root = source.path.parent().ok_or("Missing mapset folder.")?;
    let disk_files = crate::pending::listing(root, &crate::pending::Pending::default())?;
    let mut diffs: Vec<(PathBuf, &VolumeEnvelope)> = Vec::new();
    let entries = std::fs::read_dir(root).map_err(|e| format!("Could not read the mapset folder: {e}"))?;
    // `file_type`, not `metadata`: NTFS directory entries can hold stale metadata.
    let paths = osu_paths(entries.map(|entry| entry.map(|e| (e.path(), e.file_type().map(|t| t.is_file())))))?;
    for path in paths {
        if let Some(curve) = curve_key(&path).and_then(|k| curves.get(&k)).filter(|c| !c.is_empty()) {
            diffs.push((path, curve));
        }
    }
    diffs.sort_by(|a, b| a.0.cmp(&b.0));
    let total = diffs.len();
    let mut files = Vec::new();
    let mut details = Vec::new();
    // The difficulties left out; the "Nothing to write" answer keeps them too.
    let mut not_written = Vec::new();
    let mut redundant = 0;
    for (done, (path, curve)) in diffs.into_iter().enumerate() {
        if cancel() {
            return Err("Write volume curves cancelled; no files written.".into());
        }
        progress(done, total);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = std::fs::read(&path).map_err(|e| format!("Could not read {name}: {e}"))?;
        let file = OsuFile::read(bytes.clone()).file;
        let out = match raster(&file, curve, &disk_files) {
            Ok(out) => out,
            Err(RasterError::UnsupportedMode { mode }) => {
                let line = format!("{name}: not written; volume curves are not supported for game mode {mode}.");
                details.push(line.clone());
                not_written.push(line);
                continue;
            }
            Err(e) => return Err(format!("{name}: {e}. Nothing was written.")),
        };
        let removable = dawsu_hitsounding::cleanup::clean_up_green_lines(&out.file).removed;
        let changed = out.file.to_bytes() != bytes;
        if !changed && !(clean_redundant_greenlines && removable > 0) {
            continue;
        }
        details.push(raster_detail(&name, &out));
        redundant += removable;
        files.push((path, out.file, bytes));
    }
    progress(total, total);
    if files.is_empty() {
        return Err(nothing_to_write(&not_written));
    }
    if !clean_redundant_greenlines && redundant > 0 {
        details.push(format!(
            "{redundant} green lines no longer change any volume; turn on Clean redundant green lines to remove them on write."
        ));
    }
    details.push(ONE_WAY.to_string());
    let mut plan = WritePlan::volume_only(source, files, details);
    if clean_redundant_greenlines {
        plan.clean_redundant_greenlines();
    }
    plan.files.retain(|f| f.expected.as_deref() != Some(f.file.to_bytes().as_slice()));
    if plan.files.is_empty() {
        return Err(nothing_to_write(&not_written));
    }
    Ok(plan)
}

/// The review line of one written difficulty: its counts, then every sound too close to the
/// sound before by raw time, split into those that play their cluster's first volume and those
/// that keep their volume (owner decision 2026-12-05, R-RV-PACK1 choice 2).
fn raster_detail(name: &str, out: &Raster) -> String {
    let mut line = format!(
        "{name}: {} green lines added, {} green lines edited, {} object lines changed; {} sounds before the first timing line keep their volume.",
        out.added,
        out.edited_lines,
        out.edited_objects,
        out.before_first_line.len(),
    );
    let sounds = out.too_close.iter().zip(&out.too_close_plays);
    let plays: Vec<String> = sounds.clone().filter_map(|(t, p)| p.map(|v| format!("{} ms ({v}%)", ms_text(*t)))).collect();
    let keeps: Vec<String> = sounds.filter(|(_, p)| p.is_none()).map(|(t, _)| format!("{} ms", ms_text(*t))).collect();
    if !plays.is_empty() {
        line.push_str(&format!(
            " Too close to the sound before for their own volume, these play the volume of the first sound in their group: {}.",
            plays.join(", ")
        ));
    }
    if !keeps.is_empty() {
        line.push_str(&format!(" Too close to the sound before for their own volume, these keep their volume: {}.", keeps.join(", ")));
    }
    line
}

/// A raw file time without float noise (`999.2000000000001` shows as `999.2`, `1000.0` as `1000`).
fn ms_text(raw: f64) -> String {
    let t = (raw * 1000.0).round() / 1000.0;
    format!("{}", if t == 0.0 { 0.0 } else { t })
}

/// "Nothing to write.", followed by the line of each difficulty that was left out.
fn nothing_to_write(not_written: &[String]) -> String {
    std::iter::once(format!("{NOTHING_TO_WRITE}.")).chain(not_written.iter().cloned()).collect::<Vec<_>>().join(" ")
}
