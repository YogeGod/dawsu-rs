//! The saved look of the drum guides over the waveform.

use crate::Application;
use serde::{Deserialize, Serialize};

/// How the drum guides look. Which drums show stays per session.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrumGuidePreferences {
    /// Draw the guides through the lanes, not only while the mouse is on the waveform.
    pub extend: bool,
    pub width: f32,
    pub contrast: f32,
    pub sensitivity: f32,
    /// Kick, snare and hat color; `None` is the drum's standard color.
    pub colors: [Option<[u8; 3]>; 3],
}

impl Default for DrumGuidePreferences {
    fn default() -> Self {
        Self { extend: false, width: 2., contrast: 0.4, sensitivity: 1., colors: [None; 3] }
    }
}

impl Application {
    /// Remembers the drum guides' look; the standard look leaves nothing in the settings.
    pub fn set_drum_guides(&mut self, look: DrumGuidePreferences) {
        let look = (look != DrumGuidePreferences::default()).then_some(look);
        if self.shell.preferences.drum_guides == look {
            return;
        }
        self.shell.preferences.drum_guides = look;
        self.bump_view_revision();
        self.save_preferences();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_look_survives_a_restart_and_the_standard_look_is_not_stored() {
        let scratch = dawsu_test_support::Scratch::new("drum-guide-look");
        let look = DrumGuidePreferences { extend: true, width: 3., colors: [None, Some([1, 2, 3]), None], ..Default::default() };
        let mut app = Application::with_data_root(scratch.path("data"));
        app.set_drum_guides(look);
        assert_eq!(Application::with_data_root(scratch.path("data")).preferences().drum_guides, Some(look));
        app.set_drum_guides(DrumGuidePreferences::default());
        assert_eq!(Application::with_data_root(scratch.path("data")).preferences().drum_guides, None);
    }
}
