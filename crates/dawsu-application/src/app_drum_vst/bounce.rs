use super::VST_DRUM_LANE_PREFIX;
use crate::vst3::{BounceOutput, VelocityExportMode, Vst3DrumExportPlan, Vst3DrumHit, Vst3Manager, plan_vst3_drum_export};
use crate::{Application, DrumVstSource, bounce_plan, lane_name, mixes, pending};
use dawsu_audio::AudioClip;
use dawsu_foundation::SampleIdentity;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

type DrumVstNamedPlan = (Vst3DrumExportPlan, Vec<DrumVstSource>, Vec<bounce_plan::DrumBounceName>);

pub(super) fn clean_vst_drum_hit_name(raw: &str) -> String {
    let stem = raw.strip_suffix(".wav").or_else(|| raw.strip_suffix(".ogg")).or_else(|| raw.strip_suffix(".mp3")).unwrap_or(raw);
    if let Some(rest) = stem.strip_prefix(VST_DRUM_LANE_PREFIX) {
        // Strip `NNN-` note prefix (`vst-drum-024-kick` -> `kick`).
        let stripped = rest
            .split_once('-')
            .filter(|(digits, tail)| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) && !tail.is_empty())
            .map_or(rest, |(_, tail)| tail);
        return stripped.to_string();
    }
    raw.to_string()
}

#[derive(Debug, Clone)]
pub enum DrumVstBounceOutcome {
    Preview(serde_json::Value),
    Rendered { plan: Vst3DrumExportPlan, outputs: Vec<BounceOutput> },
}

pub(crate) struct DrumVstProcessedSample {
    pub(crate) name: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) clip: Arc<AudioClip>,
}

pub(crate) fn decode_and_process_drum_outputs(
    outputs: &mut [BounceOutput],
    plan: &mut Vst3DrumExportPlan,
    format: bounce_plan::BounceAudioFormat,
    normalize: bool,
    remove_dir: Option<&Path>,
    cancel: Option<&bounce_plan::BounceCancelToken>,
) -> Result<Vec<DrumVstProcessedSample>, String> {
    let mut staged_samples = Vec::with_capacity(outputs.len());
    let read_result = (|| -> Result<(), String> {
        for output in outputs.iter() {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                return Err("Render cancelled.".into());
            }
            let name =
                output.path.file_name().and_then(|n| n.to_str()).ok_or_else(|| format!("Invalid rendered WAV path: {}", output.path.display()))?.to_string();
            let bytes = std::fs::read(&output.path).map_err(|e| format!("Reading rendered WAV {name}: {e}"))?;
            let clip = dawsu_audio::decode(&output.path)?;
            staged_samples.push(DrumVstProcessedSample { name, bytes, clip });
        }
        Ok(())
    })();
    for output in outputs.iter() {
        let _ = std::fs::remove_file(&output.path);
    }
    if let Some(dir) = remove_dir {
        let _ = std::fs::remove_dir_all(dir);
    }
    read_result?;

    let want_ogg = matches!(format, bounce_plan::BounceAudioFormat::OggVorbis);
    if normalize || want_ogg {
        let mut buffers: Vec<Vec<f32>> = staged_samples
            .iter()
            .map(|sample| {
                if sample.clip.channels == 1 {
                    let mut stereo = Vec::with_capacity(sample.clip.samples.len() * 2);
                    for &s in &sample.clip.samples {
                        stereo.push(s);
                        stereo.push(s);
                    }
                    stereo
                } else {
                    sample.clip.samples.clone()
                }
            })
            .collect();
        if normalize {
            let _ = bounce_plan::uniform_batch_normalize(&mut buffers, format.target_peak_dbfs());
        }
        let mut rename_map: HashMap<String, String> = HashMap::new();
        for (idx, (sample, stereo)) in staged_samples.iter_mut().zip(buffers).enumerate() {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                return Err("Render cancelled.".into());
            }
            let sr = sample.clip.sample_rate.max(8_000);
            if want_ogg {
                let ogg_bytes = bounce_plan::encode_vorbis_ogg(&stereo, sr)?;
                let new_name = match sample.name.rsplit_once('.') {
                    Some((stem, _)) => format!("{stem}.ogg"),
                    None => format!("{}.ogg", sample.name),
                };
                rename_map.insert(sample.name.clone(), new_name.clone());
                sample.name = new_name.clone();
                sample.bytes = ogg_bytes;
                if let Some(out) = outputs.get_mut(idx) {
                    out.path = out.path.with_file_name(&new_name);
                }
            } else {
                sample.bytes = bounce_plan::encode_wav16_stereo(&stereo, sr);
            }
            sample.clip = Arc::new(AudioClip { samples: stereo, channels: 2, sample_rate: sr });
        }
        if !rename_map.is_empty() {
            for job in &mut plan.jobs {
                if let Some(next) = rename_map.get(&job.filename) {
                    job.filename = next.clone();
                }
            }
            for assignment in &mut plan.assignments {
                if let Some(next) = rename_map.get(&assignment.filename) {
                    assignment.filename = next.clone();
                }
            }
        }
    }
    Ok(staged_samples)
}

