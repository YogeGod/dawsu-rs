use super::{load, recorded_pending};
use crate::{
    Application, JobProgress, JobResult, OpenSource, ReloadPreserve, SnapshotPreview, original_snapshot, pending, recovery, refusals, safe_child, sweep,
};
use dawsu_audio::AudioEngine;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

impl Application {
    pub fn request_open(&mut self, path: PathBuf) {
        if self.is_mapset_busy() {
            return;
        }
        self.remember_vst3_instruments();
        if self.is_dirty() {
            self.pending_open = Some(path);
            self.bump_view_revision();
            return;
        }
        self.open_now(OpenSource::Map(path));
    }

    /// Opens the first difficulty/archive in `paths` and imports any additional `.osz` archives or
    /// `.osu` files into the Recent list on the same background worker.
    pub fn request_open_many(&mut self, mut paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if paths.len() == 1 {
            self.request_open(paths.remove(0));
            return;
        }
        if self.is_mapset_busy() {
            return;
        }
        if self.is_dirty() {
            self.error = Some("Save or discard your changes before importing multiple maps.".into());
            self.bump_view_revision();
            return;
        }
        self.remember_vst3_instruments();
        self.open_now(OpenSource::MapBatch(paths));
    }

    /// Opens the bundled synthetic practice mapset inside an isolated temp directory without
    /// touching `preferences.recent` or user files.
    pub fn request_open_practice_mapset(&mut self) {
        if self.is_mapset_busy() || self.is_stroke_open() {
            return;
        }
        if self.is_dirty() {
            self.error = Some("Save or discard your changes before opening the practice mapset.".into());
            self.bump_view_revision();
            return;
        }
        self.start_open(OpenSource::Practice, true);
    }
    pub fn confirm_revert(&mut self) {
        if self.is_mapset_busy() || !std::mem::take(&mut self.revert_requested) {
            return;
        }
        self.bump_view_revision();
        if let Some(path) = self.document.as_ref().map(|d| d.path.clone()) {
            self.pending_open = None;
            self.start_open(OpenSource::Map(path), false);
        }
    }

    pub fn revert_document(&mut self) {
        if self.is_mapset_busy() || self.document.is_none() {
            return;
        }
        self.revert_requested = true;
        self.confirm_revert();
    }

    pub fn has_original_snapshot(&self) -> bool {
        self.document.is_some() && self.has_original_snapshot.load(Ordering::Relaxed)
    }

    pub fn can_undo_revert(&self) -> bool {
        self.document.is_some() && self.can_undo_revert.load(Ordering::Relaxed)
    }

    pub fn preview_revert_mapset_to_original(&self) -> Result<SnapshotPreview, String> {
        let path = self.document.as_ref().map(|d| &d.path).ok_or("Open a difficulty first.")?;
        let folder = path.parent().ok_or("Missing mapset folder.")?;
        original_snapshot::preview(&self.data_root, folder)
    }

    pub fn revert_mapset_to_original(&mut self, include_deleted: &[String]) -> Result<usize, String> {
        if self.is_mapset_busy() || self.is_stroke_open() {
            return Err("Finish the current operation before reverting the mapset.".into());
        }
        let path = self.document.as_ref().map(|d| d.path.clone()).ok_or("Open a difficulty first.")?;
        let folder = path.parent().ok_or("Missing mapset folder.")?.to_path_buf();
        let restored = original_snapshot::restore_with_options(&self.data_root, &folder, include_deleted)?;
        self.pending_open = None;
        self.revert_requested = false;
        self.start_open(OpenSource::Map(path), false);
        self.sweep_after_open = true;
        self.can_undo_revert.store(original_snapshot::has_pre_revert_backup(&self.data_root, &folder), Ordering::Relaxed);
        self.status = format!("Reverted {restored} mapset file(s) to original snapshot (pre-revert backup saved).");
        self.bump_view_revision();
        Ok(restored)
    }

    pub fn undo_mapset_revert(&mut self) -> Result<usize, String> {
        if self.is_mapset_busy() || self.is_stroke_open() {
            return Err("Finish the current operation before undoing the revert.".into());
        }
        let path = self.document.as_ref().map(|d| d.path.clone()).ok_or("Open a difficulty first.")?;
        let folder = path.parent().ok_or("Missing mapset folder.")?.to_path_buf();
        let restored = original_snapshot::undo_revert(&self.data_root, &folder)?;
        self.pending_open = None;
        self.revert_requested = false;
        self.start_open(OpenSource::Map(path), false);
        self.sweep_after_open = true;
        self.status = format!("Restored {restored} mapset file(s) from pre-revert backup.");
        self.bump_view_revision();
        Ok(restored)
    }

    pub fn discard_and_open(&mut self) {
        if self.is_mapset_busy() {
            return;
        }
        if let Some(path) = self.pending_open.take() {
            self.bump_view_revision();
            self.open_now(OpenSource::Map(path));
        }
    }
    pub(crate) fn open_now(&mut self, source: OpenSource) {
        self.cancel_media_preview();
        self.start_open(source, true);
    }

    pub fn reload_from_disk(&mut self) {
        self.start_reload_from_disk("Reloaded changes from disk", true);
    }

