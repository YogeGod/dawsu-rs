//! Pure state-machine transitions for [`MixerFxManager`]: add/remove/move/bypass/wet_dry/A-B,
//! Single-Window Swap + Pin editor management, undo/redo, and session restore.

use crate::manager::Vst3Manager;
use crate::mixer_fx::{
    AbBank, FxSlotConfig, LiveBackend, MAX_INSERTS_PER_STRIP, MAX_MIXER_FX_UNDO, MixerFxManager, MixerFxMutation, MixerFxSession, normalize_strip_key,
};
#[cfg(any(test, feature = "mock-host"))]
use crate::shm_fx::TestEffectHost;
use crate::shm_fx::{SpawnedEffectResult, SpawnedSlotOutcome};
use std::path::PathBuf;

fn find_slot_mut<'a>(session: &'a mut MixerFxSession, strip_key: &str, slot_id: &str) -> Result<&'a mut FxSlotConfig, String> {
    session
        .strips
        .get_mut(strip_key)
        .and_then(|slots| slots.iter_mut().find(|slot| slot.slot_id == slot_id))
        .ok_or_else(|| format!("FX slot {slot_id} not found on strip {strip_key}"))
}

fn default_plugin_name(plugin_path: &str, explicit_name: Option<String>) -> String {
    if let Some(name) = explicit_name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        return name;
    }
    PathBuf::from(plugin_path).file_stem().and_then(|s| s.to_str()).map(str::to_string).filter(|s| !s.is_empty()).unwrap_or_else(|| "VST3 Effect".to_string())
}

impl MixerFxManager {
    pub fn prepare_add_insert(
        &mut self,
        strip: &str,
        plugin_path: String,
        plugin_uid: Option<String>,
        name: Option<String>,
    ) -> Result<(String, FxSlotConfig), String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let count = self.session.strips.get(&strip_key).map_or(0, Vec::len);
        if count >= MAX_INSERTS_PER_STRIP {
            return Err(format!("A mixer strip supports at most {MAX_INSERTS_PER_STRIP} insert effects."));
        }

