//! High-level audio output engine, transport/command submission, and off-thread retirement.

use crate::AudioClip;
#[cfg(windows)]
use crate::directsound;
use crate::dll::{ClockSnapshot, ClockSnapshotSlot};
use crate::fx_graph::MixerFxGraph;
use crate::mixer::{LiveAudioSource, Schedule, ScheduledSound};
#[cfg(windows)]
use crate::mme;
#[cfg(windows)]
use crate::output::NATIVE_SAMPLE_RATE;
#[cfg(all(windows, feature = "asio-local"))]
use crate::output::registered_asio_devices;
use crate::output::{
    OutputBackend, OutputDevice, OutputStream, UNSUPPORTED_SAMPLE_FORMAT, buffer_request, output_name, stream, system_devices, system_host, validate_buffer_ms,
};
use crate::ring::{SpscConsumer, SpscProducer};
use crate::stream_render::{CMD_RING_CAPACITY, Command, RETIRE_FX_CAPACITY, RETIRE_LIVE_CAPACITY, Retired, SpectrumTap, build_render_parts};
use crate::stretcher::clamp_sync_rate_ratio;
use crate::telemetry::{AudioTelemetry, AudioTelemetryHandle, LISTEN_PROGRESS_IDLE, pack_listen_progress, unpack_listen_progress};
#[cfg(windows)]
use crate::wasapi_low_latency;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The caller's side of Listen. A Listen clip can be a whole song, so the audio thread never holds
/// its last handle: the slot keeps one until the audio thread lets go, then frees it on the caller's
/// thread in [`ListenSlot::collect`].
type ListenState = (Option<Arc<AudioClip>>, Vec<Arc<AudioClip>>);

#[derive(Default)]
struct ListenSlot(Mutex<ListenState>);

impl ListenSlot {
    /// Makes `clip` the current one and returns the handle to send to the audio thread.
    fn start(&self, clip: Option<Arc<AudioClip>>) -> Option<Arc<AudioClip>> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(old) = std::mem::replace(&mut slot.0, clip.clone()) {
            slot.1.push(old);
        }
        // The current clip has its handle in `slot.0`; a second one here would keep both alive.
        slot.1.retain(|old| Arc::strong_count(old) > 1 && clip.as_ref().is_none_or(|new| !Arc::ptr_eq(old, new)));
        clip
    }

    /// Whether the slot keeps `clip` already.
    fn holds(&self, clip: &Arc<AudioClip>) -> bool {
        let slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        slot.0.iter().chain(&slot.1).any(|held| Arc::ptr_eq(held, clip))
    }

    /// Whether the audio thread still holds (or is about to receive) the current clip.
    fn is_listening(&self) -> bool {
        let slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        slot.0.as_ref().is_some_and(|clip| Arc::strong_count(clip) > 1)
    }

    /// Frees the clips the audio thread let go of; true while one is still held there.
    fn collect(&self) -> bool {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        slot.1.retain(|clip| Arc::strong_count(clip) > 1);
        if slot.0.as_ref().is_some_and(|clip| Arc::strong_count(clip) == 1) {
            slot.0 = None;
        }
        slot.0.is_some() || !slot.1.is_empty()
    }
}

/// Frees what only this list still holds; true while the audio thread holds something of it.
fn collect_retired<T>(slots: &mut Vec<Arc<T>>) -> bool {
    slots.retain(|slot| Arc::strong_count(slot) > 1);
    !slots.is_empty()
}

/// Keeps each clip of Audition and Listen until the audio thread has let go of it. One handle for each
/// clip in both together: a second one would look like that of the audio thread.
#[derive(Default)]
struct Heard {
    listen: ListenSlot,
    auditions: Mutex<Vec<Arc<AudioClip>>>,
}

impl Heard {
    fn audition(&self, clip: &Arc<AudioClip>) {
        let mut auditions = self.auditions.lock().unwrap_or_else(|e| e.into_inner());
        collect_retired(&mut auditions);
        if !self.listen.holds(clip) && !auditions.iter().any(|held| Arc::ptr_eq(held, clip)) {
            auditions.push(clip.clone());
        }
    }

