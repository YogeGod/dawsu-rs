//! Non-blocking background job spawners and `Application::poll()` completion handlers
//! for long-running sidecar, bounce, and mixer FX operations.

mod activity;
mod drum_review;
mod drum_revision;
mod drum_take;
pub use drum_review::DrumConversionReview;
use drum_revision::DrumRevision;
use drum_take::DrumTake;
mod keysounds;
use crate::app_drum_vst::{DrumVstBounceOutcome, DrumVstProcessedSample, build_drum_vst_preview_json, decode_and_process_drum_outputs};
use crate::bounce_plan::BounceAudioFormat;
use crate::keysound_export::build_keysounds_preview_value;
use crate::keysound_session::{
    StagedKeysoundGenerate, commit_staged_keysounds, export_settings_from_payload, prepare_and_write_wavs, prepare_keysound_render_job,
    render_manifest_clips_standalone, resolve_apply_batch_norm, summary as keysounds_summary_json,
};
use crate::mixer_fx::{FxSlotConfig, MixerFxSession, MixerFxSnapshot};
use crate::vst3::{
    BounceOutput, PluginRole, VelocityExportMode, Vst3Blacklist, Vst3DrumExportPlan, Vst3Error, Vst3ScanReport, run_offline_drum_export,
    scan_dirs_with_blacklist,
};
use crate::{Application, DrumVstSource};
use dawsu_audio_instruments::SampleInstrument;
use dawsu_audio_instruments::host::{HostSession, ProcessTransport};
use dawsu_keysounding::generate::{GeneratePlan, plan_generate_keysounds};
use serde_json::{Value, json};
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

pub(crate) mod vst3_remember;

type DrumVstBounceWorkerOutput = Result<DrumVstBounceWorkerDone, String>;

enum DrumVstBounceWorkerDone {
    Preview {
        revision: Box<DrumRevision>,
        payload: Value,
        take: Option<Box<DrumTake>>,
    },
    Rendered {
        revision: Box<DrumRevision>,
        plan: Box<Vst3DrumExportPlan>,
        outputs: Vec<BounceOutput>,
        hit_sources: Vec<DrumVstSource>,
        staged_samples: Vec<DrumVstProcessedSample>,
    },
}

struct KeysoundsVst3WorkerOutput {
    track_id: u64,
    plugin_path: PathBuf,
    plugin_uid: Option<String>,
    plugin_name: String,
    result: Result<(HostSession<ProcessTransport>, Option<String>), String>,
}

type KeysoundsBounceWorkerOutput = Result<KeysoundsBounceWorkerDone, String>;

pub(crate) enum KeysoundsBounceWorkerDone {
    Preview { generation: u64, preview: Value, newly_loaded_sf: Vec<(PathBuf, Arc<SampleInstrument>)> },
    Generated(Box<StagedKeysoundGenerate>),
    ExportedHitsounds(Box<crate::keysound_export::StagedHitsoundExport>),
}

struct MixerFxAddWorkerOutput {
    seq: u64,
    strip_key: String,
    config: FxSlotConfig,
    result: Result<(HostSession<ProcessTransport>, Option<String>), String>,
}

type RestoreSlotOutcome = (FxSlotConfig, Result<(HostSession<ProcessTransport>, Option<String>), String>);

type Vst3ScanResult = Result<(Vst3ScanReport, Vst3Blacklist, bool), Vst3Error>;

struct MixerFxRestoreWorkerOutput {
    seq: u64,
    outcomes: Vec<RestoreSlotOutcome>,
}

pub(crate) type KeysoundPreviewMsg = (Option<u64>, Arc<dawsu_audio::AudioClip>, f32);

