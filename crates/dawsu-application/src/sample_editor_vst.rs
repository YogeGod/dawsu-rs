//! Sample Editor VST3 FX insert rack and non-blocking sidecar spawning. A file has effects of its
//! own here; a lane has those of its Mixer strip (`sample_editor_lane_fx.rs`).

use crate::Application;
use crate::effect_copies::EffectCopies;
use crate::mixer_fx::{AvailableEffectView, FxSlotConfig, SpawnEffectParams, spawn_effect_session};
use crate::sample_editor::SampleEditTarget;
use crate::sample_editor_bounce::{AsyncBounceOutcome, SampleBounceTarget};
pub use crate::sample_editor_vst_chain::SampleFxProcessor;
use crate::sample_editor_vst_chain::{ActiveVstJobSlot, ShmSampleFxProcessor, VstSlotRunReport};
use dawsu_audio_instruments::host::HostSession;
use dawsu_foundation::SampleIdentity;
use dawsu_sample_editor::MAX_OUTPUT_SAMPLE_RATE;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

pub const MAX_SAMPLE_EDITOR_VST3: usize = 8;

/// UI snapshot of a single Sample Editor VST3 FX insert slot.
#[derive(Debug, Clone, PartialEq)]
pub struct SampleEditorFxSlotView {
    pub slot_id: String,
    pub plugin_path: String,
    pub plugin_uid: Option<String>,
    pub name: String,
    pub bypassed: bool,
    pub wet_dry: f32,
    pub editor_open: bool,
    pub alive: bool,
    pub latency_samples: u32,
    pub error: Option<String>,
}

pub(crate) struct SampleEditorVstSlot {
    pub(crate) slot_id: String,
    pub(crate) plugin_path: String,
    pub(crate) plugin_uid: Option<String>,
    pub(crate) name: String,
    pub(crate) bypassed: bool,
    pub(crate) wet_dry: f32,
    pub(crate) instance_id: Option<String>,
    pub(crate) mock_editor_open: bool,
    pub(crate) processor: Arc<Mutex<Box<dyn SampleFxProcessor>>>,
    pub(crate) last_error: Option<String>,
    pub(crate) last_latency: u32,
}

pub(crate) struct VstSpawnOutcome {
    pub(crate) session_id: u64,
    pub(crate) slot_id: String,
    pub(crate) plugin_path: String,
    pub(crate) plugin_uid: Option<String>,
    pub(crate) name: String,
    pub(crate) result: Result<HostSession, String>,
}

pub(crate) struct SampleEditorVstState {
    pub(crate) next_slot_seq: u64,
    pub(crate) slots: Vec<SampleEditorVstSlot>,
    pub(crate) spawn_rx: Option<mpsc::Receiver<VstSpawnOutcome>>,
    pub(crate) bounce_rx: Option<mpsc::Receiver<AsyncBounceOutcome>>,
    pub(crate) pending_silent_bounce: Option<SampleBounceTarget>,
    pub(crate) sidecar_available: bool,
    pub(crate) render_cancel: Arc<AtomicBool>,
    pub(crate) bounce_cancel: Arc<AtomicBool>,
    /// The copies of the lane's Mixer effects that renders use.
    pub(crate) lane_copies: Option<Arc<Mutex<EffectCopies>>>,
    /// Why effects of the lane did not run in the last render, by slot.
    pub(crate) lane_errors: Vec<(String, String)>,
    /// The Mixer revision and strip that `check_lane_effects` saw last.
    pub(crate) lane_seen: Option<(u64, String)>,
    /// The lane's effects at the last render.
    pub(crate) lane_rendered: Vec<FxSlotConfig>,
    pub(crate) lane_retry: bool,
}

impl Default for SampleEditorVstState {
    fn default() -> Self {
        Self {
            next_slot_seq: 1,
            slots: Vec::new(),
            spawn_rx: None,
            bounce_rx: None,
            pending_silent_bounce: None,
            sidecar_available: false,
            render_cancel: Arc::new(AtomicBool::new(false)),
            bounce_cancel: Arc::new(AtomicBool::new(false)),
            lane_copies: None,
            lane_errors: Vec::new(),
            lane_seen: None,
            lane_rendered: Vec::new(),
            lane_retry: false,
        }
    }
}

impl SampleEditorVstState {
    pub(crate) fn is_loading(&self) -> bool {
        self.spawn_rx.is_some()
    }

