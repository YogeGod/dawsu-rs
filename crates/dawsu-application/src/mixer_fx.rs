//! Thin `Application` wiring for Mixer FX backed by Layer 4 `dawsu-vst3`.

use crate::Application;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::Hitsounds;
use std::collections::BTreeSet;

#[cfg(test)]
pub(crate) use dawsu_vst3::TestEffectHost;
pub use dawsu_vst3::{
    AbBank, AvailableEffectView, FxSlotConfig, FxSlotRuntime, FxSlotView, MAX_INSERTS_PER_STRIP, MAX_MIXER_FX_UNDO, MixerFxManager, MixerFxMutation,
    MixerFxSession, MixerFxSnapshot, SpawnEffectParams, SpawnedEffectResult, SpawnedSlotOutcome, available_effects_from, normalize_strip_key,
    spawn_effect_session,
};

/// The Mixer strip of the lanes that play `sound`.
pub(crate) fn lane_strip(sound: &SampleIdentity) -> String {
    format!("lane:{}", crate::lane_layout_key(sound))
}

impl Application {
    /// The effects to save with the map: not those that only Undo needs.
    pub(crate) fn mixer_fx_to_save(&self, hits: &Hitsounds) -> Option<MixerFxSession> {
        let left: BTreeSet<String> = self.plugins.mixer_versions.iter().filter(|sound| self.is_for_undo_only(hits, sound)).map(lane_strip).collect();
        let mut saved = self.plugins.mixer_fx.session().clone();
        saved.strips.retain(|strip, _| !left.contains(strip));
        (!saved.is_empty()).then_some(saved)
    }

    /// Remembers that the Mixer or the Sample Editor made a new version of a sound: the `old` ones
    /// keep their fader and effects for Undo, the `new` one has its own.
    pub(crate) fn remember_versions(&mut self, old: impl IntoIterator<Item = SampleIdentity>, new: SampleIdentity) {
        self.plugins.mixer_versions.extend(old);
        self.plugins.mixer_versions.insert(new);
    }

    /// Drops the fader and effects kept for `sound`, a file that is new now: they are left from a
    /// deleted file of the same name.
    pub(crate) fn forget_fader_and_effects(&mut self, sound: &SampleIdentity) {
        if self.playback.lane_gains.contains_key(sound) {
            self.set_lane_gain(sound.clone(), 1.0);
        }
        let mutation = self.plugins.mixer_fx.forget_strip(&lane_strip(sound));
        if mutation.changed {
            self.apply_mixer_fx_mutation(mutation);
        }
    }

    /// Refuses to put the Mixer into a sound while an effect is being added: it would land on the
    /// sound that goes away.
    pub(crate) fn ensure_no_effect_loads(&self) -> Result<(), String> {
        if self.jobs.async_jobs.is_adding_mixer_fx() { Err("Wait until the effect is loaded, then try again.".into()) } else { Ok(()) }
    }

    /// Whether `sound` is a version that no lane has now, so that only Undo or Redo brings it back.
    pub(crate) fn is_for_undo_only(&self, hits: &Hitsounds, sound: &SampleIdentity) -> bool {
        self.plugins.mixer_versions.contains(sound)
            && !hits.lanes().iter().filter(|lane| lane.plays_as() == *sound).any(|lane| {
                let lane = &lane.identity;
                let shown = !hits.is_lane_hidden(lane) && !hits.lane_slots().any(|(_, slot)| slot == lane);
                shown || hits.lane_slot(lane).is_some() || hits.moments().iter().any(|moment| moment.has_hit(lane))
            })
    }

    pub fn mixer_fx_snapshot(&self) -> MixerFxSnapshot {
        self.plugins.mixer_fx.snapshot(&self.plugins.vst3, self.live_sample_rate())
    }

    /// Counts the changes of the effects, also those made outside the Mixer.
    pub fn mixer_fx_revision(&self) -> u64 {
        self.plugins.mixer_fx.revision()
    }

    /// Builds the graph again when an effect got a longer delay than it can hold.
    pub(crate) fn poll_mixer_fx_delay(&mut self) {
        if self.plugins.mixer_fx.needs_more_delay_room() {
            self.push_mixer_fx_graph();
        }
    }