#[derive(Default)]
pub(crate) struct AsyncJobsState {
    pub(crate) audio_disconnected: bool,
    pub(crate) drum_vst_write_session_on_attach: bool,
    pub(crate) drum_vst_load_result: Option<Result<(), String>>,
    vst3_scan: Option<mpsc::Receiver<Vst3ScanResult>>,
    vst3_scan_result: Option<Result<Vst3ScanReport, Vst3Error>>,
    drum_vst_bounce: Option<mpsc::Receiver<DrumVstBounceWorkerOutput>>,
    drum_take: Option<Box<DrumTake>>,
    drum_vst_bounce_result: Option<Result<DrumVstBounceOutcome, String>>,
    keysounds_vst3_load: Option<mpsc::Receiver<KeysoundsVst3WorkerOutput>>,
    keysounds_vst3_load_result: Option<Result<Value, String>>,
    /// The name of the plug-in that loads there, and the Undo step at which it was picked.
    keysounds_vst3_pick: (String, i64),
    pub(crate) keysound_write: Option<Arc<(u64, PathBuf)>>,
    pub(crate) bounce_revision: u64,
    pub(crate) keysounds_bounce: Option<mpsc::Receiver<KeysoundsBounceWorkerOutput>>,
    pub(crate) keysounds_bounce_result: Option<Result<Value, String>>,
    mixer_fx_add: Option<mpsc::Receiver<MixerFxAddWorkerOutput>>,
    /// Effects of an opened map, or copied ones, whose plug-ins are loading.
    mixer_fx_restore: Vec<mpsc::Receiver<MixerFxRestoreWorkerOutput>>,
    /// Goes up when the effects of the open difficulty go away: a load from before is not wanted.
    mixer_fx_load_seq: u64,
    mixer_fx_result: Option<Result<MixerFxSnapshot, String>>,
    pub(crate) keysounds_preview_rx: Option<mpsc::Receiver<KeysoundPreviewMsg>>,
    pub(crate) kit_undo: crate::pending::ClaimReleases,
    pub(crate) kit_redo: Option<crate::document::KitRedo>,
    pub(crate) drum_kits: crate::drum_kits::Jobs,
    pub(crate) drum_presets: crate::drum_preset_jobs::DrumPresetJobs,
    pub(crate) vst3_pack_preview: crate::bounce_plan::vst3_pack::PackPreviewJobState,
    pub(crate) mapset_overview: crate::mapset_overview::OverviewJobs,
    pub(crate) mapset_peek: crate::mapset_peek::PeekJobs,
    pub(crate) keysound_vst3_restore: vst3_remember::KeysoundVst3Restore,
    pub(crate) shared_base_scan: crate::base_layer::SharedBaseScanJobs,
    pub(crate) shared_base_apply_all: Option<mpsc::Receiver<crate::base_layer::SharedBaseApplyAllJobOutput>>,
    pub(crate) shared_base_apply_all_result: Option<Result<crate::base_layer::SharedBaseApplyAllResult, String>>,
}

impl AsyncJobsState {
    /// Whether an effect that the user added to a strip is loading.
    pub(crate) fn is_adding_mixer_fx(&self) -> bool {
        self.mixer_fx_add.is_some()
    }

    /// The effects go away, so the ones still loading are not wanted any more. A Save keeps them.
    pub(crate) fn drop_mixer_fx_loads(&mut self) {
        self.mixer_fx_load_seq = self.mixer_fx_load_seq.wrapping_add(1);
        self.mixer_fx_restore.clear();
        (self.mixer_fx_add, self.mixer_fx_result) = (None, None);
    }

    /// The keysound tracks go away: a plug-in that still loads for one of them, or that nobody took
    /// yet, must not land on the next tracks.
    pub(crate) fn drop_keysounds_vst3_load(&mut self) {
        (self.keysounds_vst3_load, self.keysounds_vst3_load_result) = (None, None);
    }

    pub(crate) fn is_active(&self) -> bool {
        self.vst3_scan.is_some()
            || self.drum_vst_bounce.is_some()
            || self.keysounds_vst3_load.is_some()
            || self.keysounds_bounce.is_some()
            || self.mixer_fx_add.is_some()
            || !self.mixer_fx_restore.is_empty()
            || self.keysounds_preview_rx.is_some()
            || self.kit_undo.writing()
            || self.drum_kits.active()
            || self.drum_presets.is_active()
            || self.vst3_pack_preview.is_active()
            || self.mapset_overview.is_active()
            || self.mapset_peek.is_active()
            || self.keysound_vst3_restore.is_active()
            || self.shared_base_scan.is_active()
            || self.shared_base_apply_all.is_some()
    }

