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
#[path = "../../../tests/crates/dawsu-application/unit/drum_guide_preferences.rs"]
mod tests;
