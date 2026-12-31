//! Real-time audio callback renderer, command ring, spectrum tap, and benchmark harness.

use crate::AudioClip;
use crate::denormal;
use crate::dll::{AudioClockDll, ClockSnapshot, ClockSnapshotSlot, monotonic_rel_ns};
use crate::fx_graph::MixerFxGraph;
use crate::mixer::{LiveAudioSource, Mixer, Schedule, ScheduledSound};
use crate::ring::{SpscConsumer, SpscProducer, spsc_ring};
use crate::rt_thread;
use crate::telemetry::{AudioTelemetry, LISTEN_PROGRESS_IDLE, pack_f32_pair, pack_listen_progress, unpack_f32_pair, unpack_listen_progress};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

pub(crate) type Retired = Arc<OnceLock<Schedule>>;

pub(crate) const CMD_RING_CAPACITY: usize = 256;
/// Between two collections come at most a full command ring, one command that is being applied and
/// the one that is being sent. The next size that a ring can have holds them all.
pub(crate) const RETIRE_LIVE_CAPACITY: usize = CMD_RING_CAPACITY * 2;
pub(crate) const RETIRE_FX_CAPACITY: usize = CMD_RING_CAPACITY * 2;
const MAX_COMMANDS_PER_BUFFER: usize = 64;
const SPECTRUM_TAP_CAP: usize = 16_384;

#[doc(hidden)]
pub struct PreparedLoad {
    schedule: Schedule,
    slot: Retired,
}

pub(crate) enum Command {
    MeasureLoop(u64),
    Load(Schedule, Retired),
    SetLiveSource(Option<Box<dyn LiveAudioSource>>),
    SetKeysoundsLiveSource(Option<Box<dyn LiveAudioSource>>),
    SetFxGraph(Option<Box<MixerFxGraph>>),
    Play(bool, u64),
    Seek(f64, u64),
    Audition(Arc<AudioClip>, f32),
    StopAuditions,
    Listen(Option<Arc<AudioClip>>, f64, bool, u64),
    Gains(f32, f32),
    HitsoundGain(f32),
    Cycle(Option<(f64, f64)>),
    Offset(f64),
    KeepPitch(bool),
    SyncRateRatio(f64),
}

/// Lock-free mono sample tap fed by the real-time audio callback only when `enabled` is true.
pub struct SpectrumTap {
    enabled: AtomicBool,
    sample_rate: AtomicU32,
    consumer: Mutex<SpscConsumer<f32, SPECTRUM_TAP_CAP>>,
}

impl SpectrumTap {
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Relaxed)
    }

    /// Drains pending mono samples into `dst` (up to `max_samples`), returning `(count, sample_rate)`.
    pub fn drain_into(&self, dst: &mut Vec<f32>, max_samples: usize) -> (usize, u32) {
        let mut rx = self.consumer.lock().unwrap_or_else(|e| e.into_inner());
        let mut drained = 0usize;
        while drained < max_samples {
            let Some(sample) = rx.try_pop() else { break };
            dst.push(sample);
            drained += 1;
        }
        (drained, self.sample_rate())
    }
}

pub(crate) struct EngineHandles {
    pub(crate) history: Arc<crate::limiter_history::History>,
    pub(crate) cmd_tx: SpscProducer<Command, CMD_RING_CAPACITY>,
    pub(crate) retire_live_rx: SpscConsumer<Box<dyn LiveAudioSource>, RETIRE_LIVE_CAPACITY>,
    pub(crate) retire_fx_rx: SpscConsumer<Box<MixerFxGraph>, RETIRE_FX_CAPACITY>,
    pub(crate) telemetry: Arc<AudioTelemetry>,
    pub(crate) spectrum_tap: Arc<SpectrumTap>,
    pub(crate) clock_slot: Arc<ClockSnapshotSlot>,
}

