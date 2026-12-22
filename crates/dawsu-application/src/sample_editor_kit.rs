//! The Sample Editor inside the hitsound pack maker: edits one kit sound at a time and sets an
//! open lane or file session aside until the pack maker closes.

use crate::Application;
use crate::sample_editor::{SampleEditRecipe, SampleEditTarget};
use dawsu_audio::AudioClip;
use std::sync::Arc;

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
        self.open_sample_editor_with_clip(SampleEditTarget::KitSound { label }, Arc::new(clip))?;
        self.sample_editor_set_recipe(recipe, false);
        Ok(())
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

    fn clip() -> AudioClip {
        AudioClip { samples: vec![0.4; 4410], channels: 1, sample_rate: 44_100 }
    }

    #[test]
    fn a_kit_sound_sets_the_open_session_aside_and_brings_it_back() {
        let mut app = Application::headless();
        let file = SampleEditTarget::StandaloneFile { path: "kick.wav".into(), label: "kick.wav".into() };
        app.open_sample_editor_with_clip(file, Arc::new(clip())).unwrap();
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
}