    /// Makes `clip` the one that Listen plays and returns the handle to send to the audio thread.
    fn listen(&self, clip: Option<Arc<AudioClip>>) -> Option<Arc<AudioClip>> {
        let clip = self.listen.start(clip);
        if let Some(new) = &clip {
            self.auditions.lock().unwrap_or_else(|e| e.into_inner()).retain(|held| !Arc::ptr_eq(held, new));
        }
        clip
    }

    /// Frees the clips the audio thread let go of; true while one is still held there.
    fn collect(&self) -> bool {
        let listening = self.listen.collect();
        collect_retired(&mut self.auditions.lock().unwrap_or_else(|e| e.into_inner())) || listening
    }
}

pub struct AudioEngine {
    _stream: OutputStream,
    backend: OutputBackend,
    sample_rate: u32,
    effective_buffer_ms: Option<u32>,
    cmd_tx: Mutex<SpscProducer<Command, CMD_RING_CAPACITY>>,
    retirements: Mutex<Vec<Retired>>,
    retired_live_sources: Mutex<SpscConsumer<Box<dyn LiveAudioSource>, RETIRE_LIVE_CAPACITY>>,
    retired_fx_graphs: Mutex<SpscConsumer<Box<MixerFxGraph>, RETIRE_FX_CAPACITY>>,
    heard: Heard,
    telemetry: Arc<AudioTelemetry>,
    history: Arc<crate::limiter_history::History>,
    spectrum_tap: Arc<SpectrumTap>,
    clock_slot: Arc<ClockSnapshotSlot>,
    pub errors: Arc<AtomicU64>,
    pub device_name: String,
    device_id: Option<String>,
}

impl AudioEngine {
    pub fn open(device_name: Option<&str>) -> Result<Self, String> {
        Self::open_with_buffer(device_name, None)
    }

    /// Requests a device buffer in milliseconds. The host chooses the actual callback size.
    pub fn open_with_buffer(device_name: Option<&str>, buffer_ms: Option<u32>) -> Result<Self, String> {
        Self::open_system(device_name, None, buffer_ms)
    }

    pub fn open_output(backend: OutputBackend, device_id: Option<&str>, buffer_ms: Option<u32>) -> Result<Self, String> {
        if backend == OutputBackend::System {
            return Self::open_system(None, device_id, buffer_ms);
        }
        if backend == OutputBackend::Asio {
            #[cfg(all(windows, feature = "asio-local"))]
            {
                let id = device_id.ok_or("Choose an ASIO driver")?;
                if !registered_asio_devices().iter().any(|device| device.id == id) {
                    return Err("Selected ASIO driver is unavailable".into());
                }
                let host = cpal::host_from_id(cpal::HostId::Asio).map_err(|error| error.to_string())?;
                return Self::open_cpal(backend, host, None, Some(id), buffer_ms);
            }
            #[cfg(not(all(windows, feature = "asio-local")))]
            return Err("ASIO is unavailable in this build".into());
        }
        #[cfg(windows)]
        {
            if let Some(ms) = buffer_ms {
                validate_buffer_ms(backend, ms)?;
            }
            let errors = Arc::new(AtomicU64::new(0));
            let (mut state, handles) = build_render_parts(NATIVE_SAMPLE_RATE, 2, false, None);
            let render = move |out: &mut [i16]| state.fill(out);
            let stream = match backend {
                OutputBackend::Mme => mme::open(device_id, buffer_ms, render, errors.clone()),
                OutputBackend::DirectSound => directsound::open(device_id, buffer_ms, render, errors.clone()),
                OutputBackend::System | OutputBackend::Asio => unreachable!("CPAL output opened above"),
            }?;
            handles.telemetry.set_observed_buffer_ms(stream.buffer_ms, NATIVE_SAMPLE_RATE);
            Ok(Self {
                backend,
                sample_rate: NATIVE_SAMPLE_RATE,
                effective_buffer_ms: Some(stream.buffer_ms),
                device_name: stream.name.clone(),
                device_id: device_id.map(str::to_owned),
                _stream: OutputStream::Native { _stream: stream },
                cmd_tx: Mutex::new(handles.cmd_tx),
                retirements: Mutex::new(Vec::new()),
                retired_live_sources: Mutex::new(handles.retire_live_rx),
                retired_fx_graphs: Mutex::new(handles.retire_fx_rx),
                heard: Heard::default(),
                telemetry: handles.telemetry,
                history: handles.history,
                spectrum_tap: handles.spectrum_tap,
                clock_slot: handles.clock_slot,
                errors,
            })
        }
        #[cfg(not(windows))]
        Err(format!("{} output is available only on Windows", backend.label()))
    }