pub(crate) fn build_render_parts(
    sample_rate: u32,
    channels: usize,
    rt_promotion: bool,
    telemetry: Option<Arc<AudioTelemetry>>,
) -> (StreamRender, EngineHandles) {
    let _ = monotonic_rel_ns(Instant::now());
    let (cmd_tx, cmd_rx) = spsc_ring::<Command, CMD_RING_CAPACITY>();
    let (retire_live_tx, retire_live_rx) = spsc_ring::<Box<dyn LiveAudioSource>, RETIRE_LIVE_CAPACITY>();
    let (retire_fx_tx, retire_fx_rx) = spsc_ring::<Box<MixerFxGraph>, RETIRE_FX_CAPACITY>();
    let (tap_tx, tap_rx) = spsc_ring::<f32, SPECTRUM_TAP_CAP>();
    let telemetry = telemetry.unwrap_or_else(|| Arc::new(AudioTelemetry::default()));
    let spectrum_tap = Arc::new(SpectrumTap { enabled: AtomicBool::new(false), sample_rate: AtomicU32::new(sample_rate.max(1)), consumer: Mutex::new(tap_rx) });
    let clock_slot = Arc::new(ClockSnapshotSlot::new());
    let render = StreamRender::new(
        sample_rate,
        channels,
        cmd_rx,
        retire_live_tx,
        retire_fx_tx,
        Arc::clone(&telemetry),
        Arc::clone(&spectrum_tap),
        tap_tx,
        Arc::clone(&clock_slot),
    )
    .with_rt_promotion(rt_promotion);
    let history = render.mixer.observer.history.clone();
    (render, EngineHandles { history, cmd_tx, retire_live_rx, retire_fx_rx, telemetry, spectrum_tap, clock_slot })
}

pub(crate) struct StreamRender {
    mixer: Mixer,
    receive: SpscConsumer<Command, CMD_RING_CAPACITY>,
    retire_live: SpscProducer<Box<dyn LiveAudioSource>, RETIRE_LIVE_CAPACITY>,
    retire_fx: SpscProducer<Box<MixerFxGraph>, RETIRE_FX_CAPACITY>,
    telemetry: Arc<AudioTelemetry>,
    spectrum_tap: Arc<SpectrumTap>,
    tap_tx: SpscProducer<f32, SPECTRUM_TAP_CAP>,
    clock_slot: Arc<ClockSnapshotSlot>,
    clock_dll: AudioClockDll,
    clock_generation: u64,
    applied_seq: u64,
    applied_listen_seq: u64,
    channels: usize,
    scratch: Vec<f32>,
    rt_promotion: bool,
    rt_promoted: bool,
    last_callback: Option<Instant>,
}

impl StreamRender {
    #[allow(clippy::too_many_arguments)]
    fn new(
        rate: u32,
        channels: usize,
        receive: SpscConsumer<Command, CMD_RING_CAPACITY>,
        retire_live: SpscProducer<Box<dyn LiveAudioSource>, RETIRE_LIVE_CAPACITY>,
        retire_fx: SpscProducer<Box<MixerFxGraph>, RETIRE_FX_CAPACITY>,
        telemetry: Arc<AudioTelemetry>,
        spectrum_tap: Arc<SpectrumTap>,
        tap_tx: SpscProducer<f32, SPECTRUM_TAP_CAP>,
        clock_slot: Arc<ClockSnapshotSlot>,
    ) -> Self {
        let channels = channels.max(1);
        telemetry.sample_rate.store(rate.max(1), Ordering::Relaxed);
        // Reused, frame-aligned scratch space. Callbacks never allocate sample buffers.
        let samples = (262144 / channels).max(1) * channels;
        Self {
            mixer: Mixer::new(rate),
            receive,
            retire_live,
            retire_fx,
            telemetry,
            spectrum_tap,
            tap_tx,
            clock_slot,
            clock_dll: AudioClockDll::new(0.1),
            clock_generation: 0,
            applied_seq: 0,
            applied_listen_seq: 0,
            channels,
            scratch: vec![0.0; samples],
            rt_promotion: false,
            rt_promoted: false,
            last_callback: None,
        }
    }

