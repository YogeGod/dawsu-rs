use super::{export_lanes, load, recorded_pending, switch::Switch};
use crate::app_state::Loaded;
use crate::export::transaction::settle::Look;
use crate::open_project::{Belongs, Choice, Found, OpenFailed};
use crate::project_file::is_project_file;
use crate::{Application, JobProgress, JobResult, OpenSource, ReloadPreserve, pending, recovery, refusals, safe_child, sweep};
use dawsu_audio::AudioEngine;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

impl Application {
    pub fn request_open(&mut self, path: PathBuf) {
        self.begin_open(path, None);
    }

    pub(super) fn begin_open(&mut self, path: PathBuf, switch: Option<Switch>) {
        if self.open_after_export(path.clone()) {
            self.doc_session.switch = switch;
            return;
        }
        if self.is_mapset_busy() {
            return;
        }
        self.doc_session.switch = switch;
        self.remember_vst3_instruments();
        if self.asks_before_opening(&path) {
            self.shell.pending_open = Some(path);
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
        if self.would_lose_work() {
            self.save_first("Save or discard your changes before importing multiple maps.");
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
        if self.would_lose_work() {
            self.save_first("Save or discard your changes before opening the practice mapset.");
            return;
        }
        self.remember_vst3_instruments();
        self.start_open(OpenSource::Practice, true);
    }

    /// A recorded note that needs a drum row has its own error, which says what to do.
    fn save_first(&mut self, error: &str) {
        if !self.take_waits() {
            self.shell.error = Some(error.into());
        }
        self.bump_view_revision();
    }

    pub fn confirm_revert(&mut self) {
        if self.is_mapset_busy() || !std::mem::take(&mut self.doc_session.revert_requested) {
            return;
        }
        self.bump_view_revision();
        if let Some(path) = self.doc_session.document.as_ref().map(|d| d.path.clone()) {
            self.shell.pending_open = None;
            self.start_open(OpenSource::Map(path), false);
        }
    }

    pub fn revert_document(&mut self) {
        if self.is_mapset_busy() || self.doc_session.document.is_none() {
            return;
        }
        self.doc_session.revert_requested = true;
        self.confirm_revert();
    }

    pub fn has_original_snapshot(&self) -> bool {
        self.doc_session.document.is_some() && self.doc_session.has_original_snapshot
    }

    pub fn can_undo_revert(&self) -> bool {
        if self.doc_session.document.is_none() { self.doc_session.restore.fallback.is_some() } else { self.doc_session.can_undo_revert.load(Ordering::Relaxed) }
    }

    pub fn discard_and_open(&mut self) {
        if self.is_mapset_busy() {
            return;
        }
        if let Some(path) = self.shell.pending_open.take() {
            self.bump_view_revision();
            self.drop_project_work();
            self.drop_take();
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

    pub(crate) fn start_reload_from_disk(&mut self, status_note: &'static str, forced: bool) {
        if self.is_mapset_busy() || self.is_stroke_open() {
            return;
        }
        // Reload from disk throws the edits away, so only the automatic reload stores the session.
        let unsaved_session = if forced { None } else { self.save_session().err() };
        let Some(d) = &self.doc_session.document else {
            return;
        };
        let path = d.path.clone();
        let rows = export_lanes::kept_on_reload(d);
        let song_path = d.file.general("AudioFilename").and_then(|name| d.path.parent().and_then(|folder| safe_child(folder, &name).ok()));
        let preserve = ReloadPreserve {
            position_ms: self.position_ms(),
            view_start: d.composer.view_start,
            zoom: self.editor_view.zoom,
            row_height: self.editor_view.row_height,
            was_playing: self.is_playing(),
            playback_speed: self.playback.playback_speed,
            song_path,
            forced,
            unsaved_session,
            status_note,
            snap_mode: d.composer.snap_mode,
            snap_enabled: d.composer.snap_enabled,
            spacing: d.composer.spacing,
            hidden_lanes: rows.hidden,
            hidden_by_hand: rows.hidden_by_hand,
            lanes: rows.lanes,
        };
        self.doc_session.external_osu_changed = false;
        self.doc_session.keep_edits = None;
        self.doc_session.lost_sliders = None;
        self.start_open_inner(OpenSource::Map(path), false, Some(preserve));
    }

    pub(crate) fn start_open(&mut self, source: OpenSource, keep_settings: bool) {
        self.start_open_inner(source, keep_settings, None);
    }

    pub(crate) fn start_open_inner(&mut self, source: OpenSource, keep_settings: bool, preserve: Option<ReloadPreserve>) {
        // A cleanup the last Save started finishes before the difficulty changes.
        self.poll_sweep(!self.doc_session.restore.reopening);
        self.jobs.sweep_after_open = false;
        self.cancel_timeline_edit();
        if keep_settings && let Err(error) = self.save_session() {
            self.keep_project_work();
            self.shell.error = Some(error);
            self.bump_view_revision();
            return;
        }
        // Both can leave the open difficulty where it is, so what it still loads goes on.
        let keeps_loading = preserve.is_some() || self.start_switch(&source);
        if !keeps_loading {
            self.stop();
        }
        self.cancel_controller_stroke();
        if let Some(d) = self.doc_session.document.as_mut() {
            self.editor_view.tools.cancel(&mut d.composer);
        }
        self.jobs.cancel.store(true, Ordering::Relaxed);
        self.jobs.cancel = Arc::new(AtomicBool::new(false));
        if !keeps_loading {
            self.jobs.song_cancel.store(true, Ordering::Relaxed);
            self.jobs.song_cancel = Arc::new(AtomicBool::new(false));
            self.jobs.song_job = None;
            self.jobs.song_loading = false;
            self.jobs.pending_play_on_song = false;
            self.editor_view.pending_locators = None;
            self.playback.drum_stem_cancel.store(true, Ordering::Relaxed);
            self.playback.drum_stem_cancel = Arc::new(AtomicBool::new(false));
            self.playback.drum_stem_job = None;
            self.playback.drum_stem_loading = false;
            self.playback.drum_stem_auto_monitor = false;
            self.plugins.drum_vst_cancel.store(true, Ordering::Relaxed);
            self.plugins.drum_vst_cancel = Arc::new(AtomicBool::new(false));
            self.plugins.drum_vst_job = None;
            self.plugins.drum_vst_loading = false;
            self.plugins.drum_vst_generation = self.plugins.drum_vst_generation.wrapping_add(1);
            self.jobs.async_jobs.drum_vst_load_result = None;
        }
        let cancel = self.jobs.cancel.clone();
        let defaults = self.shell.preferences.default_samples.clone();
        let project_root = self.doc_session.project_root.clone();
        let data_root = self.shell.data_root.clone();
        let imports = self.shell.data_root.join("imports");
        let here = self.project_place();
        let last_saves = self.save_export.last_saves.clone();
        let search = self.search_for_earlier_work(&source, preserve.as_ref());
        let legacy_root = here.roots.as_ref().and_then(|roots| roots.legacy.clone());
        let progress = JobProgress { label: "Opening the project…", unit: "files", current: Arc::new(Mutex::new(None)) };
        self.jobs.job_progress = Some(progress.clone());
        let (send, receive) = mpsc::channel();
        self.jobs.jobs = Some(receive);
        self.jobs.busy = true;
        let outgoing = self.outgoing_edits();
        let outgoing_mapset = self.doc_session.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf));
        let outgoing_had_autosave = self.recovery.autosave_id.is_some() || self.recovery.autosave_job.is_some();
        self.shell.status = "Opening map and decoding audio…".into();
        if self.jobs.sweep_detached {
            self.shell.status = sweep::with_note(&self.shell.status, sweep::STILL_RUNNING);
        }
        self.bump_view_revision();
        std::thread::spawn(move || {
            let cancelled = || cancel.load(Ordering::Relaxed);
            let result = (|| -> Result<Loaded, OpenFailed> {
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
                let (mut extra_imported, mut batch_warnings) = (Vec::new(), Vec::new());
                let direct = |map: PathBuf, recovery: Option<PathBuf>| -> Result<Found, String> {
                    let belongs = here.belongs(&map, recovery.is_some())?;
                    Ok(Found::new(map, recovery, belongs))
                };
                let mut report = |done, total| progress.report(done, total);
                let mut answer = None;
                let mut found = match source {
                    OpenSource::Map(path) if is_project_file(&path) => here.open_file(&path, Choice::Ask, &cancelled, &mut report)?,
                    OpenSource::Map(path) => direct(resolve_osz(path)?, None)?,
                    OpenSource::Moved(path, said) => {
                        answer = Some(said);
                        direct(path, None)?
                    }
                    OpenSource::Renamed(old) => direct(search.new_name(&old)?, None)?,
                    OpenSource::Project(path, choice) => here.open_file(&path, choice, &cancelled, &mut report)?,
                    OpenSource::SaveAs(request) => here.save_as(*request, &cancelled, &mut report)?,
                    OpenSource::MapBatch(paths) => {
                        let mut ok_paths = Vec::new();
                        let mut first_err: Option<String> = None;
                        for p in paths {
                            if cancel.load(Ordering::Relaxed) {
                                return Err("Open cancelled".into());
                            }
                            let label = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
                            match resolve_osz(p) {
                                Ok(resolved) => {
                                    let resolved = std::fs::canonicalize(&resolved).unwrap_or(resolved);
                                    if !ok_paths.contains(&resolved) {
                                        ok_paths.push(resolved);
                                    }
                                }
                                Err(err) => {
                                    if first_err.is_none() {
                                        first_err = Some(err.clone());
                                    }
                                    batch_warnings.push(format!("Could not import {label}: {err}"));
                                }
                            }
                        }
                        if ok_paths.is_empty() {
                            return Err(first_err.unwrap_or_else(|| "No valid maps selected.".into()).into());
                        }
                        let first = ok_paths.remove(0);
                        extra_imported = ok_paths;
                        if is_project_file(&first) { here.open_file(&first, Choice::Ask, &cancelled, &mut report)? } else { direct(first, None)? }
                    }
                    OpenSource::Recovery(copy) => direct(recovery::read_copy(&copy)?.source().to_owned(), Some(copy))?,
                    OpenSource::Practice => direct(crate::practice::materialize_practice_mapset(outgoing_mapset.as_deref())?, None)?,
                };
                let is_practice = crate::practice::is_practice_mapset_path(&found.map);
                // Before anything reads or claims what dawsu! keeps for the map.
                let moved = if !is_practice && found.recovery.is_none() && matches!(found.belongs, Belongs::Map) {
                    search.run(&found.map, answer.as_ref())?
                } else {
                    Default::default()
                };
                let practice_project_root = is_practice.then(|| crate::practice::practice_project_root_for(&found.map)).flatten();
                let effective_project_root = if is_practice { practice_project_root.as_deref() } else { project_root.as_deref() };
                let effective_legacy_root = if is_practice { None } else { legacy_root.as_deref() };
                let loaded = found
                    .recovery
                    .as_deref()
                    .map(recovery::read_copy)
                    .transpose()
                    .and_then(|copy| load(&found.map, &defaults, &data_root, &cancel, effective_project_root, effective_legacy_root, copy))
                    .and_then(|loaded| found.loaded().map(|()| loaded));
                let mut loaded = match loaded {
                    Ok(loaded) => loaded,
                    Err(error) => {
                        found.abandon(here.roots.as_ref());
                        return Err(error.into());
                    }
                };
                let doc = &loaded.document;
                loaded.checked_save = last_saves.check(&doc.path, &doc.last_synced_sha256, doc.hs_mode, doc.composer.hitsounds(), &cancelled);
                loaded.warnings.extend(found.warning);
                loaded.belongs = found.belongs;
                if let (Some(text), Ok(Look::Nothing)) = (&moved.marker, &loaded.cut_off) {
                    loaded.cut_off = Ok(Look::Cleared(Some(text.clone())));
                }
                loaded.moved = moved;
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
            let opened = result.is_ok();
            if send.send(JobResult::Open(outgoing, keep_settings, preserve, result.map(Box::new))).is_err() || !opened || cancelled() {
                return;
            }
            // Housekeeping of dawsu!'s data folder, after the open so it never delays it.
            pending::prune_kept_copies(&data_root, project_root.as_deref(), pending::PRUNE_MIN_AGE);
            pending::cap_removed_samples(&data_root, std::time::Duration::from_secs(pending::REMOVED_SAMPLES_DAYS * 24 * 3600), pending::REMOVED_SAMPLES_BYTES);
            if let Some(roots) = &here.roots {
                crate::project_file::working::clean_up(&roots.as_ref());
            }
        });
    }
    pub fn cancel_job(&mut self) {
        let jobs = &self.jobs.async_jobs;
        if jobs.kit_redo.is_some() || jobs.drum_kits.finishing() {
            return;
        }
        if jobs.drum_kits.writing() {
            self.cancel_drum_kit();
            return;
        }
        self.jobs.cancel.store(true, Ordering::Relaxed);
        // The song is not part of the job that runs.
        if !self.jobs.busy {
            self.jobs.song_cancel.store(true, Ordering::Relaxed);
            self.jobs.pending_play_on_song = false;
            self.jobs.song_loading = false;
            self.jobs.song_job = None;
            self.editor_view.pending_locators = None;
            self.switched_song_settled();
        }
        self.shell.status = "Cancelling…".into();
        self.bump_view_revision();
    }
    pub fn collect_retired_audio(&self) -> bool {
        self.keysound.keysound_vst.drain_retired();
        self.playback.audio.as_ref().is_some_and(AudioEngine::collect_retired)
    }

    pub(crate) fn track_progress(&mut self, label: &'static str) -> JobProgress {
        self.track_progress_with_unit(label, "objects")
    }

    pub(crate) fn track_progress_with_unit(&mut self, label: &'static str, unit: &'static str) -> JobProgress {
        let progress = JobProgress { label, unit, current: Arc::new(Mutex::new(None)) };
        self.shell.status = label.into();
        self.jobs.job_progress = Some(progress.clone());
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
        assert!(app.has_original_snapshot(), "the initial capture must finish before the editor accepts changes");
        let recent = &app.preferences().recent;
        assert!(recent.iter().any(|p| p == &first_canon || p == &first), "opened map must be in Recent");
        assert!(recent.iter().any(|p| p == &second_canon || p == &second), "extra imported map must be in Recent");
        assert!(app.status().contains("Imported 2 maps"), "status should mention batch import, got: {}", app.status());
    }
}
