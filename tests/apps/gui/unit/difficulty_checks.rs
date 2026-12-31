#[test]
fn stale_verifier_results_keep_counts_and_offline_keeps_its_hint() {
    use egui_kittest::{Harness, kittest::Queryable};
    let harness = Harness::builder().allow_missing_glyphs().build_ui(|ui| {
        let mut app = Application::headless();
        verifier_result(ui, &mut app, &Outcome::Ready(Default::default()), true, "Hard");
        verifier_result(ui, &mut app, &Outcome::Offline, true, "Hard");
    });
    harness.get_by_label(STALE);
    harness.get_by_label("Mapset Verifier · 0 problems · 0 warnings · 0 minor · 0 errors");
    harness.get_by_label("Mapset Verifier is offline. Open it and try again.");
}
