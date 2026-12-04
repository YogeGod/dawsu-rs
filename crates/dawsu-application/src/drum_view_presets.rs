//! Sample preset actions of the drum view (issue #129): list the presets, Apply one onto the
//! open map's drum rows, and import drum files on the worker. The jobs live in `drum_preset_jobs`.

use crate::Application;
use crate::drum_preset_jobs::{ApplyTarget, lane_slot_identity, slot_identity};
use crate::drum_view::DrumView;
pub use crate::drum_sample_presets::SamplePresetItem;
use serde::Deserialize;
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "preset", rename_all = "snake_case")]
pub enum PresetAction {
    /// Lists the sample presets on the worker ([`Application::sample_presets`]).
    Refresh,
    /// Replaces the samples of the drum rows whose slot the preset holds, in one undo step, once
    /// the worker has decoded the preset. The outcome is [`Application::take_sample_preset_result`].
    Apply { id: String },
}

impl DrumView {
    pub(crate) fn preset_action(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        action: PresetAction,
    ) -> Result<bool, String> {
        match action {
            PresetAction::Refresh => app.refresh_sample_presets()?,
            PresetAction::Apply { id } => {
                let targets = self.apply_targets(app);
                app.request_apply_sample_preset(expected_map, &id, targets)?;
            }
        }
        Ok(false)
    }

    /// Each shown drum row with a lane, once per lane: the row's slot, or else its lane's logical
    /// slot. Rows resolve through the drum view's own slot-aware row-to-lane lookup.
    fn apply_targets(&self, app: &Application) -> Vec<ApplyTarget> {
        let (Some(document), Some(map)) = (app.document(), self.active_map(app)) else {
            return Vec::new();
        };
        let Some(rows) = self.build_view(app, true).and_then(|view| view.drum_rows) else {
            return Vec::new();
        };
        let model = document.composer.hitsounds();
        let mut seen = HashSet::new();
        rows.iter()
            .filter_map(|snap| {
                let row = map.rows.get(snap.drum_row_index?)?;
                let lane_row = snap.row?;
                let lane = document.composer.lanes.get(lane_row)?;
                if !seen.insert(lane_row) {
                    return None;
                }
                let slot = row.slot.as_deref().map(slot_identity).unwrap_or_else(|| {
                    lane_slot_identity(model.lane_slot(lane).unwrap_or(lane))
                });
                Some(ApplyTarget { lane_row, name: row.name.clone(), slot })
            })
            .collect()
    }

    /// Reads drum file `path` on the worker; [`Self::finish_import`] takes it in. `into_library`
    /// imports as Drum Map Setup does ([`Self::load_into_library_and_sync`]), else as [`Self::load`].
    pub fn request_import(
        &self,
        app: &mut Application,
        expected_map: &Path,
        path: &Path,
        into_library: bool,
    ) -> Result<(), String> {
        if app.document().map(|d| d.path.as_path()) != Some(expected_map) {
            return Err("The difficulty changed while choosing a drum map.".into());
        }
        app.request_drum_import(expected_map, path, into_library)
    }