    fn open_system(device_name: Option<&str>, device_id: Option<&str>, buffer_ms: Option<u32>) -> Result<Self, String> {
        if let Some(ms) = buffer_ms {
            validate_buffer_ms(OutputBackend::System, ms)?;
        }
        #[cfg(windows)]
        if let Ok(engine) = Self::open_wasapi_low_latency(device_name, device_id, buffer_ms) {
            return Ok(engine);
        }
        Self::open_cpal(OutputBackend::System, system_host(device_name, device_id)?, device_name, device_id, buffer_ms)
    }

    #[cfg(windows)]
    fn open_wasapi_low_latency(device_name: Option<&str>, device_id: Option<&str>, buffer_ms: Option<u32>) -> Result<Self, String> {
        let errors = Arc::new(AtomicU64::new(0));
        let telemetry = Arc::new(AudioTelemetry::default());
        let opened = wasapi_low_latency::open(device_name, device_id, buffer_ms, Arc::clone(&errors), Arc::clone(&telemetry), {
            let telemetry_for_render = Arc::clone(&telemetry);
            move |sample_rate, channels| build_render_parts(sample_rate, channels, true, Some(telemetry_for_render))
        })?;
        let effective_ms = opened.stream.buffer_ms;
        let device_name_out = opened.stream.name.clone();
        Ok(Self {
            _stream: OutputStream::Native { _stream: opened.stream },
            backend: OutputBackend::System,
            sample_rate: opened.sample_rate,
            effective_buffer_ms: Some(effective_ms),
            cmd_tx: Mutex::new(opened.payload.cmd_tx),
            retirements: Mutex::new(Vec::new()),
            retired_live_sources: Mutex::new(opened.payload.retire_live_rx),
            retired_fx_graphs: Mutex::new(opened.payload.retire_fx_rx),
            heard: Heard::default(),
            telemetry,
            history: opened.payload.history,
            spectrum_tap: opened.payload.spectrum_tap,
            clock_slot: opened.payload.clock_slot,
            errors,
            device_name: device_name_out,
            device_id: opened.device_id,
        })
    }

    pub fn output_devices(backend: OutputBackend) -> Result<Vec<OutputDevice>, String> {
        match backend {
            OutputBackend::System => system_devices(),
            OutputBackend::Asio => {
                #[cfg(all(windows, feature = "asio-local"))]
                return Ok(registered_asio_devices());
                #[cfg(not(all(windows, feature = "asio-local")))]
                return Err("ASIO is unavailable in this build".into());
            }
            #[cfg(windows)]
            OutputBackend::Mme => mme::devices(),
            #[cfg(windows)]
            OutputBackend::DirectSound => directsound::devices(),
            #[cfg(not(windows))]
            other => Err(format!("{} output is available only on Windows", other.label())),
        }
    }