    /// Jobs that write files (bounces, sample presets, shared base apply-all): closing waits for them.
    pub(crate) fn has_disk_write_in_flight(&self) -> bool {
        self.drum_vst_bounce.is_some()
            || self.keysounds_bounce.is_some()
            || self.kit_undo.writing()
            || self.kit_redo.is_some()
            || self.drum_kits.writing()
            || self.drum_presets.is_active()
            || self.shared_base_apply_all.is_some()
    }

    /// Both bounces share `Application::bounce_cancel`: a second one would reset a pending
    /// cancel and replace the first one's receiver, dropping its result.
    fn refuse_second_bounce(&self) -> Result<(), String> {
        if self.drum_vst_bounce.is_some() || self.keysounds_bounce.is_some() {
            return Err("Wait for the current bounce to finish or cancel it first.".into());
        }
        Ok(())
    }
}

/// Takes the result of a finished worker and clears its slot; `Err` when the worker stopped without one.
pub(crate) fn try_take_channel<T>(slot: &mut Option<mpsc::Receiver<T>>) -> Option<Result<T, ()>> {
    let rx = slot.as_ref()?;
    match rx.try_recv() {
        Ok(val) => {
            *slot = None;
            Some(Ok(val))
        }
        Err(mpsc::TryRecvError::Disconnected) => {
            *slot = None;
            Some(Err(()))
        }
        Err(mpsc::TryRecvError::Empty) => None,
    }
}

impl Application {
    pub fn spawn_vst3_scan(&mut self, retry_blocked: bool) {
        if self.jobs.async_jobs.vst3_scan.is_some() {
            return;
        }
        let host_exe_res = self.plugins.vst3.host_executable();
        let dirs = self.plugins.vst3.search_dirs().to_vec();
        let (blacklist, reset_dirty) = self.plugins.vst3.blacklist_snapshot(retry_blocked);
        let (send, recv) = mpsc::channel();
        self.jobs.async_jobs.vst3_scan = Some(recv);
        self.jobs.async_jobs.vst3_scan_result = None;
        self.bump_view_revision();
        std::thread::spawn(move || {
            let outcome = scan_dirs_with_blacklist(host_exe_res, &dirs, blacklist).map(|(report, bl, scan_dirty)| (report, bl, reset_dirty || scan_dirty));
            let _ = send.send(outcome);
        });
    }

    #[cfg(test)]
    pub fn take_vst3_scan_result(&mut self) -> Option<Result<Vst3ScanReport, Vst3Error>> {
        self.jobs.async_jobs.vst3_scan_result.take()
    }

    /// The finished scan's report, or `None` while it runs. With no scan running and no result
    /// left (a second caller of the same scan, after the first took it), the plug-ins the last
    /// scan cached.
    pub fn poll_vst3_scan(&mut self) -> Option<Result<Vst3ScanReport, Vst3Error>> {
        if let Some(result) = self.jobs.async_jobs.vst3_scan_result.take() {
            return Some(result);
        }
        if self.jobs.async_jobs.vst3_scan.is_some() {
            return None;
        }
        Some(Ok(Vst3ScanReport {
            discovered_paths: Vec::new(),
            plugins: self.plugins.vst3.scanned_plugins().to_vec(),
            skipped: Vec::new(),
            blocked: Vec::new(),
            sidecar_available: self.plugins.vst3.is_sidecar_available(),
        }))
    }

    pub fn take_drum_vst_bounce_result(&mut self) -> Option<Result<DrumVstBounceOutcome, String>> {
        self.jobs.async_jobs.drum_vst_bounce_result.take()
    }

