use super::*;
use dawsu_test_support::Scratch;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

/// With no difficulty open, the location menu's "Browse file for active lane…" is greyed out
/// (there is no lane to give the file to), and the Filters tooltip uses no DAW jargon.
#[test]
fn browse_file_waits_for_a_map_and_the_filters_tip_is_plain() {
    let scratch = Scratch::new("native-browse-no-map");
    let data = scratch.path("data");
    let app = Application::headless_with_projects(data.clone());
    let pool = MediaPoolCache::new(data.join("media-pool"));
    let fingerprints = SampleFingerprintCache::new(data.join("sample-fingerprints"));
    let mut harness = Harness::builder()
        .with_size(egui::vec2(320.0, 400.0))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .build_ui_state(|ui, (app, browser): &mut (Application, Browser)| show_top_bar(ui, app, browser, &pool, &fingerprints), (app, Browser::default()));
    harness.run();
    harness.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("Mapset Folder")).click();
    harness.run();
    assert!(harness.get_by_label("Browse file for active lane…").accesskit_node().is_disabled(), "no map: no lane to browse a file for");
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("Filters").hover();
    harness.run_steps(60);
    assert!(harness.query_by_label("Show or hide the file filters").is_some(), "Filters tooltip");
    assert!(harness.query_by_label_contains("Cubase").is_none(), "no DAW jargon in the Filters tooltip");
}
