use super::*;

#[test]
fn a_changed_guide_look_is_saved_and_comes_back_after_a_restart() {
    let scratch = dawsu_test_support::Scratch::new("drum-guide-sync");
    let start = || (egui::Context::default(), dawsu_application::Application::with_data_root(scratch.path("data")));
    let (ctx, mut app) = start();
    sync(&ctx, &mut app);
    let mine = Guides { width: 3., colors: [None, Some([1, 2, 3]), None], ..Guides::read(&ctx) };
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("song-guides"), mine));
    sync(&ctx, &mut app);
    let (ctx, mut app) = start();
    sync(&ctx, &mut app);
    assert!(Guides::read(&ctx) == mine);
    assert_eq!(mine.color(1), Color32::from_rgb(1, 2, 3));
    assert_eq!(mine.color(0), crate::wave::transient_colors()[0], "a drum without an own color keeps the standard one");
}