    pub fn spawn_keysounds_load_vst3(&mut self, track_id: u64, plugin_path: PathBuf, plugin_uid: Option<String>, plugin_name: String) -> Result<(), String> {
        let sound = self.waiting_vst3_sound(track_id, plugin_uid.as_deref());
        self.spawn_keysounds_vst3_load_with_state(track_id, plugin_path, plugin_uid, plugin_name, sound)
    }

    /// Finished Drum VST3 load result for `generation`, or `None` while the background load runs.
    pub fn poll_drum_vst_load(&mut self, generation: u64) -> Option<Result<(), String>> {
        if generation != self.plugins.drum_vst_generation {
            return Some(Err("Drum VST3 load was superseded.".into()));
        }
        if let Some(result) = self.jobs.async_jobs.drum_vst_load_result.take() {
            return Some(result);
        }
        if self.plugins.drum_vst_loading || self.plugins.drum_vst_job.is_some() {
            return None;
        }
        Some(Err("Drum VST3 load was cancelled.".into()))
    }

    /// Loads an effect in the background; [`Self::take_mixer_fx_job_result`] tells how it went.
    pub fn spawn_mixer_fx_add_insert(&mut self, strip: &str, plugin_path: String, plugin_uid: Option<String>, name: Option<String>) -> Result<(), String> {
        if self.jobs.async_jobs.mixer_fx_add.is_some() || !self.jobs.async_jobs.mixer_fx_restore.is_empty() {
            return Err("Wait for the current mixer FX operation to finish.".into());
        }
        #[cfg(test)]
        if self.plugins.mixer_fx.has_test_host() {
            let res = self.mixer_fx_add_insert(strip, plugin_path, plugin_uid, name);
            self.jobs.async_jobs.mixer_fx_result = Some(res.clone());
            self.bump_view_revision();
            return res.map(|_| ());
        }
        let (strip_key, config) = self.prepare_mixer_fx_add_insert(strip, plugin_path, plugin_uid, name)?;
        let host_exe = self.plugins.vst3.host_executable().map_err(|e| e.to_string())?;
        let shm_name = self.plugins.vst3.next_shm_name();
        let sr = self.live_sample_rate();
        let seq = self.jobs.async_jobs.mixer_fx_load_seq;
        let pid = std::process::id();
        let warnings = self.plugins.vst3.warnings().clone();
        let (send, recv) = mpsc::channel();
        self.jobs.async_jobs.mixer_fx_add = Some(recv);
        self.jobs.async_jobs.mixer_fx_result = None;
        self.bump_view_revision();

        std::thread::spawn(move || {
            let result = crate::mixer_fx::spawn_effect_session(crate::mixer_fx::SpawnEffectParams {
                host_executable: host_exe,
                shm_name,
                parent_pid: pid,
                plugin_path: PathBuf::from(&config.plugin_path),
                plugin_uid: config.plugin_uid.clone(),
                sample_rate_hz: sr,
                active_state: None,
                bypassed: config.bypassed,
                warnings,
            });
            let _ = send.send(MixerFxAddWorkerOutput { seq, strip_key, config, result });
        });
        Ok(())
    }

    pub fn spawn_restore_mixer_fx_from_session(&mut self, saved: Option<MixerFxSession>) {
        self.jobs.async_jobs.drop_mixer_fx_loads();
        #[cfg(test)]
        if self.plugins.mixer_fx.has_test_host() {
            self.restore_mixer_fx_from_session(saved);
            return;
        }
        let desired_slots = self.begin_mixer_fx_restore_session(saved);
        self.load_mixer_fx(desired_slots);
    }