    /// Takes a finished worker import into this view; `None` while none is waiting.
    pub fn finish_import(&mut self, app: &mut Application) -> Option<Result<(), String>> {
        let done = app.take_finished_drum_import()?;
        Some(done.result.and_then(|preset| {
            if done.into_library {
                self.load_imported_into_library(app, &done.expected_map, &done.path, preset)
            } else {
                self.load_imported(app, &done.expected_map, preset)
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drum_sample_presets::save_preset;
    use crate::drum_view::{DrumMapAction, DrumRowGroups};
    use dawsu_foundation::digest::sha256_hex;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_foundation::SampleIdentity;
    use dawsu_hitsounding::MomentId;
    use dawsu_hitsounding::drums::DrumAudio;
    use dawsu_hitsounding::rules::read_sample_file_name;
    use dawsu_osu_format::list_folder;
    use dawsu_test_support::Scratch;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    const HEAD: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Drums\nVersion:Hard\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";
    /// A drum kick (lane `drum-hitnormal`) and a normal hit with a clap.
    const HITS: &str = "256,192,1000,1,0,3:0:0:0:\n256,192,1500,1,8,1:1:0:0:\n";
    const SLIDER: &str = "100,100,2000,2,0,L|200:100,1,140\n";

    struct Fixture {
        _scratch: Scratch,
        folder: PathBuf,
        map: PathBuf,
        app: Application,
        drums: DrumView,
    }

    fn std_lane(set: SampleSet, sound: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
    }

    fn kick() -> SampleIdentity {
        std_lane(SampleSet::Drum, Hitsound::Normal)
    }

    fn clap() -> SampleIdentity {
        std_lane(SampleSet::Normal, Hitsound::Clap)
    }

    fn normal() -> SampleIdentity {
        std_lane(SampleSet::Normal, Hitsound::Normal)
    }

    /// A 16-bit mono WAV of `n` samples at `level`.
    fn wav(n: usize, level: i16) -> Vec<u8> {
        let data = (n * 2) as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&44_100u32.to_le_bytes());
        out.extend_from_slice(&88_200u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data.to_le_bytes());
        for _ in 0..n {
            out.extend_from_slice(&level.to_le_bytes());
        }
        out
    }

    fn audio(slot: &str, bytes: Vec<u8>) -> DrumAudio {
        DrumAudio { lane: slot.into(), slot: slot.into(), bytes }
    }

    fn data_root(name: &str) -> PathBuf {
        // `headless()` wipes `<pid>/` on its first call in the process: trigger it before seeding.
        drop(Application::headless());
        let root = std::env::temp_dir()
            .join("dawsu-headless")
            .join(std::process::id().to_string())
            .join(format!("apply-presets-{name}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn wait(app: &mut Application, done: impl Fn(&Application) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(app) {
            app.poll();
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Opens a copied map with `objects` and activates a New Map kit (rows without slots).
    fn fixture(name: &str, objects: &str) -> Fixture {
        let scratch = Scratch::new(&format!("apply-preset-{name}"));
        let folder = scratch.path("mapset");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Test - Drums (Me) [Hard].osu");
        fs::write(&path, format!("{HEAD}{objects}")).unwrap();
        let mut app = Application::headless_with_projects(data_root(name));
        app.request_open(path);
        wait(&mut app, |a| !a.busy);
        assert!(app.error.is_none(), "{:?}", app.error);
        let map = app.document().unwrap().path.clone();
        let folder = map.parent().unwrap().to_path_buf();
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        drums.ensure_initialized(&mut app, &map).unwrap();
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
        Fixture { _scratch: scratch, folder, map, app, drums }
    }

    impl Fixture {
        fn save(&self, audio: Vec<DrumAudio>) -> String {
            save_preset(self.app.data_root(), "Kit", &[], audio).unwrap().0
        }

        fn request(&mut self, id: &str) -> Result<(), String> {
            let action = DrumMapAction::Preset(PresetAction::Apply { id: id.into() });
            self.drums.apply_action_and_sync(&mut self.app, &self.map, action)
        }

        fn finish(&mut self) -> Result<String, String> {
            wait(&mut self.app, |a| !a.sample_preset_job_running());
            self.app.take_sample_preset_result().expect("the job reports")
        }

        fn apply(&mut self, id: &str) -> Result<String, String> {
            self.request(id)?;
            self.finish()
        }

        fn lane_row(&self, lane: &SampleIdentity) -> usize {
            self.app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap()
        }

        fn hits_at(&self, moment: usize) -> Vec<SampleIdentity> {
            let hits = self.app.document().unwrap().composer.hitsounds();
            hits.moment(MomentId(moment)).hits().cloned().collect()
        }

        /// The sha256 of the pending file behind `lane`.
        fn pending_sha(&self, lane: &SampleIdentity) -> Option<String> {
            let pending = &self.app.document().unwrap().pending;
            pending
                .files()
                .find(|f| {
                    read_sample_file_name(&f.name).unwrap_or_else(|| SampleIdentity::File(f.name.clone())) == *lane
                })
                .map(|f| f.sha256.clone())
        }

        #[allow(clippy::disallowed_methods)]
        fn files(&self) -> Vec<String> {
            list_folder(&self.folder).unwrap()
        }
    }

    #[test]
    fn slot_keys_compare_as_samples() {
        assert_eq!(slot_identity("Skin|drum-hitnormal"), slot_identity("BeatmapFile|drum-hitnormal.wav"));
        assert_eq!(slot_identity("Skin|drum-hitnormal"), lane_slot_identity(&kick()));
        assert_eq!(slot_identity("BeatmapFile|Kick.WAV"), lane_slot_identity(&SampleIdentity::File("kick.wav".into())));
        assert_ne!(slot_identity("Skin|drum-hitnormal2"), slot_identity("Skin|drum-hitnormal"));
        let action: DrumMapAction =
            serde_json::from_str(r#"{"kind":"preset","preset":"apply","id":"x"}"#).unwrap();
        assert!(matches!(action, DrumMapAction::Preset(PresetAction::Apply { id }) if id == "x"));
    }

    #[test]
    fn two_slots_are_replaced_in_one_undo_step_and_the_mapset_is_untouched() {
        let mut f = fixture("two-slots", HITS);
        let (kick_bytes, clap_bytes) = (wav(64, 9000), wav(64, -7000));
        // Saved from the New Map kit: its rows have no slot, so their lanes are the slots.
        let id = f.save(vec![audio("Skin|drum-hitnormal", kick_bytes.clone()), audio("Skin|normal-hitclap", clap_bytes.clone())]);
        // The active lane is a third lane, the clap's normal.
        let third = f.lane_row(&normal());
        f.app.active_lane = third;
        let before_files = f.files();
        let before_hits = (f.hits_at(0), f.hits_at(1));
        let steps = f.app.document().unwrap().composer.history.position();

        let status = f.apply(&id).unwrap();
        assert_eq!(status, "Applied 2 of 2 samples.");
        assert_eq!(f.app.status, status);
        assert_eq!(f.app.active_lane, third, "the active lane stays");
        let new_kick = f.hits_at(0)[0].clone();
        assert_ne!(new_kick, kick());
        assert_eq!(f.pending_sha(&new_kick), Some(sha256_hex(&kick_bytes)));
        let new_clap = f.hits_at(1).into_iter().find(|l| *l != normal()).unwrap();
        assert_ne!(new_clap, clap());
        assert_eq!(f.pending_sha(&new_clap), Some(sha256_hex(&clap_bytes)));
        assert_eq!(f.app.document().unwrap().composer.history.position(), steps + 1, "one undo step");
        assert_eq!(f.files(), before_files, "nothing is written before Save");

        f.app.command("undo");
        assert_eq!((f.hits_at(0), f.hits_at(1)), before_hits, "one Undo restores both");
        // An unrelated edit, so the Save really writes the map (as in sound_sets.rs).
        f.app.document.as_mut().unwrap().composer.add(1000.0, clap(), 100, 5.0);
        f.app.save();
        wait(&mut f.app, |a| !a.busy);
        assert!(f.app.error.is_none(), "{:?}", f.app.error);
        assert_eq!(f.files(), before_files, "Undo then Save writes no sample");
    }

    #[test]
    fn a_skin_row_matches_a_beatmap_file_slot_and_a_second_apply_replaces_again() {
        let mut f = fixture("second-apply", HITS);
        let first = f.save(vec![audio("BeatmapFile|drum-hitnormal.wav", wav(32, 4000))]);
        assert_eq!(f.apply(&first).unwrap(), "Applied 1 of 1 samples.");
        let after_first = f.hits_at(0)[0].clone();
        let second_bytes = wav(48, -3000);
        let second = f.save(vec![audio("BeatmapFile|drum-hitnormal.wav", second_bytes.clone())]);
        assert_eq!(f.apply(&second).unwrap(), "Applied 1 of 1 samples.");
        let after_second = f.hits_at(0)[0].clone();
        assert_ne!(after_second, after_first, "the second Apply finds the replaced row's lane");
        assert_eq!(f.pending_sha(&after_second), Some(sha256_hex(&second_bytes)));
    }

    #[test]
    fn an_alias_row_replaces_every_merged_lane() {
        let mut f = fixture("alias", HITS);
        let id = f.save(vec![audio("Skin|normal-hitclap", wav(32, 5000))]);
        f.request(&id).unwrap();
        // The Snare row merges the clap and the normal lane (as a shared sample would).
        let (clap_row, normal_row) = (f.lane_row(&clap()), f.lane_row(&normal()));
        f.app.drum_row_groups = Some(DrumRowGroups {
            groups: vec![vec![clap_row, normal_row]],
            group_of_lane: HashMap::from([(clap_row, 0), (normal_row, 0)]),
        });
        assert_eq!(f.finish().unwrap(), "Applied 1 of 1 samples.");
        let hits = f.hits_at(1);
        assert_eq!(hits.len(), 1, "both merged lanes play the one new sample: {hits:?}");
        assert!(!hits.contains(&clap()) && !hits.contains(&normal()));
    }

    #[test]
    fn a_slider_row_is_skipped_and_named() {
        let mut f = fixture("slider", &format!("{HITS}{SLIDER}"));
        // A drum map key can never name a slider lane (the codec refuses it), but a row can merge
        // one: here the Snare row's clap shares its row with the slider's slide.
        let id = f.save(vec![audio("Skin|drum-hitnormal", wav(32, 1000)), audio("Skin|normal-hitclap", wav(32, 2000))]);
        let steps = f.app.document().unwrap().composer.history.position();
        f.request(&id).unwrap();
        let clap_row = f.lane_row(&clap());
        let slide_row = f.app.document().unwrap().composer.lanes.iter()
            .position(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Slider(_), .. }))
            .expect("the slider has a slide lane");
        f.app.drum_row_groups = Some(DrumRowGroups {
            groups: vec![vec![clap_row, slide_row]],
            group_of_lane: HashMap::from([(clap_row, 0), (slide_row, 0)]),
        });
        assert_eq!(f.finish().unwrap(), "Applied 1 of 2 samples. Skipped: Acoustic Snare.");
        assert_ne!(f.hits_at(0)[0], kick());
        assert!(f.hits_at(1).contains(&clap()), "the skipped row keeps its sample");
        assert_eq!(f.app.document().unwrap().composer.history.position(), steps + 1, "still one undo step");
    }

    #[test]
    fn a_corrupt_sample_refuses_the_whole_preset_before_any_change() {
        let mut f = fixture("corrupt", HITS);
        let mut corrupt = b"RIFF\x24\0\0\0WAVEfmt ".to_vec();
        corrupt.extend_from_slice(&[0xAB; 40]);
        let id = f.save(vec![
            audio("Skin|drum-hitnormal", wav(32, 1000)),
            audio("Skin|normal-hitclap", corrupt),
            audio("Skin|normal-hitnormal", wav(32, 3000)),
        ]);
        let before = (f.hits_at(0), f.hits_at(1), f.files());
        let err = f.apply(&id).unwrap_err();
        assert!(err.contains("normal-hitclap"), "{err}");
        assert_eq!((f.hits_at(0), f.hits_at(1), f.files()), before);
        let document = f.app.document().unwrap();
        assert!(document.pending.is_empty(), "nothing pending");
        assert!(!document.composer.history.can_undo(), "no undo step");
    }

    #[test]
    fn a_stale_token_is_refused_with_nothing_pending() {
        let mut f = fixture("stale", HITS);
        let id = f.save(vec![audio("Skin|drum-hitnormal", wav(32, 1000))]);
        f.request(&id).unwrap();
        // The difficulty is opened again before the worker's result is taken.
        f.app.request_open(f.map.clone());
        wait(&mut f.app, |a| !a.busy);
        assert_eq!(f.finish().unwrap_err(), "The map changed while the preset loaded. Apply again.");
        let document = f.app.document().unwrap();
        assert!(document.pending.is_empty(), "nothing pending");
        assert!(!document.composer.history.can_undo(), "history unchanged");
        assert_eq!(f.hits_at(0), [kick()]);

        // Deterministic: one history edit between request and receipt, nothing busy.
        let mut f = fixture("stale-edit", HITS);
        let id = f.save(vec![audio("Skin|drum-hitnormal", wav(32, 1000))]);
        f.request(&id).unwrap();
        f.app.document.as_mut().unwrap().composer.add(1000.0, clap(), 100, 5.0);
        let steps = f.app.document().unwrap().composer.history.position();
        assert_eq!(f.finish().unwrap_err(), "The map changed while the preset loaded. Apply again.");
        let document = f.app.document().unwrap();
        assert!(document.pending.is_empty());
        assert_eq!(document.composer.history.position(), steps);
    }

    #[test]
    fn a_running_preset_job_keeps_the_app_busy_so_the_window_cannot_close() {
        let mut f = fixture("close-guard", HITS);
        assert!(!f.app.is_busy());
        f.app.refresh_sample_presets().unwrap();
        // The window-close guard (apps/native/src/closing.rs) refuses while `is_busy()`.
        assert!(f.app.is_busy(), "a preset job in flight must block closing");
        wait(&mut f.app, |a| !a.sample_preset_job_running());
        assert!(!f.app.is_busy());
    }

    #[test]
    fn a_worker_import_keeps_the_samples_as_a_preset() {
        let mut f = fixture("import", HITS);
        let file = f._scratch.path("kit.dawsudrum");
        let kit = dawsu_hitsounding::drums::DrumMap {
            id: "d1000000-0000-4000-8000-000000000001".into(),
            name: "Imported".into(),
            rows: Vec::new(),
            audio: vec![audio("Skin|drum-hitnormal", wav(16, 100))],
        };
        fs::write(&file, dawsu_hitsounding::drums::write_dawsudrum(&kit).unwrap()).unwrap();
        f.drums.request_import(&mut f.app, &f.map, &file, true).unwrap();
        assert!(f.app.has_active_background_jobs());
        wait(&mut f.app, |a| !a.sample_preset_job_running());
        f.drums.finish_import(&mut f.app).unwrap().unwrap();
        assert_eq!(f.app.sample_presets().len(), 1);
        assert_eq!(f.app.sample_presets()[0].name, "Imported");
        f.drums.apply_action_and_sync(&mut f.app, &f.map, DrumMapAction::Preset(PresetAction::Refresh)).unwrap();
        wait(&mut f.app, |a| !a.sample_preset_job_running());
        assert_eq!(f.app.sample_presets().len(), 1);
    }
}
