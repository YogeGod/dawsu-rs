//! Real-time audio callback renderer, command ring, spectrum tap, and benchmark harness.

use crate::AudioClip;
use crate::denormal;
use crate::dll::{AudioClockDll, ClockSnapshot, ClockSnapshotSlot, monotonic_rel_ns};
use crate::fx_graph::MixerFxGraph;
use crate::mixer::{LiveAudioSource, Mixer, Schedule, ScheduledSound};
use crate::ring::{SpscConsumer, SpscProducer, spsc_ring};
use crate::rt_thread;
use crate::telemetry::{AudioTelemetry, LISTEN_PROGRESS_IDLE, pack_f32_pair, pack_listen_progress, unpack_f32_pair, unpack_listen_progress};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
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
    push_count: AtomicU64,
    consumer: Mutex<SpscConsumer<f32, SPECTRUM_TAP_CAP>>,
}

impl SpectrumTap {
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn push_count(&self) -> u64 {
        self.push_count.load(Ordering::Relaxed)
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
    let spectrum_tap = Arc::new(SpectrumTap {
        enabled: AtomicBool::new(false),
        sample_rate: AtomicU32::new(sample_rate.max(1)),
        push_count: AtomicU64::new(0),
        consumer: Mutex::new(tap_rx),
    });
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
    (render, EngineHandles { cmd_tx, retire_live_rx, retire_fx_rx, telemetry, spectrum_tap, clock_slot })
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
            match command {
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
            if tap_on {
                self.spectrum_tap.push_count.fetch_add((buffer.len() / self.channels) as u64, Ordering::Relaxed);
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
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let (render, handles) = build_render_parts(sample_rate, channels, false, None);
        Self { handles, retirements: Vec::with_capacity(16), render }
    }

    pub fn prepare_load(&mut self, song: Option<Arc<AudioClip>>, cues: Vec<ScheduledSound>, speed: f64) -> PreparedLoad {
        let slot = Arc::new(OnceLock::new());
        self.retirements.push(slot.clone());
        PreparedLoad { schedule: Schedule::prepare(song, cues, speed), slot }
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
mod tests {
    use super::*;
    use crate::telemetry::AudioTelemetryHandle;

    fn clip(value: f32, frames: usize) -> Arc<AudioClip> {
        Arc::new(AudioClip { samples: vec![value; frames * 2], channels: 2, sample_rate: 1000 })
    }

    #[test]
    fn shared_renderer_produces_native_stereo_pcm_and_updates_telemetry() {
        let (mut render, mut handles) = build_render_parts(48_000, 2, false, None);
        let send = &mut handles.cmd_tx;
        let telemetry = &handles.telemetry;
        assert!(send.try_push(Command::Seek(400.0, 1)).is_ok());
        assert!(send.try_push(Command::Audition(Arc::new(AudioClip { samples: vec![0.25; 2], channels: 1, sample_rate: 48_000 }), 1.0,)).is_ok());
        let mut pcm = [0_i16; 4];
        render.fill(&mut pcm);
        assert_eq!(pcm, [8192; 4]);
        assert_eq!(f32::from_bits(telemetry.peak.load(Ordering::Relaxed)), 0.25);
        assert_eq!(unpack_f32_pair(telemetry.master_peak_lr.load(Ordering::Relaxed)), (0.25, 0.25));
        assert_eq!(unpack_f32_pair(telemetry.master_rms_lr.load(Ordering::Relaxed)), (0.25, 0.25));
        assert!((f32::from_bits(telemetry.phase_corr.load(Ordering::Relaxed)) - 1.0).abs() < 1e-6);
        assert_eq!(f64::from_bits(telemetry.position.load(Ordering::Relaxed)), 400.0);
    }

    #[test]
    fn listen_progress_is_seeded_immediately_advances_monotonically_and_clears_on_stop_or_end() {
        let mut harness = RtBenchHarness::new(1000, 2);
        assert_eq!(harness.listen_progress(), None);

        // Pre-fill immediacy: seeded before first callback runs.
        harness.listen(Some(clip(0.5, 100)));
        assert_eq!(harness.listen_progress(), Some((0.0, 100.0)));

        let mut buf = vec![0.0f32; 40 * 2];
        harness.fill(&mut buf);
        let (pos1, dur1) = harness.listen_progress().expect("still playing at 40 ms");
        assert!((pos1 - 40.0).abs() < 0.1 && (dur1 - 100.0).abs() < 0.1, "got ({pos1}, {dur1})");

        harness.fill(&mut buf);
        let (pos2, dur2) = harness.listen_progress().expect("still playing at 80 ms");
        assert!(pos2 > pos1 && (pos2 - 80.0).abs() < 0.1 && (dur2 - 100.0).abs() < 0.1);

        // Pre-fill stop immediacy: clears before next callback.
        harness.listen(None);
        assert_eq!(harness.listen_progress(), None);
        harness.fill(&mut buf);
        assert_eq!(harness.listen_progress(), None);

        // Natural end clears to None after clip finishes.
        harness.listen(Some(clip(0.25, 30)));
        assert_eq!(harness.listen_progress(), Some((0.0, 30.0)));
        harness.fill(&mut buf);
        assert_eq!(harness.listen_progress(), None);
    }

    #[test]
    fn stream_render_swaps_and_retires_live_source_without_audio_thread_drop() {
        struct ConstantLiveSource {
            left_value: f32,
            right_value: f32,
            last_sample_rate: Arc<AtomicU32>,
            last_playing: Arc<AtomicBool>,
        }

        impl LiveAudioSource for ConstantLiveSource {
            fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool) {
                self.last_sample_rate.store(sample_rate, Ordering::Relaxed);
                self.last_playing.store(is_playing, Ordering::Relaxed);
                left.fill(self.left_value);
                right.fill(self.right_value);
            }
        }

        let (mut render, mut handles) = build_render_parts(48_000, 2, false, None);
        let send = &mut handles.cmd_tx;
        let retire_live_rx = &mut handles.retire_live_rx;
        let telemetry = &handles.telemetry;

        assert!(
            send.try_push(Command::SetLiveSource(Some(Box::new(ConstantLiveSource {
                left_value: 0.5,
                right_value: 0.5,
                last_sample_rate: Arc::new(AtomicU32::new(0)),
                last_playing: Arc::new(AtomicBool::new(false)),
            }))))
            .is_ok()
        );

        let mut pcm = [0_i16; 8];
        render.fill(&mut pcm);
        assert!(retire_live_rx.try_pop().is_none());
        assert_eq!(f32::from_bits(telemetry.peak.load(Ordering::Relaxed)), 0.5);

        // Replacing with None hands the previous source back over the retirement ring.
        assert!(send.try_push(Command::SetLiveSource(None)).is_ok());
        render.fill(&mut pcm);
        assert!(retire_live_rx.try_pop().is_some());
        assert!(retire_live_rx.try_pop().is_none());
    }

    #[test]
    fn spectrum_tap_zero_pushes_when_disabled_and_phase_corr_negative_one_on_inverted_tone() {
        struct InvertedTone;
        impl LiveAudioSource for InvertedTone {
            fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _rate: u32, _playing: bool) {
                for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                    let s = (i as f32 * 0.1).sin() * 0.5;
                    *l = s;
                    *r = -s;
                }
            }
        }
        let mut harness = RtBenchHarness::new(48_000, 2);
        harness.set_live_source(Some(Box::new(InvertedTone)));
        harness.play(true);
        let mut out = vec![0.0_f32; 512 * 2];
        for _ in 0..4 {
            harness.fill(&mut out);
        }
        assert_eq!(harness.spectrum_tap().push_count(), 0);
        assert!(harness.phase_correlation() <= -0.99, "phase={}", harness.phase_correlation());

        harness.set_spectrum_tap_enabled(true);
        harness.fill(&mut out);
        assert_eq!(harness.spectrum_tap().push_count(), 512);
        let mut drained = Vec::new();
        let (n, sr) = harness.spectrum_tap().drain_into(&mut drained, 1024);
        assert_eq!((n, sr), (512, 48_000));
        // Inverted L + (-L) sums cleanly to zero mono signal.
        assert!(drained.iter().all(|v| v.abs() < 1e-6));
    }

    #[test]
    fn stop_auditions_immediately_silences_active_preview_voices() {
        let mut engine = RtBenchHarness::new(48_000, 2);
        let clip = Arc::new(AudioClip { samples: vec![0.5; 4800], channels: 1, sample_rate: 48_000 });
        engine.audition(clip, 1.0);
        let mut before = vec![0.0f32; 128];
        engine.fill(&mut before);
        assert!(before.iter().any(|&s| s.abs() > 0.1), "audition voice must emit audio before stop_auditions");
        engine.stop_auditions();
        let mut after = vec![0.0f32; 128];
        engine.fill(&mut after);
        assert!(after.iter().all(|&s| s.abs() < 1e-6), "stop_auditions must immediately silence active audition voices");
    }

    #[test]
    fn song_and_hitsound_impulses_align_to_exact_zero_sample_offset_and_monotonic_counter() {
        let rate = 48_000u32;
        let impulse_frame = 480usize; // 10.0 ms at 48 kHz
        let mut song_samples = vec![0.0f32; 2400];
        song_samples[impulse_frame] = 0.4;
        let song = Arc::new(AudioClip { samples: song_samples, channels: 1, sample_rate: rate });
        let hit = Arc::new(AudioClip { samples: vec![0.3, 0.0, 0.0, 0.0], channels: 1, sample_rate: rate });
        let cue = ScheduledSound { at_ms: 10.0, end_ms: None, clip: hit, gain: 1.0, strip_id: 0, shape: Default::default() };

        let mut engine = RtBenchHarness::new(rate, 2);
        let load = engine.prepare_load(Some(song), vec![cue], 1.0);
        engine.push_prepared_load(load);
        engine.seek(0.0);
        engine.play(true);

        let mut buf = vec![0.0f32; 960 * 2]; // 20 ms stereo
        engine.fill(&mut buf);

        let left_at_10ms = buf[impulse_frame * 2];
        assert!((left_at_10ms - 0.7).abs() < 0.02, "song (0.4) + hitsound (0.3) must sum at exact 0-sample offset (got {left_at_10ms})");
        let handle = AudioTelemetryHandle(Arc::clone(&engine.handles.telemetry));
        assert_eq!(handle.callback_samples(), 960);
        // Visual playhead subtracts the 20 ms hardware buffer (960 frames) while playing.
        assert!((handle.position_ms() - 20.0).abs() < 1e-3);
        assert!(handle.visual_position_ms() < 1e-3);

        engine.fill(&mut buf);
        assert_eq!(handle.callback_samples(), 1920);
        assert!((handle.position_ms() - 40.0).abs() < 1e-3);
        assert!((handle.visual_position_ms() - 20.0).abs() < 1e-3);

        // Seeking while playing must not jump the visual playhead backwards before the next callback.
        engine.seek(500.0);
        engine.handles.telemetry.position.store(500.0_f64.to_bits(), Ordering::Release);
        assert!((handle.visual_position_ms() - 500.0).abs() < 1e-3);
        engine.fill(&mut buf);
        assert!((handle.position_ms() - 520.0).abs() < 1e-3);
        assert!((handle.visual_position_ms() - 500.0).abs() < 1e-3);
    }

    #[test]
    fn pause_without_seek_returns_normal_speed_to_the_unstretched_path() {
        let mut engine = RtBenchHarness::new(48_000, 2);
        let load = engine.prepare_load(Some(clip(0.25, 4_000)), Vec::new(), 1.0);
        engine.push_prepared_load(load);
        engine.keep_pitch(true);
        engine.play(true);
        engine.set_sync_rate_ratio(1.01);
        let mut buf = [0.0f32; 960];
        engine.fill(&mut buf);
        assert!(engine.render.mixer.stretcher.is_primed());
        engine.set_sync_rate_ratio(1.0);
        engine.fill(&mut buf);
        assert!(engine.render.mixer.stretcher.is_primed(), "stay continuous across 1x while playing");
        engine.play(false);
        engine.fill(&mut buf);
        engine.play(true);
        engine.fill(&mut buf);
        assert!(!engine.render.mixer.stretcher.is_primed(), "pause must release the stretcher without a seek");
    }

    #[test]
    fn sync_rate_ratio_command_trims_advance_clamps_preserves_dll_generation_and_resets_on_stop() {
        let rate = 48_000u32;
        let frames = 480usize; // 10.0 ms at 48 kHz
        let mut buf = vec![0.0_f32; frames * 2];

        let mut engine = RtBenchHarness::new(rate, 2);
        engine.seek(1000.0);
        engine.play(true);
        engine.fill(&mut buf);
        let pos_after_nominal = engine.position_ms();
        assert!((pos_after_nominal - 1010.0).abs() < 1e-6, "got {pos_after_nominal}");
        let snap_initial = engine.clock_snapshot().expect("snapshot published");
        let gen_before = snap_initial.generation;
        assert!((snap_initial.speed - 1.0).abs() < 1e-9);

        // +2% sync rate ratio advances 2% faster (10.2 ms) WITHOUT bumping DLL generation.
        engine.set_sync_rate_ratio(1.02);
        engine.fill(&mut buf);
        let delta_fast = engine.position_ms() - pos_after_nominal;
        assert!((delta_fast - 10.2).abs() < 1e-6, "expected 10.2 ms advance at 1.02x, got {delta_fast}");
        let snap_fast = engine.clock_snapshot().expect("snapshot published");
        assert_eq!(snap_fast.generation, gen_before, "SyncRateRatio must not reset DLL generation");
        assert!((snap_fast.speed - 1.02).abs() < 1e-9, "DLL snapshot must publish effective speed");

        // Audible song time subtracts output latency scaled by effective speed.
        let audible = engine.audible_song_ms(snap_fast.anchor_instant_ns).expect("audible_song_ms available");
        let expected_audible = (snap_fast.anchor_song_ms - 10.0 * 1.02).max(0.0);
        assert!((audible - expected_audible).abs() < 1e-4, "expected {expected_audible}, got {audible}");

        // Clamping: NaN -> 1.0, 5.0 -> 1.02, 0.1 -> 0.98, +Inf -> 1.0.
        for (input, expected_delta) in [(f64::NAN, 10.0), (5.0, 10.2), (0.1, 9.8), (f64::INFINITY, 10.0)] {
            let before = engine.position_ms();
            engine.set_sync_rate_ratio(input);
            engine.fill(&mut buf);
            let delta = engine.position_ms() - before;
            assert!((delta - expected_delta).abs() < 1e-6, "input {input:?}: expected delta {expected_delta}, got {delta}");
            assert_eq!(engine.clock_snapshot().unwrap().generation, gen_before, "clamped SyncRateRatio({input:?}) must not reset DLL generation");
        }

        // Stopping playback (Play(false)) resets sync_rate_ratio back to 1.0.
        engine.set_sync_rate_ratio(1.02);
        engine.fill(&mut buf);
        engine.play(false);
        engine.fill(&mut buf);
        let stopped_pos = engine.position_ms();
        engine.play(true);
        engine.fill(&mut buf);
        let resumed_delta = engine.position_ms() - stopped_pos;
        assert!((resumed_delta - 10.0).abs() < 1e-6, "stop must reset sync_rate_ratio to 1.0, got delta {resumed_delta}");
        assert!((engine.clock_snapshot().unwrap().speed - 1.0).abs() < 1e-9);
    }

    #[test]
    fn many_quick_instrument_changes_end_no_instrument_on_the_audio_thread() {
        struct Noted(Arc<AtomicU32>);
        impl LiveAudioSource for Noted {
            fn process_block(&mut self, _left: &mut [f32], _right: &mut [f32], _rate: u32, _playing: bool) {}
        }
        impl Drop for Noted {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let ended = Arc::new(AtomicU32::new(0));
        let mut engine = RtBenchHarness::new(48_000, 2);
        for _ in 0..200 {
            engine.set_live_source(Some(Box::new(Noted(Arc::clone(&ended)))));
        }
        engine.set_live_source(None);
        // Each buffer takes 64 commands at most.
        for _ in 0..4 {
            engine.fill(&mut [0.0; 32]);
        }
        assert_eq!(ended.load(Ordering::Relaxed), 0, "instruments that ended on the audio thread");
        engine.drain_retired();
        assert_eq!(ended.load(Ordering::Relaxed), 200, "all are collected");
    }
}
