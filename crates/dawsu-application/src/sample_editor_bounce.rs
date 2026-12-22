//! The Sample Editor's bounces: the edited sound goes into its lane, into a new lane or into a file.

use crate::Application;
use crate::lane_edit::StagedSample;
use crate::sample_checks::{encode_pcm16_wav, silent_wav_44};
use crate::sample_editor::{SILENT_OUTPUT_CONFIRM_ERR, SampleEditTarget, clean_stem, lane_display_label};
use crate::sample_editor_vst_chain::VstSlotRunReport;
use dawsu_audio::AudioClip;
use dawsu_foundation::SampleIdentity;
use dawsu_sample_editor::{finalize_post_fx, render_pre_fx, render_sample_with_layer};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

/// Destination for a Sample Editor bounce action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SampleBounceTarget {
    ReplaceLane,
    NewLane,
    SaveWav(PathBuf),
}

pub(crate) struct AsyncBounceRequest {
    pub(crate) session_id: u64,
    pub(crate) target: SampleBounceTarget,
    pub(crate) allow_silent: bool,
    pub(crate) doc_generation: u64,
    pub(crate) map_path: Option<PathBuf>,
    pub(crate) expected_lane: Option<SampleIdentity>,
    pub(crate) stem: String,
    /// Whether effects go into the sound.
    pub(crate) effects: bool,
}

pub(crate) enum BouncePrepared {
    Audio { bytes: Vec<u8>, clip: Arc<AudioClip> },
    NeedsSilentConfirm,
}

pub(crate) struct AsyncBounceOutcome {
    pub(crate) request: AsyncBounceRequest,
    pub(crate) result: Result<BouncePrepared, String>,
    pub(crate) slot_reports: Vec<VstSlotRunReport>,
}

impl Application {
    pub fn sample_editor_cancel_silent_bounce(&mut self) {
        if self.editor_view.sample_editor.vst.pending_silent_bounce.take().is_some() {
            self.editor_view.sample_editor.bump();
        }
    }

