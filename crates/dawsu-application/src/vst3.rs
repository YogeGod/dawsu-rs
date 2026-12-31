//! Thin `Application` VST3 wiring and re-exports backed by Layer 4 `dawsu-vst3`.

use crate::Application;
use std::collections::BTreeSet;
use std::path::Path;

pub use dawsu_vst3::{
    AUTO_TRIM_MINUS_60_DBFS, BlacklistEntry, BounceCancelToken, BounceOptions, BounceOutput, InstalledVst3, LoadedPluginSummary, MidiPreviewNote,
    OfflineRenderer, PluginRole, PluginWarningQueue, SCAN_CACHE_FILE, ScanError, ScanSkip, SilenceCheck, VelocityExportMode, Vst3Blacklist, Vst3BounceJob,
    Vst3DrumExportPlan, Vst3DrumHit, Vst3Error, Vst3HitAssignment, Vst3Manager, Vst3PickDone, Vst3PickFor, Vst3PluginInfo, Vst3ScanReport, default_vst3_dirs,
    discover_vst3_paths_in, execute_vst3_drum_export_with_options, list_installed_vst3, list_installed_vst3_in, plan_vst3_drum_export,
    render_midi_batches_standalone, resolve_vst3_binary, run_offline_drum_export, scan_dirs_with_blacklist, scan_plugin, try_scan_moduleinfo, uids_equivalent,
};

/// Ensures every job (and its hit assignments) in `plan` takes a filename that is free in
/// `taken_names` (case-insensitively, including `.wav`/`.ogg`/`.mp3` stem collisions).
pub(crate) fn assign_free_vst3_filenames(plan: &mut Vst3DrumExportPlan, taken_names: &mut BTreeSet<String>) -> Result<(), String> {
    for (job_index, job) in plan.jobs.iter_mut().enumerate() {
        let chosen = if !crate::mixes::name_is_reserved(&job.filename, taken_names) {
            job.filename.clone()
        } else {
            let (stem, ext) = match job.filename.rsplit_once('.') {
                Some((s, e)) if !s.is_empty() && !e.is_empty() => (s, e),
                _ => (job.filename.as_str(), "wav"),
            };
            (2..=u32::MAX)
                .map(|n| format!("{stem}-{n}.{ext}"))
                .find(|candidate| !crate::mixes::name_is_reserved(candidate, taken_names))
                .ok_or_else(|| "No safe sample filename is available for rendered drums.".to_string())?
        };
        taken_names.insert(chosen.to_ascii_lowercase());
        if chosen != job.filename {
            job.filename = chosen.clone();
            for assignment in plan.assignments.iter_mut().filter(|a| a.job_index == job_index) {
                assignment.filename = chosen.clone();
            }
        }
    }
    Ok(())
}

impl Application {
    /// Reads one picked VST3 (a `.vst3` file, or a file inside a `.vst3` bundle) on a worker:
    /// only that plug-in is scanned, and an unchanged one comes from the cache. The library
    /// scan is not needed. A plug-in the folder scan blocked is tried again, since the user chose it.
    pub fn spawn_vst3_pick(&mut self, picked: &Path, for_: Vst3PickFor) -> Result<(), String> {
        if self.plugins.vst3.drain_pick() {
            self.bump_view_revision();
        }
        self.plugins.vst3.spawn_pick(picked, for_)?;
        if for_ == Vst3PickFor::DrumKit {
            self.plugins.drum_pick_generation = self.plugins.drum_vst_generation;
        }
        self.bump_view_revision();
        Ok(())
    }

    /// The plug-in being read for `for_`, while its scan runs.
    pub fn vst3_pick_running(&self, for_: Vst3PickFor) -> Option<&Path> {
        self.plugins.vst3.pick_running(for_)
    }

    /// Takes `for_`'s finished pick. Whoever polls first adds the plug-in to the list. One for the drums
    /// does no more than that when another map or another instrument came since.
    pub fn poll_vst3_pick(&mut self, for_: Vst3PickFor) -> Option<Vst3PickDone> {
        if self.plugins.vst3.drain_pick() {
            self.bump_view_revision();
        }
        let done = self.plugins.vst3.poll_pick(for_);
        done.filter(|_| for_ != Vst3PickFor::DrumKit || self.plugins.drum_pick_generation == self.plugins.drum_vst_generation)
    }

    /// Shows every queued plug-in warning on the status line (main thread). Called on every
    /// poll: with nothing queued it changes nothing and does not bump the view revision.
    pub(crate) fn apply_plugin_warnings(&mut self) {
        let warnings = self.plugins.vst3.warnings().take_all();
        self.show_plugin_warnings(&warnings);
    }

    pub(crate) fn show_plugin_warnings(&mut self, warnings: &[String]) {
        if warnings.is_empty() {
            return;
        }
        self.shell.status = warnings.join(" ");
        self.plugins.vst3.warnings().set_shown(&self.shell.status);
        self.bump_view_revision();
    }

    /// Sets the status line after a plug-in render finished. Plug-in warnings from that render
    /// (still on the status line, or still queued) come first, so `done` never hides them.
    pub fn set_status_after_plugin_render(&mut self, done: impl Into<String>) {
        let shown = self.plugins.vst3.warnings().take_shown();
        let mut parts = Vec::new();
        if !shown.is_empty() && self.shell.status == shown {
            parts.push(shown);
        }
        parts.extend(self.plugins.vst3.warnings().take_all());
        parts.push(done.into());
        self.shell.status = parts.join(" ");
        self.bump_view_revision();
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/vst3.rs"]
mod tests;
