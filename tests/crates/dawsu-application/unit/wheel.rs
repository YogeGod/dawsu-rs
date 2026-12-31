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
