//! The user's own choices for the mouse wheel over the timeline. They are kept per key preset, as
//! the shortcuts are; without a choice the preset decides.

use crate::Application;

/// The keys held while the wheel turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelKeys {
    None,
    Shift,
    Ctrl,
    Alt,
    CtrlShift,
}

impl WheelKeys {
    pub const ALL: [Self; 5] = [Self::None, Self::Shift, Self::Ctrl, Self::Alt, Self::CtrlShift];

    /// Ctrl decides over Alt, and both decide over Shift, except for Ctrl+Shift.
    pub fn held(ctrl: bool, shift: bool, alt: bool) -> Self {
        match (ctrl, shift, alt) {
            (true, true, _) => Self::CtrlShift,
            (true, false, _) => Self::Ctrl,
            (false, _, true) => Self::Alt,
            (false, true, false) => Self::Shift,
            (false, false, false) => Self::None,
        }
    }

    /// The name on screen and in the settings.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "Wheel",
            Self::Shift => "Shift+Wheel",
            Self::Ctrl => "Ctrl+Wheel",
            Self::Alt => "Alt+Wheel",
            Self::CtrlShift => "Ctrl+Shift+Wheel",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelAction {
    ScrollLanes,
    Pan,
    Zoom,
    Snap,
    LaneHeight,
    Seek,
    SeekFar,
    Nothing,
}

impl WheelAction {
    pub const ALL: [Self; 8] = [Self::ScrollLanes, Self::Pan, Self::Zoom, Self::Snap, Self::LaneHeight, Self::Seek, Self::SeekFar, Self::Nothing];

    pub fn name(self) -> &'static str {
        match self {
            Self::ScrollLanes => "Scroll the lanes",
            Self::Pan => "Scroll along the song",
            Self::Zoom => "Zoom",
            Self::Snap => "Change the snap",
            Self::LaneHeight => "Change the lane height",
            Self::Seek => "Move the playhead",
            Self::SeekFar => "Move the playhead further",
            Self::Nothing => "Nothing",
        }
    }

    /// The name in the settings, which never changes.
    fn id(self) -> &'static str {
        match self {
            Self::ScrollLanes => "scrollLanes",
            Self::Pan => "pan",
            Self::Zoom => "zoom",
            Self::Snap => "snap",
            Self::LaneHeight => "laneHeight",
            Self::Seek => "seek",
            Self::SeekFar => "seekFar",
            Self::Nothing => "nothing",
        }
    }
}

/// The preset's name in the settings.
pub(crate) fn preset_name(osu: bool) -> &'static str {
    if osu { "osu!" } else { "DAW" }
}

impl Application {
    /// The user's choice for the wheel with `keys` held, in the osu! or the DAW-like preset.
    pub fn wheel_choice(&self, osu: bool, keys: WheelKeys) -> Option<WheelAction> {
        let id = self.shell.preferences.wheel.get(preset_name(osu))?.get(keys.name())?;
        WheelAction::ALL.into_iter().find(|action| action.id() == id)
    }

    /// Sets the wheel with `keys` held for the preset in use; `None` goes back to the preset's own.
    pub fn choose_wheel(&mut self, keys: WheelKeys, action: Option<WheelAction>) {
        let preferences = &mut self.shell.preferences;
        let choices = preferences.wheel.entry(preset_name(preferences.key_preset == "osu!").into()).or_default();
        let before = match action {
            Some(action) => choices.insert(keys.name().into(), action.id().into()),
            None => choices.remove(keys.name()),
        };
        preferences.wheel.retain(|_, choices| !choices.is_empty());
        if before.as_deref() != action.map(WheelAction::id) {
            self.save_preferences();
            self.bump_view_revision();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_choices_are_kept_per_preset_and_reset_with_the_shortcuts() {
        let scratch = dawsu_test_support::Scratch::new("wheel-choices");
        let mut app = Application::with_data_root(scratch.path("data"));
        app.choose_key_preset("DAW");
        app.choose_wheel(WheelKeys::Alt, Some(WheelAction::Seek));
        app.choose_key_preset("osu!");
        app.choose_wheel(WheelKeys::None, Some(WheelAction::Zoom));
        app.choose_wheel(WheelKeys::Ctrl, Some(WheelAction::Pan));
        app.choose_wheel(WheelKeys::Ctrl, None);

        let mut app = Application::with_data_root(scratch.path("data"));
        assert_eq!((app.wheel_choice(true, WheelKeys::None), app.wheel_choice(true, WheelKeys::Ctrl)), (Some(WheelAction::Zoom), None));
        assert_eq!((app.wheel_choice(false, WheelKeys::Alt), app.wheel_choice(false, WheelKeys::None)), (Some(WheelAction::Seek), None));
        app.reset_shortcuts();
        assert_eq!((app.wheel_choice(true, WheelKeys::None), app.wheel_choice(false, WheelKeys::Alt)), (None, Some(WheelAction::Seek)));

        // A choice of a newer dawsu! is left to the preset.
        app.shell.preferences.wheel.insert("osu!".into(), [("Wheel".to_owned(), "teleport".to_owned())].into());
        assert_eq!(app.wheel_choice(true, WheelKeys::None), None);
    }
}
