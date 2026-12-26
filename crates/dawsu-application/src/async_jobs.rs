//! Non-blocking background job spawners and `Application::poll()` completion handlers
//! for long-running sidecar, bounce, sound-set, and mixer FX operations.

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
use crate::sound_sets::{SaveSetError, execute_save_sound_set};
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
    keysound_write: Option<Arc<(u64, PathBuf)>>,
    pub(crate) keysounds_bounce: Option<mpsc::Receiver<KeysoundsBounceWorkerOutput>>,
    pub(crate) keysounds_bounce_result: Option<Result<Value, String>>,
    mixer_fx_add: Option<mpsc::Receiver<MixerFxAddWorkerOutput>>,
    /// Effects of an opened map, or copied ones, whose plug-ins are loading.
    mixer_fx_restore: Vec<mpsc::Receiver<MixerFxRestoreWorkerOutput>>,
    /// Goes up when the effects of the open difficulty go away: a load from before is not wanted.
    mixer_fx_load_seq: u64,
    mixer_fx_result: Option<Result<MixerFxSnapshot, String>>,
    sound_set_save: Option<mpsc::Receiver<Result<(String, usize), SaveSetError>>>,
    sound_set_save_result: Option<Result<(), SaveSetError>>,
    pub(crate) keysounds_preview_rx: Option<mpsc::Receiver<KeysoundPreviewMsg>>,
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
            || self.sound_set_save.is_some()
            || self.keysounds_preview_rx.is_some()
            || self.drum_presets.is_active()
            || self.vst3_pack_preview.is_active()
            || self.mapset_overview.is_active()
            || self.mapset_peek.is_active()
            || self.keysound_vst3_restore.is_active()
            || self.shared_base_scan.is_active()
            || self.shared_base_apply_all.is_some()
    }

    /// Jobs that write files (bounces, sound set save, sample presets, shared base apply-all): closing waits for them.
    pub(crate) fn has_disk_write_in_flight(&self) -> bool {
        self.drum_vst_bounce.is_some()
            || self.keysounds_bounce.is_some()
            || self.sound_set_save.is_some()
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

    pub fn spawn_save_sound_set_from_selection(&mut self, map: PathBuf, name: String) -> Result<(), SaveSetError> {
        if self.jobs.async_jobs.sound_set_save.is_some() {
            return Err(SaveSetError::Refused("Wait for the current saved hit save to finish.".into()));
        }
        let prepared = self.prepare_save_sound_set_from_selection(&map, &name)?;
        let (send, recv) = mpsc::channel();
        self.jobs.async_jobs.sound_set_save = Some(recv);
        self.jobs.async_jobs.sound_set_save_result = None;
        self.bump_view_revision();
        std::thread::spawn(move || {
            let _ = send.send(execute_save_sound_set(prepared));
        });
        Ok(())
    }

    pub fn take_save_sound_set_result(&mut self) -> Option<Result<(), SaveSetError>> {
        self.jobs.async_jobs.sound_set_save_result.take()
    }

    pub(crate) fn poll_async_jobs(&mut self) {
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

        if let Some(msg) = try_take_channel(&mut self.jobs.async_jobs.sound_set_save) {
            self.jobs.async_jobs.sound_set_save_result = Some(match msg {
                Ok(Ok((saved_name, silent))) => {
                    self.apply_save_sound_set_success(&saved_name, silent);
                    Ok(())
                }
                Ok(Err(err)) => Err(err),
                Err(()) => Err(SaveSetError::Refused("Saved hit save stopped unexpectedly.".into())),
            });
            self.bump_view_revision();
        }
        self.apply_plugin_warnings();
    }
}

