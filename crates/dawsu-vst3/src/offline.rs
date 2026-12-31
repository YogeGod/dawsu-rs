//! Standalone offline VST3 scanning and rendering helpers callable from background worker threads.

use crate::manager::Vst3Manager;
use crate::types::{
    AUTO_TRIM_MINUS_60_DBFS, BounceCancelToken, BounceOptions, BounceOutput, MidiPreviewNote, ScanSkip, Vst3DrumExportPlan, Vst3Error, Vst3ScanReport,
};
use crate::warnings::{PluginWarningQueue, SilenceCheck};
use dawsu_audio_instruments::bounce::{DEFAULT_TAIL_FADE_MS, relative_tail_threshold, trim_and_fade_tail};
use dawsu_audio_instruments::host::{HostSession, MidiEvent, ProcessTransport, RenderRequest, Vst3HostConfig};
use dawsu_audio_instruments::scanner::{Vst3Blacklist, discover_vst3_paths_in, resolve_vst3_binary, scan_plugin, try_scan_moduleinfo};
use std::path::{Path, PathBuf};

/// Lower offline silence-detection floor (`-80 dBFS`) so quiet cymbals keep full decay before normalization.
const OFFLINE_RENDER_FLOOR_MINUS_80_DBFS: f32 = 1e-4;

/// Executes every bounce job in `plan` into `out_dir` with explicit `-60 dBFS` `auto_trim`
/// and cooperative cancellation, removing all temp/WAV files created if cancelled or failed.
pub fn execute_vst3_drum_export_with_options<F>(
    plan: &Vst3DrumExportPlan,
    out_dir: &Path,
    sample_rate: u32,
    auto_trim: bool,
    cancel: Option<&BounceCancelToken>,
    mut render_raw: F,
) -> Result<Vec<BounceOutput>, Vst3Error>
where
    F: FnMut(Vec<MidiEvent>, &Path, &BounceOptions) -> Result<bool, Vst3Error>,
{
    std::fs::create_dir_all(out_dir).map_err(|err| Vst3Error::Bounce(format!("create output dir failed: {err}")))?;

    let options = BounceOptions { sample_rate, silence_threshold: if auto_trim { AUTO_TRIM_MINUS_60_DBFS } else { 0.0 }, ..BounceOptions::default() };
    let mut outputs = Vec::with_capacity(plan.jobs.len());
    let mut created_files: Vec<PathBuf> = Vec::new();
    let result = (|| -> Result<(), Vst3Error> {
        for job in &plan.jobs {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                return Err(Vst3Error::Bounce("Render cancelled.".into()));
            }
            let events = Vst3Manager::preview_note_to_midi_events(
                MidiPreviewNote { channel: 9, note: job.pitch, velocity: job.midi_velocity, duration_ms: 100 },
                sample_rate,
            )
            .to_vec();
            let raw_path = out_dir.join(format!(".{}.f32.tmp", job.filename));
            let wav_path = out_dir.join(&job.filename);
            created_files.push(raw_path.clone());
            let truncated = render_raw(events, &raw_path, &options)?;
            let raw_bytes = std::fs::read(&raw_path).map_err(|err| Vst3Error::Bounce(format!("read raw VST3 render failed: {err}")))?;
            let _ = std::fs::remove_file(&raw_path);
            let mut interleaved = Vec::with_capacity(raw_bytes.len() / 4);
            for chunk in raw_bytes.as_chunks::<4>().0 {
                interleaved.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
            created_files.push(wav_path.clone());
            let mut wav = Vst3Manager::bounce_audio_to_wav(&interleaved, &wav_path, &options)?;
            wav.truncated = truncated;
            outputs.push(wav);
        }
        Ok(())
    })();
    if result.is_err() {
        for path in created_files {
            let _ = std::fs::remove_file(path);
        }
    }
    result?;
    Ok(outputs)
}

pub fn scan_dirs_with_blacklist(
    host_exe_result: Result<PathBuf, Vst3Error>,
    dirs: &[PathBuf],
    mut blacklist: Vst3Blacklist,
) -> Result<(Vst3ScanReport, Vst3Blacklist, bool), Vst3Error> {
    let sidecar_available = host_exe_result.is_ok();
    let discovered_paths = discover_vst3_paths_in(dirs);
    if discovered_paths.is_empty() {
        return Ok((Vst3ScanReport { discovered_paths, plugins: Vec::new(), skipped: Vec::new(), blocked: Vec::new(), sidecar_available }, blacklist, false));
    }

    let mut plugins = Vec::new();
    let mut skipped = Vec::new();
    let mut blocked = Vec::new();
    let mut blacklist_dirty = false;

    for path in &discovered_paths {
        if resolve_vst3_binary(path).is_none() {
            skipped.push(ScanSkip { path: path.clone(), reason: "No compatible platform binary found in VST3 bundle.".to_string() });
            continue;
        }
        if let Some(entry) = blacklist.is_blocked(path) {
            blocked.push(ScanSkip { path: path.clone(), reason: entry.reason.clone() });
            continue;
        }
        if let Some(found) = try_scan_moduleinfo(path) {
            plugins.extend(found);
            continue;
        }
        let host_exe = host_exe_result.clone()?;
        match scan_plugin(&host_exe, path) {
            Ok(found) => plugins.extend(found),
            Err(err) => {
                let reason = err.to_string();
                blacklist.record_failure(path, reason.clone());
                blacklist_dirty = true;
                skipped.push(ScanSkip { path: path.clone(), reason });
            }
        }
    }
    Ok((Vst3ScanReport { discovered_paths, plugins, skipped, blocked, sidecar_available }, blacklist, blacklist_dirty))
}