    /// UI entry point for all Sample Editor bounce actions (`ReplaceLane`, `NewLane`, `SaveWav`).
    /// Runs synchronously when zero active VST3 slots are loaded, or asynchronously on a background
    /// worker when >= 1 active VST3 slot is loaded (keeping the 60 Hz UI thread non-blocking).
    pub fn sample_editor_start_bounce(&mut self, target: SampleBounceTarget, allow_silent: bool) -> Result<(), String> {
        if !self.editor_view.sample_editor.open {
            return Err("Open a sample in the Sample Editor first.".into());
        }
        if self.editor_view.sample_editor.vst.is_bouncing() {
            return Err("A sample bounce is already in progress.".into());
        }
        self.ensure_no_effect_loads()?;
        self.editor_view.sample_editor.vst.pending_silent_bounce = None;
        self.editor_view.sample_editor.error = None;

        if !self.sample_editor_effects_are_on() {
            let res = match &target {
                SampleBounceTarget::ReplaceLane => self.sample_editor_bounce_replace_lane(allow_silent).map(|_| ()),
                SampleBounceTarget::NewLane => self.sample_editor_bounce_to_new_lane(allow_silent).map(|_| ()),
                SampleBounceTarget::SaveWav(path) => self.sample_editor_bounce_save_wav(path, allow_silent),
            };
            if let Err(err) = res {
                if err == SILENT_OUTPUT_CONFIRM_ERR {
                    self.editor_view.sample_editor.vst.pending_silent_bounce = Some(target);
                    self.editor_view.sample_editor.bump();
                    return Ok(());
                }
                self.editor_view.sample_editor.error = Some(err.clone());
                self.editor_view.sample_editor.bump();
                return Err(err);
            }
            return Ok(());
        }

        // Validate target preconditions before spawning the background VST3 bounce worker.
        if matches!(target, SampleBounceTarget::ReplaceLane | SampleBounceTarget::NewLane) && (self.is_busy() || self.is_stroke_open()) {
            return Err("Finish the current operation before bouncing a sample.".into());
        }
        let (map_path, expected_lane, doc_generation) = match &target {
            SampleBounceTarget::ReplaceLane => match self.editor_view.sample_editor.target.as_ref() {
                Some(SampleEditTarget::Lane { map_path, doc_generation, lane, can_replace, .. }) => {
                    if !*can_replace {
                        return Err("Slider body samples cannot be replaced here; use Bounce to new lane or Save WAV copy.".into());
                    }
                    let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
                    if doc.path != *map_path || self.doc_session.document_generation != *doc_generation {
                        return Err("The open difficulty changed while editing this sample.".into());
                    }
                    (Some(map_path.clone()), Some(lane.clone()), *doc_generation)
                }
                Some(SampleEditTarget::StandaloneFile { .. } | SampleEditTarget::KitSound { .. }) => {
                    return Err("Standalone files cannot replace a lane directly; use Bounce to new lane or Save WAV copy.".into());
                }
                None => return Err("Open a sample in the Sample Editor first.".into()),
            },
            SampleBounceTarget::NewLane => {
                if self.doc_session.document.is_none() {
                    return Err("Open a difficulty first.".into());
                }
                (None, None, self.doc_session.document_generation)
            }
            SampleBounceTarget::SaveWav(_) => (None, None, self.doc_session.document_generation),
        };
        let stem = self.editor_view.sample_editor.target.as_ref().map(|t| clean_stem(t.label())).ok_or("Open a sample in the Sample Editor first.")?;
        let source = self.editor_view.sample_editor.source_clip.clone().ok_or("No sample loaded in Sample Editor.")?;
        let layer_b = self.editor_view.sample_editor.layer_b_clip.clone();
        let recipe = self.editor_view.sample_editor.recipe.clone();
        let effects = self.sample_editor_job_effects();

        // Cancel any in-flight preview render so the bounce worker owns the slot mutexes cleanly,
        // while keeping a dedicated bounce cancel flag immune to preview re-renders.
        self.editor_view.sample_editor.vst.signal_cancel();
        self.editor_view.sample_editor.vst.signal_bounce_cancel();
        let cancel = Arc::clone(&self.editor_view.sample_editor.vst.bounce_cancel);
        let session_id = self.editor_view.sample_editor.session_id;
        let request = AsyncBounceRequest { session_id, target, allow_silent, doc_generation, map_path, expected_lane, stem, effects: true };
        let (tx, rx) = mpsc::channel();
        self.editor_view.sample_editor.vst.bounce_rx = Some(rx);
        self.editor_view.sample_editor.bump();

        let _ = std::thread::Builder::new().name("dawsu-se-vst3-bounce".into()).spawn(move || {
            let outcome = match render_pre_fx(&source, layer_b.as_deref(), &recipe) {
                Err(e) => AsyncBounceOutcome { request, result: Err(e.to_string()), slot_reports: Vec::new() },
                Ok(pre) => match effects.run(pre.clip.clone(), &cancel) {
                    None => AsyncBounceOutcome { request, result: Err("Bounce cancelled.".into()), slot_reports: Vec::new() },
                    Some((_, slot_reports)) if effects.problem(&slot_reports).is_some() => {
                        AsyncBounceOutcome { request, result: Err(effects.problem(&slot_reports).unwrap_or_default()), slot_reports }
                    }
                    Some((fx_clip, slot_reports)) => {
                        let rendered = finalize_post_fx(pre, Some(fx_clip), &recipe);
                        let result = if rendered.metrics.is_silent {
                            if !request.allow_silent {
                                Ok(BouncePrepared::NeedsSilentConfirm)
                            } else {
                                let bytes = silent_wav_44(rendered.clip.sample_rate, rendered.clip.channels);
                                let clip =
                                    Arc::new(AudioClip { samples: Vec::new(), channels: rendered.clip.channels, sample_rate: rendered.clip.sample_rate });
                                Ok(BouncePrepared::Audio { bytes, clip })
                            }
                        } else {
                            encode_pcm16_wav(&rendered.clip.samples, rendered.clip.sample_rate, rendered.clip.channels)
                                .map(|bytes| BouncePrepared::Audio { bytes, clip: Arc::new(rendered.clip) })
                        };
                        AsyncBounceOutcome { request, result, slot_reports }
                    }
                },
            };
            let _ = tx.send(outcome);
        });
        Ok(())
    }

