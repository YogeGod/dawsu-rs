//! The colors behind "Back to my colors" in the Colors tab.

use super::ColorConfig;

/// The mapper's own colors from before each loaded theme, newest last.
#[derive(Clone, Default)]
pub(super) struct EarlierColors {
    mine: Vec<ColorConfig>,
    /// The theme loaded last. While it is unchanged, the colors on screen are not the mapper's own.
    loaded: Option<ColorConfig>,
}

impl EarlierColors {
    /// `theme` takes the place of `now`, the colors on screen.
    pub(super) fn load(&mut self, now: &ColorConfig, theme: &ColorConfig) {
        if self.loaded.as_ref() != Some(now) {
            self.mine.push(now.clone());
        }
        self.loaded = Some(theme.clone());
    }

    /// The newest own colors, taken off the list. The next theme puts them on it again.
    pub(super) fn back(&mut self) -> Option<ColorConfig> {
        self.loaded = None;
        self.mine.pop()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.mine.is_empty()
    }
}
