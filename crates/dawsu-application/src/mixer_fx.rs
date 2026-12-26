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
pub(crate) mod tests {
    use super::*;
    use crate::project::lane_key;
    use dawsu_audio::{AudioClip, AudioEffectProcessor, Mixer, MixerFxGraph, STRIP_DRY, STRIP_LANE_BASE, ScheduledSound};
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    thread_local! {
        /// The graphs that an app without an audio output would have sent to it.
        pub(super) static GRAPHS: RefCell<Vec<MixerFxGraph>> = const { RefCell::new(Vec::new()) };
    }

    struct MockPluginData {
        state: String,
        bypassed: bool,
        editor_open: bool,
    }

    pub(crate) struct MockHostState {
        next_id: u64,
        plugins: HashMap<String, MockPluginData>,
        /// What every plug-in reports, also while it runs.
        latency: Arc<AtomicU32>,
        events: Vec<String>,
        /// Plug-ins with this in their path no longer load.
        pub(crate) gone: Option<&'static str>,
    }

    impl MockHostState {
        pub(crate) fn new(latency: u32) -> Self {
            Self { next_id: 0, plugins: HashMap::new(), latency: Arc::new(AtomicU32::new(latency)), events: Vec::new(), gone: None }
        }
    }

    struct MockProc {
        latency: Arc<AtomicU32>,
    }

    impl AudioEffectProcessor for MockProc {
        fn process_block(
            &mut self,
            _left: &mut [f32],
            _right: &mut [f32],
            _sample_rate: u32,
            _is_playing: bool,
            _position_ms: f64,
            _speed: f64,
            _bypassed: bool,
        ) {
        }

        fn latency_samples(&self) -> u32 {
            self.latency.load(Ordering::Relaxed)
        }
    }

    pub(crate) struct MockHostHandle {
        pub(crate) inner: Arc<Mutex<MockHostState>>,
    }

    impl TestEffectHost for MockHostHandle {
        fn spawn_effect(
            &mut self,
            plugin_path: &str,
            _plugin_uid: Option<&str>,
            _runtime: Arc<FxSlotRuntime>,
        ) -> Result<(String, Box<dyn AudioEffectProcessor>, String), String> {
            let mut st = self.inner.lock().unwrap();
            if st.gone.is_some_and(|gone| plugin_path.contains(gone)) {
                return Err("the file is gone".into());
            }
            st.next_id += 1;
            let id = format!("mock-{}", st.next_id);
            let initial_state = format!("init:{plugin_path}:{}", st.next_id);
            let latency = Arc::clone(&st.latency);
            st.plugins.insert(id.clone(), MockPluginData { state: initial_state.clone(), bypassed: false, editor_open: false });
            st.events.push(format!("spawn:{id}:{plugin_path}"));
            Ok((id, Box::new(MockProc { latency }), initial_state))
        }

        fn set_state(&mut self, id: &str, state_b64: &str) -> Result<(), String> {
            let mut st = self.inner.lock().unwrap();
            if let Some(p) = st.plugins.get_mut(id) {
                p.state = state_b64.to_string();
                st.events.push(format!("set_state:{id}:{state_b64}"));
                Ok(())
            } else {
                Err("missing".into())
            }
        }

        fn get_state(&mut self, id: &str) -> Result<String, String> {
            let st = self.inner.lock().unwrap();
            st.plugins.get(id).map(|p| p.state.clone()).ok_or_else(|| "missing".to_string())
        }

        fn set_bypass(&mut self, id: &str, bypassed: bool) -> Result<(), String> {
            let mut st = self.inner.lock().unwrap();
            if let Some(p) = st.plugins.get_mut(id) {
                p.bypassed = bypassed;
                st.events.push(format!("bypass:{id}:{bypassed}"));
                Ok(())
            } else {
                Err("missing".into())
            }
        }

        fn open_editor(&mut self, id: &str) -> Result<(), String> {
            let mut st = self.inner.lock().unwrap();
            if let Some(p) = st.plugins.get_mut(id) {
                p.editor_open = true;
                st.events.push(format!("open_editor:{id}"));
                Ok(())
            } else {
                Err("missing".into())
            }
        }