    pub(crate) fn is_bouncing(&self) -> bool {
        self.bounce_rx.is_some()
    }

    pub(crate) fn has_active_slots(&self) -> bool {
        self.slots.iter().any(|s| !s.bypassed)
    }

    pub(crate) fn active_job_slots(&self) -> Vec<ActiveVstJobSlot> {
        self.slots
            .iter()
            .filter(|s| !s.bypassed)
            .map(|s| ActiveVstJobSlot {
                slot_id: s.slot_id.clone(),
                name: s.name.clone(),
                wet_dry: s.wet_dry.clamp(0.0, 1.0),
                processor: Arc::clone(&s.processor),
            })
            .collect()
    }

    pub(crate) fn signal_cancel(&mut self) {
        self.render_cancel.store(true, Ordering::Release);
        self.render_cancel = Arc::new(AtomicBool::new(false));
    }

    pub(crate) fn signal_bounce_cancel(&mut self) {
        self.bounce_cancel.store(true, Ordering::Release);
        self.bounce_cancel = Arc::new(AtomicBool::new(false));
    }

    pub(crate) fn apply_slot_reports(&mut self, reports: &[VstSlotRunReport]) {
        self.lane_errors = reports.iter().filter_map(|r| Some((r.slot_id.clone(), r.error.clone()?))).collect();
        for r in reports {
            if let Some(slot) = self.slots.iter_mut().find(|s| s.slot_id == r.slot_id) {
                slot.last_error = r.error.clone();
                slot.last_latency = r.latency_samples;
            }
        }
    }
}

impl Application {
    /// Returns the lane identity currently open in the Sample Editor (O(1), no snapshot cloning).
    pub fn sample_editor_target_lane(&self) -> Option<&SampleIdentity> {
        if !self.editor_view.sample_editor.open {
            return None;
        }
        match self.editor_view.sample_editor.target.as_ref()? {
            SampleEditTarget::Lane { lane, .. } => Some(lane),
            SampleEditTarget::StandaloneFile { .. } | SampleEditTarget::KitSound { .. } => None,
        }
    }

    pub(crate) fn sample_editor_available_effects(&self) -> Vec<AvailableEffectView> {
        crate::mixer_fx::available_effects_from(&self.plugins.vst3)
    }

    pub(crate) fn sample_editor_vst3_slot_views(&self) -> Vec<SampleEditorFxSlotView> {
        if let Some(strip) = self.sample_editor_strip() {
            return self.lane_effect_views(&strip);
        }
        self.editor_view
            .sample_editor
            .vst
            .slots
            .iter()
            .map(|slot| {
                let (editor_open, alive) = match &slot.instance_id {
                    Some(id) => {
                        let ed = self.plugins.vst3.instance_editor_open(id);
                        (ed.unwrap_or(false), ed.is_some())
                    }
                    None => (slot.mock_editor_open, true),
                };
                SampleEditorFxSlotView {
                    slot_id: slot.slot_id.clone(),
                    plugin_path: slot.plugin_path.clone(),
                    plugin_uid: slot.plugin_uid.clone(),
                    name: slot.name.clone(),
                    bypassed: slot.bypassed,
                    wet_dry: slot.wet_dry,
                    editor_open,
                    alive,
                    latency_samples: slot.last_latency,
                    error: slot.last_error.clone(),
                }
            })
            .collect()
    }

    pub(crate) fn sample_editor_has_open_vst3_editor(&self) -> bool {
        self.sample_editor_vst3_slot_views().iter().any(|slot| !slot.bypassed && slot.editor_open)
    }

    pub(crate) fn unload_sample_editor_vst3(&mut self) {
        self.editor_view.sample_editor.session_id = self.editor_view.sample_editor.session_id.wrapping_add(1);
        self.editor_view.sample_editor.vst.signal_cancel();
        self.editor_view.sample_editor.vst.signal_bounce_cancel();
        self.editor_view.sample_editor.vst.spawn_rx = None;
        self.editor_view.sample_editor.vst.bounce_rx = None;
        self.editor_view.sample_editor.vst.pending_silent_bounce = None;
        self.editor_view.sample_editor.vst.lane_copies = None;
        self.editor_view.sample_editor.vst.lane_errors.clear();
        self.editor_view.sample_editor.vst.lane_seen = None;
        let slots = std::mem::take(&mut self.editor_view.sample_editor.vst.slots);
        for slot in slots {
            if let Some(id) = slot.instance_id {
                let _ = self.plugins.vst3.unload_plugin(&id);
            }
        }
    }