pub(crate) fn build_drum_vst_preview_json(plan: &Vst3DrumExportPlan, base_bytes: u64, samples: &[DrumVstProcessedSample]) -> serde_json::Value {
    let mut bounced_bytes = 0u64;
    let mut samples_json = Vec::with_capacity(plan.jobs.len());
    for (idx, sample) in samples.iter().enumerate() {
        let sr = sample.clip.sample_rate.max(8_000);
        let frames = sample.clip.samples.len() / sample.clip.channels.max(1);
        let duration_ms = ((frames as f64 / f64::from(sr)) * 1000.0).round() as u32;
        let peak = sample.clip.samples.iter().copied().filter(|s| s.is_finite()).fold(0.0f32, |acc, s| acc.max(s.abs()));
        let silent = peak < bounce_plan::SILENT_PEAK_THRESHOLD;
        let peak_dbfs = if silent { -120.0 } else { 20.0 * peak.log10() };
        let bytes = sample.bytes.len() as u64;
        bounced_bytes = bounced_bytes.saturating_add(bytes);
        let job = plan.jobs.get(idx);
        samples_json.push(serde_json::json!({
            "filename": sample.name,
            "durationMs": duration_ms,
            "peakDbfs": peak_dbfs,
            "usageCount": job.map_or(1, |j| j.hit_count),
            "silent": silent,
            "bytes": bytes,
            "pitch": job.map_or(36, |j| j.pitch),
            "velocity": job.map_or(100, |j| j.midi_velocity),
        }));
    }
    serde_json::json!({
        "baseBytes": base_bytes,
        "bouncedBytes": bounced_bytes,
        "samples": samples_json,
    })
}

impl Application {
    /// Plans a "Render drums to WAVs…" bake over all hits on currently routed VST3 drum lanes,
    /// picking free filenames that do not collide with existing mapset or pending files.
    pub fn plan_drum_vst_render(&self, mode: VelocityExportMode) -> Result<Vst3DrumExportPlan, String> {
        let (plan, _) = self.plan_drum_vst_render_with_sources(mode)?;
        Ok(plan)
    }

    pub(crate) fn plan_drum_vst_render_with_sources(&self, mode: VelocityExportMode) -> Result<(Vst3DrumExportPlan, Vec<DrumVstSource>), String> {
        self.plan_drum_vst_render_named(mode).map(|(plan, sources, _)| (plan, sources))
    }

    /// Files on an osu! hitsound lane are named after it (`bounce_plan::plan_osu_named_drum_export`).
    pub(crate) fn plan_drum_vst_render_named(&self, mode: VelocityExportMode) -> Result<DrumVstNamedPlan, String> {
        let d = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let vst = self.plugins.drum_vst.as_ref().ok_or("Load a Drum VST3 instrument first.")?;
        let routed = vst.routed_notes();
        let mut hits = Vec::new();
        let mut sources = Vec::new();
        for (moment_idx, moment) in d.composer.hitsounds().moments().iter().enumerate() {
            for lane in moment.hits() {
                if let Some(&pitch) = routed.get(lane).filter(|_| !vst.is_lane_vst_muted(lane)) {
                    let orig_vol = moment.hit_volume(lane);
                    let volume = orig_vol.clamp(5, 100) as u8;
                    hits.push(Vst3DrumHit { time_ms: moment.time().ms(), name: clean_vst_drum_hit_name(&lane_name(lane)), pitch, volume });
                    sources.push((moment_idx, lane.clone(), orig_vol));
                }
            }
        }
        if hits.is_empty() {
            return Ok((plan_vst3_drum_export(&hits, mode), sources, Vec::new()));
        }
        let root = d.path.parent().ok_or("Map folder unavailable.")?;
        let mut taken = mixes::reserved_mix_names(root, &[], &d.pending)?;
        let lanes: Vec<SampleIdentity> = sources.iter().map(|s| s.1.clone()).collect();
        let occupied: HashSet<SampleIdentity> = d.composer.hitsounds().moments().iter().flat_map(|m| m.hits().cloned()).collect();
        let (plan, names) = bounce_plan::plan_osu_named_drum_export(&hits, &lanes, mode, &mut taken, &occupied)?;
        Ok((plan, sources, names))
    }