    pub fn backend(&self) -> OutputBackend {
        self.backend
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn effective_buffer_ms(&self) -> Option<u32> {
        if let Some(ms) = self.effective_buffer_ms {
            return Some(ms);
        }
        let observed = self.telemetry.observed_buffer_frames.load(Ordering::Relaxed);
        (observed > 0 && self.sample_rate > 0)
            .then(|| ((u64::from(observed) * 1000 + u64::from(self.sample_rate) / 2) / u64::from(self.sample_rate)).max(1) as u32)
    }

    pub fn device_id(&self) -> Option<&str> {
        self.device_id.as_deref()
    }

    fn open_cpal(backend: OutputBackend, host: cpal::Host, device_name: Option<&str>, device_id: Option<&str>, buffer_ms: Option<u32>) -> Result<Self, String> {
        if let Some(ms) = buffer_ms {
            validate_buffer_ms(backend, ms)?;
        }
        let device = if let Some(id) = device_id {
            let id = id.parse::<cpal::DeviceId>().map_err(|error| error.to_string())?;
            host.device_by_id(&id).ok_or("Selected output device is unavailable")?
        } else if let Some(name) = device_name {
            host.output_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.description().is_ok_and(|desc| output_name(host.id(), desc.name()) == name))
                .ok_or("Selected output device is unavailable")?
        } else {
            host.default_output_device().ok_or("No audio output device is available")?
        };
        let name = device.description().map(|d| output_name(host.id(), d.name())).unwrap_or_else(|_| "Audio output".into());
        let device_id = device.id().ok().map(|id| id.to_string());
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        let mut config = supported.config();
        let sample_rate = config.sample_rate;
        if sample_rate == 0 || config.channels == 0 {
            return Err("Audio output reported zero sample rate or channel count.".into());
        }
        let mut fixed_buffer_ms = None;
        if let Some(ms) = buffer_ms {
            let req = buffer_request(backend, ms, sample_rate, supported.buffer_size())?;
            if let cpal::BufferSize::Fixed(frames) = req {
                fixed_buffer_ms = Some(((u64::from(frames) * 1000 + u64::from(sample_rate.max(1)) / 2) / u64::from(sample_rate.max(1))).max(1) as u32);
            }
            config.buffer_size = req;
        }
        let errors = Arc::new(AtomicU64::new(0));
        let (render, handles) = build_render_parts(sample_rate, config.channels as usize, true, None);
        let telemetry = Arc::clone(&handles.telemetry);
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => stream::<f32>(&device, config, render, telemetry, errors.clone()),
            cpal::SampleFormat::F64 => stream::<f64>(&device, config, render, telemetry, errors.clone()),
            cpal::SampleFormat::I16 => stream::<i16>(&device, config, render, telemetry, errors.clone()),
            cpal::SampleFormat::I24 => stream::<cpal::I24>(&device, config, render, telemetry, errors.clone()),
            cpal::SampleFormat::I32 => stream::<i32>(&device, config, render, telemetry, errors.clone()),
            cpal::SampleFormat::U16 => stream::<u16>(&device, config, render, telemetry, errors.clone()),
            _ => return Err(UNSUPPORTED_SAMPLE_FORMAT.into()),
        }?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            _stream: OutputStream::System { _stream: stream },
            backend,
            sample_rate,
            effective_buffer_ms: fixed_buffer_ms,
            retirements: Mutex::new(Vec::new()),
            retired_live_sources: Mutex::new(handles.retire_live_rx),
            retired_fx_graphs: Mutex::new(handles.retire_fx_rx),
            heard: Heard::default(),
            cmd_tx: Mutex::new(handles.cmd_tx),
            telemetry: handles.telemetry,
            history: handles.history,
            spectrum_tap: handles.spectrum_tap,
            clock_slot: handles.clock_slot,
            errors,
            device_name: name,
            device_id,
        })
    }

    fn drain_retired_live_sources(&self) {
        let mut live_rx = self.retired_live_sources.lock().unwrap_or_else(|e| e.into_inner());
        while live_rx.try_pop().is_some() {}
        let mut fx_rx = self.retired_fx_graphs.lock().unwrap_or_else(|e| e.into_inner());
        while fx_rx.try_pop().is_some() {}
    }

    fn send_command(&self, cmd: Command, critical: bool) {
        if !self.is_stream_alive() {
            return;
        }
        send_command_with_retry(&self.cmd_tx, &self.retired_live_sources, &self.retired_fx_graphs, cmd, critical);
    }

    fn send_sequenced_command(&self, build: impl Fn(u64) -> Command, on_commit: impl FnOnce()) -> bool {
        if !self.is_stream_alive() {
            return false;
        }
        send_sequenced_command_with_retry(&self.cmd_tx, &self.retired_live_sources, &self.retired_fx_graphs, &self.telemetry.command_seq, build, on_commit)
    }

    pub fn devices() -> Vec<String> {
        system_devices().unwrap_or_default().into_iter().map(|device| device.name).collect()
    }

    pub fn load(&self, song: Option<Arc<AudioClip>>, cues: Vec<ScheduledSound>) {
        self.load_at_speed(song, cues, 1.0);
    }

    pub fn load_at_speed(&self, song: Option<Arc<AudioClip>>, cues: Vec<ScheduledSound>, speed: f64) {
        self.load_with_sample_speed(song, cues, speed, false);
    }

    /// When matched, scheduled samples follow the song clock, independently of Keep pitch.
    pub fn load_with_sample_speed(&self, song: Option<Arc<AudioClip>>, cues: Vec<ScheduledSound>, speed: f64, match_speed: bool) {
        let schedule = Schedule::prepare_with_sample_speed(song, cues, speed, match_speed);
        let slot = Arc::new(OnceLock::new());
        // Only producers touch this mutex. Keep ownership until the callback
        // has released its handle, so old clips and vectors are freed here.
        let mut retirements = self.retirements.lock().unwrap_or_else(|e| e.into_inner());
        collect_retired(&mut retirements);
        retirements.push(slot.clone());
        drop(retirements);
        self.send_command(Command::Load(schedule, slot), true);
    }

    /// Release completed schedules on the caller thread; request another poll
    /// if a callback has yet to hand one back.
    pub fn collect_retired(&self) -> bool {
        let mut slots = self.retirements.lock().unwrap_or_else(|e| e.into_inner());
        self.drain_retired_live_sources();
        let heard = self.heard.collect();
        collect_retired(&mut slots) || heard
    }

    /// Installs or replaces the live audio source mixed ahead of the master limiter.
    ///
    /// The previous source is sent back over a bounded SPSC retirement ring so it is
    /// dropped on the caller's thread rather than the real-time audio thread.
    pub fn set_live_source(&self, source: Option<Box<dyn LiveAudioSource>>) {
        self.drain_retired_live_sources();
        self.send_command(Command::SetLiveSource(source), true);
    }

    /// Detaches any active live audio source.
    pub fn clear_live_source(&self) {
        self.set_live_source(None);
    }

    /// Installs or replaces the dedicated Keysounds live audio source mixed ahead of the master
    /// limiter alongside the Drum VST3 live source.
    pub fn set_keysounds_live_source(&self, source: Option<Box<dyn LiveAudioSource>>) {
        self.drain_retired_live_sources();
        self.send_command(Command::SetKeysoundsLiveSource(source), true);
    }

    /// Installs or replaces the multi-strip FX/PDC routing graph.
    ///
    /// Previous graphs are returned over a bounded SPSC retirement ring and dropped off-thread.
    pub fn set_fx_graph(&self, graph: Option<Box<MixerFxGraph>>) {
        self.drain_retired_live_sources();
        self.send_command(Command::SetFxGraph(graph), true);
    }

    /// Detaches the active multi-strip FX/PDC routing graph.
    pub fn clear_fx_graph(&self) {
        self.set_fx_graph(None);
    }

    /// Plays `clip` in place of the current Listen clip; `None` stops Listen.
    pub fn listen(&self, clip: Option<Arc<AudioClip>>) {
        self.listen_from(clip, 0.0, false);
    }

    /// Plays `clip` starting at `start_frame` with optional looping; `None` stops Listen.
    pub fn listen_from(&self, clip: Option<Arc<AudioClip>>, start_frame: f64, looping: bool) {
        if !self.is_stream_alive() {
            return;
        }
        let (clamped_start, initial) = match &clip {
            Some(c) => {
                let len = c.samples.len() / c.channels.max(1);
                let frame = if start_frame.is_finite() && len > 0 { start_frame.clamp(0.0, (len.saturating_sub(1)) as f64) } else { 0.0 };
                let dur_ms = c.duration_ms();
                let start_ms = (frame * 1000.0 / c.sample_rate.max(1) as f64).clamp(0.0, dur_ms);
                (frame, pack_listen_progress(start_ms, dur_ms))
            }
            None => (0.0, LISTEN_PROGRESS_IDLE),
        };
        let clip = self.heard.listen(clip);
        let _ = send_sequenced_command_with_retry(
            &self.cmd_tx,
            &self.retired_live_sources,
            &self.retired_fx_graphs,
            &self.telemetry.listen_seq,
            |seq| Command::Listen(clip.clone(), clamped_start, looping, seq),
            || self.telemetry.listen_progress.store(initial, Ordering::Release),
        );
    }

    /// Whether a Listen clip is still playing.
    pub fn is_listening(&self) -> bool {
        self.heard.listen.is_listening()
    }

    /// Sample-accurate `(position_ms, duration_ms)` of the active Listen clip, or `None` when idle.
    pub fn listen_progress(&self) -> Option<(f64, f64)> {
        unpack_listen_progress(self.telemetry.listen_progress.load(Ordering::Acquire))
    }

    pub fn play(&self, on: bool) {
        self.send_sequenced_command(|seq| Command::Play(on, seq), || self.telemetry.playing.store(on, Ordering::Release));
    }

    pub fn seek(&self, ms: f64) {
        let clamped = if ms.is_finite() { ms.max(0.0) } else { 0.0 };
        self.send_sequenced_command(|seq| Command::Seek(clamped, seq), || self.telemetry.position.store(clamped.to_bits(), Ordering::Release));
    }

    pub fn audition(&self, clip: Arc<AudioClip>, gain: f32) {
        self.heard.audition(&clip);
        self.send_command(Command::Audition(clip, gain), false);
    }

    pub fn stop_auditions(&self) {
        self.send_command(Command::StopAuditions, true);
    }

    pub fn gains(&self, song: f32, master: f32) {
        self.send_command(Command::Gains(song.clamp(0.0, 1.0), master.clamp(0.0, 1.0)), false);
    }

    pub fn hitsound_gain(&self, hitsound: f32) {
        self.send_command(Command::HitsoundGain(hitsound.clamp(0.0, 2.0)), false);
    }

    pub fn cycle(&self, range: Option<(f64, f64)>) {
        self.send_command(Command::Cycle(range), true);
    }

    pub fn offset(&self, ms: f64) {
        self.send_command(Command::Offset(ms), true);
    }

    pub fn keep_pitch(&self, enabled: bool) {
        self.send_command(Command::KeepPitch(enabled), true);
    }

    /// Sets the Live Sync micro-rate trim ratio (`SYNC_RATE_MIN..=SYNC_RATE_MAX`, default `1.0`).
    /// Non-finite inputs sanitize to `1.0`. Adjusts playback clock smoothly without resetting
    /// the audio DLL or jumping ringing hitsound voices.
    pub fn set_sync_rate_ratio(&self, ratio: f64) {
        self.send_command(Command::SyncRateRatio(clamp_sync_rate_ratio(ratio)), false);
    }

    pub fn peaks(&self) -> (f32, f32, f32) {
        let master = f32::from_bits(self.telemetry.peak.load(Ordering::Relaxed));
        let packed = self.telemetry.bus_peaks.load(Ordering::Relaxed);
        let song = f32::from_bits((packed >> 32) as u32);
        let hitsounds = f32::from_bits(packed as u32);
        (master, song, hitsounds)
    }

    pub fn underruns(&self) -> u64 {
        self.telemetry.underruns.load(Ordering::Relaxed)
    }

    pub fn position_ms(&self) -> f64 {
        f64::from_bits(self.telemetry.position.load(Ordering::Relaxed))
    }

    pub fn visual_position_ms(&self) -> f64 {
        self.telemetry.visual_position_ms(self.is_playing())
    }

    pub fn output_latency_ms(&self) -> f64 {
        self.telemetry.output_latency_ms()
    }

    pub fn is_playing(&self) -> bool {
        self.is_stream_alive() && self.telemetry.playing.load(Ordering::Relaxed)
    }

    /// Checks the current stream without waiting for its render thread.
    pub fn is_stream_alive(&self) -> bool {
        #[cfg(windows)]
        if let OutputStream::Native { _stream: stream } = &self._stream
            && stream.thread.as_ref().is_some_and(|thread| thread.is_finished())
        {
            self.telemetry.stream.native_exit(stream.stop.load(Ordering::Acquire));
        }
        self.telemetry.stream.alive()
    }

    pub fn take_stream_loss(&self) -> bool {
        !self.is_stream_alive() && self.telemetry.stream.take_loss()
    }

    pub fn telemetry_handle(&self) -> AudioTelemetryHandle {
        AudioTelemetryHandle(Arc::clone(&self.telemetry))
    }

    pub fn measure_loop(&self) -> Option<crate::LimiterPass> {
        if !self.is_stream_alive() {
            return None;
        }
        let pass = self.history.request();
        self.cmd_tx.lock().ok()?.try_push(Command::MeasureLoop(pass.id())).ok()?;
        Some(pass)
    }
    pub fn spectrum_tap(&self) -> Arc<SpectrumTap> {
        Arc::clone(&self.spectrum_tap)
    }

    pub fn set_spectrum_tap_enabled(&self, enabled: bool) {
        self.spectrum_tap.set_enabled(enabled);
    }

    pub fn clock_snapshot(&self) -> Option<ClockSnapshot> {
        self.clock_slot.load()
    }

    /// Returns the estimated currently audible song position (ms) at `now_ns` (from
    /// [`crate::monotonic_now_ns`]) by interpolating [`Self::clock_snapshot`] and subtracting
    /// [`Self::output_latency_ms`] scaled by the snapshot's effective playback speed while
    /// playing (matching [`Self::visual_position_ms`]).
    pub fn audible_song_ms(&self, now_ns: i64) -> Option<f64> {
        let snap = self.clock_snapshot()?;
        Some(snap.audible_song_ms(now_ns, self.output_latency_ms()))
    }
}