    pub(crate) fn push_mixer_fx_graph(&mut self) {
        #[cfg(test)]
        if self.playback.audio.is_none()
            && let Some(graph) = self.plugins.mixer_fx.build_fx_graph(self.live_sample_rate())
        {
            tests::GRAPHS.with_borrow_mut(|graphs| graphs.push(*graph));
        }
        if let Some(a) = &self.playback.audio {
            match self.plugins.mixer_fx.build_fx_graph(a.sample_rate()) {
                Some(graph) => a.set_fx_graph(Some(graph)),
                None => a.clear_fx_graph(),
            }
        }
    }

    pub(crate) fn unload_all_mixer_fx(&mut self) {
        if let Some(a) = &self.playback.audio {
            a.clear_fx_graph();
        }
        self.plugins.mixer_fx.unload_all(&mut self.plugins.vst3);
        self.plugins.mixer_versions.clear();
        self.jobs.async_jobs.drop_mixer_fx_loads();
    }

    #[cfg(test)]
    pub(crate) fn restore_mixer_fx_from_session(&mut self, saved: Option<MixerFxSession>) {
        if let Some(a) = &self.playback.audio {
            a.clear_fx_graph();
        }
        self.plugins.mixer_versions.clear();
        let sr = self.live_sample_rate();
        let stale = self.plugins.mixer_fx.restore_from_session(saved, &mut self.plugins.vst3, sr);
        self.push_mixer_fx_graph();
        self.plugins.mixer_fx.unload_slots_live(&stale, &mut self.plugins.vst3);
        self.bump_view_revision();
    }

    pub(crate) fn bump_revision_and_push_graph(&mut self) {
        self.plugins.mixer_fx.bump_revision();
        self.push_mixer_fx_graph();
        self.bump_view_revision();
    }

    fn apply_mixer_fx_mutation(&mut self, mutation: MixerFxMutation) -> MixerFxSnapshot {
        if !mutation.changed {
            return self.mixer_fx_snapshot();
        }
        if mutation.rebuild_graph {
            self.push_mixer_fx_graph();
        }
        if !mutation.unload_after_graph.is_empty() {
            self.plugins.mixer_fx.unload_slots_live(&mutation.unload_after_graph, &mut self.plugins.vst3);
        }
        if mutation.resync_cues {
            self.sync_audio();
        }
        let _ = self.write_session(None, None, None, None);
        self.bump_view_revision();
        self.mixer_fx_snapshot()
    }

    pub(crate) fn ensure_fx_doc_ready(&self) -> Result<(), String> {
        if self.jobs.busy {
            return Err("Wait for the current job before editing mixer effects.".into());
        }
        if self.doc_session.document.is_none() {
            return Err("Open a difficulty first.".into());
        }
        Ok(())
    }

    pub(crate) fn finish_spawned_add_insert(
        &mut self,
        strip_key: String,
        config: FxSlotConfig,
        spawn_result: SpawnedEffectResult,
    ) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let mutation = self.plugins.mixer_fx.finish_spawned_add_insert(&mut self.plugins.vst3, strip_key, config, spawn_result)?;
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub(crate) fn begin_mixer_fx_restore_session(&mut self, saved: Option<MixerFxSession>) -> Vec<FxSlotConfig> {
        if let Some(a) = &self.playback.audio {
            a.clear_fx_graph();
        }
        self.plugins.mixer_versions.clear();
        let desired_slots = self.plugins.mixer_fx.begin_restore_session(saved, &mut self.plugins.vst3);
        self.push_mixer_fx_graph();
        self.bump_view_revision();
        desired_slots
    }

    pub(crate) fn finish_spawned_restore_slots(&mut self, outcomes: Vec<SpawnedSlotOutcome>) {
        if self.plugins.mixer_fx.finish_spawned_restore_slots(outcomes, &mut self.plugins.vst3) {
            self.bump_revision_and_push_graph();
        }
    }