    /// Loads a new VST3 effect in the background: onto the lane's Mixer strip, or for the open file.
    pub fn sample_editor_add_vst3(&mut self, plugin_path: String, plugin_uid: Option<String>, display_name: Option<String>) -> Result<(), String> {
        if !self.editor_view.sample_editor.open {
            return Err("Open a sample in the Sample Editor first.".into());
        }
        if let Some(strip) = self.sample_editor_strip() {
            self.editor_view.sample_editor.error = None;
            self.editor_view.sample_editor.bump();
            return self.spawn_mixer_fx_add_insert(&strip, plugin_path, plugin_uid, display_name);
        }
        if self.editor_view.sample_editor.vst.is_loading() {
            return Err("Wait for the current VST3 plugin to finish loading.".into());
        }
        if self.editor_view.sample_editor.vst.slots.len() >= MAX_SAMPLE_EDITOR_VST3 {
            return Err(format!("Maximum of {MAX_SAMPLE_EDITOR_VST3} VST3 inserts reached."));
        }
        let host_exe = self.plugins.vst3.host_executable().map_err(|e| e.to_string())?;
        let shm_name = self.plugins.vst3.next_shm_name();
        let sr = self.editor_view.sample_editor.source_clip.as_ref().map_or(48_000, |c| c.sample_rate.clamp(1, MAX_OUTPUT_SAMPLE_RATE));
        let session_id = self.editor_view.sample_editor.session_id;
        let seq = self.editor_view.sample_editor.vst.next_slot_seq;
        self.editor_view.sample_editor.vst.next_slot_seq += 1;
        let slot_id = format!("se-fx-{seq}");
        let name = display_name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| PathBuf::from(&plugin_path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "VST3 FX".into()));
        let pid = std::process::id();
        let warnings = self.plugins.vst3.warnings().clone();
        let (tx, rx) = mpsc::channel();
        self.editor_view.sample_editor.vst.spawn_rx = Some(rx);
        self.editor_view.sample_editor.error = None;
        self.editor_view.sample_editor.bump();