    fn with_rt_promotion(mut self, enabled: bool) -> Self {
        self.rt_promotion = enabled;
        self
    }

    pub(crate) fn fill<T: cpal::SizedSample + cpal::FromSample<f32>>(&mut self, out: &mut [T]) {
        let _denormal = denormal::DenormalGuard::enter();
        if self.rt_promotion && !self.rt_promoted {
            self.rt_promoted = true;
            rt_thread::promote_callback_thread();
        }
        let cb_now = Instant::now();
        let total_frames = out.len() / self.channels;
        if total_frames > 0 {
            let _ = self.telemetry.observed_buffer_frames.compare_exchange(0, total_frames as u32, Ordering::Relaxed, Ordering::Relaxed);
            if self.rt_promotion {
                let period_secs = total_frames as f64 / self.mixer.sample_rate.max(1) as f64;
                if period_secs >= 0.002
                    && let Some(prev) = self.last_callback
                    && cb_now.duration_since(prev).as_secs_f64() > period_secs * 1.8
                {
                    self.telemetry.underruns.fetch_add(1, Ordering::Relaxed);
                }
                self.last_callback = Some(cb_now);
            }
        }

        let mut reset_dll = false;
        for _ in 0..MAX_COMMANDS_PER_BUFFER {
            let Some(command) = self.receive.try_pop() else {
                break;
            };
            match &command {
                Command::MeasureLoop(_) => {}
                Command::Play(..) | Command::Seek(..) | Command::Audition(..) | Command::StopAuditions | Command::Listen(..) => self.mixer.observer.interrupt(),
                _ => self.mixer.observer.invalidate(),
            }
            match command {
                Command::MeasureLoop(id) => self.mixer.arm_limiter(id),
                Command::Load(schedule, slot) => {
                    let prev_speed = self.mixer.speed;
                    let old = schedule.swap_into(&mut self.mixer);
                    let _ = slot.set(old);
                    if (prev_speed - self.mixer.speed).abs() > 1e-6 {
                        reset_dll = true;
                    }
                }
                Command::SetLiveSource(source) => {
                    if let Some(old) = self.mixer.set_live_source(source) {
                        let _ = self.retire_live.try_push(old);
                    }
                }
                Command::SetKeysoundsLiveSource(source) => {
                    if let Some(old) = self.mixer.set_keysounds_live_source(source) {
                        let _ = self.retire_live.try_push(old);
                    }
                }
                Command::SetFxGraph(graph) => {
                    if let Some(old) = self.mixer.set_fx_graph(graph) {
                        let _ = self.retire_fx.try_push(old);
                    }
                }
                Command::Play(on, seq) => {
                    self.applied_seq = self.applied_seq.max(seq);
                    let was_playing = self.mixer.playing;
                    self.mixer.playing = on;
                    if !on {
                        self.mixer.sync_rate_ratio = 1.0;
                        self.mixer.stretcher.reset();
                    }
                    if on != was_playing {
                        reset_dll = true;
                    }
                    if on && !was_playing {
                        self.mixer.seek_fade_pos = 0;
                        self.mixer.seek_fade_active = true;
                    } else if !on && was_playing {
                        if let Some(source) = self.mixer.live_source.as_mut() {
                            source.reset();
                        }
                        if let Some(source) = self.mixer.keysound_live_source.as_mut() {
                            source.reset();
                        }
                        if let Some(graph) = self.mixer.fx_graph.as_mut() {
                            graph.reset();
                        }
                    }
                }
                Command::Seek(ms, seq) => {
                    self.applied_seq = self.applied_seq.max(seq);
                    self.mixer.seek(ms);
                    reset_dll = true;
                }
                Command::Audition(clip, gain) => self.mixer.audition(clip, gain),
                Command::StopAuditions => self.mixer.stop_auditions(),
                Command::Listen(clip, start_frame, looping, seq) => {
                    self.applied_listen_seq = self.applied_listen_seq.max(seq);
                    self.mixer.listen_from(clip, start_frame, looping);
                }
                Command::Gains(song, master) => {
                    self.mixer.song_gain = song;
                    self.mixer.master_gain = master;
                }
                Command::HitsoundGain(hitsound) => {
                    self.mixer.hitsound_gain = hitsound;
                }
                Command::Cycle(range) => self.mixer.cycle = range,
                Command::Offset(ms) => {
                    self.mixer.song_offset = ms;
                    self.mixer.stretcher.reset();
                }
                Command::KeepPitch(enabled) => {
                    if self.mixer.keep_pitch != enabled {
                        self.mixer.keep_pitch = enabled;
                        self.mixer.stretcher.reset();
                    }
                }
                Command::SyncRateRatio(ratio) => {
                    self.mixer.set_sync_rate_ratio(ratio);
                }
            }
        }

        let wraps_before = self.mixer.cycle_wraps;
        let song_pos_before = self.mixer.position_ms;
        let speed_for_dll = self.mixer.effective_speed();

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let mut sum_l2 = 0.0_f64;
        let mut sum_r2 = 0.0_f64;
        let mut sum_lr = 0.0_f64;
        let mut rendered_frames = 0_usize;
        self.mixer.song_peak = 0.0;
        self.mixer.hitsound_peak = 0.0;
        for chunk in out.chunks_mut(self.scratch.len()) {
            let buffer = &mut self.scratch[..chunk.len()];
            self.mixer.render(buffer, self.channels);
            for (sample, value) in chunk.iter_mut().zip(buffer.iter()) {
                *sample = T::from_sample(*value);
            }
            let tap_on = self.spectrum_tap.enabled.load(Ordering::Relaxed);
            for frame in buffer.chunks_exact(self.channels) {
                let l = frame[0];
                let r = if self.channels >= 2 { frame[1] } else { l };
                peak_l = peak_l.max(l.abs());
                peak_r = peak_r.max(r.abs());
                let lf = f64::from(l);
                let rf = f64::from(r);
                sum_l2 += lf * lf;
                sum_r2 += rf * rf;
                sum_lr += lf * rf;
                rendered_frames += 1;
                if tap_on {
                    let _ = self.tap_tx.try_push(0.5 * (l + r));
                }
            }
        }

        if self.mixer.cycle_wraps != wraps_before {
            reset_dll = true;
        }
        if reset_dll {
            self.clock_generation = self.clock_generation.wrapping_add(1);
            self.clock_dll.reset(self.clock_generation);
        }
        if total_frames > 0 {
            let anchor_song_ms = if self.mixer.playing {
                if self.mixer.cycle_wraps == wraps_before { song_pos_before } else { self.mixer.cycle.map_or(self.mixer.position_ms, |(l, _)| l) }
            } else {
                self.mixer.position_ms
            };
            let snap =
                self.clock_dll.update(monotonic_rel_ns(cb_now), total_frames as u32, self.mixer.sample_rate, anchor_song_ms, speed_for_dll, self.mixer.playing);
            self.clock_slot.store(snap);
        }
        let highest = peak_l.max(peak_r);
        self.telemetry.peak.store(highest.to_bits(), Ordering::Relaxed);
        self.telemetry.master_peak_lr.store(pack_f32_pair(peak_l, peak_r), Ordering::Relaxed);
        let frames_denom = rendered_frames.max(1) as f64;
        let rms_l = (sum_l2 / frames_denom).sqrt() as f32;
        let rms_r = (sum_r2 / frames_denom).sqrt() as f32;
        self.telemetry.master_rms_lr.store(pack_f32_pair(rms_l, rms_r), Ordering::Relaxed);
        let corr_denom = (sum_l2 * sum_r2).sqrt();
        let phase_corr = if corr_denom > 1e-12 { (sum_lr / corr_denom).clamp(-1.0, 1.0) as f32 } else { 0.0 };
        let phase_corr = if phase_corr.is_finite() { phase_corr } else { 0.0 };
        self.telemetry.phase_corr.store(phase_corr.to_bits(), Ordering::Relaxed);
        let bus_packed = pack_f32_pair(self.mixer.song_peak, self.mixer.hitsound_peak);
        self.telemetry.bus_peaks.store(bus_packed, Ordering::Relaxed);
        self.telemetry.pdc_latency_samples.store(self.mixer.pdc_latency_samples(), Ordering::Relaxed);
        self.telemetry.callback_samples.fetch_add(rendered_frames as u64, Ordering::Relaxed);
        self.telemetry.speed_bits.store(speed_for_dll.to_bits(), Ordering::Relaxed);

        let synced = self.applied_seq >= self.telemetry.command_seq.load(Ordering::Acquire);
        if synced {
            self.telemetry.position.store(self.mixer.position_ms.to_bits(), Ordering::Relaxed);
            self.telemetry.playing.store(self.mixer.playing, Ordering::Relaxed);
            self.telemetry.applied_seq.store(self.applied_seq, Ordering::Release);
        }
        if self.applied_listen_seq >= self.telemetry.listen_seq.load(Ordering::Acquire) {
            let packed = self.mixer.listen.as_ref().map_or(LISTEN_PROGRESS_IDLE, |v| {
                let pos_ms = v.frame * 1000.0 / f64::from(v.clip.sample_rate.max(1));
                pack_listen_progress(pos_ms, v.clip.duration_ms())
            });
            self.telemetry.listen_progress.store(packed, Ordering::Release);
        }
    }
}