    pub fn dismiss_external_osu_change(&mut self) {
        self.external_osu_changed = false;
        if let Some(d) = &self.document {
            self.osu_watch.dismiss(&d.path);
        }
        self.status = "Kept your edits. Save will still check for conflicts.".into();
        self.bump_view_revision();
    }

    pub(crate) fn start_reload_from_disk(&mut self, status_note: &'static str, forced: bool) {
        if self.is_mapset_busy() || self.is_stroke_open() {
            return;
        }
        let Some(d) = &self.document else {
            return;
        };
        let path = d.path.clone();
        let song_path = d.file.general("AudioFilename").and_then(|name| d.path.parent().and_then(|folder| safe_child(folder, &name).ok()));
        let preserve = ReloadPreserve {
            position_ms: self.position_ms(),
            view_start: d.composer.view_start,
            zoom: self.zoom,
            row_height: self.row_height,
            was_playing: self.is_playing(),
            playback_speed: self.playback_speed,
            song_path,
            forced,
            status_note,
            snap_mode: d.composer.snap_mode,
            snap_enabled: d.composer.snap_enabled,
            spacing: d.composer.spacing,
            hidden_lanes: d.composer.hitsounds().hidden_lanes().cloned().collect(),
        };
        self.external_osu_changed = false;
        self.start_open_inner(OpenSource::Map(path), false, Some(preserve));
    }

    pub(crate) fn start_open(&mut self, source: OpenSource, keep_settings: bool) {
        self.start_open_inner(source, keep_settings, None);
    }

