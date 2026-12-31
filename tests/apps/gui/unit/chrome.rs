use super::*;

#[test]
fn switch_tracks_have_round_ends_in_both_states() {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        switch(ui, false);
        switch(ui, true);
    });
    out.textures_delta.clear();
    let tracks: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.size() == vec2(28.0, 16.0) => Some(r.corner_radius),
            _ => None,
        })
        .collect();
    assert_eq!(tracks, [CornerRadius::from(8u8); 2]);
}

/// A solid danger button's label reads at 4.5:1 on its fill and its hover fill, for the
/// built-in error colors and a custom Reverse Cycle color at brightness 0.05 to 1.0.
#[test]
fn a_solid_danger_button_label_reads_on_any_error_color() {
    use crate::schemes::{ColorConfig, Hsb, SCHEMES, contrast32, native_palette};
    for (scheme, _, _) in SCHEMES {
        let mut errors = vec![native_palette(&ColorConfig { scheme: scheme.into(), ..ColorConfig::default() }).error];
        for b in [0.05, 0.2, 0.35, 0.5, 0.6, 0.8, 1.0] {
            for h in [0.0, 30.0, 200.0] {
                let mut config = ColorConfig { scheme: scheme.into(), ..ColorConfig::default() };
                config.rows.insert("rulerReverse".into(), Hsb { h, s: 0.9, b });
                errors.push(native_palette(&config).error);
            }
        }
        for error in errors {
            let (ink, hover) = solid_danger_colors(error);
            assert!(contrast32(ink, error) >= 4.5, "{scheme}: ink {ink:?} on {error:?}");
            assert!(contrast32(ink, hover) >= 4.5, "{scheme}: ink {ink:?} on hover {hover:?}");
        }
    }
}

fn key_escape_input() -> egui::RawInput {
    egui::RawInput {
        events: vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }],
        ..Default::default()
    }
}

fn draw_test_modal(ctx: &egui::Context, open: &mut bool) {
    modal_frame(ctx, ModalSpec::new("test-modal", "Test", 320.0), open, |m| {
        m.body(|ui| {
            ui.label("body");
        });
    });
}

#[test]
fn modal_frame_same_frame_guard_survives_multipass_and_consecutive_reopen() {
    let ctx = egui::Context::default();
    let mut open = true;

    // Frame 0 (opening frame): same-frame Escape must NOT dismiss the modal.
    let mut out = ctx.run_ui(key_escape_input(), |ui| draw_test_modal(ui.ctx(), &mut open));
    out.textures_delta.clear();
    assert!(open, "Escape on the opening frame must not dismiss modal_frame");

    // Frame 1 (steady-state multi-pass frame via request_discard): must preserve opened_on
    // from Frame 0 across both passes (never re-arm opened_this_frame on pass 2).
    let mut pass = 0u32;
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        pass += 1;
        if pass == 1 {
            ui.ctx().request_discard("simulate layout sizing pass");
        }
        draw_test_modal(ui.ctx(), &mut open);
    });
    out.textures_delta.clear();
    assert_eq!(pass, 2, "test must exercise a 2-pass frame");
    assert!(open, "multi-pass steady-state frame without Escape keeps modal open");
    let seen_key = egui::Id::unique("test-modal").with("open_frames");
    let recorded = ctx.data(|d| d.get_temp::<(u64, u64)>(seen_key));
    assert_eq!(recorded, Some((1, 0)), "pass 2 of Frame 1 must preserve opened_on=0 rather than re-arming opened_this_frame");

    // Frame 2 (steady-state Escape): MUST dismiss the modal and clear open_frames state.
    let mut out = ctx.run_ui(key_escape_input(), |ui| draw_test_modal(ui.ctx(), &mut open));
    out.textures_delta.clear();
    assert!(!open, "Escape on a steady-state frame must dismiss modal_frame");
    assert_eq!(ctx.data(|d| d.get_temp::<(u64, u64)>(seen_key)), None, "closing modal_frame must clear open_frames state");

    // Frame 3 (immediately reopened on the consecutive frame after closing):
    // same-frame Escape must again be suppressed.
    open = true;
    let mut out = ctx.run_ui(key_escape_input(), |ui| draw_test_modal(ui.ctx(), &mut open));
    out.textures_delta.clear();
    assert!(open, "Reopening on the very next frame after closing must suppress same-frame Escape");
}

#[test]
fn bundled_window_icon_decodes_at_high_resolution() {
    let icon = window_icon().expect("bundled apps/gui/icons/icon.png must decode");
    assert!(icon.width >= 256 && icon.height >= 256, "unexpected icon size {}x{}", icon.width, icon.height);
    assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
}

#[test]
fn buttons_report_enabled_state_for_disabled_hover_tooltips() {
    let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
        assert!(!primary_button(ui, "Primary", false).enabled());
        assert!(primary_button(ui, "Primary", true).enabled());
        assert!(!secondary_button(ui, "Secondary", false).enabled());
        assert!(secondary_button(ui, "Secondary", true).enabled());
        assert!(!danger_button(ui, "Danger", true, false).enabled());
        assert!(danger_button(ui, "Danger", true, true).enabled());
        crate::controls::enabled_ui(ui, false, |ui| {
            assert!(!primary_button(ui, "Primary", true).enabled());
            assert!(!secondary_button(ui, "Secondary", true).enabled());
            assert!(!danger_button(ui, "Danger", false, true).enabled());
        });
    });
    out.textures_delta.clear();
}