    /// Executes "Render drums to WAVs…" into dawsu!'s render staging folder, registers the WAVs
    /// as pending samples, and switches routed hits onto those WAV lanes in one Undo step.
    pub fn render_drum_vst_to_wavs(&mut self, mode: VelocityExportMode) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String> {
        self.render_drum_vst_with_options(mode, bounce_plan::BounceAudioFormat::Wav16, false, true)
    }

    /// Renders routed VST3 drum hits with optional uniform batch peak normalisation, `-60 dBFS`
    /// auto-trim, cooperative cancellation, and Ogg Vorbis or 16-bit WAV output, staging them as
    /// pending mapset samples in one Undo step.
    pub fn render_drum_vst_with_options(
        &mut self,
        mode: VelocityExportMode,
        format: bounce_plan::BounceAudioFormat,
        normalize: bool,
        auto_trim: bool,
    ) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String> {
        self.keysound.bounce_cancel.reset();
        let cancel = self.keysound.bounce_cancel.clone();
        self.render_drum_vst_to_wavs_formatted(mode, format, normalize, move |vst3, instance_id, plan, staging_dir| {
            vst3.execute_vst3_drum_export_with_options(instance_id, plan, staging_dir, 44_100, auto_trim, Some(&cancel)).map_err(|e| e.to_string())
        })
    }

    /// Renders a non-destructive preview of the planned VST3 drum bounce and returns real measured
    /// duration, sample peak (dBFS), usage count, silence flag, and encoded byte size per sample
    /// without mutating the open difficulty or staging pending samples.
    pub fn preview_drum_vst_render_with_options(
        &mut self,
        mode: VelocityExportMode,
        format: bounce_plan::BounceAudioFormat,
        normalize: bool,
        auto_trim: bool,
    ) -> Result<serde_json::Value, String> {
        self.keysound.bounce_cancel.reset();
        let cancel = self.keysound.bounce_cancel.clone();
        self.preview_drum_vst_render_with(mode, format, normalize, move |vst3, instance_id, plan, staging_dir| {
            vst3.execute_vst3_drum_export_with_options(instance_id, plan, staging_dir, 44_100, auto_trim, Some(&cancel)).map_err(|e| e.to_string())
        })
    }