    pub fn mixer_fx_add_insert(
        &mut self,
        strip: &str,
        plugin_path: String,
        plugin_uid: Option<String>,
        name: Option<String>,
    ) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let sr = self.live_sample_rate();
        let mutation = self.plugins.mixer_fx.add_insert(&mut self.plugins.vst3, sr, strip, plugin_path, plugin_uid, name)?;
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    /// Copies an insert with its settings to another strip, as one FX undo step. Its plug-in loads
    /// in the background.
    pub fn mixer_fx_copy_insert(&mut self, from: &str, slot_id: &str, to: &str) -> Result<MixerFxSnapshot, String> {
        self.copy_mixer_fx(from, &[slot_id.to_owned()], to)
    }

    pub(crate) fn copy_mixer_fx(&mut self, from: &str, slot_ids: &[String], to: &str) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let (mutation, copies) = self.plugins.mixer_fx.add_copies(&mut self.plugins.vst3, from, slot_ids, to)?;
        self.load_mixer_fx(copies);
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub(crate) fn prepare_mixer_fx_add_insert(
        &mut self,
        strip: &str,
        plugin_path: String,
        plugin_uid: Option<String>,
        name: Option<String>,
    ) -> Result<(String, FxSlotConfig), String> {
        self.ensure_fx_doc_ready()?;
        self.plugins.mixer_fx.prepare_add_insert(strip, plugin_path, plugin_uid, name)
    }

    pub fn mixer_fx_remove_insert(&mut self, strip: &str, slot_id: &str) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        self.plugins.mixer_fx.keep_open_window_settings(&mut self.plugins.vst3);
        let mutation = self.plugins.mixer_fx.remove_insert(strip, slot_id)?;
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub fn mixer_fx_move_insert(&mut self, strip: &str, slot_id: &str, to_index: usize) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let mutation = self.plugins.mixer_fx.move_insert(strip, slot_id, to_index)?;
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub fn mixer_fx_set_bypass(&mut self, strip: &str, slot_id: &str, bypassed: bool) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let mutation = self.plugins.mixer_fx.set_bypass(&mut self.plugins.vst3, strip, slot_id, bypassed)?;
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub fn mixer_fx_set_wet_dry(&mut self, strip: &str, slot_id: &str, wet_dry: f32) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let mutation = self.plugins.mixer_fx.set_wet_dry(&mut self.plugins.vst3, strip, slot_id, wet_dry)?;
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub fn mixer_fx_switch_ab(&mut self, strip: &str, slot_id: &str) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let mutation = self.plugins.mixer_fx.switch_ab(&mut self.plugins.vst3, strip, slot_id)?;
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub fn mixer_fx_copy_ab(&mut self, strip: &str, slot_id: &str) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let mutation = self.plugins.mixer_fx.copy_ab(&mut self.plugins.vst3, strip, slot_id)?;
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub fn mixer_fx_open_editor(&mut self, strip: &str, slot_id: &str) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        self.plugins.mixer_fx.open_editor(&mut self.plugins.vst3, strip, slot_id)?;
        self.bump_view_revision();
        Ok(self.mixer_fx_snapshot())
    }

    pub fn mixer_fx_close_editor(&mut self, strip: &str, slot_id: &str) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        self.plugins.mixer_fx.close_editor(&mut self.plugins.vst3, strip, slot_id)?;
        let _ = self.write_session(None, None, None, None);
        self.bump_view_revision();
        Ok(self.mixer_fx_snapshot())
    }

    pub fn mixer_fx_set_pinned(&mut self, strip: &str, slot_id: &str, pinned: bool) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let mutation = self.plugins.mixer_fx.set_pinned(strip, slot_id, pinned)?;
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub fn mixer_fx_undo(&mut self) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let sr = self.live_sample_rate();
        let mutation = self.plugins.mixer_fx.undo(&mut self.plugins.vst3, sr);
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    pub fn mixer_fx_redo(&mut self) -> Result<MixerFxSnapshot, String> {
        self.ensure_fx_doc_ready()?;
        let sr = self.live_sample_rate();
        let mutation = self.plugins.mixer_fx.redo(&mut self.plugins.vst3, sr);
        Ok(self.apply_mixer_fx_mutation(mutation))
    }

    #[cfg(test)]
    pub(crate) fn install_mock_fx_host(&mut self, host: Box<dyn TestEffectHost>) {
        self.plugins.mixer_fx.install_test_host(host);
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/mixer_fx.rs"]
pub(crate) mod tests;