#[doc(hidden)]
pub struct RtBenchHarness {
    handles: EngineHandles,
    retirements: Vec<Retired>,
    render: StreamRender,
}

impl RtBenchHarness {
    pub fn measure_loop(&mut self) -> crate::LimiterPass {
        let pass = self.handles.history.request();
        assert!(self.handles.cmd_tx.try_push(Command::MeasureLoop(pass.id())).is_ok());
        pass
    }
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let (render, handles) = build_render_parts(sample_rate, channels, false, None);
        Self { handles, retirements: Vec::with_capacity(16), render }
    }

    pub fn prepare_load(&mut self, song: Option<Arc<AudioClip>>, cues: Vec<ScheduledSound>, speed: f64) -> PreparedLoad {
        self.prepare_load_with_sample_speed(song, cues, speed, false)
    }

    pub fn prepare_load_with_sample_speed(&mut self, song: Option<Arc<AudioClip>>, cues: Vec<ScheduledSound>, speed: f64, match_speed: bool) -> PreparedLoad {
        let slot = Arc::new(OnceLock::new());
        self.retirements.push(slot.clone());
        PreparedLoad { schedule: Schedule::prepare_with_sample_speed(song, cues, speed, match_speed), slot }
    }

    pub fn push_prepared_load(&mut self, load: PreparedLoad) {
        let _ = self.handles.cmd_tx.try_push(Command::Load(load.schedule, load.slot));
    }

    pub fn play(&mut self, on: bool) {
        let seq = self.handles.telemetry.command_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.handles.cmd_tx.try_push(Command::Play(on, seq));
    }

    pub fn seek(&mut self, ms: f64) {
        let seq = self.handles.telemetry.command_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.handles.cmd_tx.try_push(Command::Seek(ms, seq));
    }

    pub fn cycle(&mut self, range: Option<(f64, f64)>) {
        let _ = self.handles.cmd_tx.try_push(Command::Cycle(range));
    }

    pub fn cycle_wraps(&self) -> u64 {
        self.render.mixer.cycle_wraps
    }

    pub fn keep_pitch(&mut self, on: bool) {
        let _ = self.handles.cmd_tx.try_push(Command::KeepPitch(on));
    }

    pub fn set_sync_rate_ratio(&mut self, ratio: f64) {
        let _ = self.handles.cmd_tx.try_push(Command::SyncRateRatio(ratio));
    }

    pub fn gains(&mut self, song: f32, master: f32) {
        let _ = self.handles.cmd_tx.try_push(Command::Gains(song.clamp(0.0, 1.0), master.clamp(0.0, 1.0)));
    }

    pub fn position_ms(&self) -> f64 {
        f64::from_bits(self.handles.telemetry.position.load(Ordering::Relaxed))
    }

    pub fn audible_song_ms(&self, now_ns: i64) -> Option<f64> {
        let snap = self.clock_snapshot()?;
        Some(snap.audible_song_ms(now_ns, self.handles.telemetry.output_latency_ms()))
    }

    pub fn audition(&mut self, clip: Arc<AudioClip>, gain: f32) {
        let _ = self.handles.cmd_tx.try_push(Command::Audition(clip, gain));
    }

    pub fn stop_auditions(&mut self) {
        let _ = self.handles.cmd_tx.try_push(Command::StopAuditions);
    }

    pub fn listen(&mut self, clip: Option<Arc<AudioClip>>) {
        let initial = clip.as_ref().map_or(LISTEN_PROGRESS_IDLE, |c| pack_listen_progress(0.0, c.duration_ms()));
        let seq = self.handles.telemetry.listen_seq.fetch_add(1, Ordering::AcqRel) + 1;
        self.handles.telemetry.listen_progress.store(initial, Ordering::Release);
        let _ = self.handles.cmd_tx.try_push(Command::Listen(clip, 0.0, false, seq));
    }

    pub fn listen_progress(&self) -> Option<(f64, f64)> {
        unpack_listen_progress(self.handles.telemetry.listen_progress.load(Ordering::Acquire))
    }

    pub fn set_live_source(&mut self, source: Option<Box<dyn LiveAudioSource>>) {
        let _ = self.handles.cmd_tx.try_push(Command::SetLiveSource(source));
    }

    pub fn set_keysounds_live_source(&mut self, source: Option<Box<dyn LiveAudioSource>>) {
        let _ = self.handles.cmd_tx.try_push(Command::SetKeysoundsLiveSource(source));
    }

    pub fn set_fx_graph(&mut self, graph: Option<Box<MixerFxGraph>>) {
        let _ = self.handles.cmd_tx.try_push(Command::SetFxGraph(graph));
    }

    pub fn fill(&mut self, out: &mut [f32]) {
        self.render.fill(out);
    }

    pub fn drain_retired(&mut self) {
        while self.handles.retire_live_rx.try_pop().is_some() {}
        while self.handles.retire_fx_rx.try_pop().is_some() {}
        self.retirements.clear();
    }

    pub fn pdc_latency_samples(&self) -> u32 {
        self.handles.telemetry.pdc_latency_samples.load(Ordering::Relaxed)
    }

    pub fn stereo_peaks(&self) -> (f32, f32) {
        unpack_f32_pair(self.handles.telemetry.master_peak_lr.load(Ordering::Relaxed))
    }

    pub fn stereo_rms(&self) -> (f32, f32) {
        unpack_f32_pair(self.handles.telemetry.master_rms_lr.load(Ordering::Relaxed))
    }

    pub fn phase_correlation(&self) -> f32 {
        f32::from_bits(self.handles.telemetry.phase_corr.load(Ordering::Relaxed))
    }

    pub fn spectrum_tap(&self) -> Arc<SpectrumTap> {
        Arc::clone(&self.handles.spectrum_tap)
    }

    pub fn set_spectrum_tap_enabled(&self, enabled: bool) {
        self.handles.spectrum_tap.set_enabled(enabled);
    }

    pub fn clock_snapshot(&self) -> Option<ClockSnapshot> {
        self.handles.clock_slot.load()
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio/unit/stream_render.rs"]
mod tests;