    pub(crate) fn preview_drum_vst_render_with<F>(
        &mut self,
        mode: VelocityExportMode,
        format: bounce_plan::BounceAudioFormat,
        normalize: bool,
        render_export: F,
    ) -> Result<serde_json::Value, String>
    where
        F: FnOnce(&mut Vst3Manager, &str, &Vst3DrumExportPlan, &Path) -> Result<Vec<BounceOutput>, String>,
    {
        let (plan, _) = self.plan_drum_vst_render_with_sources(mode)?;
        let mapset_root = self.doc_session.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf)).ok_or("Map folder unavailable.")?;
        let base_bytes = crate::osz_budget::mapset_osz_uncompressed_bytes(&mapset_root);
        if plan.jobs.is_empty() {
            return Ok(serde_json::json!({
                "baseBytes": base_bytes,
                "bouncedBytes": 0u64,
                "samples": [],
            }));
        }
        let instance_id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let preview_dir = self.shell.data_root.join("renders").join(format!("preview-{}", std::process::id()));
        let mut outputs = render_export(&mut self.plugins.vst3, &instance_id, &plan, &preview_dir)?;
        self.apply_plugin_warnings();
        let mut plan_out = plan;
        let samples = decode_and_process_drum_outputs(&mut outputs, &mut plan_out, format, normalize, Some(&preview_dir), Some(&self.keysound.bounce_cancel))?;
        Ok(build_drum_vst_preview_json(&plan_out, base_bytes, &samples))
    }

    #[cfg(test)]
    pub(crate) fn render_drum_vst_to_wavs_with<F>(
        &mut self,
        mode: VelocityExportMode,
        render_export: F,
    ) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String>
    where
        F: FnOnce(&mut Vst3Manager, &str, &Vst3DrumExportPlan, &Path) -> Result<Vec<BounceOutput>, String>,
    {
        self.render_drum_vst_to_wavs_formatted(mode, bounce_plan::BounceAudioFormat::Wav16, false, render_export)
    }

    pub(crate) fn finish_rendered_drum_vst_samples(
        &mut self,
        plan: Vst3DrumExportPlan,
        outputs: Vec<BounceOutput>,
        hit_sources: Vec<DrumVstSource>,
        staged_samples: Vec<DrumVstProcessedSample>,
    ) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String> {
        let mut added_names: Vec<String> = Vec::with_capacity(staged_samples.len());
        let mut additions = Vec::with_capacity(staged_samples.len());
        {
            let d = self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
            for sample in staged_samples {
                if let Err(err) = d.pending.add(&sample.name, &sample.bytes) {
                    for added in &added_names {
                        d.pending.release(added);
                    }
                    return Err(err);
                }
                added_names.push(sample.name.clone());
                additions.push((sample.name, sample.clip));
            }
        }
        self.register_samples(additions, false);

        {
            let doc = self.doc_session.document.as_mut().expect("open document");
            let composer = &mut doc.composer;
            let mut selected = composer.selected.items().iter().cloned().collect::<Vec<_>>();
            composer.history.begin("Render VST3 drums");
            let _ = composer.history.edit(true, |hits| {
                let mut touched_virtual: HashSet<SampleIdentity> = HashSet::new();
                for assignment in &plan.assignments {
                    let (moment_idx, source_lane, orig_vol) = &hit_sources[assignment.hit_index];
                    let moment_id = dawsu_hitsounding::MomentId(*moment_idx);
                    // A file named after an osu! hitsound is played by its own custom index.
                    let target_lane = dawsu_hitsounding::rules::read_sample_file_name(&assignment.filename)
                        .filter(|_| matches!(source_lane, SampleIdentity::Standard { .. }))
                        .unwrap_or_else(|| SampleIdentity::File(assignment.filename.clone()));
                    if source_lane != &target_lane {
                        let orig_color = hits.hit_color(moment_id, source_lane).map(str::to_owned);
                        hits.remove_hit(moment_id, source_lane);
                        hits.add_hit_with_volume_and_color(moment_id, target_lane.clone(), *orig_vol, orig_color.as_deref());
                        if matches!(source_lane, SampleIdentity::File(name) if name.starts_with(VST_DRUM_LANE_PREFIX)) {
                            touched_virtual.insert(source_lane.clone());
                        }
                        for sel in &mut selected {
                            if sel.moment == *moment_idx && &sel.lane == source_lane {
                                sel.lane = target_lane.clone();
                            }
                        }
                    }
                }
                // Hide virtual VST3 lanes that now have 0 hits inside the same Undo transaction.
                for vlane in touched_virtual {
                    let still_used = hits.moments().iter().any(|m| m.has_hit(&vlane));
                    if !still_used {
                        hits.set_lane_hidden(&vlane, true);
                    }
                }
                Ok::<_, std::convert::Infallible>(())
            });
            composer.history.commit();
            composer.selected.replace(selected);
        }

        self.sync_audio();
        self.shell.status = format!(
            "Staged {} VST3 drum WAV {} and switched {} mapped {} onto lanes (written to mapset on Save).",
            outputs.len(),
            if outputs.len() == 1 { "file" } else { "files" },
            plan.assignments.len(),
            if plan.assignments.len() == 1 { "hit" } else { "hits" },
        );
        let layers = bounce_plan::drum_bounce_layer_summary(&plan);
        if !layers.is_empty() {
            self.shell.status.push_str(&format!(" Files: {layers}."));
        }
        self.bump_view_revision();
        Ok((plan, outputs))
    }

    pub(crate) fn render_drum_vst_to_wavs_formatted<F>(
        &mut self,
        mode: VelocityExportMode,
        format: bounce_plan::BounceAudioFormat,
        normalize: bool,
        render_export: F,
    ) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String>
    where
        F: FnOnce(&mut Vst3Manager, &str, &Vst3DrumExportPlan, &Path) -> Result<Vec<BounceOutput>, String>,
    {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before rendering drums.".into());
        }
        let (mut plan, hit_sources) = self.plan_drum_vst_render_with_sources(mode)?;
        if plan.jobs.is_empty() {
            return Err("No hits found on mapped VST3 drum lanes.".into());
        }
        let instance_id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let mapset_root = self.doc_session.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf)).ok_or("Map folder unavailable.")?;
        let staging_dir = self.shell.data_root.join("renders").join(pending::mapset_key(&mapset_root));
        let mut outputs = render_export(&mut self.plugins.vst3, &instance_id, &plan, &staging_dir)?;
        let staged_samples = decode_and_process_drum_outputs(&mut outputs, &mut plan, format, normalize, None, None)?;
        self.finish_rendered_drum_vst_samples(plan, outputs, hit_sources, staged_samples)
    }
}