    /// Loads the plug-ins of `desired_slots`, which are in the session, in the background. One that
    /// cannot load stays in its strip as unavailable.
    pub(crate) fn load_mixer_fx(&mut self, desired_slots: Vec<FxSlotConfig>) {
        if desired_slots.is_empty() {
            return;
        }
        #[cfg(test)]
        if self.plugins.mixer_fx.has_test_host() {
            let sr = self.live_sample_rate();
            self.plugins.mixer_fx.load_slots_now(&mut self.plugins.vst3, sr, &desired_slots);
            return;
        }
        let host_exe = match self.plugins.vst3.host_executable() {
            Ok(path) => path,
            Err(err) => {
                let reason = err.to_string();
                let outcomes = desired_slots.into_iter().map(|slot| (slot, Err(reason.clone()))).collect();
                self.finish_spawned_restore_slots(outcomes);
                return;
            }
        };
        let sr = self.live_sample_rate();
        let seq = self.jobs.async_jobs.mixer_fx_load_seq;
        let pid = std::process::id();
        let warnings = self.plugins.vst3.warnings().clone();
        let specs: Vec<(FxSlotConfig, String)> = desired_slots
            .into_iter()
            .map(|slot| {
                let shm = self.plugins.vst3.next_shm_name();
                (slot, shm)
            })
            .collect();
        let (send, recv) = mpsc::channel();
        self.jobs.async_jobs.mixer_fx_restore.push(recv);
        self.bump_view_revision();

        std::thread::spawn(move || {
            let mut outcomes = Vec::with_capacity(specs.len());
            for (slot, shm_name) in specs {
                let active_state = match slot.active_bank {
                    crate::mixer_fx::AbBank::A => slot.state_a_b64.clone(),
                    crate::mixer_fx::AbBank::B => slot.state_b_b64.clone().or_else(|| slot.state_a_b64.clone()),
                };
                let res = crate::mixer_fx::spawn_effect_session(crate::mixer_fx::SpawnEffectParams {
                    host_executable: host_exe.clone(),
                    shm_name,
                    parent_pid: pid,
                    plugin_path: PathBuf::from(&slot.plugin_path),
                    plugin_uid: slot.plugin_uid.clone(),
                    sample_rate_hz: sr,
                    active_state,
                    bypassed: slot.bypassed,
                    warnings: Arc::clone(&warnings),
                });
                outcomes.push((slot, res));
            }
            let _ = send.send(MixerFxRestoreWorkerOutput { seq, outcomes });
        });
    }

    pub fn take_mixer_fx_job_result(&mut self) -> Option<Result<MixerFxSnapshot, String>> {
        self.jobs.async_jobs.mixer_fx_result.take()
    }

