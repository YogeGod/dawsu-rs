//! Per-map mixer insert VST3 effects, weighted-DAG PDC routing, live backend tracking,
//! and snapshot projection. Pure state-machine transitions live in `mixer_fx_ops.rs`.

use crate::manager::Vst3Manager;
pub use crate::mixer_fx_types::{
    AbBank, AvailableEffectView, FxSlotConfig, FxSlotView, MAX_INSERTS_PER_STRIP, MAX_MIXER_FX_UNDO, MixerFxMutation, MixerFxSession, MixerFxSnapshot,
    available_effects_from, normalize_strip_key,
};
#[cfg(any(test, feature = "mock-host"))]
use crate::shm_fx::TestEffectHost;
use crate::shm_fx::{FxSlotRuntime, SharedSlotProcessor, ShmEffectProcessor, SpawnedEffectResult};
use crate::types::PluginRole;
use dawsu_audio::{
    AudioEffectProcessor, FxInsertSpec, FxStripSpec, MixerFxGraph, PdcNode, STRIP_DRY, STRIP_HITSOUNDS, STRIP_LANE_BASE, STRIP_MASTER, STRIP_SONG, compute_pdc,
};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::rules::project_lane_key;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
#[cfg(any(test, feature = "mock-host"))]
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

pub(crate) enum LiveBackend {
    Vst3 {
        instance_id: String,
    },
    #[cfg(any(test, feature = "mock-host"))]
    Mock {
        id: String,
        editor_open: bool,
        state: String,
        bypassed: bool,
    },
    Unavailable {
        reason: String,
    },
}

pub(crate) struct LiveSlotState {
    pub(crate) plugin_path: String,
    pub(crate) plugin_uid: Option<String>,
    pub(crate) backend: LiveBackend,
    pub(crate) runtime: Arc<FxSlotRuntime>,
    pub(crate) processor: Option<Arc<Mutex<Box<dyn AudioEffectProcessor>>>>,
}

#[derive(Default)]
pub struct MixerFxManager {
    pub(crate) session: MixerFxSession,
    pub(crate) live: BTreeMap<String, LiveSlotState>,
    pub(crate) lane_strip_ids: BTreeMap<String, u32>,
    pub(crate) next_slot_seq: u64,
    pub(crate) revision: u64,
    pub(crate) undo_stack: VecDeque<MixerFxSession>,
    pub(crate) redo_stack: Vec<MixerFxSession>,
    /// The delay that the last graph has room for.
    graph_room: u32,
    #[cfg(any(test, feature = "mock-host"))]
    pub(crate) test_host: Option<Box<dyn TestEffectHost>>,
}

impl MixerFxManager {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn session(&self) -> &MixerFxSession {
        &self.session
    }

    pub fn strip_id_for_sample(&self, sample: &SampleIdentity) -> u32 {
        let key = format!("lane:{}", project_lane_key(sample));
        self.lane_strip_ids.get(&key).copied().unwrap_or(STRIP_DRY)
    }

    pub fn bump_revision(&mut self) {
        self.rebuild_lane_strip_ids();
        self.revision = self.revision.wrapping_add(1);
    }

