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

fn bank_state(slot: &mut FxSlotConfig, bank: AbBank) -> &mut Option<String> {
    match bank {
        AbBank::A => &mut slot.state_a_b64,
        AbBank::B => &mut slot.state_b_b64,
    }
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
        self.spawn_slot_live(&config, vst3, sample_rate_hz);
        let unavailable_err = self.live.get(&config.slot_id).and_then(|live| match &live.backend {
            LiveBackend::Unavailable { reason } => Some(reason.clone()),
            _ => None,
        });
        if let Some(reason) = unavailable_err {
            self.live.remove(&config.slot_id);
            return Err(reason);
        }
        let initial_state = self.capture_live_state(&config.slot_id, vst3);
        let mut stored = config;
        stored.state_a_b64 = initial_state;

        let before = self.session.clone();
        self.push_undo(before);
        self.session.strips.entry(strip_key).or_default().push(stored);
        self.rebuild_lane_strip_ids();
        self.revision = self.revision.wrapping_add(1);
        Ok(MixerFxMutation { changed: true, rebuild_graph: true, resync_cues: true, unload_after_graph: Vec::new() })
    }

    /// Adds copies of the inserts `slot_ids` of strip `from`, with their current settings, at the
    /// end of strip `to`, as one undo step. Returns the copies: their plug-ins still have to load,
    /// as those of a saved session do. A plug-in that is missing stays in the list as unavailable.
    pub fn add_copies(&mut self, vst3: &mut Vst3Manager, from: &str, slot_ids: &[String], to: &str) -> Result<(MixerFxMutation, Vec<FxSlotConfig>), String> {
        let from = normalize_strip_key(from).ok_or_else(|| format!("Unknown mixer strip '{from}'."))?;
        let to = normalize_strip_key(to).ok_or_else(|| format!("Unknown mixer strip '{to}'."))?;
        if self.session.strips.get(&to).map_or(0, Vec::len) + slot_ids.len() > MAX_INSERTS_PER_STRIP {
            return Err(format!("A mixer strip supports at most {MAX_INSERTS_PER_STRIP} insert effects."));
        }
        let mut copies = Vec::with_capacity(slot_ids.len());
        for slot_id in slot_ids {
            self.keep_window_settings(vst3, &from, slot_id);
            let source = find_slot_mut(&mut self.session, &from, slot_id)?.clone();
            let source = self.with_current_settings(vst3, source);
            // Also in the session: Undo sets every plug-in to what is in there.
            find_slot_mut(&mut self.session, &from, slot_id)?.clone_from(&source);
            copies.push(FxSlotConfig { slot_id: self.next_slot_id(), pinned: false, ..source });
        }
        let before = self.session.clone();
        self.push_undo(before);
        self.session.strips.entry(to).or_default().extend(copies.iter().cloned());
        self.rebuild_lane_strip_ids();
        self.revision = self.revision.wrapping_add(1);
        Ok((MixerFxMutation { changed: true, rebuild_graph: true, resync_cues: true, unload_after_graph: Vec::new() }, copies))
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

    /// Stores what the plug-in is set to in the session, if its window is open: only there the
    /// settings change without the session knowing. The undo and redo steps with the same old
    /// settings get them too: turning a knob is no step of its own, so no step may turn it back.
    fn keep_window_settings(&mut self, vst3: &mut Vst3Manager, strip_key: &str, slot_id: &str) {
        let Ok(slot) = find_slot_mut(&mut self.session, strip_key, slot_id) else { return };
        let mut old = slot.clone();
        if !self.slot_view(vst3, &old).editor_open {
            return;
        }
        let bank = old.active_bank;
        let mut current = self.with_current_settings(vst3, old.clone());
        let (old, new) = (bank_state(&mut old, bank), bank_state(&mut current, bank));
        if old == new {
            return;
        }
        let sessions = std::iter::once(&mut self.session).chain(&mut self.undo_stack).chain(&mut self.redo_stack);
        for slot in sessions.flat_map(|session| session.strips.values_mut()).flatten().filter(|slot| slot.slot_id == slot_id) {
            let state = bank_state(slot, bank);
            if state == old {
                state.clone_from(new);
            }
        }
    }

    /// Stores what every plug-in with an open window is set to in the session. True when that
    /// changed it. A window closed with its own X is only hidden, so it still counts as open.
    pub fn keep_open_window_settings(&mut self, vst3: &mut Vst3Manager) -> bool {
        let slots = |(strip, slots): (&String, &Vec<FxSlotConfig>)| slots.iter().map(|slot| (strip.clone(), slot.slot_id.clone())).collect::<Vec<_>>();
        let slots: Vec<(String, String)> = self.session.strips.iter().flat_map(slots).collect();
        let before = self.session.clone();
        for (strip, slot_id) in slots {
            self.keep_window_settings(vst3, &strip, &slot_id);
        }
        let changed = self.session != before;
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
        changed
    }

    /// Empties `strip`, also in the undo and redo steps: its name belongs to another sound now.
    pub fn forget_strip(&mut self, strip: &str) -> MixerFxMutation {
        for step in self.undo_stack.iter_mut().chain(&mut self.redo_stack) {
            step.strips.remove(strip);
        }
        let Some(slots) = self.session.strips.remove(strip) else { return MixerFxMutation::default() };
        self.rebuild_lane_strip_ids();
        self.revision = self.revision.wrapping_add(1);
        let unload_after_graph = slots.into_iter().map(|slot| slot.slot_id).collect();
        MixerFxMutation { changed: true, rebuild_graph: true, resync_cues: true, unload_after_graph }
    }

    /// The effects of `strip` that are not bypassed, in order, with their current settings. Only an
    /// open plug-in window can have newer ones than the session: closing it keeps them there.
    pub fn effects_that_are_on(&mut self, vst3: &mut Vst3Manager, strip: &str) -> Vec<FxSlotConfig> {
        let slots = self.session.strips.get(strip).cloned().unwrap_or_default();
        let on = slots.into_iter().filter(|slot| !slot.bypassed);
        on.map(|slot| if self.slot_view(vst3, &slot).editor_open { self.with_current_settings(vst3, slot) } else { slot }).collect()
    }

    /// Loads the plug-ins of `slots` at once, as tests with a pretend host do.
    #[cfg(any(test, feature = "mock-host"))]
    pub fn load_slots_now(&mut self, vst3: &mut Vst3Manager, sample_rate_hz: u32, slots: &[FxSlotConfig]) {
        for slot in slots {
            self.spawn_slot_live(slot, vst3, sample_rate_hz);
        }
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
            // Undo and Redo load what they bring back themselves.
            let loaded = self.live.get(&slot.slot_id).is_some_and(|live| !matches!(live.backend, LiveBackend::Unavailable { .. }));
            let current = self.session.strips.values().flatten().find(|s| !loaded && s.slot_id == slot.slot_id).cloned();
            let Some(current) = current else {
                if let Ok((mut session, _)) = result {
                    let _ = session.quit();
                }
                continue;
            };
            let _ = self.attach_spawned_slot(&current, vst3, result);
            // What the user changed while it was loading counts.
            let other_bank = current.active_bank != slot.active_bank;
            if other_bank || current.bypassed != slot.bypassed {
                self.sync_live_slot_params(&current, vst3, other_bank);
            }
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
        self.keep_window_settings(vst3, &strip_key, slot_id);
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
        self.keep_window_settings(vst3, &strip_key, slot_id);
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

        // Single-Window Swap + Pin: close every other unpinned slot's native editor, and keep what
        // was set in it.
        let unpinned_others: Vec<(String, String)> = self
            .session
            .strips
            .iter()
            .flat_map(|(strip, slots)| slots.iter().map(move |slot| (strip, slot)))
            .filter(|(_, slot)| slot.slot_id != slot_id && !slot.pinned)
            .map(|(strip, slot)| (strip.clone(), slot.slot_id.clone()))
            .collect();
        for (strip, other_id) in unpinned_others {
            self.keep_window_settings(vst3, &strip, &other_id);
            let _ = self.close_slot_editor(&other_id, vst3);
        }

        self.open_slot_editor(slot_id, vst3)?;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn close_editor(&mut self, vst3: &mut Vst3Manager, strip: &str, slot_id: &str) -> Result<(), String> {
        let strip_key = normalize_strip_key(strip).ok_or_else(|| format!("Unknown mixer strip '{strip}'."))?;
        let _ = find_slot_mut(&mut self.session, &strip_key, slot_id)?;
        self.keep_window_settings(vst3, &strip_key, slot_id);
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
        self.keep_open_window_settings(vst3);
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
        self.keep_open_window_settings(vst3);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn what_the_user_changes_while_an_effect_loads_counts() {
        let (mut fx, mut vst3) = (MixerFxManager::default(), Vst3Manager::new());
        let slot = |id: &str| -> FxSlotConfig {
            serde_json::from_str(&format!(r#"{{"slot_id":"{id}","plugin_path":"C:/Gone.vst3","name":"Gone","state_a_b64":"YQ=="}}"#)).unwrap()
        };
        let strip = "master".to_owned();
        let saved = MixerFxSession { strips: [(strip.clone(), vec![slot("fx-1"), slot("fx-2")])].into() };
        let loading = fx.begin_restore_session(Some(saved), &mut vst3);
        assert_eq!(loading.len(), 2);
        fx.set_bypass(&mut vst3, &strip, "fx-1", true).unwrap();
        fx.set_wet_dry(&mut vst3, &strip, "fx-1", 0.25).unwrap();
        fx.remove_insert(&strip, "fx-2").unwrap();

        let outcomes = loading.into_iter().map(|slot| (slot, Err("the file is gone".to_owned()))).collect();
        assert!(fx.finish_spawned_restore_slots(outcomes, &mut vst3));
        let runtime = &fx.live["fx-1"].runtime;
        assert!(runtime.bypassed.load(Ordering::Relaxed), "it was turned off while it loaded");
        assert_eq!(f32::from_bits(runtime.wet_dry_bits.load(Ordering::Relaxed)), 0.25);
        assert!(!fx.live.contains_key("fx-2"), "it was removed while it loaded");
    }
}
