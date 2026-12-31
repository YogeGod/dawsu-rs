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
#[path = "../../../tests/crates/dawsu-application/unit/sample_editor_kit.rs"]
mod tests;
