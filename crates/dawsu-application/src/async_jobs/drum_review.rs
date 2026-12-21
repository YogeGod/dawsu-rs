//! Preflight conversion without loading a second plugin or touching mapset files.
use super::*;

pub struct DrumConversionReview {
    revision: Box<DrumRevision>,
    settings: (VelocityExportMode, BounceAudioFormat, bool, bool),
    plan: Vst3DrumExportPlan,
    rows: Vec<Value>,
}

impl DrumConversionReview {
    /// Stereo PCM16 plus one WAV header per distinct render, before trimming.
    pub fn max_wav_bytes(&self) -> u64 {
        (self.plan.jobs.len() as u64).saturating_mul(44 + 4 * crate::vst3::BounceOptions::default().max_frames)
    }

    pub fn rows(&self) -> &[Value] {
        &self.rows
    }
}

impl Application {
    /// Resolve file reservations on a worker before asking the instrument to render.
    pub fn review_drum_conversion(
        &self,
        mode: VelocityExportMode,
        format: BounceAudioFormat,
        normalize: bool,
        auto_trim: bool,
    ) -> Result<mpsc::Receiver<Result<DrumConversionReview, String>>, String> {
        let inputs = self.drum_render_inputs()?;
        let notes = self.cached_drum_vst_note_names().to_vec();
        let revision = DrumRevision::capture(self).ok_or("Load a Drum VST3 instrument first.")?;
        let (send, recv) = mpsc::channel();
        std::thread::Builder::new()
            .name("drum-output-plan".into())
            .spawn(move || {
                let strengths: Vec<_> = inputs.strikes.iter().map(|strike| strike.as_ref().map(|s| s.velocity)).collect();
                let mut claims = std::collections::BTreeMap::new();
                let result = inputs.plan_with_claims(mode, &mut claims).map(|(plan, sources, names)| {
                    let mut ranges = vec![(127u8, 0u8); plan.jobs.len()];
                    let mut slots = vec![String::new(); plan.jobs.len()];
                    for hit in &plan.assignments {
                        let v = strengths[hit.hit_index].unwrap_or(hit.midi_velocity);
                        let range = &mut ranges[hit.job_index];
                        range.0 = range.0.min(v);
                        range.1 = range.1.max(v);
                        if slots[hit.job_index].is_empty() {
                            slots[hit.job_index] = crate::lane_name(&sources[hit.hit_index].1);
                        }
                    }
                    let rows = plan
                        .jobs
                        .iter()
                        .enumerate()
                        .map(|(i, job)| {
                            let filename = match format {
                                BounceAudioFormat::Wav16 => job.filename.clone(),
                                BounceAudioFormat::OggVorbis => format!("{}.ogg", job.filename.trim_end_matches(".wav")),
                            };
                            let mapping = names.iter().find(|n| n.filename == job.filename);
                            let siblings: std::collections::BTreeSet<_> =
                                mapping.into_iter().flat_map(|m| &m.skipped).filter_map(|name| claims.get(name)).flatten().collect();
                            let instrument = notes.iter().find(|(pitch, _)| *pitch == job.pitch).map(|(_, n)| n.as_str()).unwrap_or(&slots[i]);
                            json!({"filename":filename,"instrument":instrument,"pitch":job.pitch,"velocity":job.midi_velocity,
                        "low":ranges[i].0,"high":ranges[i].1,"slot":slots[i],"usageCount":job.hit_count,
                        "siblings":siblings,"skipped":mapping.map(|n|n.skipped.as_slice()).unwrap_or_default()})
                        })
                        .collect();
                    DrumConversionReview { revision, settings: (mode, format, normalize, auto_trim), plan, rows }
                });
                let _ = send.send(result);
            })
            .map_err(|e| e.to_string())?;
        Ok(recv)
    }

    /// The worker must derive the same physical output plan again before rendering.
    pub fn preview_reviewed_drums(&mut self, review: DrumConversionReview) -> Result<(), String> {
        if DrumRevision::capture(self).as_deref() != Some(&review.revision) {
            return Err("The drum map changed. Check the file list again.".into());
        }
        self.start_drum_take(review.settings, true, Some(review.plan))
    }
}