    /// Takes the finished bounce of the worker.
    pub(crate) fn poll_sample_editor_bounce(&mut self) {
        let bounced = match self.editor_view.sample_editor.vst.bounce_rx.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(out) => Some(Ok(out)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
            },
            None => None,
        };
        if let Some(received) = bounced {
            self.editor_view.sample_editor.vst.bounce_rx = None;
            match received {
                Ok(out) if self.editor_view.sample_editor.open && out.request.session_id == self.editor_view.sample_editor.session_id => {
                    self.editor_view.sample_editor.vst.apply_slot_reports(&out.slot_reports);
                    match out.result {
                        Ok(BouncePrepared::NeedsSilentConfirm) => {
                            self.editor_view.sample_editor.vst.pending_silent_bounce = Some(out.request.target);
                        }
                        Ok(BouncePrepared::Audio { bytes, clip }) => {
                            if let Err(err) = self.commit_async_bounce(out.request, bytes, clip) {
                                self.editor_view.sample_editor.error = Some(err);
                            }
                        }
                        Err(err) => {
                            self.editor_view.sample_editor.error = Some(err);
                        }
                    }
                    self.editor_view.sample_editor.bump();
                }
                Ok(_) => {}
                Err(()) => {
                    self.editor_view.sample_editor.error = Some("Sample bounce stopped unexpectedly.".into());
                    self.editor_view.sample_editor.bump();
                }
            }
            if self.editor_view.sample_editor.open && self.editor_view.sample_editor.pending_rerender && !self.editor_view.sample_editor.is_rendering() {
                self.schedule_sample_editor_render();
            }
        }
    }

    fn commit_async_bounce(&mut self, req: AsyncBounceRequest, bytes: Vec<u8>, clip: Arc<AudioClip>) -> Result<(), String> {
        match req.target {
            SampleBounceTarget::ReplaceLane => {
                if self.is_busy() || self.is_stroke_open() {
                    return Err("Finish the current operation before bouncing a sample.".into());
                }
                let expected_lane = req.expected_lane.ok_or("Missing target lane for bounce.")?;
                let map_path = req.map_path.ok_or("Missing map path for bounce.")?;
                let lane_row = {
                    let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
                    if doc.path != map_path || self.doc_session.document_generation != req.doc_generation {
                        return Err("The open difficulty changed while bouncing this sample.".into());
                    }
                    doc.composer.lanes.iter().position(|l| l == &expected_lane).ok_or("The target lane was removed or changed.")?
                };
                let groups = self.editor_view.drum_row_groups.clone();
                let members = self.lane_members(lane_row, groups.as_ref())?;
                let old_sounds: Vec<_> = members.iter().map(|lane| self.lane_plays(lane)).collect();
                let old = self.lane_plays(&expected_lane);
                let sample = StagedSample { ext: "wav".into(), bytes, clip };
                let replacement = if req.effects {
                    self.replace_lane_with_new_version(lane_row, sample, groups.as_ref())?
                } else {
                    self.replace_lane_with_staged(lane_row, sample, groups.as_ref())?
                };
                // Fader and effects belong to a sound: the new one gets those that are not in it.
                let new = self.lane_plays(&replacement);
                if new != old {
                    self.set_lane_gain(new.clone(), self.lane_gain(&old));
                    self.remember_versions(old_sounds, new);
                }
                let kept = self.keep_effects_that_are_off(&old, &replacement);
                let row = self.document().and_then(|doc| doc.composer.lanes.iter().position(|l| l == &replacement));
                if let Some(row) = row {
                    self.editor_view.active_lane = row;
                }
                if let Some(SampleEditTarget::Lane { lane, label, .. }) = self.editor_view.sample_editor.target.as_mut() {
                    *lane = replacement.clone();
                    *label = lane_display_label(&replacement);
                }
                // The effects are in the sound now, so the edit goes on from the new sound.
                if req.effects && row.is_none_or(|row| self.open_sample_editor_for_lane(row).is_err()) {
                    self.close_sample_editor();
                }
                self.shell.status = "Bounced edited sample into lane (Ctrl+Z to undo)".into();
                self.sync_audio();
                self.refresh_recovery_edit();
                self.bump_view_revision();
                kept
            }
            SampleBounceTarget::NewLane => {
                if self.is_busy() || self.is_stroke_open() {
                    return Err("Finish the current operation before bouncing a sample.".into());
                }
                if self.doc_session.document.is_none() || self.doc_session.document_generation != req.doc_generation {
                    return Err("The open difficulty changed while bouncing this sample.".into());
                }
                let (name, _) = {
                    let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
                    crate::layers::create_custom_file_name(doc, &req.stem, "wav", &bytes)?
                };
                let identity = SampleIdentity::File(name.clone());
                self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?.pending.add(&name, &bytes)?;
                self.register_samples(vec![(name.clone(), clip)], false);
                if let Some(doc) = self.doc_session.document.as_mut() {
                    doc.composer.history.update_external(|hits| hits.set_lane_hidden(&identity, true));
                    doc.composer.show_lane(&identity);
                }
                self.restore_active_lane(Some(identity));
                self.shell.status = format!("Bounced edited sample to new lane {name}");
                self.sync_audio();
                self.refresh_recovery_edit();
                self.bump_view_revision();
                Ok(())
            }
            SampleBounceTarget::SaveWav(dest) => {
                dawsu_foundation::safe_write::write_new(&dest, &bytes).map_err(|e| format!("Saving {}: {e}", dest.display()))?;
                let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dest.display().to_string());
                self.record_output_save(format!("Saved edited WAV to {name}"));
                Ok(())
            }
        }
    }

    fn render_and_encode_current(&self, allow_silent: bool) -> Result<(Vec<u8>, Arc<AudioClip>), String> {
        if self.sample_editor_effects_are_on() {
            return Err("Use sample_editor_start_bounce when VST3 inserts are active.".into());
        }
        let source = self.editor_view.sample_editor.source_clip.as_ref().ok_or("No sample loaded in Sample Editor.")?;
        let rendered = render_sample_with_layer(source, self.editor_view.sample_editor.layer_b_clip.as_deref(), &self.editor_view.sample_editor.recipe)
            .map_err(|e| e.to_string())?;
        if rendered.metrics.is_silent {
            if !allow_silent {
                return Err(SILENT_OUTPUT_CONFIRM_ERR.into());
            }
            let bytes = silent_wav_44(rendered.clip.sample_rate, rendered.clip.channels);
            let clip = Arc::new(AudioClip { samples: Vec::new(), channels: rendered.clip.channels, sample_rate: rendered.clip.sample_rate });
            return Ok((bytes, clip));
        }
        let bytes = encode_pcm16_wav(&rendered.clip.samples, rendered.clip.sample_rate, rendered.clip.channels)?;
        Ok((bytes, Arc::new(rendered.clip)))
    }

    /// Bounces the edited sample into its target lane via Undo-backed pending staging (0-VST3 sync path).
    pub fn sample_editor_bounce_replace_lane(&mut self, allow_silent: bool) -> Result<SampleIdentity, String> {
        let (map_path, doc_generation, expected_lane, can_replace) = match self.editor_view.sample_editor.target.as_ref() {
            Some(SampleEditTarget::Lane { map_path, doc_generation, lane, can_replace, .. }) => (map_path.clone(), *doc_generation, lane.clone(), *can_replace),
            Some(SampleEditTarget::StandaloneFile { .. } | SampleEditTarget::KitSound { .. }) => {
                return Err("Standalone files cannot replace a lane directly; use Bounce to new lane or Save WAV copy.".into());
            }
            None => return Err("Open a sample in the Sample Editor first.".into()),
        };
        if !can_replace {
            return Err("Slider body samples cannot be replaced here; use Bounce to new lane or Save WAV copy.".into());
        }
        let (bytes, clip) = self.render_and_encode_current(allow_silent)?;
        let req = AsyncBounceRequest {
            session_id: self.editor_view.sample_editor.session_id,
            target: SampleBounceTarget::ReplaceLane,
            allow_silent,
            doc_generation,
            map_path: Some(map_path),
            expected_lane: Some(expected_lane),
            stem: String::new(),
            effects: false,
        };
        self.commit_async_bounce(req, bytes, clip)?;
        self.editor_view.sample_editor.bump();
        match self.editor_view.sample_editor.target.as_ref() {
            Some(SampleEditTarget::Lane { lane, .. }) => Ok(lane.clone()),
            _ => Err("Replacement lane missing after bounce.".into()),
        }
    }

    /// Bounces the edited sample into a brand-new custom lane in the active difficulty (0-VST3 sync path).
    pub fn sample_editor_bounce_to_new_lane(&mut self, allow_silent: bool) -> Result<SampleIdentity, String> {
        let stem = self.editor_view.sample_editor.target.as_ref().map(|t| clean_stem(t.label())).ok_or("Open a sample in the Sample Editor first.")?;
        let (bytes, clip) = self.render_and_encode_current(allow_silent)?;
        let req = AsyncBounceRequest {
            session_id: self.editor_view.sample_editor.session_id,
            target: SampleBounceTarget::NewLane,
            allow_silent,
            doc_generation: self.doc_session.document_generation,
            map_path: None,
            expected_lane: None,
            stem,
            effects: false,
        };
        self.commit_async_bounce(req, bytes, clip)?;
        let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        doc.composer.lanes.get(self.editor_view.active_lane).cloned().ok_or_else(|| "Bounced lane missing.".into())
    }

    /// Writes the edited sample as a 16-bit PCM WAV file via atomic `safe_write` (0-VST3 sync path).
    pub fn sample_editor_bounce_save_wav(&mut self, dest: &Path, allow_silent: bool) -> Result<(), String> {
        let (bytes, clip) = self.render_and_encode_current(allow_silent)?;
        let req = AsyncBounceRequest {
            session_id: self.editor_view.sample_editor.session_id,
            target: SampleBounceTarget::SaveWav(dest.to_path_buf()),
            allow_silent,
            doc_generation: self.doc_session.document_generation,
            map_path: None,
            expected_lane: None,
            stem: String::new(),
            effects: false,
        };
        self.commit_async_bounce(req, bytes, clip)
    }
}