fn prepare_sound_manifest_job_safe(app: &mut Application, plan: &GeneratePlan) -> Result<crate::keysound_session::PreparedKeysoundRenderJob, String> {
    prepare_keysound_render_job(app, &plan.manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_difficulty_matches_in_any_case() {
        let open = Path::new("C:/Songs/Map/Artist - Song (Me) [Keysounds].osu");
        assert!(crate::keysound_ops::same_file_name(open, Path::new("C:/Songs/Map/artist - song (me) [keysounds].osu")));
        assert!(!crate::keysound_ops::same_file_name(open, Path::new("C:/Songs/Map/Artist - Song (Me) [Hard].osu")));
    }
    use crate::{ColorSchemePreference, Preferences};
    use dawsu_editor_composer::VolumeScope;
    use dawsu_foundation::SampleIdentity;
    use dawsu_test_support::Scratch;
    use std::collections::{BTreeMap, BTreeSet};
    use std::time::{Duration, Instant};

    const MINIMAL_MAP: &str = "\
osu file format v14

[General]
Mode: 0

[Metadata]
Title: Async Test
Artist: Tester
Creator: Mapper
Version: Normal

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,0,1,0,0:0:0:0:
256,192,500,1,0,0:0:0:0:
";

    fn poll_until(app: &mut Application, done: impl Fn(&mut Application) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            app.poll();
            if done(app) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out polling async job");
    }

    /// A Save gives the document a new generation, but the difficulty and its effects stay.
    #[test]
    fn an_effect_that_loads_during_a_save_is_kept_and_one_that_loads_during_a_close_is_not() {
        let scratch = Scratch::new("fx-load-save");
        let map = scratch.path("map.osu");
        std::fs::write(&map, MINIMAL_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map);
        poll_until(&mut app, |app| app.document().is_some() && !app.is_busy());
        let slot: FxSlotConfig = serde_json::from_str(r#"{"slot_id":"fx-1","plugin_path":"C:/Gone.vst3","name":"Gone"}"#).unwrap();
        for closes in [false, true] {
            let saved = MixerFxSession { strips: [("master".to_owned(), vec![slot.clone()])].into() };
            let loading = app.begin_mixer_fx_restore_session(Some(saved));
            let (send, recv) = mpsc::channel();
            app.jobs.async_jobs.mixer_fx_restore.push(recv);
            let (_adding, added) = mpsc::channel();
            app.jobs.async_jobs.mixer_fx_add = Some(added);
            let seq = app.jobs.async_jobs.mixer_fx_load_seq;
            if closes {
                app.unload_all_mixer_fx();
            } else {
                app.doc_session.document_generation += 1;
            }
            let loaded = send.send(MixerFxRestoreWorkerOutput { seq, outcomes: vec![(loading[0].clone(), Err("the file is gone".into()))] });
            app.poll();
            assert_eq!(loaded.is_err(), closes);
            assert_eq!(app.jobs.async_jobs.is_adding_mixer_fx(), !closes, "the next difficulty can add effects at once");
            assert_eq!(app.ensure_no_effect_loads().is_err(), !closes, "a bounce waits for the effect that is being added");
            assert_eq!(app.start_mixer_write().unwrap_err().starts_with("Wait until the effect is loaded"), !closes, "so does the list of new versions");
            if !closes {
                assert_eq!(app.mixer_fx_snapshot().strips["master"][0].unavailable_reason.as_deref(), Some("the file is gone"), "the load counts");
            }
        }
    }

    #[test]
    fn cached_drum_take_commits_without_reopening_the_instrument() {
        check_cached_take(false);
    }

    #[test]
    fn cached_drum_take_rejects_replaced_audio_after_preview() {
        check_cached_take(true);
    }

    fn check_cached_take(replace: bool) {
        struct Silent;
        impl crate::drum_vst::DrumBlockProcessor for Silent {
            fn process_block(&mut self, _: f64, _: &[crate::drum_vst::ShmEvent], _: &mut [f32], _: &mut [f32]) -> bool {
                true
            }
        }
        let scratch = Scratch::new("late-preview");
        let path = scratch.path("map.osu");
        let existing = scratch.path("normal-hitnormal3.wav");
        let pcm = vec![0.31; 2048];
        let bytes = crate::bounce_plan::encode_wav16_stereo(&pcm, 44100);
        if replace {
            std::fs::write(&existing, &bytes).unwrap();
            std::fs::write(&path, MINIMAL_MAP.replace("0:0:0:0:", "1:0:3:0:")).unwrap();
        } else {
            std::fs::write(&path, MINIMAL_MAP).unwrap();
        }
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(path);
        poll_until(&mut app, |app| !app.jobs.busy);
        let lane = app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).hits().next().unwrap().clone();
        let (mut kit, _source) = crate::drum_vst::DrumVstLiveHandle::new("id".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(Silent));
        kit.set_routed_notes([(lane.clone(), 36)].into());
        app.plugins.drum_vst = Some(kit);
        let mode = VelocityExportMode::ExactPerVolume;
        let format = BounceAudioFormat::Wav16;
        let review = app.review_drum_conversion(mode, BounceAudioFormat::OggVorbis, true, true).unwrap().recv().unwrap().unwrap();
        assert_eq!(review.rows().len(), 1);
        assert_eq!(review.max_wav_bytes(), 1_920_044);
        assert!(review.rows()[0]["filename"].as_str().unwrap().ends_with(".ogg"));
        assert_eq!(review.rows()[0]["pitch"], 36);
        app.plugins.drum_vst.as_ref().unwrap().set_choke_groups([(36, 2)].into());
        assert!(app.preview_reviewed_drums(review).unwrap_err().contains("changed"));
        let (plan, hit_sources) = app.plan_drum_vst_render_with_sources(mode).unwrap();
        assert_eq!(plan.jobs.len(), 1);
        let name = plan.jobs[0].filename.clone();
        let mut staged_samples = vec![DrumVstProcessedSample {
            reused: false,
            name: name.clone(),
            bytes: bytes.clone(),
            clip: Arc::new(dawsu_audio::AudioClip { samples: pcm, channels: 2, sample_rate: 44100 }),
        }];
        let mut outputs = vec![BounceOutput { path: scratch.path(&name), frames: 1024, sample_rate: 44100, peak: 0.31, truncated: false }];
        let revision = DrumRevision::capture(&app).unwrap();
        let (send, recv) = mpsc::channel();
        app.jobs.async_jobs.drum_vst_bounce = Some(recv);
        let original = plan.clone();
        let mut plan = plan;
        let inputs = app.drum_render_inputs().unwrap();
        crate::app_drum_vst::reuse_matching_slots(&inputs.root, &inputs.pending, &hit_sources, &mut plan, &mut outputs, &mut staged_samples).unwrap();
        let name = plan.jobs[0].filename.clone();
        let payload = build_drum_vst_preview_json(&plan, 0, &staged_samples);
        assert_eq!(payload["samples"][0]["reused"], replace);
        if replace {
            assert_eq!(payload["bouncedBytes"], 0);
            let mut changed = bytes.clone();
            *changed.last_mut().unwrap() ^= 1;
            std::fs::write(&existing, changed).unwrap();
        }
        let take = Box::new(DrumTake {
            revision: revision.clone(),
            state: None,
            settings: (mode, format, true, true),
            original,
            plan,
            outputs,
            hit_sources,
            staged_samples,
        });
        send.send(Ok(DrumVstBounceWorkerDone::Preview { revision, payload, take: Some(take) })).unwrap();
        app.poll_async_jobs();
        assert!(app.take_drum_vst_bounce_result().unwrap().is_ok());
        assert_eq!(app.drum_take_clip(&name).unwrap().samples[0], 0.31);
        assert!(app.spawn_drum_vst_bounce(mode, format, false, true, false).is_err());
        app.spawn_drum_vst_bounce(mode, format, true, true, false).unwrap();
        poll_until(&mut app, |app| app.jobs.async_jobs.drum_vst_bounce_result.is_some());
        if replace {
            assert!(app.take_drum_vst_bounce_result().unwrap().unwrap_err().contains("normal-hitnormal3.wav changed"));
            assert!(app.document().unwrap().pending.is_empty());
            assert_ne!(std::fs::read(existing).unwrap(), bytes);
            return;
        }
        assert!(matches!(app.take_drum_vst_bounce_result(), Some(Ok(DrumVstBounceOutcome::Rendered { .. }))));
        assert_eq!(std::fs::read(&app.document().unwrap().pending.get(&name).unwrap().path).unwrap(), bytes);
    }

    #[test]
    fn delayed_drum_preview_rejects_edits_and_rerouting_on_same_map() {
        struct Silent;
        impl crate::drum_vst::DrumBlockProcessor for Silent {
            fn process_block(&mut self, _: f64, _: &[crate::drum_vst::ShmEvent], _: &mut [f32], _: &mut [f32]) -> bool {
                true
            }
        }
        let scratch = Scratch::new("late-preview");
        let path = scratch.path("map.osu");
        std::fs::write(&path, MINIMAL_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(path);
        poll_until(&mut app, |app| !app.jobs.busy);
        let lane = app.document().unwrap().composer.lanes[0].clone();
        let (mut kit, _source) = crate::drum_vst::DrumVstLiveHandle::new("id".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(Silent));
        kit.set_routed_notes([(lane.clone(), 36)].into());
        app.plugins.drum_vst = Some(kit);
        for case in ["unchanged", "edit", "routing", "mute", "choke", "kit"] {
            let revision = DrumRevision::capture(&app).unwrap();
            let (send, receive) = mpsc::channel();
            app.jobs.async_jobs.drum_vst_bounce = Some(receive);
            let kit = app.plugins.drum_vst.as_mut().unwrap();
            match case {
                "edit" => {
                    app.doc_session.document.as_mut().unwrap().composer.apply("gain", |hits| {
                        hits.set_volume(dawsu_hitsounding::MomentId(0), 40);
                    });
                }
                "routing" => kit.set_routed_notes([(lane.clone(), 38)].into()),
                "mute" => kit.set_lane_vst_muted(&lane, true),
                "choke" => kit.set_choke_groups([(38, 1)].into()),
                "kit" => app.doc_session.document.as_mut().unwrap().drum_map_json = Some("{}".into()),
                _ => {}
            }
            send.send(Ok(DrumVstBounceWorkerDone::Preview { revision, payload: json!({}), take: None })).unwrap();
            app.poll_async_jobs();
            assert_eq!(app.take_drum_vst_bounce_result().unwrap().is_ok(), case == "unchanged", "{case}");
        }
    }

    #[test]
    fn legacy_v13_preferences_deserialize_defaults_and_new_setters_roundtrip() {
        let legacy_json = r#"{
            "recent": [],
            "songs_folder": "",
            "default_samples": "",
            "device": null,
            "song_gain": 0.7,
            "song_muted": false,
            "master_gain": 0.2,
            "audition": true,
            "follow": false,
            "return_on_stop": true,
            "show_browser": true,
            "show_inspector": true,
            "show_controller": true,
            "used_only": false,
            "lane_names": true,
            "object_lines": false,
            "classic_browser": false,
            "theme": 0,
            "key_preset": "DAW",
            "key_overrides": {},
            "protect_hitnormals": false,
            "clean_redundant_greenlines": false
        }"#;
        let prefs: Preferences = serde_json::from_str(legacy_json).expect("legacy prefs");
        assert_eq!(prefs.ui_scale_pct, 100);
        assert_eq!(prefs.color_scheme, None);
        assert_eq!(prefs.midi_input_port, None);
        assert!(!prefs.setup_checklist_dismissed);
        assert!(!prefs.practice_tried);
        assert_eq!(prefs.preview_skin, None);
        assert_eq!(prefs.autosave_interval_secs, 30, "a missing field is the 30 s default, not Off");

        let mut app = Application::headless();
        let mut custom = BTreeMap::new();
        custom.insert("accent".to_string(), [210.0, 80.0, 90.0]);
        let scheme = Some(ColorSchemePreference { preset: Some("midnight".into()), custom_hsb: custom });
        app.set_ui_scale_pct(250);
        assert_eq!(app.preferences().ui_scale_pct, 200);
        app.set_ui_scale_pct(50);
        assert_eq!(app.preferences().ui_scale_pct, 90);
        app.set_color_scheme(scheme.clone());
        app.set_midi_input_port(Some("Launchpad".into()));
        app.set_setup_checklist_dismissed(true);
        app.set_practice_tried(true);
        app.set_preview_skin(Some("classic".into()));
        app.set_autosave_interval_secs(999);
        assert_eq!(app.preferences().autosave_interval_secs, 120);
        app.set_autosave_interval_secs(5);
        assert_eq!(app.preferences().autosave_interval_secs, 15);

        let roundtrip: Preferences = serde_json::from_str(&serde_json::to_string(app.preferences()).unwrap()).unwrap();
        assert_eq!(roundtrip.ui_scale_pct, 90);
        assert_eq!(roundtrip.color_scheme, scheme);
        assert_eq!(roundtrip.midi_input_port.as_deref(), Some("Launchpad"));
        assert!(roundtrip.setup_checklist_dismissed);
        assert!(roundtrip.practice_tried);
        assert_eq!(roundtrip.preview_skin.as_deref(), Some("classic"));
        assert_eq!(roundtrip.autosave_interval_secs, 15);
    }

    #[test]
    fn view_state_token_bumps_when_persist_preferences_is_false_across_audited_mutators() {
        let scratch = Scratch::new("slice0-view-token");
        let map = scratch.path("Normal.osu");
        std::fs::write(&map, MINIMAL_MAP).unwrap();

        let mut app = Application::headless();
        app.open_now(crate::OpenSource::Map(map.clone()));
        poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());

        macro_rules! assert_token_bumps {
            ($label:literal, $op:expr) => {{
                let before = app.view_state_token();
                $op;
                let after = app.view_state_token();
                assert_ne!(before, after, "ViewStateToken did not bump after {}", $label);
            }};
        }

        assert_token_bumps!("save_preferences(!persist)", app.save_preferences());
        assert_token_bumps!("set_normal_protection", app.set_normal_protection(true));
        assert_token_bumps!("set_reload_osu_after_save", app.set_reload_osu_after_save(true));
        assert_token_bumps!("set_auto_check_updates", app.set_auto_check_updates(false));
        assert_token_bumps!("set_ui_scale_pct", app.set_ui_scale_pct(125));
        assert_token_bumps!("set_setup_checklist_dismissed", app.set_setup_checklist_dismissed(true));
        assert_token_bumps!("set_practice_tried", app.set_practice_tried(true));
        assert_token_bumps!("set_autosave_interval_secs", app.set_autosave_interval_secs(15));
        assert_token_bumps!("set_preview_skin", app.set_preview_skin(Some("default".into())));
        assert_token_bumps!("set_selection_lane_scope", app.set_selection_lane_scope(Some(BTreeSet::from([SampleIdentity::File("kick.wav".into())]))).unwrap());
        assert_token_bumps!("set_export_settings", app.set_export_settings(crate::ExportSettings::default()).unwrap());
        assert_token_bumps!("keysound_history.mark_saved", app.keysound.keysound_history.mark_saved(scratch.path("p.dawsuks"), vec![1, 2]));
        let t1 = app.keysounds_add_track("Lead", None);
        let t2 = app.keysounds_add_track("Pad", None);
        assert_ne!(t1, t2);
        assert_token_bumps!(
            "keysounds_action select_track",
            crate::keysound_session::handle(&mut app, &json!({ "kind": "select_track", "trackId": t2 })).unwrap()
        );

        app.set_song_loading_for_test(true);
        assert_token_bumps!("play_pause_from(song_loading)", app.play_pause_from(Some(10.0)));
        assert_token_bumps!("play_from(song_loading)", app.play_from(20.0));
        app.set_song_loading_for_test(false);

        assert_token_bumps!("close_document", app.close_document());
        let _ = VolumeScope::All;
    }

    #[test]
    fn a_failed_explicit_drum_vst_load_keeps_the_saved_session_as_the_sync_load_does() {
        let scratch = Scratch::new("slice0-drum-vst-load-fail");
        let map = scratch.path("Normal.osu");
        std::fs::write(&map, MINIMAL_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(crate::OpenSource::Map(map));
        poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
        assert!(app.plugins.drum_vst_saved.is_none());

        app.spawn_load_drum_vst(scratch.path("missing.vst3"), None);
        assert!(app.has_active_background_jobs());
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        assert!(app.drum_vst().is_none());
        assert!(app.plugins.drum_vst_saved.is_none(), "a plug-in that never loaded must not become the session's drum VST3");
        assert!(!app.jobs.async_jobs.drum_vst_write_session_on_attach);
    }

    #[test]
    fn has_active_background_jobs_reports_accurately() {
        let mut app = Application::headless();
        assert!(!app.has_active_background_jobs());

        app.set_busy_for_test(true);
        assert!(app.has_active_background_jobs());
        app.set_busy_for_test(false);
        assert!(!app.has_active_background_jobs());

        app.set_song_loading_for_test(true);
        assert!(app.has_active_background_jobs());
        app.set_song_loading_for_test(false);
        assert!(!app.has_active_background_jobs());
    }

    /// PL-FINDING-11: each file-writing job keeps the window open, while `is_busy` stays narrow.
    #[test]
    fn has_disk_write_in_flight_counts_bounces_and_sound_set_saves() {
        let mut app = Application::headless();
        assert!(!app.has_disk_write_in_flight());

        let (_drum_send, drum_recv) = mpsc::channel();
        app.jobs.async_jobs.drum_vst_bounce = Some(drum_recv);
        assert!(app.has_disk_write_in_flight(), "Drum VST3 bounce writes renders");
        assert!(!app.is_busy());
        app.jobs.async_jobs.drum_vst_bounce = None;

        let (_keys_send, keys_recv) = mpsc::channel();
        app.jobs.async_jobs.keysounds_bounce = Some(keys_recv);
        assert!(app.has_disk_write_in_flight(), "keysound bounce writes WAVs into the mapset");
        assert!(!app.is_busy());
        app.jobs.async_jobs.keysounds_bounce = None;

        let (_set_send, set_recv) = mpsc::channel();
        app.jobs.async_jobs.sound_set_save = Some(set_recv);
        assert!(app.has_disk_write_in_flight(), "saved hit save writes the set");
        assert!(!app.is_busy());
        app.jobs.async_jobs.sound_set_save = None;

        assert!(!app.has_disk_write_in_flight());
    }

    #[test]
    fn nonblocking_vst3_scan_keysounds_bounce_cancel_save_set_and_close() {
        let scratch = Scratch::new("slice0-async-jobs");
        let empty_vst_dir = scratch.path("vst3-empty");
        std::fs::create_dir_all(&empty_vst_dir).unwrap();
        let lib_dir = scratch.path("library");
        std::fs::create_dir_all(&lib_dir).unwrap();
        let sample_wav = scratch.path("kick.wav");
        let clip = dawsu_audio::AudioClip { samples: vec![0.25, 0.25, -0.25, -0.25], channels: 2, sample_rate: 44_100 };
        let wav_bytes = {
            let mut v = Vec::new();
            let data_bytes = (clip.samples.len() * 2) as u32;
            v.extend_from_slice(b"RIFF");
            v.extend_from_slice(&(36 + data_bytes).to_le_bytes());
            v.extend_from_slice(b"WAVEfmt ");
            v.extend_from_slice(&16u32.to_le_bytes());
            v.extend_from_slice(&1u16.to_le_bytes());
            v.extend_from_slice(&2u16.to_le_bytes());
            v.extend_from_slice(&44_100u32.to_le_bytes());
            v.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
            v.extend_from_slice(&4u16.to_le_bytes());
            v.extend_from_slice(&16u16.to_le_bytes());
            v.extend_from_slice(b"data");
            v.extend_from_slice(&data_bytes.to_le_bytes());
            for s in clip.samples {
                v.extend_from_slice(&((s * 32767.0).round() as i16).to_le_bytes());
            }
            v
        };
        std::fs::write(&sample_wav, &wav_bytes).unwrap();
        let map = scratch.path("Normal.osu");
        std::fs::write(
            &map,
            "\
osu file format v14

[General]
Mode: 0

[Metadata]
Title: Async Test
Artist: Tester
Creator: Mapper
Version: Normal

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,0,1,0,0:0:0:0:kick.wav
",
        )
        .unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(crate::OpenSource::Map(map.clone()));
        poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
        app.reset_fresh_open_for_tests();
        let map_canonical = app.document().unwrap().path.clone();

        // 1. Non-blocking VST3 scan
        app.set_drum_vst_search_dirs(vec![empty_vst_dir]);
        app.spawn_vst3_scan(false);
        assert!(app.has_active_background_jobs());
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        let scan = app.take_vst3_scan_result().expect("scan result").expect("ok");
        assert!(scan.plugins.is_empty());
        // A second caller that started the same scan polls after the first took the result.
        let again = app.poll_vst3_scan().expect("no scan runs, so the cached list answers").expect("ok");
        assert!(again.plugins.is_empty());
        app.spawn_vst3_scan(false);
        assert!(app.poll_vst3_scan().is_none(), "a running scan has no answer yet");
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        assert!(app.poll_vst3_scan().expect("finished").is_ok());

        // 2. Non-blocking keysounds preview & immediate cancellation
        let tid = app.keysounds_add_track("Piano", None);
        crate::keysound_session::handle(
            &mut app,
            &json!({
                "kind": "add_note",
                "trackId": tid,
                "startMs": 0.0,
                "endMs": 200.0,
                "pitch": 60,
                "velocity": 100
            }),
        )
        .unwrap();
        app.spawn_keysounds_bounce(json!({}), true).unwrap();
        assert!(app.has_active_background_jobs());
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        let preview = app.take_keysounds_bounce_result().expect("preview result").expect("preview ok");
        assert!(preview.get("bouncePreview").is_some());
        // The preview names the `[Keysounds]` file Commit writes and says whether it is there
        // (PL-FINDING-48), so the dialog never repeats the naming rule.
        let target = &preview["bouncePreview"]["targetFile"];
        let target_name = target["name"].as_str().expect("the preview names its target file").to_string();
        assert!(target_name.ends_with("[Keysounds].osu"), "{target_name}");
        assert_eq!((target["exists"].as_bool(), target["isOpen"].as_bool()), (Some(false), Some(false)));
        let target_path = map_canonical.with_file_name(&target_name);
        std::fs::copy(&map_canonical, &target_path).unwrap();
        app.spawn_keysounds_bounce(json!({}), true).unwrap();
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        let again = app.take_keysounds_bounce_result().expect("preview result").expect("preview ok");
        assert_eq!(again["bouncePreview"]["targetFile"]["exists"], json!(true), "a [Keysounds] file already there");
        std::fs::remove_file(&target_path).unwrap();

        // A second bounce while one runs is refused: both share `bounce_cancel`, so starting
        // another would un-cancel the first and drop its result.
        app.spawn_keysounds_bounce(json!({}), true).unwrap();
        let second = app.spawn_keysounds_bounce(json!({}), true);
        assert!(second.is_err(), "a second bounce must be refused while one runs");
        app.keysound.bounce_cancel.cancel();
        assert!(app.spawn_keysounds_bounce(json!({}), true).is_err());
        assert!(app.keysound.bounce_cancel.is_cancelled(), "a refused spawn leaves the cancel standing");
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        let _ = app.take_keysounds_bounce_result().expect("first bounce result");

        app.spawn_keysounds_bounce(json!({}), false).unwrap();
        app.keysound.bounce_cancel.cancel();
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        let cancelled = app.take_keysounds_bounce_result().expect("cancelled bounce").unwrap_err();
        assert!(cancelled.contains("cancelled"));

        // 3. Non-blocking sound set save
        app.update_preferences(|p| p.hitsound_library = Some(lib_dir.clone()));
        let rows: Vec<usize> = (0..app.document().unwrap().composer.lanes.len()).collect();
        app.select_box(-1.0, 1000.0, &rows, false, None);
        app.spawn_save_sound_set_from_selection(map_canonical.clone(), "KickSet".into()).unwrap();
        assert!(app.has_active_background_jobs());
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        app.take_save_sound_set_result().expect("saved hit save result").expect("saved");
        assert!(app.sound_set_library().unwrap().sets.iter().any(|s| s.name == "KickSet"));

        // 4. Non-blocking close_document_nonblocking
        app.close_document_nonblocking();
        assert!(app.document().is_none());
        poll_until(&mut app, |a| !a.has_active_background_jobs());
    }

    #[test]
    fn open_restores_persisted_mixer_fx_nonblockingly_and_reports_unavailable_without_hanging() {
        let scratch = Scratch::new("slice0-mixer-fx-open-restore");
        let projects = scratch.path("projects");
        let map = scratch.path("Normal.osu");
        std::fs::write(&map, MINIMAL_MAP).unwrap();

        let missing_vst = scratch.path("missing-reverb.vst3");
        let mut proj = crate::project::Project::load(&projects, None, &map).unwrap();
        let mut settings = proj.settings.clone();
        let mut session = MixerFxSession::default();
        session.strips.insert(
            "master".into(),
            vec![FxSlotConfig {
                slot_id: "fx-1".into(),
                plugin_path: missing_vst.to_string_lossy().into_owned(),
                plugin_uid: None,
                name: "Missing Reverb".into(),
                bypassed: false,
                wet_dry: 1.0,
                active_bank: crate::mixer_fx::AbBank::A,
                state_a_b64: None,
                state_b_b64: None,
                pinned: false,
            }],
        );
        settings.mixer_fx = Some(session);
        proj.save(settings).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.doc_session.project_root = Some(projects.clone());
        app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("missing-dawsu-vst3-host.exe"));

        app.open_now(crate::OpenSource::Map(map.clone()));
        poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
        assert!(app.document().is_some());
        poll_until(&mut app, |a| !a.has_active_background_jobs());

        let snap = app.mixer_fx_snapshot();
        let slots = snap.strips.get("master").expect("master slot restored");
        assert_eq!(slots.len(), 1);
        assert!(!slots[0].available);
        assert!(
            slots[0].unavailable_reason.as_deref().is_some_and(|r| !r.is_empty() && r != "Not initialized"),
            "unexpected reason: {:?}",
            slots[0].unavailable_reason
        );
        app.close_document_nonblocking();
        poll_until(&mut app, |a| !a.has_active_background_jobs());

        // Also test async worker restore path when `host_executable` exists on disk.
        let dummy_host = scratch.path("dummy-restore-host.exe");
        std::fs::write(&dummy_host, b"").unwrap();
        let mut async_app = Application::headless_with_projects(scratch.path("data2"));
        async_app.doc_session.project_root = Some(projects);
        async_app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(dummy_host);
        async_app.open_now(crate::OpenSource::Map(map));
        poll_until(&mut async_app, |a| a.document().is_some() && !a.is_busy());
        poll_until(&mut async_app, |a| !a.has_active_background_jobs());
        let snap2 = async_app.mixer_fx_snapshot();
        let slots2 = snap2.strips.get("master").expect("worker restore slot");
        assert_eq!(slots2.len(), 1);
        assert!(!slots2[0].available);
        assert!(
            slots2[0].unavailable_reason.as_deref().is_some_and(|r| !r.is_empty() && r != "Not initialized"),
            "unexpected worker reason: {:?}",
            slots2[0].unavailable_reason
        );
    }

    #[test]
    fn async_mixer_fx_add_insert_single_flight_and_missing_plugin_error() {
        let scratch = Scratch::new("slice0-mixer-fx-add-async");
        let map = scratch.path("Normal.osu");
        std::fs::write(&map, MINIMAL_MAP).unwrap();

        let dummy_host = scratch.path("dummy-vst3-host.exe");
        std::fs::write(&dummy_host, b"").unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(dummy_host);
        app.open_now(crate::OpenSource::Map(map));
        poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());

        let missing = scratch.path("missing-eq.vst3").to_string_lossy().into_owned();
        app.spawn_mixer_fx_add_insert("master", missing.clone(), None, Some("EQ".into())).unwrap();
        assert!(app.has_active_background_jobs());
        assert!(
            app.spawn_mixer_fx_add_insert("master", missing, None, Some("EQ2".into())).is_err(),
            "concurrent mixer FX add must be refused while one is in flight"
        );
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        let err = app.take_mixer_fx_job_result().expect("mixer FX add outcome").unwrap_err();
        assert!(!err.is_empty());
    }

    #[test]
    fn task04_guards_sweep_keysounds_vst3_drum_bounce_scan_saveset_and_keymap() {
        let scratch = Scratch::new("slice0-task04-guards");
        let map = scratch.path("Normal.osu");
        std::fs::write(&map, MINIMAL_MAP).unwrap();

        let dummy_host = scratch.path("dummy-vst3-host.exe");
        std::fs::write(&dummy_host, b"").unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(dummy_host);
        app.open_now(crate::OpenSource::Map(map.clone()));
        poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());

        // 1. keymap_mut bumps ViewStateToken
        let before = app.view_state_token();
        let _ = app.keymap_mut();
        assert_ne!(before, app.view_state_token());

        // 2. Non-preview spawn_keysounds_bounce refuses active sweep immediately without blocking
        //    and leaves a standing bounce_cancel untouched.
        let (sweep_tx, sweep_rx) = mpsc::channel();
        app.jobs.sweep = Some(sweep_rx);
        app.keysound.bounce_cancel.cancel();
        let t0 = Instant::now();
        let refused = app.spawn_keysounds_bounce(json!({}), false);
        assert!(refused.is_err(), "must refuse while sweep is running");
        assert!(t0.elapsed() < Duration::from_secs(1), "must not block waiting on sweep");
        assert!(app.keysound.bounce_cancel.is_cancelled());
        drop(sweep_tx);
        app.jobs.sweep = None;
        app.keysound.bounce_cancel.reset();

        // 3. spawn_drum_vst_bounce refuses missing drum instrument and concurrent keysounds bounce
        assert!(app.spawn_drum_vst_bounce(VelocityExportMode::ExactPerVolume, BounceAudioFormat::Wav16, true, true, true).is_err());
        let (bounce_tx, bounce_rx) = mpsc::channel();
        app.jobs.async_jobs.keysounds_bounce = Some(bounce_rx);
        assert!(app.spawn_drum_vst_bounce(VelocityExportMode::ExactPerVolume, BounceAudioFormat::Wav16, true, true, true).is_err());
        drop(bounce_tx);
        app.jobs.async_jobs.keysounds_bounce = None;

        // 4. spawn_keysounds_load_vst3 validates track, blocks concurrent loads, and settles error
        assert!(app.spawn_keysounds_load_vst3(999_999, scratch.path("missing.vst3"), None, "Missing".into()).is_err());
        let tid = app.keysounds_add_track("Lead", None);
        app.spawn_keysounds_load_vst3(tid, scratch.path("missing.vst3"), None, "Missing".into()).unwrap();
        assert!(app.spawn_keysounds_load_vst3(tid, scratch.path("missing2.vst3"), None, "Missing2".into()).is_err());
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        let err = app.take_keysounds_vst3_load_result().expect("keysounds vst3 load result").unwrap_err();
        assert!(!err.is_empty());

        // 5. spawn_vst3_scan skips when a scan is already active
        let (scan_tx, scan_rx) = mpsc::channel();
        app.jobs.async_jobs.vst3_scan = Some(scan_rx);
        app.spawn_vst3_scan(false);
        assert!(
            scan_tx
                .send(Ok((
                    Vst3ScanReport { discovered_paths: Vec::new(), plugins: Vec::new(), skipped: Vec::new(), blocked: Vec::new(), sidecar_available: false },
                    Vst3Blacklist::default(),
                    false
                )))
                .is_ok(),
            "existing scan channel must remain intact when duplicate spawn_vst3_scan is ignored"
        );
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        assert!(app.take_vst3_scan_result().is_some());

        // 6. spawn_save_sound_set_from_selection refuses when already saving
        let (ss_tx, ss_rx) = mpsc::channel();
        app.jobs.async_jobs.sound_set_save = Some(ss_rx);
        let save_err = app.spawn_save_sound_set_from_selection(map, "DupSet".into()).unwrap_err();
        assert!(matches!(save_err, SaveSetError::Refused(_)));
        drop(ss_tx);
        app.jobs.async_jobs.sound_set_save = None;

        // 7. poll_keysounds_vst3_load transitions pending -> settled -> cancelled
        app.spawn_keysounds_load_vst3(tid, scratch.path("missing-ks-poll.vst3"), None, "MissingKs".into()).unwrap();
        poll_until(&mut app, |a| !a.has_active_background_jobs());
        let ks_err = app.poll_keysounds_vst3_load().expect("settled keysounds load result").unwrap_err();
        assert!(!ks_err.is_empty());
        assert_eq!(
            app.poll_keysounds_vst3_load(),
            Some(Err("Keysounds VST3 load was cancelled.".into())),
            "second poll with no active load must report cancelled instead of hanging"
        );

        // 8. poll_drum_vst_load tracks monotonic generation, settled errors, and document switches
        let gen1 = app.spawn_load_drum_vst(scratch.path("missing-drum.vst3"), None);
        let gen2 = app.spawn_load_drum_vst(scratch.path("missing-drum-2.vst3"), None);
        assert!(gen2 != gen1);
        assert!(app.poll_drum_vst_load(gen1).is_some_and(|r| r.is_err()), "superseded generation must settle immediately with an error");
        poll_until(&mut app, |a| !a.is_drum_vst_loading());
        let drum_err = app.poll_drum_vst_load(gen2).expect("settled drum load result").unwrap_err();
        assert!(!drum_err.is_empty());

        // A settled Ok result from Doc #1 must never leak across opening Doc #2, even if
        // document_generation catches up to the old drum_vst_generation.
        let gen3 = app.spawn_load_drum_vst(scratch.path("missing-drum-3.vst3"), None);
        poll_until(&mut app, |a| !a.is_drum_vst_loading());
        app.jobs.async_jobs.drum_vst_load_result = Some(Ok(()));
        let map2 = scratch.path("map2.osu");
        std::fs::write(&map2, MINIMAL_MAP).unwrap();
        app.open_now(crate::OpenSource::Map(map2.clone()));
        poll_until(&mut app, |a| !a.is_busy() && a.document().and_then(|d| d.path.file_name()) == map2.file_name());
        assert!(
            app.poll_drum_vst_load(gen3).is_some_and(|r| r.is_err()),
            "opening a new map must advance drum_vst_generation monotonically and clear stale results"
        );
    }
}