    pub(crate) fn poll_async_jobs(&mut self) {
        self.poll_kit_redo();
        self.poll_mixer_fx_delay();
        self.poll_drum_preset_jobs();
        self.poll_vst3_pack_preview_job();
        self.poll_mapset_overview();
        self.poll_mapset_peeks();
        self.poll_shared_base_apply_all();
        self.poll_shared_base_scan();
        if let Some(Ok((track_id, clip, gain))) = try_take_channel(&mut self.jobs.async_jobs.keysounds_preview_rx)
            && track_id.is_none_or(|tid| crate::keysound_ops::is_track_audible(&self.keysound.keysounds.document, tid))
            && let Some(audio) = self.playback.audio.as_ref()
        {
            audio.audition(clip, gain);
        }
        if let Some(msg) = try_take_channel(&mut self.jobs.async_jobs.vst3_scan) {
            self.jobs.async_jobs.vst3_scan_result = Some(match msg {
                Ok(Ok((report, blacklist, dirty))) => {
                    self.plugins.vst3.apply_scan_result(&report, blacklist, dirty);
                    self.find_project_plugins();
                    Ok(report)
                }
                Ok(Err(err)) => Err(err),
                Err(()) => Err(Vst3Error::Bounce("VST3 scan worker stopped unexpectedly.".into())),
            });
            self.bump_view_revision();
        }

        if let Some(msg) = try_take_channel(&mut self.jobs.async_jobs.drum_vst_bounce) {
            self.jobs.async_jobs.drum_vst_bounce_result = Some(match msg {
                Ok(Ok(DrumVstBounceWorkerDone::Preview { revision, payload, take })) => {
                    if self.keysound.bounce_cancel.is_cancelled() {
                        Err("Render cancelled.".into())
                    } else if DrumRevision::capture(self).as_deref() != Some(&revision) {
                        Err("The difficulty or drum kit changed. Preview again.".into())
                    } else {
                        self.jobs.async_jobs.drum_take = take;
                        Ok(DrumVstBounceOutcome::Preview(payload))
                    }
                }
                Ok(Ok(DrumVstBounceWorkerDone::Rendered { revision, plan, outputs, hit_sources, staged_samples })) => {
                    if self.keysound.bounce_cancel.is_cancelled() {
                        Err("Render cancelled.".into())
                    } else if DrumRevision::capture(self).as_deref() != Some(&revision) {
                        Err("The difficulty or drum kit changed. Render again.".into())
                    } else if self.jobs.busy || self.is_stroke_open() {
                        Err("Finish the current operation before committing rendered drums.".into())
                    } else {
                        self.finish_rendered_drum_vst_samples(*plan, outputs, hit_sources, staged_samples)
                            .map(|(plan, outputs)| DrumVstBounceOutcome::Rendered { plan, outputs })
                    }
                }
                Ok(Err(err)) => Err(err),
                Err(()) => Err("Drum VST3 bounce worker stopped unexpectedly.".into()),
            });
            self.bump_view_revision();
        }

        self.poll_keysound_vst3_restore();
        if let Some(msg) = try_take_channel(&mut self.jobs.async_jobs.keysounds_vst3_load) {
            self.jobs.async_jobs.keysounds_vst3_load_result = Some(match msg {
                Ok(done) => {
                    // Another map, or other tracks, drop the load itself.
                    let stale = !self.keysound.keysounds.document.tracks.iter().any(|t| t.id == done.track_id);
                    match done.result {
                        Ok((mut session, _state)) if stale => {
                            let _ = session.quit();
                            Err("Keysound track changed before VST3 finished loading.".into())
                        }
                        Ok((session, state)) => {
                            if self.keysound.keysound_history.track_instances.contains_key(&done.track_id) {
                                // Undo starts the plug-in before again with the sound it has now.
                                self.remember_vst3_instruments();
                            }
                            let before = self.keysound.keysounds.document.clone();
                            let loaded = self.plugins.vst3.insert_loaded_session(&done.plugin_path, done.plugin_uid.clone(), PluginRole::Instrument, session);
                            if let Some(prev_inst) = self.keysound.keysound_history.track_instances.insert(done.track_id, loaded.id.clone()) {
                                self.detach_keysound_vst_track(done.track_id);
                                let _ = self.plugins.vst3.unload_plugin(&prev_inst);
                            }
                            self.attach_keysound_vst3_slot(done.track_id, &loaded.id);
                            if let Some(track) = self.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == done.track_id) {
                                track.instrument.name = format!("{} ({})", done.plugin_name, loaded.id);
                                track.instrument.soundfont_path = Some(done.plugin_path.to_string_lossy().into_owned());
                                track.instrument.vst3_plugin_uid = done.plugin_uid;
                                track.instrument.vst3_state_b64 = state;
                            }
                            self.keysound.keysound_history.active_track_id = Some(done.track_id);
                            self.remember_last_vst3_instrument(done.track_id, Some(&done.plugin_name));
                            if self.keysound.keysounds.document != before {
                                self.keysound.keysound_history.record_loaded(before, done.track_id);
                            } else {
                                self.keysound.keysound_history.revision = self.keysound.keysound_history.revision.saturating_add(1);
                            }
                            // Other tracks can have waited for the plug-in that was picked.
                            if self.find_keysound_plugins() {
                                self.spawn_keysound_vst3_restore();
                            }
                            Ok(keysounds_summary_json(self))
                        }
                        Err(err) => Err(err),
                    }
                }
                Err(()) => Err("Keysounds VST3 load worker stopped unexpectedly.".into()),
            });
            self.bump_view_revision();
        }

