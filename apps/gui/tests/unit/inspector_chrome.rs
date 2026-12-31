use super::*;

#[test]
fn slider_fraction_clamps_and_never_produces_nan_at_zero_width() {
    assert_eq!(slider_fraction(10.0, 10.0, 0.0), 0.0);
    assert_eq!(slider_fraction(50.0, 10.0, -5.0), 1.0);
    assert_eq!(slider_fraction(f32::NAN, 10.0, 100.0), 0.0);
    assert_eq!(slider_fraction(60.0, 10.0, 100.0), 0.5);
    assert_eq!(slider_fraction(-50.0, 10.0, 100.0), 0.0);
    assert_eq!(slider_fraction(250.0, 10.0, 100.0), 1.0);
}

#[test]
fn cubase_section_persists_collapse_state_across_dynamic_title_changes() {
    let ctx = egui::Context::default();
    let mut open_first = false;
    let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
        let persist_id = ui.make_persistent_id(("inspector-section", "selection-core"));
        ui.data_mut(|d| d.insert_persisted(persist_id, false));
        open_first = cubase_section(
            ui,
            SectionHeaderSpec { id: "selection-core", title: "Selection · 1 hit", a11y_label: None, icon: None, default_open: true, dock: None },
            None,
            |_| {},
        );
    });
    out1.textures_delta.clear();
    assert!(!open_first, "persisted collapsed state must hold for title 1");

    let mut open_second = true;
    let mut out2 = ctx.run_ui(egui::RawInput::default(), |ui| {
        open_second = cubase_section(
            ui,
            SectionHeaderSpec { id: "selection-core", title: "Selection · 92 hits", a11y_label: None, icon: None, default_open: true, dock: None },
            None,
            |_| {},
        );
    });
    out2.textures_delta.clear();
    assert!(!open_second, "dynamic title change must preserve collapsed state via stable spec.id");
}