        // Strict per-instance sidecar isolation: verify load succeeds before pushing onto undo/session.
        let slot_id = self.next_slot_id();
        let display_name = default_plugin_name(&plugin_path, name);
        let config = FxSlotConfig {
            slot_id,
            plugin_path,
            plugin_uid,
            name: display_name,
            bypassed: false,
            wet_dry: 1.0,
            active_bank: AbBank::A,
            state_a_b64: None,
            state_b_b64: None,
            pinned: false,
        };
        Ok((strip_key, config))
    }

    pub fn add_insert(
        &mut self,
        vst3: &mut Vst3Manager,
        sample_rate_hz: u32,
        strip: &str,
        plugin_path: String,
        plugin_uid: Option<String>,
        name: Option<String>,
    ) -> Result<MixerFxMutation, String> {
        let (strip_key, config) = self.prepare_add_insert(strip, plugin_path, plugin_uid, name)?;
        self.load_and_push(vst3, sample_rate_hz, strip_key, config)
    }

    /// Adds a copy of the insert `slot_id` of strip `from`, with its current settings, at the end
    /// of strip `to`.
    pub fn copy_insert(&mut self, vst3: &mut Vst3Manager, sample_rate_hz: u32, from: &str, slot_id: &str, to: &str) -> Result<MixerFxMutation, String> {
        let from = normalize_strip_key(from).ok_or_else(|| format!("Unknown mixer strip '{from}'."))?;
        let source = find_slot_mut(&mut self.session, &from, slot_id)?.clone();
        let source = self.with_current_settings(vst3, source);
        let (strip_key, new) = self.prepare_add_insert(to, source.plugin_path.clone(), source.plugin_uid.clone(), Some(source.name.clone()))?;
        self.load_and_push(vst3, sample_rate_hz, strip_key, FxSlotConfig { slot_id: new.slot_id, pinned: false, ..source })
    }

    /// `slot` with what its plug-in is set to right now in its active bank.
    fn with_current_settings(&mut self, vst3: &mut Vst3Manager, mut slot: FxSlotConfig) -> FxSlotConfig {
        if let Some(state) = self.capture_live_state(&slot.slot_id, vst3) {
            match slot.active_bank {
                AbBank::A => slot.state_a_b64 = Some(state),
                AbBank::B => slot.state_b_b64 = Some(state),
            }
        }
        slot
    }

    /// The effects of `strip` that are not bypassed, in order, with their current settings. Only an
    /// open plug-in window can have newer ones than the session: closing it keeps them there.
    pub fn effects_that_are_on(&mut self, vst3: &mut Vst3Manager, strip: &str) -> Vec<FxSlotConfig> {
        let slots = self.session.strips.get(strip).cloned().unwrap_or_default();
        let on = slots.into_iter().filter(|slot| !slot.bypassed);
        on.map(|slot| if self.slot_view(vst3, &slot).editor_open { self.with_current_settings(vst3, slot) } else { slot }).collect()
    }

    /// Loads `config`'s plug-in, then adds it to the strip as one undo step.
    fn load_and_push(&mut self, vst3: &mut Vst3Manager, sample_rate_hz: u32, strip_key: String, config: FxSlotConfig) -> Result<MixerFxMutation, String> {
        self.spawn_slot_live(&config, vst3, sample_rate_hz);
        let unavailable_err = self.live.get(&config.slot_id).and_then(|live| match &live.backend {
            LiveBackend::Unavailable { reason } => Some(reason.clone()),
            _ => None,
        });
        if let Some(reason) = unavailable_err {
            self.live.remove(&config.slot_id);
            return Err(reason);
        }
        let mut stored = config;
        if stored.state_a_b64.is_none() {
            stored.state_a_b64 = self.capture_live_state(&stored.slot_id, vst3);
        }

        let before = self.session.clone();
        self.push_undo(before);
        self.session.strips.entry(strip_key).or_default().push(stored);
        self.rebuild_lane_strip_ids();
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: true, resync_cues: true, unload_after_graph: Vec::new() })
    }

    pub fn finish_spawned_add_insert(
        &mut self,
        vst3: &mut Vst3Manager,
        strip_key: String,
        mut config: FxSlotConfig,
        spawn_result: SpawnedEffectResult,
    ) -> Result<MixerFxMutation, String> {
        let count = self.session.strips.get(&strip_key).map_or(0, Vec::len);
        if count >= MAX_INSERTS_PER_STRIP {
            if let Ok((mut session, _)) = spawn_result {
                let _ = session.quit();
            }
            return Err(format!("A mixer strip supports at most {MAX_INSERTS_PER_STRIP} insert effects."));
        }
        let initial_state = self.attach_spawned_slot(&config, vst3, spawn_result).inspect_err(|_| {
            self.live.remove(&config.slot_id);
        })?;
        config.state_a_b64 = initial_state;
        let before = self.session.clone();
        self.push_undo(before);
        self.session.strips.entry(strip_key).or_default().push(config);
        self.rebuild_lane_strip_ids();
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: true, resync_cues: true, unload_after_graph: Vec::new() })
    }

    /// Synchronously restores `saved` (unloading previous slots first). Returns stale slot IDs
    /// that must be unloaded via [`Self::unload_slots_live`] AFTER pushing the rebuilt audio graph.
    pub fn restore_from_session(&mut self, saved: Option<MixerFxSession>, vst3: &mut Vst3Manager, sample_rate_hz: u32) -> Vec<String> {
        self.unload_all(vst3);
        let Some(mut session) = saved else {
            return Vec::new();
        };
        session.normalize();
        let mut max_seq = self.next_slot_seq;
        for slots in session.strips.values() {
            for slot in slots {
                if let Some(n) = slot.slot_id.strip_prefix("fx-").and_then(|s| s.parse::<u64>().ok()) {
                    max_seq = max_seq.max(n);
                }
            }
        }
        self.next_slot_seq = max_seq;
        self.session = session;
        let stale = self.reconcile_live(vst3, sample_rate_hz, true);
        self.revision = self.revision.wrapping_add(1);
        stale
    }

    pub fn begin_restore_session(&mut self, saved: Option<MixerFxSession>, vst3: &mut Vst3Manager) -> Vec<FxSlotConfig> {
        self.unload_all(vst3);
        let Some(mut session) = saved else {
            return Vec::new();
        };
        session.normalize();
        let mut max_seq = self.next_slot_seq;
        let mut desired_slots = Vec::new();
        for slots in session.strips.values() {
            for slot in slots {
                if let Some(n) = slot.slot_id.strip_prefix("fx-").and_then(|s| s.parse::<u64>().ok()) {
                    max_seq = max_seq.max(n);
                }
                desired_slots.push(slot.clone());
            }
        }
        self.next_slot_seq = max_seq;
        self.session = session;
        self.rebuild_lane_strip_ids();
        self.revision = self.revision.wrapping_add(1);
        desired_slots
    }

    pub fn finish_spawned_restore_slots(&mut self, outcomes: Vec<SpawnedSlotOutcome>, vst3: &mut Vst3Manager) -> bool {
        let mut any_attached = false;
        for (slot, result) in outcomes {
            let still_present = self.session.strips.values().any(|slots| slots.iter().any(|s| s.slot_id == slot.slot_id));
            if !still_present {
                if let Ok((mut session, _)) = result {
                    let _ = session.quit();
                }
                continue;
            }
            let _ = self.attach_spawned_slot(&slot, vst3, result);
            any_attached = true;
        }
        any_attached
    }

    pub fn remove_insert(&mut self, strip: &str, slot_id: &str) -> Result<MixerFxMutation, String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let pos = self
            .session
            .strips
            .get(&strip_key)
            .and_then(|slots| slots.iter().position(|s| s.slot_id == slot_id))
            .ok_or_else(|| format!("FX slot {slot_id} not found on strip {strip_key}"))?;
        let before = self.session.clone();
        self.push_undo(before);
        if let Some(slots) = self.session.strips.get_mut(&strip_key) {
            slots.remove(pos);
            if slots.is_empty() {
                self.session.strips.remove(&strip_key);
            }
        }
        self.rebuild_lane_strip_ids();
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: true, resync_cues: true, unload_after_graph: vec![slot_id.to_string()] })
    }

    pub fn move_insert(&mut self, strip: &str, slot_id: &str, to_index: usize) -> Result<MixerFxMutation, String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let (from_idx, dest) = {
            let slots = self.session.strips.get(&strip_key).ok_or_else(|| format!("FX slot {slot_id} not found on strip {strip_key}"))?;
            let from_idx = slots.iter().position(|s| s.slot_id == slot_id).ok_or_else(|| format!("FX slot {slot_id} not found on strip {strip_key}"))?;
            let dest = to_index.min(slots.len().saturating_sub(1));
            (from_idx, dest)
        };
        if dest == from_idx {
            return Ok(MixerFxMutation::default());
        }
        let before = self.session.clone();
        self.push_undo(before);
        if let Some(slots) = self.session.strips.get_mut(&strip_key) {
            let item = slots.remove(from_idx);
            slots.insert(dest, item);
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: true, resync_cues: false, unload_after_graph: Vec::new() })
    }

    pub fn set_bypass(&mut self, vst3: &mut Vst3Manager, strip: &str, slot_id: &str, bypassed: bool) -> Result<MixerFxMutation, String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let before = self.session.clone();
        let updated = {
            let slot = find_slot_mut(&mut self.session, &strip_key, slot_id)?;
            if slot.bypassed == bypassed {
                return Ok(MixerFxMutation::default());
            }
            slot.bypassed = bypassed;
            slot.clone()
        };
        self.push_undo(before);
        self.sync_live_slot_params(&updated, vst3, false);
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: false, resync_cues: false, unload_after_graph: Vec::new() })
    }

    pub fn set_wet_dry(&mut self, vst3: &mut Vst3Manager, strip: &str, slot_id: &str, wet_dry: f32) -> Result<MixerFxMutation, String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let clamped = if wet_dry.is_finite() {
            wet_dry.clamp(0.0, 1.0)
        } else {
            return Err("Wet/dry mix must be finite.".into());
        };
        let before = self.session.clone();
        let updated = {
            let slot = find_slot_mut(&mut self.session, &strip_key, slot_id)?;
            if (slot.wet_dry - clamped).abs() < 1e-5 {
                return Ok(MixerFxMutation::default());
            }
            slot.wet_dry = clamped;
            slot.clone()
        };
        self.push_undo(before);
        self.sync_live_slot_params(&updated, vst3, false);
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: false, resync_cues: false, unload_after_graph: Vec::new() })
    }

    pub fn switch_ab(&mut self, vst3: &mut Vst3Manager, strip: &str, slot_id: &str) -> Result<MixerFxMutation, String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let before = self.session.clone();
        let live_state = self.capture_live_state(slot_id, vst3);
        let updated = {
            let slot = find_slot_mut(&mut self.session, &strip_key, slot_id)?;
            match slot.active_bank {
                AbBank::A => {
                    if let Some(state) = live_state {
                        slot.state_a_b64 = Some(state);
                    }
                    if slot.state_b_b64.is_none() {
                        slot.state_b_b64 = slot.state_a_b64.clone();
                    }
                    slot.active_bank = AbBank::B;
                }
                AbBank::B => {
                    if let Some(state) = live_state {
                        slot.state_b_b64 = Some(state);
                    }
                    if slot.state_a_b64.is_none() {
                        slot.state_a_b64 = slot.state_b_b64.clone();
                    }
                    slot.active_bank = AbBank::A;
                }
            }
            slot.clone()
        };
        self.push_undo(before);
        self.sync_live_slot_params(&updated, vst3, true);
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: false, resync_cues: false, unload_after_graph: Vec::new() })
    }

    pub fn copy_ab(&mut self, vst3: &mut Vst3Manager, strip: &str, slot_id: &str) -> Result<MixerFxMutation, String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let before = self.session.clone();
        let live_state = self.capture_live_state(slot_id, vst3);
        let slot = find_slot_mut(&mut self.session, &strip_key, slot_id)?;
        match slot.active_bank {
            AbBank::A => {
                if let Some(state) = live_state {
                    slot.state_a_b64 = Some(state);
                }
                slot.state_b_b64 = slot.state_a_b64.clone();
            }
            AbBank::B => {
                if let Some(state) = live_state {
                    slot.state_b_b64 = Some(state);
                }
                slot.state_a_b64 = slot.state_b_b64.clone();
            }
        }
        self.push_undo(before);
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: false, resync_cues: false, unload_after_graph: Vec::new() })
    }

    pub fn open_editor(&mut self, vst3: &mut Vst3Manager, strip: &str, slot_id: &str) -> Result<(), String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let _ = find_slot_mut(&mut self.session, &strip_key, slot_id)?;

        // Single-Window Swap + Pin: close every other unpinned slot's native editor.
        let unpinned_others: Vec<String> =
            self.session.strips.values().flatten().filter(|slot| slot.slot_id != slot_id && !slot.pinned).map(|slot| slot.slot_id.clone()).collect();
        for other_id in unpinned_others {
            let _ = self.close_slot_editor(&other_id, vst3);
        }

        self.open_slot_editor(slot_id, vst3)?;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn close_editor(&mut self, vst3: &mut Vst3Manager, strip: &str, slot_id: &str) -> Result<(), String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let _ = find_slot_mut(&mut self.session, &strip_key, slot_id)?;
        let captured = self.capture_live_state(slot_id, vst3);
        if let Some(state) = captured
            && let Ok(slot) = find_slot_mut(&mut self.session, &strip_key, slot_id)
        {
            match slot.active_bank {
                AbBank::A => slot.state_a_b64 = Some(state),
                AbBank::B => slot.state_b_b64 = Some(state),
            }
        }
        self.close_slot_editor(slot_id, vst3)?;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn set_pinned(&mut self, strip: &str, slot_id: &str, pinned: bool) -> Result<MixerFxMutation, String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let before = self.session.clone();
        let slot = find_slot_mut(&mut self.session, &strip_key, slot_id)?;
        if slot.pinned == pinned {
            return Ok(MixerFxMutation::default());
        }
        slot.pinned = pinned;
        self.push_undo(before);
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: false, resync_cues: false, unload_after_graph: Vec::new() })
    }

    pub fn undo(&mut self, vst3: &mut Vst3Manager, sample_rate_hz: u32) -> MixerFxMutation {
        let Some(prev) = self.undo_stack.pop_back() else {
            return MixerFxMutation::default();
        };
        let current = std::mem::replace(&mut self.session, prev);
        self.redo_stack.push(current);
        let stale = self.reconcile_live(vst3, sample_rate_hz, true);
        self.revision = self.revision.wrapping_add(1);
        MixerFxMutation { changed: true, rebuild_graph: true, resync_cues: true, unload_after_graph: stale }
    }

    pub fn redo(&mut self, vst3: &mut Vst3Manager, sample_rate_hz: u32) -> MixerFxMutation {
        let Some(next) = self.redo_stack.pop() else {
            return MixerFxMutation::default();
        };
        let current = std::mem::replace(&mut self.session, next);
        if self.undo_stack.len() >= MAX_MIXER_FX_UNDO {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(current);
        let stale = self.reconcile_live(vst3, sample_rate_hz, true);
        self.revision = self.revision.wrapping_add(1);
        MixerFxMutation { changed: true, rebuild_graph: true, resync_cues: true, unload_after_graph: stale }
    }

    #[cfg(any(test, feature = "mock-host"))]
    pub fn install_test_host(&mut self, host: Box<dyn TestEffectHost>) {
        self.test_host = Some(host);
    }

    #[cfg(any(test, feature = "mock-host"))]
    pub fn insert_strip_slots_for_test(&mut self, strip_key: String, slots: Vec<FxSlotConfig>) {
        self.session.strips.insert(strip_key, slots);
    }
}