#[allow(clippy::too_many_arguments)]
pub fn run_offline_drum_export(
    host_executable: PathBuf,
    shm_name: String,
    plugin_path: PathBuf,
    plugin_uid: Option<String>,
    state_b64: Option<String>,
    plan: &Vst3DrumExportPlan,
    out_dir: &Path,
    sample_rate: u32,
    auto_trim: bool,
    cancel: Option<&BounceCancelToken>,
    warnings: &PluginWarningQueue,
) -> Result<Vec<BounceOutput>, Vst3Error> {
    let config = Vst3HostConfig {
        host_executable,
        shm_name,
        parent_pid: std::process::id(),
        plugin_path,
        plugin_uid,
        offline: true,
        sample_rate_hz: if sample_rate > 0 { sample_rate } else { 44_100 },
    };
    let (mut session, mut silence) = warnings.spawn_offline(&config, state_b64.as_deref())?;
    let result = execute_vst3_drum_export_with_options(plan, out_dir, sample_rate, auto_trim, cancel, |events, raw_path, options| {
        let request = RenderRequest {
            out_path: raw_path.to_path_buf(),
            max_frames: options.max_frames,
            quiet_frames: options.quiet_frames,
            threshold: f64::from(if options.silence_threshold > 0.0 { options.silence_threshold } else { 1e-5 }),
            events,
        };
        session.render(&request).map(|rendered| silence.note(rendered).truncated).map_err(Vst3Error::from)
    });
    let _ = session.quit();
    silence.finish(result, &config.plugin_path, warnings)
}

#[allow(clippy::too_many_arguments)]
pub fn render_midi_batches_standalone(
    host_executable: PathBuf,
    shm_name: String,
    tmp_dir: PathBuf,
    plugin_path: PathBuf,
    plugin_uid: Option<String>,
    state_b64: Option<String>,
    batches: &[Vec<MidiEvent>],
    sample_rate: u32,
    cancel: Option<&BounceCancelToken>,
    warnings: &PluginWarningQueue,
) -> Result<Vec<Vec<f32>>, Vst3Error> {
    let config = Vst3HostConfig {
        host_executable,
        shm_name,
        parent_pid: std::process::id(),
        plugin_path,
        plugin_uid,
        offline: true,
        sample_rate_hz: if sample_rate > 0 { sample_rate } else { 44_100 },
    };
    let mut renderer = OfflineRenderer::open(config, state_b64.as_deref(), warnings)?;
    let result = renderer.render(&tmp_dir, batches, cancel);
    renderer.silence.finish(result, &renderer.config.plugin_path, warnings)
}

/// An offline host with the instrument and its settings loaded, for many renders: loading a large
/// kit takes far longer than rendering one of its sounds. Dropping it closes the host.
pub struct OfflineRenderer {
    session: HostSession<ProcessTransport>,
    silence: SilenceCheck,
    config: Vst3HostConfig,
}

impl OfflineRenderer {
    pub fn open(config: Vst3HostConfig, state_b64: Option<&str>, warnings: &PluginWarningQueue) -> Result<Self, Vst3Error> {
        let (session, silence) = warnings.spawn_offline(&config, state_b64)?;
        Ok(Self { session, silence, config })
    }

    /// One stereo clip per batch, without its silent tail. A silent clip is the caller's to report.
    pub fn render(&mut self, tmp_dir: &Path, batches: &[Vec<MidiEvent>], cancel: Option<&BounceCancelToken>) -> Result<Vec<Vec<f32>>, Vst3Error> {
        let _ = std::fs::create_dir_all(tmp_dir);
        let result = self.render_batches(tmp_dir, batches, cancel);
        let _ = std::fs::remove_dir_all(tmp_dir);
        result
    }

    fn render_batches(&mut self, tmp_dir: &Path, batches: &[Vec<MidiEvent>], cancel: Option<&BounceCancelToken>) -> Result<Vec<Vec<f32>>, Vst3Error> {
        let sample_rate = self.config.sample_rate_hz;
        let mut clips = Vec::with_capacity(batches.len());
        let sr = u64::from(sample_rate.max(8_000));
        for (idx, events) in batches.iter().enumerate() {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                return Err(Vst3Error::Bounce("Render cancelled.".into()));
            }
            let last_frame = events.iter().map(|e| e.frame).max().unwrap_or(0);
            let max_frames = (last_frame + sr * 6).max(sr * 10);
            let raw_path = tmp_dir.join(format!("clip-{idx}.f32.tmp"));
            let mut batch_events = events.clone();
            Vst3Manager::ensure_closed_midi_events(&mut batch_events);
            dawsu_audio_instruments::enforce_same_pitch_note_off_gap_frames(&mut batch_events, sr as u32);
            let request = RenderRequest {
                out_path: raw_path.clone(),
                max_frames,
                quiet_frames: sr / 2,
                threshold: f64::from(OFFLINE_RENDER_FLOOR_MINUS_80_DBFS),
                events: batch_events,
            };
            self.silence.note(self.session.render(&request)?);
            let raw_bytes = std::fs::read(&raw_path).map_err(|err| Vst3Error::Bounce(format!("read raw VST3 render failed: {err}")))?;
            let _ = std::fs::remove_file(&raw_path);
            let mut interleaved = Vec::with_capacity(raw_bytes.len() / 4);
            for chunk in raw_bytes.as_chunks::<4>().0 {
                interleaved.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
            let tail_threshold = relative_tail_threshold(&interleaved, AUTO_TRIM_MINUS_60_DBFS, OFFLINE_RENDER_FLOOR_MINUS_80_DBFS);
            let trimmed = trim_and_fade_tail(&interleaved, tail_threshold, sample_rate, DEFAULT_TAIL_FADE_MS);
            clips.push(trimmed);
        }
        Ok(clips)
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-vst3/unit/offline.rs"]
mod tests;
