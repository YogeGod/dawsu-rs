use super::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

/// Every time of a reason can be reached, a part at a time.
#[test]
fn and_more_shows_the_other_times() {
    let kept = Kept { text: "60 other objects keep their sound.".into(), times: (0..60).map(|i| f64::from(i) * 1000.0).collect() };
    let theme = |ctx: &egui::Context| crate::theme::apply(ctx);
    let mut harness = Harness::builder().with_size(vec2(760.0, 900.0)).with_context_setup(theme).build_ui(move |ui| _ = kept_bar(ui, &kept));
    harness.run();
    for (shown, more) in [(4, Some("and 56 more")), (44, Some("and 16 more")), (60, None)] {
        assert_eq!(harness.query_all_by_label_contains("Go to ").count(), shown);
        let Some(more) = more else { break };
        harness.get_by_label(more).click();
        harness.run();
    }
    assert!(harness.query_by_label_contains(" more").is_none());
}
