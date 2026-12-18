//! Shared-memory audio effect processors, slot runtime atomics, and background effect spawning.

use crate::mixer_fx::FxSlotConfig;
use crate::warnings::PluginWarningQueue;
use dawsu_audio::AudioEffectProcessor;
use dawsu_audio_instruments::ShmChannel;
use dawsu_audio_instruments::host::{CTX_FLAG_PLAYING, RESTART_LATENCY_CHANGED, ShmProcessContext};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub struct FxSlotRuntime {
    pub(crate) bypassed: AtomicBool,
    pub(crate) wet_dry_bits: AtomicU32,
    pub(crate) latency_samples: AtomicU32,
    pub(crate) late_blocks: AtomicU64,
}

impl FxSlotRuntime {
    pub(crate) fn new(bypassed: bool, wet_dry: f32, latency: u32) -> Arc<Self> {
        Arc::new(Self {
            bypassed: AtomicBool::new(bypassed),
            wet_dry_bits: AtomicU32::new(wet_dry.clamp(0.0, 1.0).to_bits()),
            latency_samples: AtomicU32::new(latency),
            late_blocks: AtomicU64::new(0),
        })
    }

    pub(crate) fn set_bypassed(&self, bypassed: bool) {
        self.bypassed.store(bypassed, Ordering::Release);
    }

    pub(crate) fn set_wet_dry(&self, wet_dry: f32) {
        self.wet_dry_bits.store(wet_dry.clamp(0.0, 1.0).to_bits(), Ordering::Release);
    }

    pub fn latency(&self) -> u32 {
        self.latency_samples.load(Ordering::Acquire)
    }

    pub fn late_blocks(&self) -> u64 {
        self.late_blocks.load(Ordering::Relaxed)
    }
}

pub(crate) struct ShmEffectProcessor {
    shm: ShmChannel,
    runtime: Arc<FxSlotRuntime>,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    last_latency: u32,
    pending_latency_changed: bool,
}

impl ShmEffectProcessor {
    pub(crate) fn new(shm: ShmChannel, runtime: Arc<FxSlotRuntime>) -> Self {
        let initial_lat = shm.latency_samples();
        runtime.latency_samples.store(initial_lat, Ordering::Release);
        Self { shm, runtime, in_l: vec![0.0; 512], in_r: vec![0.0; 512], last_latency: initial_lat, pending_latency_changed: false }
    }
}

impl AudioEffectProcessor for ShmEffectProcessor {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool, position_ms: f64, speed: f64, bypassed: bool) {
        let frames = left.len().min(right.len()).min(self.in_l.len());
        if frames == 0 {
            return;
        }
        self.in_l[..frames].copy_from_slice(&left[..frames]);
        self.in_r[..frames].copy_from_slice(&right[..frames]);
        let mut ctx = ShmProcessContext { sample_rate: f64::from(sample_rate.max(1)), ..ShmProcessContext::default() };
        if is_playing {
            ctx.state_flags |= CTX_FLAG_PLAYING;
        }
        ctx.tempo = 120.0 * speed.max(0.25);
        ctx.project_time_samples = (position_ms * ctx.sample_rate / 1000.0).round() as i64;
        let ok = self.shm.process_audio_block(
            ctx.sample_rate,
            Some(&ctx),
            &[],
            Some(&self.in_l[..frames]),
            Some(&self.in_r[..frames]),
            &mut left[..frames],
            &mut right[..frames],
            bypassed,
        );
        if !ok {
            self.runtime.late_blocks.store(self.shm.late_blocks(), Ordering::Relaxed);
        }
        let lat = self.shm.latency_samples();
        self.runtime.latency_samples.store(lat, Ordering::Release);
        let restart = self.shm.take_restart_flags();
        if (restart & RESTART_LATENCY_CHANGED) != 0 || lat != self.last_latency {
            self.last_latency = lat;
            self.pending_latency_changed = true;
        }
    }

    fn latency_samples(&self) -> u32 {
        self.runtime.latency_samples.load(Ordering::Acquire)
    }

    fn wet_dry(&self) -> f32 {
        f32::from_bits(self.runtime.wet_dry_bits.load(Ordering::Relaxed))
    }

    fn is_bypassed(&self) -> bool {
        self.runtime.bypassed.load(Ordering::Acquire)
    }

    fn take_latency_changed(&mut self) -> bool {
        std::mem::take(&mut self.pending_latency_changed)
    }
}

