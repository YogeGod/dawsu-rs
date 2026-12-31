#[test]
fn a_button_that_is_off_takes_no_click_and_none_takes_focus() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let p = theme::palette();
        let off = Button { enabled: false, ..Button::new("Off") }.show(ui, egui::Id::unique("off"), pos2(10.0, 10.0), &p);
        assert!(!off.sense.senses_click());
        for style in [Style::Primary, Style::Plain, Style::On] {
            let on = Button { style, ..Button::new("On") }.show(ui, egui::Id::unique(("on", style as u8)), pos2(10.0, 60.0), &p);
            assert!(on.sense.senses_click() && !on.sense.is_focusable());
        }
    });
    out.textures_delta.clear();
}
