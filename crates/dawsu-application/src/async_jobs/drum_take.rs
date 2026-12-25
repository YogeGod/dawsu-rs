//! Audition and commit share the exact encoded take, including randomized drums.
use super::*;

const STALE: &str = "The kit, notes or output settings changed. Render the preview again.";
const MAX_BYTES: usize = 96 * 1024 * 1024;

pub(super) struct DrumTake {
    pub(super) revision: Box<DrumRevision>,
    pub(super) state: Option<String>,
    pub(super) settings: (VelocityExportMode, BounceAudioFormat, bool, bool),
    pub(super) original: Vst3DrumExportPlan,
    pub(super) plan: Vst3DrumExportPlan,
    pub(super) outputs: Vec<BounceOutput>,
    pub(super) hit_sources: Vec<DrumVstSource>,
    pub(super) staged_samples: Vec<DrumVstProcessedSample>,
}

impl Application {
    pub(super) fn drum_take_clip(&self, name: &str) -> Result<Arc<dawsu_audio::AudioClip>, String> {
        let take = self.jobs.async_jobs.drum_take.as_ref().ok_or(STALE)?;
        if DrumRevision::capture(self).as_deref() != Some(&take.revision) {
            return Err(STALE.into());
        }
        take.staged_samples.iter().find(|sample| sample.name == name).map(|sample| sample.clip.clone()).ok_or_else(|| STALE.to_owned())
    }

    /// Audition the decoded output, without asking the instrument for another hit.
    pub fn audition_drum_take(&self, name: &str) -> Result<(), String> {
        let clip = self.drum_take_clip(name)?;
        let audio = self.playback.audio.as_ref().ok_or("Audio output unavailable.")?;
        audio.stop_auditions();
        audio.audition(clip, 1.);
        Ok(())
    }

    pub fn spawn_drum_vst_bounce(
        &mut self,
        mode: VelocityExportMode,
        format: BounceAudioFormat,
        normalize: bool,
        auto_trim: bool,
        preview_only: bool,
    ) -> Result<(), String> {
        self.start_drum_take((mode, format, normalize, auto_trim), preview_only, None)
    }

