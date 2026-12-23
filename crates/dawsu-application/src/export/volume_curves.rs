//! Export's volume step (P3-05 S5b, `docs/plans/2026-12-04-p3-05-volume-automation.md` § 3.5
//! "Export hook", § 8.1 M3 and M6, § 8.2 m7).
//!
//! With "Apply volume envelope" on, a Copy target that has a non-empty Level curve (the volume
//! curves file of the mapset, `volume-curves-<hash>.json`) is rasterized after Copy, and both the
//! shared and the per-difficulty Scale envelopes are skipped for it. Copy keeps that target's own
//! volumes (owner answer OD11-A), so repeated Exports give the same bytes. Every other planned
//! file takes the legacy Shared Base "Scale" path unchanged. With the checkbox off, neither runs.
//!
//! The Export worker reads the curves file itself (the overview state runs no jobs while its
//! panel is hidden) and never writes or renames it: an unreadable or newer file means no Level
//! curves in this Export, and the review says so. Encoder only: nothing adds, moves or removes a
//! hit object.

use crate::mapset_overview::volume_curves::{Curves, Loaded, curve_key, load, storage_path};
use crate::output::{PlannedFile, WritePlan};
use crate::{Application, ExportOptions};
use dawsu_hitsounding::copy::own_changes::OwnChanges;
use dawsu_hitsounding::volume_envelope::{VolumeEnvelope, apply_envelope_to_osu};
use dawsu_hitsounding::volume_raster::{RasterError, rasterize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

/// Pre-write verification errors per planned file, as `WritePlan::verify_and_finalize` takes them.
pub(super) type EnvelopeErrors = HashMap<PathBuf, (Option<f64>, String)>;

/// The end of every review line about a Level target.
pub(crate) const SCALE_SKIPPED: &str = "the shared and per-difficulty Scale envelopes were skipped for it.";
/// The end of the review line when the curves file cannot be used.
pub(crate) const NO_LEVELS: &str = "this Export writes no Level curves.";
/// Added to an Export refusal when a target has a Level curve.
pub(crate) const NO_LEVEL_WRITTEN: &str = "No Level curve was written.";

/// The volume envelopes of one Export: the Scale envelopes (read on the UI thread, as before) and
/// the Level curves (read on the Export worker by [`read_levels`]).
pub(super) struct Envelopes {
    shared: VolumeEnvelope,
    by_diff: BTreeMap<String, VolumeEnvelope>,
    /// `(projects root, mapset folder)` of the curves file; `None` with the checkbox off.
    levels_from: Option<(PathBuf, PathBuf)>,
    levels: Curves,
    /// Whether a target of this Export has a Level curve.
    level_targets: bool,
    /// Why the curves file gave no Level curves, for the review.
    note: Option<String>,
}

impl Application {
    /// The shared and per-difficulty Scale envelopes, when "Apply volume envelope" is on, and
    /// where the worker finds the Level curves. Reads no curves file.
    pub(super) fn export_envelopes(&self, options: &ExportOptions) -> Envelopes {
        let shared_envelope = if options.apply_volume_envelope { self.shared_base_volume_envelope(None) } else { VolumeEnvelope::default() };
        let diff_envelopes: BTreeMap<String, VolumeEnvelope> = if options.apply_volume_envelope {
            options
                .targets
                .iter()
                .filter_map(|t| {
                    let name = t.file_name()?.to_string_lossy().to_ascii_lowercase();
                    let env = self.shared_base_volume_envelope(Some(&name));
                    (!env.is_empty()).then_some((name, env))
                })
                .collect()
        } else {
            BTreeMap::new()
        };
        let root = self.doc_session.project_root.clone().unwrap_or_else(|| self.shell.data_root.join("projects"));
        let folder = self.doc_session.document.as_ref().and_then(|d| d.path.parent()).map(PathBuf::from);
        Envelopes {
            shared: shared_envelope,
            by_diff: diff_envelopes,
            levels_from: folder.filter(|_| options.apply_volume_envelope).map(|f| (root, f)),
            levels: Curves::new(),
            level_targets: false,
            note: None,
        }
    }
}

/// Export worker: reads the curves file (never renames or writes it) and makes Copy keep the
/// volumes of every target with a Level curve (OD11-A).
pub(super) fn read_levels(mut envelopes: Envelopes, mut options: ExportOptions) -> (Envelopes, ExportOptions) {
    let Some((root, folder)) = envelopes.levels_from.take() else {
        return (envelopes, options);
    };
    match load(&storage_path(&root, &folder)) {
        Loaded::Missing => {}
        Loaded::Curves(curves) => envelopes.levels = curves,
        Loaded::Newer(_) => envelopes.note = Some(format!("Volume curves were saved by a newer dawsu!; {NO_LEVELS}")),
        Loaded::Corrupt(e) | Loaded::ReadError(e) => {
            envelopes.note = Some(format!("Volume curves file could not be read ({e}); {NO_LEVELS}"));
        }
    }
    options.copy.keep_volumes = options
        .targets
        .iter()
        .enumerate()
        .filter(|(_, t)| curve_key(t).and_then(|k| envelopes.levels.get(&k)).is_some_and(|c| !c.is_empty()))
        .map(|(i, _)| i)
        .collect();
    envelopes.level_targets = !options.copy.keep_volumes.is_empty();
    (envelopes, options)
}

impl Envelopes {
    /// Whether a Shared Base curve scales the volumes of a difficulty.
    pub(super) fn scale(&self) -> bool {
        !self.shared.is_empty() || !self.by_diff.is_empty()
    }

    /// `own` without the volumes of the targets whose volumes a curve sets.
    pub(super) fn leave_volumes(&self, options: &ExportOptions, own: Vec<OwnChanges>) -> Vec<OwnChanges> {
        let scaled = |target: &PathBuf| !self.shared.is_empty() || curve_key(target).is_some_and(|key| self.by_diff.contains_key(&key));
        let curve = |i: usize| options.copy.keep_volumes.contains(&i) || options.targets.get(i).is_some_and(scaled);
        own.into_iter().enumerate().map(|(i, own)| if curve(i) { own.without_volumes() } else { own }).collect()
    }

    /// An Export refusal, saying no Level curve was written when a target has one.
    pub(super) fn refused(&self, error: String) -> String {
        if !self.level_targets {
            return error;
        }
        let stop = if error.ends_with('.') { "" } else { "." };
        format!("{error}{stop} {NO_LEVEL_WRITTEN}")
    }
}

/// Applies the Level curves to their Copy targets and the Scale envelopes to every other planned
/// file (Export worker).
pub(super) fn apply(plan: &mut WritePlan, envelopes: &Envelopes, options: &ExportOptions, cancel: &dyn Fn() -> bool) -> Result<EnvelopeErrors, String> {
    let (shared_envelope, diff_envelopes) = (&envelopes.shared, &envelopes.by_diff);
    let mut pre_envelope_errors: EnvelopeErrors = HashMap::new();
    if options.apply_volume_envelope {
        let mut total_env_changes = 0usize;
        plan.details.extend(envelopes.note.clone());
        plan.volume_notes.extend(envelopes.note.clone());
        let folder_with_writes = plan.folder_listing_after_writes();
        let targets: BTreeSet<String> = options.targets.iter().filter_map(|t| curve_key(t)).collect();
        for planned_file in &mut plan.files {
            let level = curve_key(&planned_file.path).filter(|k| targets.contains(k)).and_then(|k| envelopes.levels.get(&k)).filter(|c| !c.is_empty());
            if let Some(curve) = level {
                let (written, line) = apply_level(planned_file, curve, &folder_with_writes, cancel, &mut pre_envelope_errors)?;
                if !written {
                    plan.volume_notes.push(line.clone());
                }
                plan.details.push(line);
                continue;
            }
            let key = planned_file.path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let env = diff_envelopes.get(&key).filter(|e| !e.is_empty()).unwrap_or(shared_envelope);
            if !env.is_empty() {
                let (patched, changed) = apply_envelope_to_osu(&planned_file.file, env);
                if changed > 0 {
                    patch_verified(planned_file, patched, &folder_with_writes, cancel, &mut pre_envelope_errors)?;
                    total_env_changes += changed;
                }
            }
        }
        if total_env_changes > 0 {
            plan.details.push(format!("Applied master volume curve ({total_env_changes} green-line update(s), 0 extra sample mixes)."));
        }
    }
    Ok(pre_envelope_errors)
}

/// Rasterizes `curve` into one Copy target. Answers whether it was written, and its review line.
fn apply_level(
    planned_file: &mut PlannedFile,
    curve: &VolumeEnvelope,
    folder_with_writes: &[String],
    cancel: &dyn Fn() -> bool,
    errors: &mut EnvelopeErrors,
) -> Result<(bool, String), String> {
    let name = planned_file.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let out = match rasterize(&planned_file.file, curve, folder_with_writes) {
        Ok(out) => out,
        Err(RasterError::UnsupportedMode { mode }) => {
            return Ok((false, format!("{name}: Level curve not written; volume curves are not supported for game mode {mode}; {SCALE_SKIPPED}")));
        }
        Err(e) => return Err(format!("{name}: {e}. Nothing was written.")),
    };
    let line = format!(
        "{name}: Level curve written after Copy, which kept this difficulty's volumes ({} green lines added, {} green lines edited, {} object lines changed); {SCALE_SKIPPED}",
        out.added, out.edited_lines, out.edited_objects,
    );
    if out.file.to_bytes() != planned_file.file.to_bytes() {
        patch_verified(planned_file, out.file, folder_with_writes, cancel, errors)?;
    }
    Ok((true, line))
}

/// Replaces a planned file's `.osu` with a volume-only patch: the pre-patch bytes are checked
/// against Copy's expected hitsounds, the patch must keep every sound but its volume, and the
/// patched sounds become what the pre-write verification expects.
fn patch_verified(
    planned_file: &mut PlannedFile,
    patched: dawsu_osu_format::OsuFile,
    folder_with_writes: &[String],
    cancel: &dyn Fn() -> bool,
    pre_envelope_errors: &mut EnvelopeErrors,
) -> Result<(), String> {
    let pre_bytes = planned_file.file.to_bytes();
    let pre_expected = planned_file.expected_hitsounds().cloned();
    if let Some(ref pre_exp) = pre_expected
        && let Err(mismatch) = dawsu_hitsounding::verify_compiled_osu(&pre_bytes, pre_exp, folder_with_writes)
    {
        let msg = mismatch.time_ms.map_or_else(|| mismatch.detail.clone(), |t| format!("Pre-curve mismatch at {t:.0} ms: {}", mismatch.detail));
        pre_envelope_errors.insert(planned_file.path.clone(), (mismatch.time_ms, msg));
    }
    planned_file.replace_file(patched);
    let post_bytes = planned_file.file.to_bytes();
    let post_read = dawsu_osu_format::OsuFile::read(post_bytes);
    match dawsu_hitsounding::decompile(&post_read.file, folder_with_writes, cancel, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(post_hits) => {
            if let Some(ref pre_exp) = pre_expected
                && let Err(mismatch) = dawsu_hitsounding::verify_envelope_preserved(pre_exp, &post_hits)
            {
                let msg = mismatch.time_ms.map_or_else(|| mismatch.detail.clone(), |t| format!("Volume curve mismatch at {t:.0} ms: {}", mismatch.detail));
                pre_envelope_errors.entry(planned_file.path.clone()).or_insert((mismatch.time_ms, msg));
            }
            planned_file.set_verify_hitsounds(post_hits);
        }
        dawsu_hitsounding::Decompiled::UnsupportedMode { mode } => {
            pre_envelope_errors
                .entry(planned_file.path.clone())
                .or_insert_with(|| (None, format!("Volume curve output parsed as unsupported game mode {mode}.")));
        }
        dawsu_hitsounding::Decompiled::Cancelled => {
            return Err("Export preview cancelled.".into());
        }
    }
    Ok(())
}