    pub(crate) fn start_open_inner(&mut self, source: OpenSource, keep_settings: bool, preserve: Option<ReloadPreserve>) {
        // A cleanup the last Save started finishes before the difficulty changes.
        self.poll_sweep(true);
        self.sweep_after_open = false;
        self.cancel_timeline_edit();
        if keep_settings && let Err(error) = self.save_session() {
            self.error = Some(error);
            self.bump_view_revision();
            return;
        }
        let is_live_reload = preserve.is_some();
        if !is_live_reload {
            self.stop();
        }
        self.cancel_controller_stroke();
        if let Some(d) = self.document.as_mut() {
            self.tools.cancel(&mut d.composer);
        }
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        if !is_live_reload {
            self.song_cancel.store(true, Ordering::Relaxed);
            self.song_cancel = Arc::new(AtomicBool::new(false));
            self.song_job = None;
            self.song_loading = false;
            self.pending_play_on_song = false;
            self.pending_locators = None;
            self.drum_stem_cancel.store(true, Ordering::Relaxed);
            self.drum_stem_cancel = Arc::new(AtomicBool::new(false));
            self.drum_stem_job = None;
            self.drum_stem_loading = false;
            self.drum_stem_auto_monitor = false;
            self.drum_vst_cancel.store(true, Ordering::Relaxed);
            self.drum_vst_cancel = Arc::new(AtomicBool::new(false));
            self.drum_vst_job = None;
            self.drum_vst_loading = false;
            self.drum_vst_generation = self.drum_vst_generation.wrapping_add(1);
            self.async_jobs.drum_vst_load_result = None;
        }
        let cancel = self.cancel.clone();
        let defaults = self.preferences.default_samples.clone();
        let project_root = self.project_root.clone();
        let data_root = self.data_root.clone();
        let imports = self.data_root.join("imports");
        let legacy_root = self
            .persist_preferences
            .then(|| std::env::var_os("LOCALAPPDATA"))
            .flatten()
            .map(|base| PathBuf::from(base).join("OsuHitsoundEditor").join("projects"));
        let (send, receive) = mpsc::channel();
        self.jobs = Some(receive);
        self.busy = true;
        let outgoing = self.document.as_ref().map(|d| d.composer.history.version());
        let outgoing_mapset = self.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf));
        let outgoing_had_autosave = self.autosave_id.is_some() || self.autosave_job.is_some();
        self.status = "Opening map and decoding audio…".into();
        if self.sweep_detached {
            self.status = sweep::with_note(&self.status, sweep::STILL_RUNNING);
        }
        self.bump_view_revision();
        std::thread::spawn(move || {
            let result = (|| {
                let resolve_osz = |path: PathBuf| -> Result<PathBuf, String> {
                    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osz")) {
                        std::fs::create_dir_all(&imports).map_err(|e| e.to_string())?;
                        match dawsu_osu_format::import_osz(&path, &imports, Default::default(), &|| cancel.load(Ordering::Relaxed), &mut |_, _| {})
                            .map_err(|e| e.to_string())?
                        {
                            dawsu_osu_format::OszImport::Imported { folder } => std::fs::read_dir(folder)
                                .map_err(|e| e.to_string())?
                                .filter_map(Result::ok)
                                .map(|e| e.path())
                                .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")))
                                .ok_or_else(|| "Archive contains no difficulty".to_string()),
                            other => Err(refusals::import(&other)),
                        }
                    } else {
                        Ok(path)
                    }
                };
                let (path, recovery, extra_imported, batch_warnings) = match source {
                    OpenSource::Map(path) => (resolve_osz(path)?, None, Vec::new(), Vec::new()),
                    OpenSource::MapBatch(paths) => {
                        let mut ok_paths = Vec::new();
                        let mut batch_warnings = Vec::new();
                        let mut first_err: Option<String> = None;
                        for p in paths {
                            if cancel.load(Ordering::Relaxed) {
                                return Err("Open cancelled".into());
                            }
                            let label = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
                            match resolve_osz(p) {
                                Ok(resolved) => ok_paths.push(std::fs::canonicalize(&resolved).unwrap_or(resolved)),
                                Err(err) => {
                                    if first_err.is_none() {
                                        first_err = Some(err.clone());
                                    }
                                    batch_warnings.push(format!("Could not import {label}: {err}"));
                                }
                            }
                        }
                        if ok_paths.is_empty() {
                            return Err(first_err.unwrap_or_else(|| "No valid maps selected.".into()));
                        }
                        let first = ok_paths.remove(0);
                        (first, None, ok_paths, batch_warnings)
                    }
                    OpenSource::Recovery(path) => {
                        let copy = recovery::read_copy(&path)?;
                        (resolve_osz(copy.source().to_owned())?, Some(copy), Vec::new(), Vec::new())
                    }
                    OpenSource::Practice => (crate::practice::materialize_practice_mapset(outgoing_mapset.as_deref())?, None, Vec::new(), Vec::new()),
                };
                let is_practice = crate::practice::is_practice_mapset_path(&path);
                let practice_project_root = is_practice.then(|| crate::practice::practice_project_root_for(&path)).flatten();
                let effective_project_root = if is_practice { practice_project_root.as_deref() } else { project_root.as_deref() };
                let effective_legacy_root = if is_practice { None } else { legacy_root.as_deref() };
                let mut loaded = load(&path, &defaults, &data_root, &cancel, effective_project_root, effective_legacy_root, recovery)?;
                loaded.extra_imported = extra_imported;
                loaded.warnings.extend(batch_warnings);
                loaded.outgoing_keep = outgoing_mapset.filter(|_| !outgoing_had_autosave).and_then(|mapset| {
                    let outgoing_practice_root =
                        crate::practice::is_practice_mapset_path(&mapset).then(|| crate::practice::practice_project_root_for(&mapset)).flatten();
                    let outgoing_project_root = if outgoing_practice_root.is_some() { outgoing_practice_root.as_deref() } else { project_root.as_deref() };
                    recorded_pending(outgoing_project_root, &data_root, &mapset)
                });
                Ok(loaded)
            })();
            let _ = send.send(JobResult::Open(outgoing, keep_settings, preserve, result.map(Box::new)));
            // Housekeeping of dawsu!'s data folder, after the open so it never delays it.
            pending::prune_kept_copies(&data_root, project_root.as_deref(), pending::PRUNE_MIN_AGE);
            pending::cap_removed_samples(&data_root, std::time::Duration::from_secs(pending::REMOVED_SAMPLES_DAYS * 24 * 3600), pending::REMOVED_SAMPLES_BYTES);
        });
    }
    pub fn cancel_job(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.song_cancel.store(true, Ordering::Relaxed);
        self.pending_play_on_song = false;
        if !self.busy {
            self.song_loading = false;
            self.song_job = None;
            self.pending_locators = None;
        }
        self.status = "Cancelling…".into();
        self.bump_view_revision();
    }
    pub fn collect_retired_audio(&self) -> bool {
        self.keysound_vst.drain_retired();
        self.audio.as_ref().is_some_and(AudioEngine::collect_retired)
    }

    pub(crate) fn track_progress(&mut self, label: &'static str) -> JobProgress {
        self.track_progress_with_unit(label, "objects")
    }

    pub(crate) fn track_progress_with_unit(&mut self, label: &'static str, unit: &'static str) -> JobProgress {
        let progress = JobProgress { label, unit, current: Arc::new(Mutex::new(None)) };
        self.status = label.into();
        self.job_progress = Some(progress.clone());
        self.bump_view_revision();
        progress
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn request_open_many_opens_first_and_records_rest_in_recent() {
        let scratch = Scratch::new("open-many-batch");
        let make_map = |name: &str| {
            let path = scratch.path(name);
            std::fs::write(
                &path,
                "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n\
                 [TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
            )
            .unwrap();
            path
        };
        let first = make_map("Artist - First (Me) [Hard].osu");
        let second = make_map("Artist - Second (Me) [Hard].osu");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open_many(vec![first.clone(), second.clone()]);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let first_canon = std::fs::canonicalize(&first).unwrap();
        let second_canon = std::fs::canonicalize(&second).unwrap();
        assert_eq!(app.document().map(|d| d.path.as_path()), Some(first_canon.as_path()));
        let recent = &app.preferences().recent;
        assert!(recent.iter().any(|p| p == &first_canon || p == &first), "opened map must be in Recent");
        assert!(recent.iter().any(|p| p == &second_canon || p == &second), "extra imported map must be in Recent");
        assert!(app.status().contains("Imported 2 maps"), "status should mention batch import, got: {}", app.status());
    }
}