        if let Some(msg) = try_take_channel(&mut self.jobs.async_jobs.keysounds_bounce) {
            if self.jobs.async_jobs.keysound_write.take().is_some() {
                self.jobs.busy = false;
            }
            // All but the preview write a difficulty (also when its result comes too late to show).
            if !matches!(msg, Ok(Ok(KeysoundsBounceWorkerDone::Preview { .. }))) {
                self.recheck_mapset_peeks();
            }
            self.jobs.async_jobs.keysounds_bounce_result = Some(match msg {
                Ok(Ok(KeysoundsBounceWorkerDone::Preview { generation, preview, newly_loaded_sf })) => {
                    for (path, inst) in newly_loaded_sf {
                        self.keysound.keysound_history.soundfont_cache.entry(path).or_insert(inst);
                    }
                    if self.keysound.bounce_cancel.is_cancelled() {
                        Err("Render cancelled.".into())
                    } else if self.jobs.async_jobs.bounce_revision != self.keysound.keysound_history.revision {
                        Err("Notes changed while previewing. Preview again.".into())
                    } else if generation != self.doc_session.document_generation || self.doc_session.document.is_none() {
                        Err("Difficulty changed while previewing keysounds.".into())
                    } else {
                        let mut out = keysounds_summary_json(self);
                        out["bouncePreview"] = preview;
                        Ok(out)
                    }
                }
                Ok(Ok(KeysoundsBounceWorkerDone::Generated(stage))) => commit_staged_keysounds(self, *stage),
                Ok(Ok(KeysoundsBounceWorkerDone::ExportedHitsounds(stage))) => {
                    if self.keysound.bounce_cancel.is_cancelled() {
                        Err("Render cancelled.".into())
                    } else {
                        crate::keysound_export::commit_staged_hitsound_export(self, *stage)
                    }
                }
                Ok(Err(err)) => {
                    self.look_after_refusal(&err, self.open_folder());
                    Err(err)
                }
                Err(()) => Err("Keysounds bounce worker stopped unexpectedly.".into()),
            });
            self.bump_view_revision();
        }

        // A Save that runs right now would refuse the new effect, so it waits for its turn.
        if !self.jobs.busy
            && let Some(msg) = try_take_channel(&mut self.jobs.async_jobs.mixer_fx_add)
        {
            self.jobs.async_jobs.mixer_fx_result = Some(match msg {
                Ok(done) => {
                    if done.seq != self.jobs.async_jobs.mixer_fx_load_seq || self.doc_session.document.is_none() {
                        if let Ok((mut session, _)) = done.result {
                            let _ = session.quit();
                        }
                        Err("Difficulty changed while loading mixer FX.".into())
                    } else {
                        self.finish_spawned_add_insert(done.strip_key, done.config, done.result)
                    }
                }
                Err(()) => Err("Mixer FX load worker stopped unexpectedly.".into()),
            });
            self.bump_view_revision();
        }

        let mut loaded = Vec::new();
        self.jobs.async_jobs.mixer_fx_restore.retain(|loading| match loading.try_recv() {
            Err(mpsc::TryRecvError::Empty) => true,
            done => {
                loaded.push(done.ok());
                false
            }
        });
        for done in loaded {
            if let Some(done) = done {
                if done.seq != self.jobs.async_jobs.mixer_fx_load_seq || self.doc_session.document.is_none() {
                    for (_, res) in done.outcomes {
                        if let Ok((mut session, _)) = res {
                            let _ = session.quit();
                        }
                    }
                } else {
                    self.finish_spawned_restore_slots(done.outcomes);
                }
            }
            self.bump_view_revision();
        }
        self.apply_plugin_warnings();
    }
}

fn prepare_sound_manifest_job_safe(app: &mut Application, plan: &GeneratePlan) -> Result<crate::keysound_session::PreparedKeysoundRenderJob, String> {
    prepare_keysound_render_job(app, &plan.manifest)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/async_jobs.rs"]
mod tests;