fn send_command_with_retry(
    cmd_tx: &Mutex<SpscProducer<Command, CMD_RING_CAPACITY>>,
    retire_live_rx: &Mutex<SpscConsumer<Box<dyn LiveAudioSource>, RETIRE_LIVE_CAPACITY>>,
    retire_fx_rx: &Mutex<SpscConsumer<Box<MixerFxGraph>, RETIRE_FX_CAPACITY>>,
    mut cmd: Command,
    critical: bool,
) {
    for attempt in 0..32 {
        if let Ok(mut live_rx) = retire_live_rx.lock() {
            while live_rx.try_pop().is_some() {}
        }
        if let Ok(mut fx_rx) = retire_fx_rx.lock() {
            while fx_rx.try_pop().is_some() {}
        }
        let pushed = {
            let mut tx = cmd_tx.lock().unwrap_or_else(|e| e.into_inner());
            tx.try_push(cmd)
        };
        match pushed {
            Ok(()) => return,
            Err(rejected) => {
                if !critical {
                    return;
                }
                cmd = rejected;
                if attempt < 8 {
                    std::thread::yield_now();
                } else {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
    }
}

fn send_sequenced_command_with_retry(
    cmd_tx: &Mutex<SpscProducer<Command, CMD_RING_CAPACITY>>,
    retire_live_rx: &Mutex<SpscConsumer<Box<dyn LiveAudioSource>, RETIRE_LIVE_CAPACITY>>,
    retire_fx_rx: &Mutex<SpscConsumer<Box<MixerFxGraph>, RETIRE_FX_CAPACITY>>,
    command_seq: &AtomicU64,
    build: impl Fn(u64) -> Command,
    on_commit: impl FnOnce(),
) -> bool {
    if let Ok(mut live_rx) = retire_live_rx.lock() {
        while live_rx.try_pop().is_some() {}
    }
    if let Ok(mut fx_rx) = retire_fx_rx.lock() {
        while fx_rx.try_pop().is_some() {}
    }
    let mut on_commit = Some(on_commit);
    for attempt in 0..32 {
        let pushed = {
            let mut tx = cmd_tx.lock().unwrap_or_else(|e| e.into_inner());
            if tx.len() < tx.capacity() {
                let prev_seq = command_seq.load(Ordering::Acquire);
                let next_seq = prev_seq + 1;
                command_seq.store(next_seq, Ordering::Release);
                if let Some(commit) = on_commit.take() {
                    commit();
                }
                match tx.try_push(build(next_seq)) {
                    Ok(()) => true,
                    Err(_) => {
                        command_seq.store(prev_seq, Ordering::Release);
                        false
                    }
                }
            } else {
                false
            }
        };
        if pushed {
            return true;
        }
        if attempt < 8 {
            std::thread::yield_now();
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    false
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio/unit/engine.rs"]
mod tests;