    pub(super) fn start_drum_take(
        &mut self,
        settings: (VelocityExportMode, BounceAudioFormat, bool, bool),
        preview_only: bool,
        expected: Option<Vst3DrumExportPlan>,
    ) -> Result<(), String> {
        let (mode, format, normalize, auto_trim) = settings;
        self.jobs.async_jobs.refuse_second_bounce()?;
        if !preview_only && (self.jobs.busy || self.is_stroke_open()) {
            return Err("Finish the current operation before rendering drums.".into());
        }
        let inputs = self.drum_render_inputs()?;
        let root = inputs.root.clone();
        let pending = inputs.pending.clone();
        let revision = DrumRevision::capture(self).ok_or("Load a Drum VST3 instrument first.")?;

        let instance = self.drum_vst().unwrap().instance_id.clone();
        let state = self.plugins.vst3.get_plugin_state(&instance).ok();
        let (send, recv) = mpsc::channel();
        let cancel = self.keysound.bounce_cancel.clone();
        if !preview_only {
            let take = self.jobs.async_jobs.drum_take.as_ref().ok_or(STALE)?;
            if take.settings != settings || take.revision != revision || take.state != state {
                return Err(STALE.into());
            }
            let take = self.jobs.async_jobs.drum_take.take().unwrap();
            cancel.reset();
            std::thread::spawn(move || {
                let result = inputs.plan(mode).and_then(|(current, sources, _)| {
                    if current != take.original || sources != take.hit_sources {
                        return Err("The planned sample names or hits changed. Render the preview again.".into());
                    }
                    DrumVstProcessedSample::verify_reused(&take.staged_samples, &root, &pending)?;
                    Ok(DrumVstBounceWorkerDone::Rendered {
                        revision,
                        plan: Box::new(take.plan),
                        outputs: take.outputs,
                        hit_sources: sources,
                        staged_samples: take.staged_samples,
                    })
                });
                let _ = send.send(result);
            });
        } else {
            let notes = self.cached_drum_vst_note_names().to_vec();
            let (path, uid) = self.plugins.vst3.instance_info(&instance).ok_or("Drum instrument is not loaded.")?;
            let state = state.ok_or("Could not read the drum instrument settings.")?;
            let host = self.plugins.vst3.host_executable().map_err(|e| e.to_string())?;
            let shm = self.plugins.vst3.next_shm_name();
            let dir = self.shell.data_root.join("renders").join(format!("preview-{}-{shm}", std::process::id()));
            let warnings = self.plugins.vst3.warnings().clone();
            cancel.reset();
            std::thread::spawn(move || {
                let result = (|| {
                    let base = crate::osz_budget::mapset_osz_uncompressed_bytes(&inputs.root);
                    let (mut plan, hit_sources, names) = inputs.plan(mode)?;
                    if expected.as_ref().is_some_and(|review| review != &plan) {
                        return Err("Sample destinations changed. Check the file list again.".into());
                    }
                    if plan.jobs.is_empty() {
                        return Ok(DrumVstBounceWorkerDone::Preview { revision, payload: json!({"baseBytes":base,"bouncedBytes":0,"samples":[]}), take: None });
                    }
                    let original = plan.clone();
                    let mut outputs =
                        run_offline_drum_export(host, shm, path, uid, Some(state.clone()), &plan, &dir, 44100, auto_trim, Some(&cancel), &warnings)
                            .map_err(|e| e.to_string())?;
                    let mut staged_samples = decode_and_process_drum_outputs(&mut outputs, &mut plan, format, normalize, Some(&dir), Some(&cancel))?;
                    if staged_samples.len() != plan.jobs.len() {
                        return Err("The drum render is incomplete.".into());
                    }
                    let mut remaining = MAX_BYTES;
                    for sample in &mut staged_samples {
                        if cancel.is_cancelled() {
                            return Err("Render cancelled.".into());
                        }
                        let ext = sample.name.rsplit_once('.').map(|(_, ext)| ext);
                        sample.clip = dawsu_audio::decode_bytes(sample.bytes.clone(), ext)?;
                        remaining = remaining
                            .checked_sub(sample.bytes.len() + std::mem::size_of_val(sample.clip.samples.as_slice()))
                            .ok_or("Drum preview exceeds 96 MiB. Choose fewer layers.")?;
                    }
                    crate::app_drum_vst::reuse_matching_slots(&root, &pending, &hit_sources, &mut plan, &mut outputs, &mut staged_samples)?;
                    let mut payload = build_drum_vst_preview_json(&plan, base, &staged_samples);
                    for (idx, sample) in payload["samples"].as_array_mut().unwrap().iter_mut().enumerate() {
                        if sample["silent"] == true {
                            return Err(format!("{} rendered silent. Check the kit.", plan.jobs[idx].filename));
                        }
                        let job = &original.jobs[idx];
                        if let Some((_, name)) = notes.iter().find(|(pitch, _)| *pitch == job.pitch) {
                            sample["instrument"] = json!(name);
                        }
                        sample["truncated"] = json!(outputs[idx].truncated);
                        if let Some(mapping) = names.iter().find(|n| n.filename == job.filename) {
                            sample["slot"] = json!(mapping.lane);
                            sample["skipped"] = json!(mapping.skipped);
                        }
                    }
                    let take =
                        Box::new(DrumTake { revision: revision.clone(), state: Some(state), settings, original, plan, outputs, hit_sources, staged_samples });
                    Ok(DrumVstBounceWorkerDone::Preview { revision, payload, take: Some(take) })
                })();
                let _ = send.send(result);
            });
        }
        self.jobs.async_jobs.drum_vst_bounce = Some(recv);
        self.jobs.async_jobs.drum_vst_bounce_result = None;
        self.bump_view_revision();
        Ok(())
    }
}