        let path_clone = plugin_path.clone();
        let uid_clone = plugin_uid.clone();
        let _ = std::thread::Builder::new().name("dawsu-se-vst3-spawn".into()).spawn(move || {
            let result = spawn_effect_session(SpawnEffectParams {
                host_executable: host_exe,
                shm_name,
                parent_pid: pid,
                plugin_path: PathBuf::from(&path_clone),
                plugin_uid: uid_clone.clone(),
                sample_rate_hz: sr,
                active_state: None,
                bypassed: false,
                warnings,
            })
            .map(|(session, _)| session)
            .map_err(|e| e.to_string());
            let _ = tx.send(VstSpawnOutcome { session_id, slot_id, plugin_path: path_clone, plugin_uid: uid_clone, name, result });
        });
        Ok(())
    }

    pub fn sample_editor_remove_vst3(&mut self, slot_id: &str) {
        if let Some(strip) = self.sample_editor_strip() {
            let result = self.mixer_fx_remove_insert(&strip, slot_id);
            return self.lane_effects_changed(result);
        }
        let Some(pos) = self.editor_view.sample_editor.vst.slots.iter().position(|s| s.slot_id == slot_id) else {
            return;
        };
        let removed = self.editor_view.sample_editor.vst.slots.remove(pos);
        if let Some(id) = removed.instance_id {
            let _ = self.plugins.vst3.unload_plugin(&id);
        }
        self.editor_view.sample_editor.vst.pending_silent_bounce = None;
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_set_vst3_bypass(&mut self, slot_id: &str, bypassed: bool) {
        if let Some(strip) = self.sample_editor_strip() {
            let result = self.mixer_fx_set_bypass(&strip, slot_id, bypassed);
            return self.lane_effects_changed(result);
        }
        let Some(slot) = self.editor_view.sample_editor.vst.slots.iter_mut().find(|s| s.slot_id == slot_id) else {
            return;
        };
        if slot.bypassed == bypassed {
            return;
        }
        slot.bypassed = bypassed;
        if let Some(id) = &slot.instance_id {
            let _ = self.plugins.vst3.set_plugin_bypass(id, bypassed);
        }
        self.editor_view.sample_editor.vst.pending_silent_bounce = None;
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_set_vst3_wet_dry(&mut self, slot_id: &str, wet_dry: f32) {
        let clamped = if wet_dry.is_finite() { wet_dry.clamp(0.0, 1.0) } else { 1.0 };
        if let Some(strip) = self.sample_editor_strip() {
            let result = self.mixer_fx_set_wet_dry(&strip, slot_id, clamped);
            return self.lane_effects_changed(result);
        }
        let Some(slot) = self.editor_view.sample_editor.vst.slots.iter_mut().find(|s| s.slot_id == slot_id) else {
            return;
        };
        if (slot.wet_dry - clamped).abs() < 1e-4 {
            return;
        }
        slot.wet_dry = clamped;
        self.editor_view.sample_editor.vst.pending_silent_bounce = None;
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_move_vst3(&mut self, slot_id: &str, new_index: usize) {
        if let Some(strip) = self.sample_editor_strip() {
            let result = self.mixer_fx_move_insert(&strip, slot_id, new_index);
            return self.lane_effects_changed(result);
        }
        let Some(old_index) = self.editor_view.sample_editor.vst.slots.iter().position(|s| s.slot_id == slot_id) else {
            return;
        };
        let target = new_index.min(self.editor_view.sample_editor.vst.slots.len().saturating_sub(1));
        if old_index == target {
            return;
        }
        let slot = self.editor_view.sample_editor.vst.slots.remove(old_index);
        self.editor_view.sample_editor.vst.slots.insert(target, slot);
        self.editor_view.sample_editor.vst.pending_silent_bounce = None;
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_toggle_vst3_editor(&mut self, slot_id: &str) -> Result<(), String> {
        if let Some(strip) = self.sample_editor_strip() {
            let open = self.lane_effect_views(&strip).iter().any(|slot| slot.slot_id == slot_id && slot.editor_open);
            let result = if open { self.mixer_fx_close_editor(&strip, slot_id) } else { self.mixer_fx_open_editor(&strip, slot_id) };
            return result.map(|_| ());
        }
        let Some(idx) = self.editor_view.sample_editor.vst.slots.iter().position(|s| s.slot_id == slot_id) else {
            return Err("VST3 insert slot not found.".into());
        };
        let instance_id = self.editor_view.sample_editor.vst.slots[idx].instance_id.clone();
        if let Some(id) = instance_id {
            let currently_open = self.plugins.vst3.instance_editor_open(&id).unwrap_or(false);
            if currently_open {
                let _ = self.plugins.vst3.close_editor(&id);
                self.editor_view.sample_editor.bump();
                self.schedule_sample_editor_render();
            } else {
                self.plugins.vst3.open_editor(&id).map_err(|e| e.to_string())?;
                self.editor_view.sample_editor.bump();
            }
        } else {
            let was_open = self.editor_view.sample_editor.vst.slots[idx].mock_editor_open;
            self.editor_view.sample_editor.vst.slots[idx].mock_editor_open = !was_open;
            self.editor_view.sample_editor.bump();
            if was_open {
                self.schedule_sample_editor_render();
            }
        }
        Ok(())
    }

    /// Re-renders the Sample Editor preview through the current VST3 chain (e.g. after tweaking plugin knobs).
    pub fn sample_editor_refresh_vst3(&mut self) {
        if self.editor_view.sample_editor.open {
            self.editor_view.sample_editor.vst.lane_retry = true;
            self.editor_view.sample_editor.bump();
            self.schedule_sample_editor_render();
        }
    }

    pub(crate) fn poll_sample_editor_vst3(&mut self) {
        self.check_lane_effects();

        // 1. Poll async VST3 sidecar spawn.
        let spawned = match self.editor_view.sample_editor.vst.spawn_rx.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(out) => Some(Ok(out)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
            },
            None => None,
        };
        if let Some(received) = spawned {
            self.editor_view.sample_editor.vst.spawn_rx = None;
            match received {
                Ok(out) => {
                    if !self.editor_view.sample_editor.open || out.session_id != self.editor_view.sample_editor.session_id {
                        if let Ok(mut session) = out.result {
                            let _ = session.quit();
                        }
                    } else {
                        match out.result {
                            Ok(session) => {
                                let summary = self.plugins.vst3.insert_loaded_session(
                                    PathBuf::from(&out.plugin_path),
                                    out.plugin_uid.clone(),
                                    crate::vst3::PluginRole::Effect,
                                    session,
                                );
                                match self.plugins.vst3.take_shm(&summary.id) {
                                    Ok(Some(shm)) => {
                                        let latency = shm.latency_samples();
                                        let processor: Box<dyn SampleFxProcessor> = Box::new(ShmSampleFxProcessor(shm));
                                        self.editor_view.sample_editor.vst.slots.push(SampleEditorVstSlot {
                                            slot_id: out.slot_id,
                                            plugin_path: out.plugin_path,
                                            plugin_uid: out.plugin_uid,
                                            name: out.name,
                                            bypassed: false,
                                            wet_dry: 1.0,
                                            instance_id: Some(summary.id),
                                            mock_editor_open: false,
                                            processor: Arc::new(Mutex::new(processor)),
                                            last_error: None,
                                            last_latency: latency,
                                        });
                                        self.editor_view.sample_editor.error = None;
                                        self.editor_view.sample_editor.bump();
                                        self.schedule_sample_editor_render();
                                    }
                                    _ => {
                                        let _ = self.plugins.vst3.unload_plugin(&summary.id);
                                        self.editor_view.sample_editor.error = Some(format!("Failed to attach audio channel for {}.", out.name));
                                        self.editor_view.sample_editor.bump();
                                    }
                                }
                            }
                            Err(err) => {
                                self.editor_view.sample_editor.error = Some(format!("Failed to load {}: {err}", out.name));
                                self.editor_view.sample_editor.bump();
                            }
                        }
                    }
                }
                Err(()) => {
                    self.editor_view.sample_editor.error = Some("VST3 plugin load cancelled unexpectedly.".into());
                    self.editor_view.sample_editor.bump();
                }
            }
        }

        // 2. Poll async VST3 bounce completion.
        self.poll_sample_editor_bounce();

        // 3. Lock-free check for plugin `restart_flags` when idle (never blocks the 60 Hz UI thread).
        if self.editor_view.sample_editor.open && !self.editor_view.sample_editor.is_rendering() && !self.editor_view.sample_editor.vst.is_bouncing() {
            let mut needs_rerender = false;
            for slot in &self.editor_view.sample_editor.vst.slots {
                if slot.bypassed {
                    continue;
                }
                if let Ok(mut proc) = slot.processor.try_lock()
                    && proc.take_restart_flags() != 0
                {
                    needs_rerender = true;
                }
            }
            if !needs_rerender
                && !self.editor_view.sample_editor.ab_original
                && self.editor_view.sample_editor.looping
                && self.playback.listen_owner == crate::media_preview::ListenOwner::SampleEditor
                && self.sample_editor_has_open_vst3_editor()
            {
                let due = self.editor_view.sample_editor.last_live_vst_rerender.is_none_or(|t| t.elapsed() >= std::time::Duration::from_millis(250));
                if due {
                    self.editor_view.sample_editor.last_live_vst_rerender = Some(std::time::Instant::now());
                    needs_rerender = true;
                }
            }
            if needs_rerender {
                self.schedule_sample_editor_render();
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn sample_editor_attach_mock_vst3(&mut self, name: &str, processor: Box<dyn SampleFxProcessor>) -> String {
        let seq = self.editor_view.sample_editor.vst.next_slot_seq;
        self.editor_view.sample_editor.vst.next_slot_seq += 1;
        let slot_id = format!("se-mock-{seq}");
        let latency = processor.latency_samples();
        self.editor_view.sample_editor.vst.slots.push(SampleEditorVstSlot {
            slot_id: slot_id.clone(),
            plugin_path: format!("mock://{name}"),
            plugin_uid: None,
            name: name.to_string(),
            bypassed: false,
            wet_dry: 1.0,
            instance_id: None,
            mock_editor_open: false,
            processor: Arc::new(Mutex::new(processor)),
            last_error: None,
            last_latency: latency,
        });
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
        slot_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample_checks::encode_pcm16_wav;
    use crate::sample_editor_vst_chain::process_clip_through_vst3_chain;
    use dawsu_audio::AudioClip;
    use dawsu_audio_instruments::host::{CTX_FLAG_PLAYING, ShmProcessContext};
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    struct DelayAndTailMock {
        latency: u32,
        ring_l: VecDeque<f32>,
        ring_r: VecDeque<f32>,
        tail_decay: f32,
        tail_state: f32,
        gain: f32,
        fail_after_blocks: Option<usize>,
        blocks_processed: usize,
        saw_playing_ctx: bool,
        saw_advancing_time: bool,
        last_time: i64,
        render_count: Arc<AtomicUsize>,
    }

    impl DelayAndTailMock {
        fn new(latency: u32, gain: f32) -> Self {
            Self {
                latency,
                ring_l: VecDeque::from(vec![0.0; latency.min(48_000 * 2) as usize]),
                ring_r: VecDeque::from(vec![0.0; latency.min(48_000 * 2) as usize]),
                tail_decay: 0.0,
                tail_state: 0.0,
                gain,
                fail_after_blocks: None,
                blocks_processed: 0,
                saw_playing_ctx: false,
                saw_advancing_time: false,
                last_time: -1,
                render_count: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl SampleFxProcessor for DelayAndTailMock {
        fn latency_samples(&self) -> u32 {
            self.latency
        }

        fn take_restart_flags(&mut self) -> u32 {
            0
        }

        fn set_timeout_override_ms(&mut self, _timeout_ms: Option<u32>) {}

        fn process_audio_block(
            &mut self,
            _sample_rate: f64,
            ctx: Option<&ShmProcessContext>,
            in_l: &[f32],
            in_r: &[f32],
            out_l: &mut [f32],
            out_r: &mut [f32],
            _bypassed: bool,
        ) -> bool {
            if let Some(limit) = self.fail_after_blocks
                && self.blocks_processed >= limit
            {
                return false;
            }
            self.blocks_processed += 1;
            self.render_count.fetch_add(1, Ordering::Relaxed);
            if let Some(c) = ctx {
                if (c.state_flags & CTX_FLAG_PLAYING) != 0 {
                    self.saw_playing_ctx = true;
                }
                if self.last_time >= 0 && c.project_time_samples > self.last_time {
                    self.saw_advancing_time = true;
                }
                self.last_time = c.project_time_samples;
            }
            for i in 0..in_l.len() {
                let x_l = in_l[i] * self.gain;
                let x_r = in_r[i] * self.gain;
                self.tail_state = self.tail_state * self.tail_decay + x_l.abs().max(x_r.abs()) * 0.25;
                let tail_add = if self.tail_decay > 0.0 { self.tail_state } else { 0.0 };
                let (y_l, y_r) = if self.ring_l.is_empty() {
                    (x_l + tail_add, x_r + tail_add)
                } else {
                    self.ring_l.push_back(x_l + tail_add);
                    self.ring_r.push_back(x_r + tail_add);
                    (self.ring_l.pop_front().unwrap_or(0.0), self.ring_r.pop_front().unwrap_or(0.0))
                };
                out_l[i] = y_l;
                out_r[i] = y_r;
            }
            true
        }
    }

    #[test]
    fn high_latency_alignment_and_unbounded_latency_cap() {
        // 10 ms impulse at 48 kHz with 60,000-sample latency (> 1 s early-stop window).
        let sr = 48_000u32;
        let mut samples = vec![0.0_f32; 480 * 2];
        samples[0] = 0.8;
        samples[1] = 0.8;
        let clip = AudioClip { samples, channels: 2, sample_rate: sr };
        let proc: Box<dyn SampleFxProcessor> = Box::new(DelayAndTailMock::new(60_000, 1.0));
        let slot = ActiveVstJobSlot { slot_id: "s1".into(), name: "LinPhase".into(), wet_dry: 1.0, processor: Arc::new(Mutex::new(proc)) };
        let cancel = AtomicBool::new(false);
        let (out, reports) = process_clip_through_vst3_chain(clip.clone(), &[slot], &cancel).unwrap();
        assert!(reports[0].error.is_none());
        assert!((out.samples[0] - 0.8).abs() < 1e-4, "impulse must align to frame 0, got {}", out.samples[0]);

        // Unbounded u32::MAX latency must be clamped cleanly without OOM or panic.
        let crazy: Box<dyn SampleFxProcessor> = Box::new(DelayAndTailMock::new(u32::MAX, 1.0));
        let slot2 = ActiveVstJobSlot { slot_id: "s2".into(), name: "Buggy".into(), wet_dry: 1.0, processor: Arc::new(Mutex::new(crazy)) };
        let (out2, reports2) = process_clip_through_vst3_chain(clip, &[slot2], &cancel).unwrap();
        assert!(reports2[0].error.is_none());
        assert!(out2.samples.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn an_echo_long_after_the_sound_is_in_it_and_not_in_the_next_one() {
        let clip = AudioClip { samples: vec![0.5; 480 * 2], channels: 2, sample_rate: 48_000 };
        // It gives the sound back 0.8 seconds later. It does not report that, so it is an echo.
        let echo_at = 38_400;
        let mut echo = DelayAndTailMock::new(0, 1.0);
        echo.ring_l = VecDeque::from(vec![0.0; echo_at]);
        echo.ring_r = echo.ring_l.clone();
        let slot = ActiveVstJobSlot { slot_id: "echo".into(), name: "Echo".into(), wet_dry: 0.5, processor: Arc::new(Mutex::new(Box::new(echo))) };
        for sound in ["first", "next"] {
            let (out, _) = process_clip_through_vst3_chain(clip.clone(), std::slice::from_ref(&slot), &AtomicBool::new(false)).unwrap();
            assert_eq!(out.samples.len() / 2, echo_at + 480, "the {sound} sound ends with its echo");
            for (i, sample) in out.samples.iter().step_by(2).enumerate().take(echo_at + 1) {
                assert_eq!(*sample, if i < 480 || i == echo_at { 0.25 } else { 0.0 }, "sample {i} of the {sound} sound");
            }
        }
    }

    #[test]
    fn settle_flushes_residual_bleed_and_timeout_falls_back_to_dry() {
        let sr = 48_000u32;
        let mut samples = vec![0.0_f32; 512 * 2];
        samples[0] = 0.5;
        samples[1] = 0.5;
        let clip = AudioClip { samples, channels: 2, sample_rate: sr };

        // Pre-seed residual tail bleed from a previous render; settle pass must drain it before frame 0.
        let mut mock = DelayAndTailMock::new(0, 1.0);
        mock.tail_decay = 0.999;
        mock.tail_state = 0.5;
        let slot = ActiveVstJobSlot { slot_id: "rev".into(), name: "Reverb".into(), wet_dry: 1.0, processor: Arc::new(Mutex::new(Box::new(mock))) };
        let cancel = AtomicBool::new(false);
        let (out, reports) = process_clip_through_vst3_chain(clip.clone(), &[slot], &cancel).unwrap();
        assert!(reports[0].error.is_none());
        assert!(out.samples.len() > clip.samples.len(), "reverb tail should extend beyond dry length");

        // Timeout on block 3 must abort slot immediately and pass through dry audio.
        let mut flaky = DelayAndTailMock::new(0, 0.1);
        flaky.fail_after_blocks = Some(3);
        let flaky_slot = ActiveVstJobSlot { slot_id: "flaky".into(), name: "Flaky".into(), wet_dry: 1.0, processor: Arc::new(Mutex::new(Box::new(flaky))) };
        let (out_dry, rep_dry) = process_clip_through_vst3_chain(clip, &[flaky_slot], &cancel).unwrap();
        assert!(rep_dry[0].error.is_some());
        assert!((out_dry.samples[0] - 0.5).abs() < 1e-4, "timeout must fall back to dry audio");
    }

    fn open_test_map(name: &str) -> (dawsu_test_support::Scratch, Application, PathBuf) {
        let scratch = dawsu_test_support::Scratch::new(name);
        let map_dir = scratch.path("mapset");
        std::fs::create_dir_all(&map_dir).unwrap();
        let osu_path = map_dir.join("test.osu");
        let samples: Vec<f32> = (0..4410).map(|i| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 44_100.0).sin() as f32 * 0.4).collect();
        std::fs::write(map_dir.join("normal-hitclap.wav"), encode_pcm16_wav(&samples, 44_100, 1).unwrap()).unwrap();
        let osu = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle: Test\nArtist: A\nCreator: C\nVersion: Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,1,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
        std::fs::write(&osu_path, osu).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(crate::OpenSource::Map(osu_path.clone()));
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.document().is_none() || app.has_active_background_jobs() {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        (scratch, app, osu_path)
    }

    fn settle(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.has_active_background_jobs() {
            app.poll();
            assert!(Instant::now() < deadline, "timed out settling jobs");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn vst3_play_no_infinite_loop_reset_and_async_bounce_with_fx() {
        let (scratch, mut app, osu) = open_test_map("se-vst3-flow");
        app.open_sample_editor_for_file(&osu.with_file_name("normal-hitclap.wav")).unwrap();
        settle(&mut app);
        assert!(!app.sample_editor_snapshot().unwrap().shared_with_mixer, "a file has effects of its own");

        // Attach a mock VST3 that attenuates by 0.25x (-12 dB).
        let mock = DelayAndTailMock::new(0, 0.25);
        let counter = Arc::clone(&mock.render_count);
        let slot_id = app.sample_editor_attach_mock_vst3("GainDrop", Box::new(mock));
        settle(&mut app);

        let snap = app.sample_editor_snapshot().unwrap();
        assert!(snap.is_dirty, "VST3-only edit must mark sample editor dirty for A/B");
        assert!(snap.metrics.unwrap().sample_peak_db < -15.0, "expected attenuated peak, got {}", snap.metrics.unwrap().sample_peak_db);

        // Open mock editor and click Play: must trigger exactly ONE re-render and start playing (no infinite loop!).
        app.sample_editor_toggle_vst3_editor(&slot_id).unwrap();
        let before = counter.load(Ordering::Relaxed);
        app.sample_editor_play_from(0.0);
        settle(&mut app);
        let after = counter.load(Ordering::Relaxed);
        assert!(after > before, "Play with open editor must re-render");
        assert!(app.sample_editor_snapshot().unwrap().is_playing, "must start playback after single re-render");
        app.sample_editor_stop();

        // Async SaveWav bounce must bake the VST3 attenuation into the exported WAV.
        let out_wav = scratch.path("bounced_fx.wav");
        app.sample_editor_start_bounce(SampleBounceTarget::SaveWav(out_wav.clone()), false).unwrap();
        settle(&mut app);
        let decoded = dawsu_audio::decode(&out_wav).unwrap();
        let peak = decoded.samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(peak < 0.15, "exported WAV must contain VST3 -12 dB attenuation, got peak={peak}");

        // Async silent-output confirmation flow: attach 0.0 gain mock, bounce without allow_silent -> pending_silent_bounce.
        let silent_id = app.sample_editor_attach_mock_vst3("Mute", Box::new(DelayAndTailMock::new(0, 0.0)));
        settle(&mut app);
        let silent_wav = scratch.path("silent_fx.wav");
        app.sample_editor_start_bounce(SampleBounceTarget::SaveWav(silent_wav.clone()), false).unwrap();
        settle(&mut app);
        assert_eq!(app.sample_editor_snapshot().unwrap().pending_silent_bounce, Some(SampleBounceTarget::SaveWav(silent_wav.clone())));
        app.sample_editor_start_bounce(SampleBounceTarget::SaveWav(silent_wav.clone()), true).unwrap();
        settle(&mut app);
        assert!(silent_wav.is_file());

        // Reset with default recipe + active VST3 slots must unload slots and restore dry audio.
        let _ = silent_id;
        app.sample_editor_reset();
        settle(&mut app);
        let after_reset = app.sample_editor_snapshot().unwrap();
        assert!(!after_reset.is_dirty);
        assert!(after_reset.vst3_slots.is_empty());
        assert!(after_reset.metrics.unwrap().sample_peak_db > -10.0);
    }

    #[test]
    fn recipe_edit_during_async_vst3_bounce_does_not_cancel_or_drop_bounce() {
        let (scratch, mut app, osu) = open_test_map("se-vst3-bounce-concurrent-edit");
        app.open_sample_editor_for_file(&osu.with_file_name("normal-hitclap.wav")).unwrap();
        settle(&mut app);

        let _slot_id = app.sample_editor_attach_mock_vst3("GainDrop", Box::new(DelayAndTailMock::new(0, 0.25)));
        settle(&mut app);

        let out_wav = scratch.path("concurrent_edit_bounce.wav");
        app.sample_editor_start_bounce(SampleBounceTarget::SaveWav(out_wav.clone()), false).unwrap();
        // Immediately nudge a recipe parameter while the async bounce is in flight.
        app.sample_editor_set_recipe(dawsu_sample_editor::SampleEditRecipe { gain_db: -3.0, ..Default::default() }, true);
        settle(&mut app);

        assert!(out_wav.is_file(), "async bounce must complete even when a recipe edit arrives mid-bounce");
        assert!(app.sample_editor_snapshot().unwrap().error.is_none(), "no spurious 'Bounce cancelled.' error");
    }
}