pub(crate) struct SharedSlotProcessor {
    pub(crate) inner: Arc<Mutex<Box<dyn AudioEffectProcessor>>>,
    pub(crate) runtime: Arc<FxSlotRuntime>,
}

impl AudioEffectProcessor for SharedSlotProcessor {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool, position_ms: f64, speed: f64, bypassed: bool) {
        if let Ok(mut guard) = self.inner.try_lock() {
            guard.process_block(left, right, sample_rate, is_playing, position_ms, speed, bypassed);
            let lat = guard.latency_samples();
            self.runtime.latency_samples.store(lat, Ordering::Release);
        }
    }

    fn latency_samples(&self) -> u32 {
        self.runtime.latency_samples.load(Ordering::Acquire)
    }

    fn wet_dry(&self) -> f32 {
        f32::from_bits(self.runtime.wet_dry_bits.load(Ordering::Relaxed))
    }

    fn is_bypassed(&self) -> bool {
        self.runtime.bypassed.load(Ordering::Acquire)
    }

    fn take_latency_changed(&mut self) -> bool {
        if let Ok(mut guard) = self.inner.try_lock() { guard.take_latency_changed() } else { false }
    }

    fn reset(&mut self) {
        if let Ok(mut guard) = self.inner.try_lock() {
            guard.reset();
        }
    }
}

#[cfg(any(test, feature = "mock-host"))]
pub trait TestEffectHost: Send {
    fn spawn_effect(
        &mut self,
        plugin_path: &str,
        plugin_uid: Option<&str>,
        runtime: Arc<FxSlotRuntime>,
    ) -> Result<(String, Box<dyn AudioEffectProcessor>, String), String>;
    fn set_state(&mut self, id: &str, state_b64: &str) -> Result<(), String>;
    fn get_state(&mut self, id: &str) -> Result<String, String>;
    fn set_bypass(&mut self, id: &str, bypassed: bool) -> Result<(), String>;
    fn open_editor(&mut self, id: &str) -> Result<(), String>;
    fn close_editor(&mut self, id: &str) -> Result<(), String>;
    fn unload(&mut self, id: &str);
}

pub type SpawnedEffectResult = Result<(dawsu_audio_instruments::HostSession<dawsu_audio_instruments::ProcessTransport>, Option<String>), String>;

pub type SpawnedSlotOutcome = (FxSlotConfig, SpawnedEffectResult);

pub struct SpawnEffectParams {
    pub host_executable: PathBuf,
    pub shm_name: String,
    pub parent_pid: u32,
    pub plugin_path: PathBuf,
    pub plugin_uid: Option<String>,
    pub sample_rate_hz: u32,
    pub active_state: Option<String>,
    pub bypassed: bool,
    pub warnings: Arc<PluginWarningQueue>,
}

pub fn spawn_effect_session(params: SpawnEffectParams) -> SpawnedEffectResult {
    let config = dawsu_audio_instruments::Vst3HostConfig {
        host_executable: params.host_executable,
        shm_name: params.shm_name,
        parent_pid: params.parent_pid,
        plugin_path: params.plugin_path,
        plugin_uid: params.plugin_uid,
        offline: false,
        sample_rate_hz: if params.sample_rate_hz > 0 { params.sample_rate_hz } else { 44_100 },
    };
    let mut session = dawsu_audio_instruments::HostSession::spawn(&config).map_err(|e| e.to_string())?;
    if let Some(saved) = params.active_state.as_deref()
        && !saved.is_empty()
    {
        params.warnings.apply_fx_state(session.set_state(saved), &config.plugin_path);
    }
    let _ = session.set_bypass(params.bypassed);
    let initial_state = session.get_state().ok();
    Ok((session, initial_state))
}