    pub(crate) fn push_undo(&mut self, before: MixerFxSession) {
        if self.undo_stack.len() >= MAX_MIXER_FX_UNDO {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(before);
        self.redo_stack.clear();
    }

    pub(crate) fn rebuild_lane_strip_ids(&mut self) {
        self.lane_strip_ids.clear();
        let mut idx = 0u32;
        for (strip_key, slots) in &self.session.strips {
            if strip_key.starts_with("lane:") && !slots.is_empty() {
                self.lane_strip_ids.insert(strip_key.clone(), STRIP_LANE_BASE.saturating_add(idx));
                idx = idx.saturating_add(1);
            }
        }
    }

    pub(crate) fn next_slot_id(&mut self) -> String {
        self.next_slot_seq += 1;
        format!("fx-{}", self.next_slot_seq)
    }

    pub fn has_test_host(&self) -> bool {
        #[cfg(any(test, feature = "mock-host"))]
        {
            self.test_host.is_some()
        }
        #[cfg(not(any(test, feature = "mock-host")))]
        {
            false
        }
    }

    fn strip_own_latency(&self, strip_key: &str) -> u32 {
        self.session.strips.get(strip_key).map_or(0, |slots| {
            slots.iter().fold(0u32, |acc, slot| {
                let lat = self.live.get(&slot.slot_id).map_or(0, |live| live.runtime.latency());
                acc.saturating_add(lat)
            })
        })
    }

    pub fn total_pdc_samples(&self) -> u32 {
        if self.session.is_empty() {
            return 0;
        }
        let mut nodes = vec![
            PdcNode { id: STRIP_DRY, own_latency: 0, outputs: vec![STRIP_HITSOUNDS] },
            PdcNode { id: STRIP_SONG, own_latency: self.strip_own_latency("song"), outputs: vec![STRIP_MASTER] },
            PdcNode { id: STRIP_HITSOUNDS, own_latency: self.strip_own_latency("hitsounds"), outputs: vec![STRIP_MASTER] },
            PdcNode { id: STRIP_MASTER, own_latency: self.strip_own_latency("master"), outputs: vec![] },
        ];
        for (strip_key, &strip_id) in &self.lane_strip_ids {
            nodes.push(PdcNode { id: strip_id, own_latency: self.strip_own_latency(strip_key), outputs: vec![STRIP_HITSOUNDS] });
        }
        compute_pdc(&nodes).map_or(0, |plan| plan.total_latency)
    }

    /// Whether an effect reports a longer delay than the last graph can hold.
    pub fn needs_more_delay_room(&self) -> bool {
        self.total_pdc_samples() > self.graph_room
    }

    pub fn build_fx_graph(&mut self, sample_rate: u32) -> Option<Box<MixerFxGraph>> {
        if self.session.is_empty() {
            return None;
        }
        let build_inserts = |strip_key: &str| -> Vec<FxInsertSpec> {
            self.session
                .strips
                .get(strip_key)
                .into_iter()
                .flatten()
                .filter_map(|slot| {
                    let live = self.live.get(&slot.slot_id)?;
                    let inner = live.processor.as_ref()?;
                    Some(FxInsertSpec::new(Box::new(SharedSlotProcessor { inner: Arc::clone(inner), runtime: Arc::clone(&live.runtime) })))
                })
                .collect()
        };

        let mut specs = vec![
            FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
            FxStripSpec { id: STRIP_SONG, inserts: build_inserts("song"), outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_HITSOUNDS, inserts: build_inserts("hitsounds"), outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_MASTER, inserts: build_inserts("master"), outputs: vec![] },
        ];
        for (strip_key, &strip_id) in &self.lane_strip_ids {
            specs.push(FxStripSpec { id: strip_id, inserts: build_inserts(strip_key), outputs: vec![(STRIP_HITSOUNDS, 1.0)] });
        }

        let graph = MixerFxGraph::new(sample_rate, specs).ok()?;
        self.graph_room = graph.delay_room();
        Some(Box::new(graph))
    }

    pub(crate) fn spawn_slot_live(&mut self, slot: &FxSlotConfig, vst3: &mut Vst3Manager, sample_rate_hz: u32) {
        let runtime = FxSlotRuntime::new(slot.bypassed, slot.wet_dry, 0);
        let active_state = match slot.active_bank {
            AbBank::A => slot.state_a_b64.as_deref(),
            AbBank::B => slot.state_b_b64.as_deref().or(slot.state_a_b64.as_deref()),
        };

        #[cfg(any(test, feature = "mock-host"))]
        if let Some(host) = &mut self.test_host {
            match host.spawn_effect(&slot.plugin_path, slot.plugin_uid.as_deref(), Arc::clone(&runtime)) {
                Ok((id, proc_box, mut initial_state)) => {
                    if let Some(saved) = active_state
                        && !saved.is_empty()
                    {
                        let _ = host.set_state(&id, saved);
                        initial_state = saved.to_string();
                    }
                    let _ = host.set_bypass(&id, slot.bypassed);
                    runtime.latency_samples.store(proc_box.latency_samples(), Ordering::Release);
                    self.live.insert(
                        slot.slot_id.clone(),
                        LiveSlotState {
                            plugin_path: slot.plugin_path.clone(),
                            plugin_uid: slot.plugin_uid.clone(),
                            backend: LiveBackend::Mock { id, editor_open: false, state: initial_state, bypassed: slot.bypassed },
                            runtime,
                            processor: Some(Arc::new(Mutex::new(proc_box))),
                        },
                    );
                    return;
                }
                Err(reason) => {
                    self.live.insert(
                        slot.slot_id.clone(),
                        LiveSlotState {
                            plugin_path: slot.plugin_path.clone(),
                            plugin_uid: slot.plugin_uid.clone(),
                            backend: LiveBackend::Unavailable { reason },
                            runtime,
                            processor: None,
                        },
                    );
                    return;
                }
            }
        }

        match vst3.load_effect_at_rate(PathBuf::from(&slot.plugin_path), slot.plugin_uid.clone(), sample_rate_hz) {
            Ok(summary) => {
                if let Some(saved) = active_state
                    && !saved.is_empty()
                {
                    let warnings = Arc::clone(vst3.warnings());
                    warnings.apply_fx_state(vst3.set_plugin_state(&summary.id, saved), Path::new(&slot.plugin_path));
                }
                let _ = vst3.set_plugin_bypass(&summary.id, slot.bypassed);
                let processor = vst3.take_shm(&summary.id).ok().flatten().map(|shm| {
                    let proc_box: Box<dyn AudioEffectProcessor> = Box::new(ShmEffectProcessor::new(shm, Arc::clone(&runtime)));
                    Arc::new(Mutex::new(proc_box))
                });
                self.live.insert(
                    slot.slot_id.clone(),
                    LiveSlotState {
                        plugin_path: slot.plugin_path.clone(),
                        plugin_uid: slot.plugin_uid.clone(),
                        backend: LiveBackend::Vst3 { instance_id: summary.id },
                        runtime,
                        processor,
                    },
                );
            }
            Err(err) => {
                self.live.insert(
                    slot.slot_id.clone(),
                    LiveSlotState {
                        plugin_path: slot.plugin_path.clone(),
                        plugin_uid: slot.plugin_uid.clone(),
                        backend: LiveBackend::Unavailable { reason: err.to_string() },
                        runtime,
                        processor: None,
                    },
                );
            }
        }
    }

    pub(crate) fn attach_spawned_slot(&mut self, slot: &FxSlotConfig, vst3: &mut Vst3Manager, result: SpawnedEffectResult) -> Result<Option<String>, String> {
        let runtime = FxSlotRuntime::new(slot.bypassed, slot.wet_dry, 0);
        match result {
            Ok((session, initial_state)) => {
                let summary = vst3.insert_loaded_session(PathBuf::from(&slot.plugin_path), slot.plugin_uid.clone(), PluginRole::Effect, session);
                let processor = vst3.take_shm(&summary.id).ok().flatten().map(|shm| {
                    let proc_box: Box<dyn AudioEffectProcessor> = Box::new(ShmEffectProcessor::new(shm, Arc::clone(&runtime)));
                    Arc::new(Mutex::new(proc_box))
                });
                self.live.insert(
                    slot.slot_id.clone(),
                    LiveSlotState {
                        plugin_path: slot.plugin_path.clone(),
                        plugin_uid: slot.plugin_uid.clone(),
                        backend: LiveBackend::Vst3 { instance_id: summary.id },
                        runtime,
                        processor,
                    },
                );
                Ok(initial_state)
            }
            Err(reason) => {
                self.live.insert(
                    slot.slot_id.clone(),
                    LiveSlotState {
                        plugin_path: slot.plugin_path.clone(),
                        plugin_uid: slot.plugin_uid.clone(),
                        backend: LiveBackend::Unavailable { reason: reason.clone() },
                        runtime,
                        processor: None,
                    },
                );
                Err(reason)
            }
        }
    }

    pub(crate) fn unload_slot_live(&mut self, slot_id: &str, vst3: &mut Vst3Manager) {
        let Some(live) = self.live.remove(slot_id) else {
            return;
        };
        match live.backend {
            LiveBackend::Vst3 { instance_id } => {
                let _ = vst3.unload_plugin(&instance_id);
            }
            #[cfg(any(test, feature = "mock-host"))]
            LiveBackend::Mock { id, .. } => {
                if let Some(host) = &mut self.test_host {
                    host.unload(&id);
                }
            }
            LiveBackend::Unavailable { .. } => {}
        }
    }

    pub fn unload_slots_live(&mut self, ids: &[String], vst3: &mut Vst3Manager) {
        for id in ids {
            self.unload_slot_live(id, vst3);
        }
    }

    pub(crate) fn sync_live_slot_params(&mut self, slot: &FxSlotConfig, vst3: &mut Vst3Manager, restore_state: bool) {
        let Some(live) = self.live.get_mut(&slot.slot_id) else {
            return;
        };
        live.runtime.set_bypassed(slot.bypassed);
        live.runtime.set_wet_dry(slot.wet_dry);
        let desired_state = match slot.active_bank {
            AbBank::A => slot.state_a_b64.as_deref(),
            AbBank::B => slot.state_b_b64.as_deref().or(slot.state_a_b64.as_deref()),
        };
        match &mut live.backend {
            LiveBackend::Vst3 { instance_id } => {
                let _ = vst3.set_plugin_bypass(instance_id, slot.bypassed);
                if restore_state
                    && let Some(state) = desired_state
                    && !state.is_empty()
                {
                    let warnings = Arc::clone(vst3.warnings());
                    warnings.apply_fx_state(vst3.set_plugin_state(instance_id, state), Path::new(&live.plugin_path));
                }
            }
            #[cfg(any(test, feature = "mock-host"))]
            LiveBackend::Mock { id, state: mock_state, bypassed, .. } => {
                *bypassed = slot.bypassed;
                if let Some(host) = &mut self.test_host {
                    let _ = host.set_bypass(id, slot.bypassed);
                    if restore_state
                        && let Some(saved) = desired_state
                        && !saved.is_empty()
                    {
                        let _ = host.set_state(id, saved);
                        *mock_state = saved.to_string();
                    }
                }
            }
            LiveBackend::Unavailable { .. } => {}
        }
    }

    pub(crate) fn capture_live_state(&mut self, slot_id: &str, vst3: &mut Vst3Manager) -> Option<String> {
        let live = self.live.get(slot_id)?;
        match &live.backend {
            LiveBackend::Vst3 { instance_id } => {
                let warnings = Arc::clone(vst3.warnings());
                warnings.fx_state_or_warn(vst3.get_plugin_state(instance_id), Path::new(&live.plugin_path))
            }
            #[cfg(any(test, feature = "mock-host"))]
            LiveBackend::Mock { id, state, .. } => {
                if let Some(host) = &mut self.test_host {
                    host.get_state(id).ok().or_else(|| Some(state.clone()))
                } else {
                    Some(state.clone())
                }
            }
            LiveBackend::Unavailable { .. } => None,
        }
    }

    pub(crate) fn open_slot_editor(&mut self, slot_id: &str, vst3: &mut Vst3Manager) -> Result<(), String> {
        let live = self.live.get_mut(slot_id).ok_or_else(|| format!("FX slot {slot_id} is not loaded"))?;
        match &mut live.backend {
            LiveBackend::Vst3 { instance_id } => vst3.open_editor(instance_id).map_err(|e| e.to_string()),
            #[cfg(any(test, feature = "mock-host"))]
            LiveBackend::Mock { id, editor_open, .. } => {
                if let Some(host) = &mut self.test_host {
                    host.open_editor(id)?;
                }
                *editor_open = true;
                Ok(())
            }
            LiveBackend::Unavailable { reason } => Err(reason.clone()),
        }
    }

    pub(crate) fn close_slot_editor(&mut self, slot_id: &str, vst3: &mut Vst3Manager) -> Result<(), String> {
        let Some(live) = self.live.get_mut(slot_id) else {
            return Ok(());
        };
        match &mut live.backend {
            LiveBackend::Vst3 { instance_id } => vst3.close_editor(instance_id).map_err(|e| e.to_string()),
            #[cfg(any(test, feature = "mock-host"))]
            LiveBackend::Mock { id, editor_open, .. } => {
                if let Some(host) = &mut self.test_host {
                    let _ = host.close_editor(id);
                }
                *editor_open = false;
                Ok(())
            }
            LiveBackend::Unavailable { .. } => Ok(()),
        }
    }

    pub(crate) fn reconcile_live(&mut self, vst3: &mut Vst3Manager, sample_rate_hz: u32, restore_state: bool) -> Vec<String> {
        let mut desired: BTreeMap<String, FxSlotConfig> = BTreeMap::new();
        for slots in self.session.strips.values() {
            for slot in slots {
                desired.insert(slot.slot_id.clone(), slot.clone());
            }
        }

        let existing_ids: Vec<String> = self.live.keys().cloned().collect();
        let mut stale_ids = Vec::new();
        for id in existing_ids {
            let keep = desired
                .get(&id)
                .is_some_and(|slot| self.live.get(&id).is_some_and(|live| live.plugin_path == slot.plugin_path && live.plugin_uid == slot.plugin_uid));
            if !keep {
                stale_ids.push(id);
            }
        }

        for slot in desired.values() {
            let is_stale_replacement = stale_ids.iter().any(|s| s == &slot.slot_id);
            if self.live.contains_key(&slot.slot_id) && !is_stale_replacement {
                self.sync_live_slot_params(slot, vst3, restore_state);
            } else {
                if is_stale_replacement {
                    self.unload_slot_live(&slot.slot_id, vst3);
                    stale_ids.retain(|s| s != &slot.slot_id);
                }
                self.spawn_slot_live(slot, vst3, sample_rate_hz);
            }
        }
        self.rebuild_lane_strip_ids();
        stale_ids
    }

    pub fn unload_all(&mut self, vst3: &mut Vst3Manager) {
        let ids: Vec<String> = self.live.keys().cloned().collect();
        for id in ids {
            self.unload_slot_live(&id, vst3);
        }
        self.session.strips.clear();
        self.lane_strip_ids.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    /// The effects of `strip` in order, as the Mixer shows them.
    pub fn strip_views(&self, vst3: &Vst3Manager, strip: &str) -> Vec<FxSlotView> {
        self.session.strips.get(strip).into_iter().flatten().map(|slot| self.slot_view(vst3, slot)).collect()
    }

    pub(crate) fn slot_view(&self, vst3: &Vst3Manager, slot: &FxSlotConfig) -> FxSlotView {
        let live = self.live.get(&slot.slot_id);
        let (editor_open, alive, available, latency_samples, late_blocks, reason) = match live {
            Some(live) => {
                let latency = live.runtime.latency();
                let late = live.runtime.late_blocks();
                match &live.backend {
                    LiveBackend::Vst3 { instance_id } => {
                        let ed = vst3.instance_editor_open(instance_id);
                        (ed.unwrap_or(false), ed.is_some(), true, latency, late, None)
                    }
                    #[cfg(any(test, feature = "mock-host"))]
                    LiveBackend::Mock { editor_open, .. } => (*editor_open, true, true, latency, late, None),
                    LiveBackend::Unavailable { reason } => (false, false, false, latency, late, Some(reason.clone())),
                }
            }
            None => (false, false, false, 0, 0, Some("Not initialized".into())),
        };
        FxSlotView {
            slot_id: slot.slot_id.clone(),
            plugin_path: slot.plugin_path.clone(),
            plugin_uid: slot.plugin_uid.clone(),
            name: slot.name.clone(),
            bypassed: slot.bypassed,
            wet_dry: slot.wet_dry,
            active_bank: slot.active_bank,
            has_state_a: slot.state_a_b64.as_ref().is_some_and(|s| !s.is_empty()),
            has_state_b: slot.state_b_b64.as_ref().is_some_and(|s| !s.is_empty()),
            pinned: slot.pinned,
            editor_open,
            alive,
            available,
            latency_samples,
            late_blocks,
            unavailable_reason: reason,
        }
    }

    pub fn snapshot(&self, vst3: &Vst3Manager, sample_rate: u32) -> MixerFxSnapshot {
        let available_effects = available_effects_from(vst3);

        let mut strips = BTreeMap::new();
        for (strip_key, slots) in &self.session.strips {
            let views: Vec<FxSlotView> = slots.iter().map(|slot| self.slot_view(vst3, slot)).collect();
            if !views.is_empty() {
                strips.insert(strip_key.clone(), views);
            }
        }

        MixerFxSnapshot {
            revision: self.revision,
            total_pdc_samples: self.total_pdc_samples(),
            sample_rate: sample_rate.max(1),
            can_undo: !self.undo_stack.is_empty(),
            can_redo: !self.redo_stack.is_empty(),
            sidecar_available: vst3.is_sidecar_available(),
            available_effects,
            strips,
        }
    }
}