        fn close_editor(&mut self, id: &str) -> Result<(), String> {
            let mut st = self.inner.lock().unwrap();
            if let Some(p) = st.plugins.get_mut(id) {
                p.editor_open = false;
                st.events.push(format!("close_editor:{id}"));
                Ok(())
            } else {
                Err("missing".into())
            }
        }

        fn unload(&mut self, id: &str) {
            let mut st = self.inner.lock().unwrap();
            st.plugins.remove(id);
            st.events.push(format!("unload:{id}"));
        }
    }

    fn make_temp_mapset(label: &str) -> (PathBuf, PathBuf) {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("dawsu-mixer-fx-{label}-{nanos}"));
        let data_root = root.join("data");
        let mapset = root.join("mapset");
        std::fs::create_dir_all(&data_root).unwrap();
        std::fs::create_dir_all(&mapset).unwrap();
        let osu = mapset.join("test [Diff].osu");
        std::fs::write(
            &osu,
            "\
osu file format v14

[General]
AudioFilename: audio.mp3
Mode: 0

[Metadata]
Title: FX Test
Artist: Tester
Version: Diff

[TimingPoints]
0,500,4,2,0,50,1,0

[HitObjects]
256,192,1000,1,8,0:0:0:0:
256,192,1500,1,0,0:0:0:0:
",
        )
        .unwrap();
        (root, osu)
    }

    fn open_test_app(root: &Path, osu: &Path, mock: Arc<Mutex<MockHostState>>) -> Application {
        let mut app = Application::headless_with_projects(root.join("data"));
        app.install_mock_fx_host(Box::new(MockHostHandle { inner: Arc::clone(&mock) }));
        app.open_now(crate::OpenSource::Map(osu.to_path_buf()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while app.is_busy() && std::time::Instant::now() < deadline {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(app.document().is_some(), "expected open document, error={:?}", app.error());
        app
    }

    #[test]
    fn a_copied_insert_keeps_its_settings_and_one_undo_removes_it() {
        let (root, osu) = make_temp_mapset("copy-insert");
        let mock = Arc::new(Mutex::new(MockHostState::new(0)));
        let mut app = open_test_app(&root, &osu, Arc::clone(&mock));
        let song = app.mixer_fx_add_insert("song", "C:/Plugins/Eq.vst3".into(), Some("UID".into()), Some("EQ".into())).unwrap();
        let id = song.strips["song"][0].slot_id.clone();
        app.mixer_fx_set_wet_dry("song", &id, 0.25).unwrap();
        app.mixer_fx_set_bypass("song", &id, true).unwrap();
        // The knobs were turned in the plug-in's own window, after the insert was added.
        for plugin in mock.lock().unwrap().plugins.values_mut() {
            plugin.state = "turned".into();
        }

        let copied = app.mixer_fx_copy_insert("song", &id, "master").unwrap();
        let (from, to) = (&copied.strips["song"][0], &copied.strips["master"][0]);
        assert_ne!(from.slot_id, to.slot_id, "a copy is its own insert");
        assert_eq!((&to.name, to.wet_dry, to.bypassed), (&from.name, 0.25, true));
        let states: Vec<String> = mock.lock().unwrap().plugins.values().map(|p| p.state.clone()).collect();
        assert_eq!(states, ["turned", "turned"], "the copy sounds like the original");

        let undone = app.mixer_fx_undo().unwrap();
        assert!(!undone.strips.contains_key("master") && undone.strips["song"].len() == 1);
        assert!(app.mixer_fx_copy_insert("song", "fx-none", "master").is_err());

        // A plug-in that is no longer there stays in the list with its settings.
        mock.lock().unwrap().gone = Some("Eq.vst3");
        let copied = app.mixer_fx_copy_insert("song", &id, "master").unwrap();
        let copy = &copied.strips["master"][0];
        assert_eq!((copy.available, copy.unavailable_reason.as_deref(), copy.wet_dry), (false, Some("the file is gone"), 0.25));
        assert_eq!(app.plugins.mixer_fx.session().strips["master"][0].state_a_b64.as_deref(), Some("turned"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_window_that_closes_for_another_one_keeps_what_was_set_in_it() {
        let (root, osu) = make_temp_mapset("window-swap");
        let mock = Arc::new(Mutex::new(MockHostState::new(0)));
        let mut app = open_test_app(&root, &osu, Arc::clone(&mock));
        let mut ids = Vec::new();
        for plugin in ["Eq", "Limiter"] {
            let all = app.mixer_fx_add_insert("song", format!("C:/Plugins/{plugin}.vst3"), None, None).unwrap();
            ids.push(all.strips["song"].last().unwrap().slot_id.clone());
        }
        app.mixer_fx_open_editor("song", &ids[0]).unwrap();
        for plugin in mock.lock().unwrap().plugins.values_mut().filter(|plugin| plugin.editor_open) {
            plugin.state = "turned".into();
        }
        let swapped = app.mixer_fx_open_editor("song", &ids[1]).unwrap();
        assert_eq!(swapped.strips["song"].iter().map(|slot| slot.editor_open).collect::<Vec<_>>(), [false, true]);
        let on = app.plugins.mixer_fx.effects_that_are_on(&mut app.plugins.vst3, "song");
        assert_eq!(on[0].state_a_b64.as_deref(), Some("turned"), "a render has the settings the user hears");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn undo_and_redo_leave_the_knobs_of_a_plug_in_alone() {
        type Steps = fn(&mut Application, &str, &dyn Fn());
        // What the effect is after the steps: on or off, and its bank.
        let cases: [(&str, bool, AbBank, Steps); 5] = [
            ("bypass, Undo", true, AbBank::A, |app, id, turn| {
                app.mixer_fx_open_editor("song", id).unwrap();
                turn();
                app.mixer_fx_set_bypass("song", id, true).unwrap();
                app.mixer_fx_undo().unwrap();
            }),
            ("bypass, Undo, Redo", false, AbBank::A, |app, id, turn| {
                app.mixer_fx_open_editor("song", id).unwrap();
                turn();
                app.mixer_fx_set_bypass("song", id, true).unwrap();
                app.mixer_fx_undo().unwrap();
                app.mixer_fx_redo().unwrap();
            }),
            ("remove, Undo", true, AbBank::A, |app, id, turn| {
                app.mixer_fx_open_editor("song", id).unwrap();
                turn();
                app.mixer_fx_remove_insert("song", id).unwrap();
                app.mixer_fx_undo().unwrap();
            }),
            ("bypass before the knobs, Undo", true, AbBank::A, |app, id, turn| {
                app.mixer_fx_set_bypass("song", id, true).unwrap();
                app.mixer_fx_open_editor("song", id).unwrap();
                turn();
                app.mixer_fx_close_editor("song", id).unwrap();
                app.mixer_fx_undo().unwrap();
            }),
            ("switch to B, Undo", true, AbBank::A, |app, id, turn| {
                app.mixer_fx_open_editor("song", id).unwrap();
                turn();
                app.mixer_fx_switch_ab("song", id).unwrap();
                app.mixer_fx_undo().unwrap();
            }),
        ];
        let (mut seen, mut expected) = (Vec::new(), Vec::new());
        for (name, on, bank, steps) in cases {
            let (root, osu) = make_temp_mapset("undo-knobs");
            let mock = Arc::new(Mutex::new(MockHostState::new(0)));
            let mut app = open_test_app(&root, &osu, Arc::clone(&mock));
            let added = app.mixer_fx_add_insert("song", "C:/Plugins/Eq.vst3".into(), None, None).unwrap();
            let turn = || mock.lock().unwrap().plugins.values_mut().for_each(|plugin| plugin.state = "turned".into());
            steps(&mut app, &added.strips["song"][0].slot_id, &turn);
            let slot = app.mixer_fx_snapshot().strips["song"][0].clone();
            let knobs: Vec<String> = mock.lock().unwrap().plugins.values().map(|plugin| plugin.state.clone()).collect();
            seen.push((name, !slot.bypassed, slot.active_bank, knobs));
            expected.push((name, on, bank, vec!["turned".to_owned()]));
            let _ = std::fs::remove_dir_all(root);
        }
        assert_eq!(seen, expected);
    }

    /// Some plug-ins write the same settings in other bytes each time. The steps still know each other.
    #[test]
    fn undo_leaves_the_knobs_alone_when_a_plug_in_writes_its_settings_anew_each_time() {
        let (root, osu) = make_temp_mapset("undo-new-bytes");
        let mock = Arc::new(Mutex::new(MockHostState::new(0)));
        let mut app = open_test_app(&root, &osu, Arc::clone(&mock));
        let added = app.mixer_fx_add_insert("song", "C:/Plugins/Eq.vst3".into(), None, None).unwrap();
        let id = added.strips["song"][0].slot_id.clone();
        let write = |state: &str| mock.lock().unwrap().plugins.values_mut().for_each(|plugin| plugin.state = state.into());
        app.mixer_fx_set_bypass("song", &id, true).unwrap();
        write("the first settings in other bytes");
        app.mixer_fx_copy_ab("song", &id).unwrap();
        app.mixer_fx_open_editor("song", &id).unwrap();
        write("turned");
        app.mixer_fx_undo().unwrap();
        app.mixer_fx_undo().unwrap();
        assert!(!app.mixer_fx_snapshot().strips["song"][0].bypassed, "both steps are undone");
        assert_eq!(mock.lock().unwrap().plugins.values().map(|plugin| plugin.state.as_str()).collect::<Vec<_>>(), ["turned"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn what_is_set_in_an_open_window_is_kept_by_a_save_and_by_leaving_the_map() {
        let (root, osu) = make_temp_mapset("window-save");
        let mock = Arc::new(Mutex::new(MockHostState::new(0)));
        let mut app = open_test_app(&root, &osu, Arc::clone(&mock));
        let all = app.mixer_fx_add_insert("song", "C:/Plugins/Eq.vst3".into(), None, None).unwrap();
        app.mixer_fx_open_editor("song", &all.strips["song"][0].slot_id).unwrap();
        let path = app.document().unwrap().path.clone();
        let turn = |to: &str| mock.lock().unwrap().plugins.values_mut().for_each(|plugin| plugin.state = to.into());
        let stored = |app: &Application| {
            let project = crate::project::Project::load(app.doc_session.project_root.as_ref().unwrap(), None, &path).unwrap();
            project.settings.mixer_fx.unwrap().strips["song"][0].state_a_b64.clone().unwrap()
        };
        turn("turned");
        app.save_with_backups(root.join("backups"));
        while app.is_busy() {
            app.poll();
        }
        assert_eq!((stored(&app), app.error()), ("turned".into(), None));
        turn("for practice");
        app.request_open_practice_mapset();
        while app.is_busy() {
            app.poll();
        }
        assert_eq!(stored(&app), "for practice");
        // Quitting saves the session before it closes the map.
        app = open_test_app(&root, &osu, Arc::clone(&mock));
        let slot = app.mixer_fx_snapshot().strips["song"][0].slot_id.clone();
        app.mixer_fx_open_editor("song", &slot).unwrap();
        turn("again");
        app.save_session().unwrap();
        app.close_document();
        assert_eq!(stored(&app), "again");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn mixer_fx_ab_bypass_wet_pin_undo_and_persistence_work() {
        let (root, osu) = make_temp_mapset("workflow");
        let mock = Arc::new(Mutex::new(MockHostState::new(512)));
        let mut app = open_test_app(&root, &osu, Arc::clone(&mock));

        let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
        let clap_strip = format!("lane:{}", lane_key(&clap));

        let s1 = app.mixer_fx_add_insert(&clap_strip, "C:/Plugins/ProQ.vst3".into(), Some("UID1".into()), Some("Pro-Q".into())).unwrap();
        assert_eq!(s1.total_pdc_samples, 512);
        let id1 = s1.strips[&clap_strip][0].slot_id.clone();

        let doc = app.document().unwrap();
        let sounds = app.scheduled_sounds(doc);
        assert!(sounds.iter().any(|s| s.strip_id == STRIP_LANE_BASE));
        assert!(sounds.iter().any(|s| s.strip_id == STRIP_DRY));

        let s2 = app.mixer_fx_add_insert("master", "C:/Plugins/Comp.vst3".into(), None, Some("Comp".into())).unwrap();
        let id2 = s2.strips["master"][0].slot_id.clone();
        let s3 = app.mixer_fx_add_insert("master", "C:/Plugins/Lim.vst3".into(), None, Some("Lim".into())).unwrap();
        let id3 = s3.strips["master"][1].slot_id.clone();
        assert_eq!(mock.lock().unwrap().plugins.len(), 3);
        assert_eq!(s3.total_pdc_samples, 1536);

        let s_bypass = app.mixer_fx_set_bypass(&clap_strip, &id1, true).unwrap();
        assert!(s_bypass.strips[&clap_strip][0].bypassed);
        assert_eq!(s_bypass.strips[&clap_strip][0].latency_samples, 512);
        assert_eq!(s_bypass.total_pdc_samples, 1536);

        let s_wet = app.mixer_fx_set_wet_dry(&clap_strip, &id1, 0.35).unwrap();
        assert!((s_wet.strips[&clap_strip][0].wet_dry - 0.35).abs() < 1e-5);

        let inst1 = mock.lock().unwrap().plugins.keys().find(|k| k.ends_with("-1")).unwrap().clone();
        mock.lock().unwrap().plugins.get_mut(&inst1).unwrap().state = "preset_A".into();
        app.mixer_fx_copy_ab(&clap_strip, &id1).unwrap();
        mock.lock().unwrap().plugins.get_mut(&inst1).unwrap().state = "preset_A_edited".into();
        let s_b = app.mixer_fx_switch_ab(&clap_strip, &id1).unwrap();
        assert_eq!(s_b.strips[&clap_strip][0].active_bank, AbBank::B);
        assert_eq!(mock.lock().unwrap().plugins[&inst1].state, "preset_A");
        let s_a = app.mixer_fx_switch_ab(&clap_strip, &id1).unwrap();
        assert_eq!(s_a.strips[&clap_strip][0].active_bank, AbBank::A);
        assert_eq!(mock.lock().unwrap().plugins[&inst1].state, "preset_A_edited");

        app.mixer_fx_set_pinned("master", &id2, true).unwrap();
        let e2 = app.mixer_fx_open_editor("master", &id2).unwrap();
        assert!(e2.strips["master"][0].editor_open);
        let e1 = app.mixer_fx_open_editor(&clap_strip, &id1).unwrap();
        assert!(e1.strips[&clap_strip][0].editor_open);
        assert!(e1.strips["master"][0].editor_open, "pinned slot 2 must remain open");
        let e3 = app.mixer_fx_open_editor("master", &id3).unwrap();
        assert!(e3.strips["master"][1].editor_open);
        assert!(e3.strips["master"][0].editor_open, "pinned slot 2 stays open");
        assert!(!e3.strips[&clap_strip][0].editor_open, "unpinned slot 1 auto-closed");

        let moved = app.mixer_fx_move_insert("master", &id3, 0).unwrap();
        assert_eq!(moved.strips["master"][0].slot_id, id3);

        let undone = app.mixer_fx_undo().unwrap();
        assert_eq!(undone.strips["master"][0].slot_id, id2);
        let redone = app.mixer_fx_redo().unwrap();
        assert_eq!(redone.strips["master"][0].slot_id, id3);

        app.save_session().unwrap();
        app.close_document();
        assert_eq!(mock.lock().unwrap().plugins.len(), 0, "close must unload live FX sidecars");

        let app2 = open_test_app(&root, &osu, Arc::clone(&mock));
        let restored = app2.mixer_fx_snapshot();
        assert_eq!(restored.strips[&clap_strip].len(), 1);
        assert!(restored.strips[&clap_strip][0].bypassed);
        assert!((restored.strips[&clap_strip][0].wet_dry - 0.35).abs() < 1e-5);
        assert_eq!(restored.strips["master"].len(), 2);
        assert_eq!(restored.strips["master"][0].slot_id, id3);
        assert!(restored.strips["master"][1].pinned);
        assert_eq!(restored.total_pdc_samples, 1536);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mixer_fx_param_edits_avoid_respawn_and_remove_undo_unload_stale_slots() {
        let (root, osu) = make_temp_mapset("lifecycle");
        let mock = Arc::new(Mutex::new(MockHostState::new(256)));
        let mut app = open_test_app(&root, &osu, Arc::clone(&mock));

        let s1 = app.mixer_fx_add_insert("master", "C:/Plugins/Eq.vst3".into(), None, Some("EQ".into())).unwrap();
        let id1 = s1.strips["master"][0].slot_id.clone();
        let s2 = app.mixer_fx_add_insert("master", "C:/Plugins/Lim.vst3".into(), None, Some("Lim".into())).unwrap();
        let id2 = s2.strips["master"][1].slot_id.clone();

        let count_events = |prefix: &str| mock.lock().unwrap().events.iter().filter(|ev| ev.starts_with(prefix)).count();
        assert_eq!(count_events("spawn:"), 2);
        assert_eq!(count_events("unload:"), 0);

        app.mixer_fx_set_bypass("master", &id1, true).unwrap();
        app.mixer_fx_set_wet_dry("master", &id1, 0.5).unwrap();
        app.mixer_fx_copy_ab("master", &id1).unwrap();
        app.mixer_fx_switch_ab("master", &id1).unwrap();
        app.mixer_fx_set_pinned("master", &id1, true).unwrap();
        assert_eq!(count_events("spawn:"), 2);
        assert_eq!(count_events("unload:"), 0);
        assert_eq!(mock.lock().unwrap().plugins.len(), 2);

        app.mixer_fx_remove_insert("master", &id2).unwrap();
        assert_eq!(count_events("unload:"), 1);
        assert_eq!(mock.lock().unwrap().plugins.len(), 1);

        app.mixer_fx_undo().unwrap();
        assert_eq!(count_events("spawn:"), 3);
        assert_eq!(mock.lock().unwrap().plugins.len(), 2);
        app.mixer_fx_redo().unwrap();
        assert_eq!(count_events("unload:"), 2);
        assert_eq!(mock.lock().unwrap().plugins.len(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_plug_in_that_gets_a_long_delay_while_it_runs_stays_in_time_with_the_hits() {
        let (root, osu) = make_temp_mapset("long-delay");
        let mock = Arc::new(Mutex::new(MockHostState::new(0)));
        let mut app = open_test_app(&root, &osu, Arc::clone(&mock));
        app.mixer_fx_add_insert("song", "C:/Plugins/Linear.vst3".into(), None, None).unwrap();
        let rate = app.live_sample_rate();
        let mut mixer = Mixer::new(rate);
        mixer.set_fx_graph(GRAPHS.take().pop().map(Box::new));
        for _ in 0..3 {
            app.poll();
        }
        assert_eq!(GRAPHS.take().len(), 0, "nothing changed");

        mock.lock().unwrap().latency.store(12_288, Ordering::Relaxed);
        mixer.render(&mut [0.0; 256], 2);
        assert_eq!(app.mixer_fx_snapshot().total_pdc_samples, 12_288);
        for _ in 0..3 {
            app.poll();
        }
        let mut graphs = GRAPHS.take();
        assert_eq!(graphs.len(), 1, "new graphs for the longer delay");

        // The hits wait for the song, which comes out of the plug-in 12288 samples later.
        mixer.set_fx_graph(graphs.pop().map(Box::new));
        let hit = Arc::new(AudioClip { samples: vec![0.5], channels: 1, sample_rate: rate });
        mixer.cues = vec![ScheduledSound { at_ms: 0.0, end_ms: None, clip: hit, gain: 1.0, strip_id: STRIP_DRY, shape: Default::default() }];
        mixer.playing = true;
        let mut out = vec![0.0_f32; 13_000 * 2];
        mixer.render(&mut out, 2);
        assert_eq!(out.iter().step_by(2).position(|sample| *sample > 0.1), Some(12_288));
        let _ = std::fs::remove_dir_all(root);
    }
}
