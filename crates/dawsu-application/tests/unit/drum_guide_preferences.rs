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
