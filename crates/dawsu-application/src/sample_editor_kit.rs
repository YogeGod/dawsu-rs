//! The Sample Editor inside the hitsound pack maker: edits one kit sound at a time and sets an
//! open lane or file session aside until the pack maker closes.

use crate::Application;
use crate::app_state::EditorViewState;
use crate::sample_editor::{SampleEditRecipe, SampleEditTarget};
use dawsu_audio::AudioClip;
use std::sync::Arc;

impl EditorViewState {
    /// The open difficulty got its next generation and is still the same map: the open session and
    /// the one set aside go on with it.
    pub(crate) fn sample_editors_follow(&mut self, prev_gen: u64, next_gen: u64) {
        let aside = self.sample_editor_aside.as_deref_mut();
        for target in std::iter::once(&mut self.sample_editor).chain(aside).filter_map(|session| session.target.as_mut()) {
            target.on_save_generation_bump(prev_gen, next_gen);
        }
    }
}

impl Application {
    /// Opens `clip` as the pack maker's current sound with the edits it already has.
    pub fn open_kit_sound_editor(&mut self, label: String, clip: AudioClip, recipe: SampleEditRecipe) -> Result<(), String> {
        if self.sample_editor_is_open() && !self.sample_editor_is_kit_sound() {
            if self.editor_view.sample_editor.is_bouncing() {
                return Err("Wait for the Sample Editor to finish its bounce.".into());
            }
            self.sample_editor_stop();
            self.editor_view.sample_editor_aside = Some(Box::new(std::mem::take(&mut self.editor_view.sample_editor)));
        }
        self.open_sample_editor_with_clip(SampleEditTarget::KitSound { label }, Arc::new(clip), recipe)
    }

    pub fn sample_editor_is_kit_sound(&self) -> bool {
        matches!(self.editor_view.sample_editor.target, Some(SampleEditTarget::KitSound { .. }))
    }

    /// The current edits of the pack maker's sound.
    pub fn kit_sound_recipe(&self) -> Option<&SampleEditRecipe> {
        self.sample_editor_is_kit_sound().then_some(&self.editor_view.sample_editor.recipe)
    }

    /// Ends the pack maker's use of the editor and brings back the session it set aside.
    pub fn close_kit_sound_editor(&mut self) {
        let aside = self.editor_view.sample_editor_aside.take();
        if self.sample_editor_is_kit_sound() {
            self.close_sample_editor();
        }
        if let Some(aside) = aside {
            self.editor_view.sample_editor = *aside;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
    use dawsu_test_support::Scratch;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn clip() -> AudioClip {
        AudioClip { samples: vec![0.4; 4410], channels: 1, sample_rate: 44_100 }
    }

    #[test]
    fn a_kit_sound_sets_the_open_session_aside_and_brings_it_back() {
        let mut app = Application::headless();
        let file = SampleEditTarget::StandaloneFile { path: "kick.wav".into(), label: "kick.wav".into() };
        app.open_sample_editor_with_clip(file, Arc::new(clip()), SampleEditRecipe::default()).unwrap();
        let mine = SampleEditRecipe { reverse: true, ..Default::default() };
        app.sample_editor_set_recipe(mine.clone(), true);

        let kit = SampleEditRecipe { fade_in_ms: 5.0, ..Default::default() };
        app.open_kit_sound_editor("Snare".into(), clip(), kit.clone()).unwrap();
        app.open_kit_sound_editor("Kick".into(), clip(), kit.clone()).unwrap();
        assert_eq!(app.kit_sound_recipe(), Some(&kit));
        app.close_kit_sound_editor();
        let back = app.sample_editor_snapshot().expect("the earlier session is open again");
        assert_eq!((back.target_label.as_str(), &back.recipe, back.can_undo), ("kick.wav", &mine, true));

        // Closing the map closes both.
        app.open_kit_sound_editor("Kick".into(), clip(), kit).unwrap();
        app.close_sample_editor();
        assert!(!app.sample_editor_is_open());
        app.close_kit_sound_editor();
        assert!(!app.sample_editor_is_open());
    }

    const MAP: &str = "osu file format v14\n\n[General]\nMode: 0\n\n[Metadata]\nTitle: Test\nArtist: A\nCreator: C\nVersion: Normal\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,1,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";

    fn wait_for_jobs(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.has_active_background_jobs() {
            app.poll();
            assert!(Instant::now() < deadline, "a job timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error().is_none(), "{:?}", app.error());
    }

    /// A map with a clap of its own, which is open in the Sample Editor with an edit.
    fn editing_the_clap_lane(scratch: &Scratch) -> (Application, PathBuf) {
        let folder = scratch.path("mapset");
        std::fs::create_dir(&folder).unwrap();
        let map = folder.join("test.osu");
        std::fs::write(&map, MAP).unwrap();
        let samples: Vec<f32> = (0..4410).map(|i| (i as f32 * 0.06).sin() * 0.4).collect();
        std::fs::write(folder.join("normal-hitclap.wav"), crate::sample_checks::encode_pcm16_wav(&samples, 44_100, 1).unwrap()).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait_for_jobs(&mut app);
        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        let row = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &clap).expect("clap lane");
        app.open_sample_editor_for_lane(row).unwrap();
        app.sample_editor_set_recipe(SampleEditRecipe { trim_start_ms: 10.0, ..Default::default() }, true);
        wait_for_jobs(&mut app);
        (app, map)
    }

    fn assert_bounces_into_its_lane(app: &mut Application) {
        let new = app.sample_editor_bounce_replace_lane(false).unwrap();
        let clip = app.clip_for_lane(&new).unwrap();
        assert!(clip.samples.len() < 4410, "the lane plays the shorter sound");
    }

    #[test]
    fn a_lane_set_aside_by_the_pack_maker_bounces_after_a_save() {
        let scratch = Scratch::new("kit-aside-save");
        let (mut app, map) = editing_the_clap_lane(&scratch);
        app.open_kit_sound_editor("Snare".into(), clip(), SampleEditRecipe::default()).unwrap();
        app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_volume(dawsu_hitsounding::MomentId(1), 55));
        app.save();
        wait_for_jobs(&mut app);
        assert_ne!(std::fs::read_to_string(&map).unwrap(), MAP, "saved");
        app.close_kit_sound_editor();
        assert_bounces_into_its_lane(&mut app);
    }

    #[test]
    fn an_open_lane_bounces_after_changes_from_osu() {
        let scratch = Scratch::new("editor-osu-merge");
        let (mut app, map) = editing_the_clap_lane(&scratch);
        std::fs::write(&map, MAP.replace("2000,1,0,", "2000,1,2,")).unwrap();
        let before = app.document_generation();
        app.spawn_live_sync_disk_parse();
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.document_generation() == before {
            app.poll_live_sync_disk_merge();
            assert!(Instant::now() < deadline, "the change from osu! did not arrive");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_bounces_into_its_lane(&mut app);
    }
}
