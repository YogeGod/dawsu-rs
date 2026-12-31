use super::*;
use dawsu_application::view::snapshot_scene;
use dawsu_test_support::Scratch;

fn assert_partition_invariants(width: f32, left_w: f32, right_w: f32, gap: f32) -> (Rect, Rect, Rect) {
    let row = Rect::from_min_size(pos2(12.0, 52.0), vec2(width, RIBBON_HEIGHT));
    let (left, center, right) = partition_ribbon_rects(row, left_w, right_w, gap);
    assert_eq!(left.left(), row.left(), "left must anchor flush left at width={width}");
    assert_eq!(right.right(), row.right(), "right must anchor flush right at width={width}");
    assert!(left.width() >= 0.0, "left width non-negative at width={width}");
    assert!(center.width() >= 0.0, "center width non-negative at width={width}");
    assert!(right.width() >= 0.0, "right width non-negative at width={width}");
    assert!(left.right() <= center.left() + 0.01, "left must not overlap center at width={width}");
    assert!(center.right() <= right.left() + 0.01, "center must not overlap right at width={width}");
    assert!(left.right() <= right.left() + 0.01, "left must not overlap right at width={width}");
    assert_eq!(left.height(), RIBBON_HEIGHT);
    assert_eq!(center.height(), RIBBON_HEIGHT);
    assert_eq!(right.height(), RIBBON_HEIGHT);
    (left, center, right)
}

#[test]
fn partition_ribbon_rects_anchors_edges_and_never_overlaps_across_widths() {
    for width in [1600.0, 1024.0, 900.0, 400.0] {
        let (l, c, r) = assert_partition_invariants(width, 94.0, RIGHT_GROUP_WIDTH, 6.0);
        assert_eq!(l.width(), 94.0);
        assert_eq!(r.width(), RIGHT_GROUP_WIDTH);
        assert_eq!(c.width(), width - 94.0 - RIGHT_GROUP_WIDTH - 12.0);
    }
    // Ultra-narrow edge cases where left + right + 2*gap exceeds row width (full modes = 240 px).
    let (l400, c400, r400) = assert_partition_invariants(400.0, 240.0, RIGHT_GROUP_WIDTH, 8.0);
    assert_eq!(l400.width(), 240.0);
    assert_eq!(r400.width(), RIGHT_GROUP_WIDTH);
    assert_eq!(c400.width(), 400.0 - 240.0 - RIGHT_GROUP_WIDTH - 16.0);

    let (_l200, c200, r200) = assert_partition_invariants(200.0, 240.0, RIGHT_GROUP_WIDTH, 8.0);
    assert_eq!(r200.width(), RIGHT_GROUP_WIDTH);
    assert_eq!(c200.width(), 0.0, "center collapses cleanly to 0 when left+right exceeds row");
}

fn open_test_app(name: &str) -> (Scratch, Application) {
    timeline::tests::opened(name, "256,192,1000,1,0,0:0:0:0:\n")
}

fn collect_button_rects(out: &egui::FullOutput) -> Vec<(String, Rect)> {
    let update = out.platform_output.accesskit_update.as_ref().expect("accesskit tree");
    update
        .nodes
        .iter()
        .filter_map(|(_, node)| {
            if node.role() != egui::accesskit::Role::Button {
                return None;
            }
            let label = node.label()?.to_string();
            let bounds = node.bounds()?;
            Some((label, Rect::from_min_max(pos2(bounds.x0 as f32, bounds.y0 as f32), pos2(bounds.x1 as f32, bounds.y1 as f32))))
        })
        .collect()
}

#[test]
fn compact_ribbon_fits_1024px_without_overflow_and_full_keeps_insert_vol_visible() {
    let (_scratch, mut app) = open_test_app("ribbon-layout-fit");
    let scene = snapshot_scene(&app, true).expect("scene");
    let lanes = timeline::lanes_of(&scene);
    let mut drums = DrumView::for_editor();
    let mut drum_ui = drums::DrumUi::default();
    let mut lane_options = popovers::LaneOptions::default();
    let mut follow = crate::follow_ui::FollowState::default();
    let mut roll = roll::Roll::default();
    let mut color_popover = color_popover::ColorPopoverState::default();
    let mut keys_mode = false;

    let ctx = egui::Context::default();
    theme::apply(&ctx);
    ctx.enable_accesskit();

    let mut render_at = |app: &mut Application, width: f32, keys_mode: &mut bool, roll: &mut roll::Roll| {
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 640.0))), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            let _ = show(
                ui,
                RibbonCtx {
                    app,
                    scene: Some(&scene),
                    drums: &mut drums,
                    drum_view: None,
                    drum_ui: &mut drum_ui,
                    keys_mode,
                    snap_group: None,
                    lanes: &lanes,
                    lane_options: &mut lane_options,
                    follow: &mut follow,
                    roll,
                    color_popover: &mut color_popover,
                    mixer_active: false,
                },
            );
        });
        out.textures_delta.clear();
        collect_button_rects(&out)
    };

    // 1. Full mode at 1024 px: "Insert volume presets" must lie cleanly inside viewport left of Pinned Right.
    app.set_compact_toolbar(false);
    let _ = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
    let full_btns = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
    let find_btn = |btns: &[(String, Rect)], label: &str| -> Rect {
        let found: Vec<Rect> = btns.iter().filter(|(l, _)| l == label).map(|(_, r)| *r).collect();
        assert_eq!(found.len(), 1, "expected exactly 1 button {label:?}, found {found:?} (all={btns:?})");
        found[0]
    };
    let vol_full = find_btn(&full_btns, "Insert volume presets");
    let compact_full = find_btn(&full_btns, "Compact toolbar");
    assert!(
        vol_full.right() <= compact_full.left(),
        "Full mode at 1024 px must keep Insert volume presets ({vol_full:?}) visible left of Compact ({compact_full:?})"
    );

    // 2. Compact mode at 1024 px (Hitsounds): every control fits cleanly left of Pinned Right with zero scroll!
    app.set_compact_toolbar(true);
    let _ = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
    let compact_btns = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
    let compact_btn = find_btn(&compact_btns, "Compact toolbar");
    let right_zone_btn = find_btn(&compact_btns, "Side Panel");
    assert!(right_zone_btn.right() <= 1024.0, "Right Zone must stay inside 1024 px: {right_zone_btn:?}");

    for label in [
        "Hitsounds",
        "Drums",
        "Keysounds",
        "Default hitsounding",
        "Event Color",
        "Select",
        "Draw",
        "Erase",
        "Insert volume presets",
        "Audition",
        "Object lines",
        "Follow",
        "Center",
        "Return on stop",
    ] {
        let r = find_btn(&compact_btns, label);
        assert!(r.right() <= compact_btn.left(), "Compact 1024 px: {label:?} ({r:?}) must sit strictly left of Pinned Right ({compact_btn:?})");
    }
    // Audition and Object lines remain adjacent inside one well (< 24 px apart).
    let aud = find_btn(&compact_btns, "Audition");
    let obj = find_btn(&compact_btns, "Object lines");
    assert!(
        obj.left() >= aud.right() - 1.0 && obj.left() - aud.right() < 24.0,
        "Audition ({aud:?}) and Object lines ({obj:?}) must stay adjacent in compact mode"
    );
    // Snap mode button ("Grid" or "Objects") must also fit completely left of Pinned Right!
    let snap_mode_rect = compact_btns.iter().find(|(l, _)| l == "Grid" || l == "Objects").map(|(_, r)| *r).expect("Snap Grid/Objects button must render");
    assert!(snap_mode_rect.right() <= compact_btn.left(), "Compact 1024 px: Snap mode ({snap_mode_rect:?}) must fit left of Pinned Right ({compact_btn:?})");
    // Verify zero horizontal overflow in the ScrollArea: Grid options "▾" (rightmost item in Snap) fits!
    let rightmost_center = compact_btns
        .iter()
        .filter(|(l, _)| !matches!(l.as_str(), "Compact toolbar" | "Left Inspector" | "Volume and Mixer" | "Side Panel"))
        .map(|(_, r)| r.right())
        .fold(0.0f32, f32::max);
    assert!(
        rightmost_center <= compact_btn.left() - 4.0,
        "Compact 1024 px center strip must fit with zero horizontal scroll: rightmost={rightmost_center}, pinned_right_left={}",
        compact_btn.left()
    );

    // 3. Compact mode at 1024 px (Keysounds): Instrument well, Ghosts & Typing all fit cleanly left of Pinned Right!
    keys_mode = true;
    let _ = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
    let ks_btns = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
    let ks_compact = find_btn(&ks_btns, "Compact toolbar");
    for label in ["Track instrument", "Instrument", "Ghosts", "Typing"] {
        let r = find_btn(&ks_btns, label);
        assert!(r.right() <= ks_compact.left(), "Compact Keysounds 1024 px: {label:?} ({r:?}) must fit left of Pinned Right ({ks_compact:?})");
    }

    // 4. Compact mode at 1024 px (Keysounds) with a long 35-char VST3 name still fits without overflow!
    let _ = app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" }));
    roll.refresh(&mut app);
    if let Some(summary) = roll.summary.as_mut()
        && let Some(t) = std::sync::Arc::make_mut(summary).tracks.first_mut()
    {
        t.has_vst3 = true;
        t.instrument = "Super Long Orchestral Kontakt Piano (vst3-1)".to_string();
    }
    let _ = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
    let ks_long_btns = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
    let ks_long_compact = find_btn(&ks_long_btns, "Compact toolbar");
    for label in ["Track instrument", "Instrument", "Ghosts", "Typing"] {
        let r = find_btn(&ks_long_btns, label);
        assert!(
            r.right() <= ks_long_compact.left(),
            "Compact Keysounds 1024 px (long VST3 name): {label:?} ({r:?}) must fit left of Pinned Right ({ks_long_compact:?})"
        );
    }
}

#[test]
fn pinned_right_buttons_toggle_compact_zones_and_mixer_ask() {
    let (_scratch, mut app) = open_test_app("ribbon-right-actions");
    let scene = snapshot_scene(&app, true).expect("scene");
    let lanes = timeline::lanes_of(&scene);
    let mut drums = DrumView::for_editor();
    let mut drum_ui = drums::DrumUi::default();
    let mut lane_options = popovers::LaneOptions::default();
    let mut follow = crate::follow_ui::FollowState::default();
    let mut roll = roll::Roll::default();
    let mut color_popover = color_popover::ColorPopoverState::default();
    let mut keys_mode = false;

    let ctx = egui::Context::default();
    theme::apply(&ctx);
    ctx.enable_accesskit();

    let mut step = |app: &mut Application, events: Vec<egui::Event>| -> (RibbonAsk, Vec<(String, Rect)>) {
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 640.0))), events, ..Default::default() };
        let mut ask = RibbonAsk::default();
        let mut out = ctx.run_ui(raw, |ui| {
            ask = show(
                ui,
                RibbonCtx {
                    app,
                    scene: Some(&scene),
                    drums: &mut drums,
                    drum_view: None,
                    drum_ui: &mut drum_ui,
                    keys_mode: &mut keys_mode,
                    snap_group: None,
                    lanes: &lanes,
                    lane_options: &mut lane_options,
                    follow: &mut follow,
                    roll: &mut roll,
                    color_popover: &mut color_popover,
                    mixer_active: false,
                },
            );
        });
        out.textures_delta.clear();
        (ask, collect_button_rects(&out))
    };

    let (_, btns) = step(&mut app, vec![]);
    let center_of = |label: &str| btns.iter().find(|(l, _)| l == label).map(|(_, r)| r.center()).unwrap_or_else(|| panic!("missing button {label:?}"));

    let click = |pos: egui::Pos2| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]
    };

    let before_compact = app.preferences().compact_toolbar;
    let _ = step(&mut app, click(center_of("Compact toolbar")));
    assert_eq!(app.preferences().compact_toolbar, !before_compact, "Compact toolbar button must toggle pref");

    let before_insp = app.preferences().show_inspector;
    let _ = step(&mut app, click(center_of("Left Inspector")));
    assert_eq!(app.preferences().show_inspector, !before_insp, "Left Inspector button must toggle show_inspector");

    let (mixer_ask, _) = step(&mut app, click(center_of("Volume and Mixer")));
    assert!(mixer_ask.toggle_mixer, "Volume and Mixer button must set RibbonAsk::toggle_mixer");

    let before_rz = app.preferences().show_browser;
    let _ = step(&mut app, click(center_of("Side Panel")));
    assert_eq!(app.preferences().show_browser, !before_rz, "Right Zone button must toggle show_browser");
}

/// Build 3 findings 57/11 (T7) and 9 (T8), in the real window.
mod chrome_journey {
    use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
    use dawsu_application::WorkspacePreset;
    use dawsu_test_support::Scratch;
    use eframe::egui::{self, accesskit::Role};
    use egui_kittest::kittest::Queryable;

    #[test]
    fn space_plays_after_a_button_click_and_does_not_press_the_button_again() {
        let scratch = Scratch::new("kittest-space-after-click");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        harness.state_mut().app.set_simulated_playing_for_tests(Some(false));
        harness.get_by_label("Compact toolbar").click();
        harness.run_steps(2);
        // A real click on a button leaves it with the keyboard focus; the test pointer does not.
        harness.get_by_label("Compact toolbar").focus();
        harness.run_steps(2);
        let compact = harness.state().app.preferences().compact_toolbar;
        let button = harness.ctx.memory(|m| m.focused()).expect("the click leaves the button focused");
        // A held Space: one press, then key repeats while it stays down, then the release.
        let space =
            |pressed: bool, repeat: bool| egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed, repeat, modifiers: egui::Modifiers::NONE };
        harness.event(space(true, false));
        harness.run_steps(2);
        assert!(harness.state().app.is_playing(), "Space plays");
        assert_eq!(harness.state().app.preferences().compact_toolbar, compact, "Space does not press the focused button again");
        assert_eq!(harness.ctx.memory(|m| m.focused()), Some(button), "the same button keeps its focus, so the Tab order stays");
        // One repeat: if it toggled, play would stop.
        harness.event(space(true, true));
        harness.step();
        harness.event(space(false, false));
        harness.run_steps(2);
        assert!(harness.state().app.is_playing(), "a held Space toggles play once");
        assert_eq!(harness.state().app.preferences().compact_toolbar, compact, "the repeats do not press the button");
    }

    /// Keysounds mode: plain Space plays with a button focused and keeps the focus; Shift+Space does not play.
    #[test]
    fn space_plays_in_keysounds_with_a_button_focused() {
        let scratch = Scratch::new("kittest-space-keysounds");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        {
            let native = harness.state_mut();
            native.keys_mode = true;
            native.roll.refresh(&mut native.app);
            native.app.set_simulated_playing_for_tests(Some(false));
        }
        harness.run_steps(2);
        harness.get_by_label("Compact toolbar").focus();
        harness.run_steps(2);
        let compact = harness.state().app.preferences().compact_toolbar;
        let button = harness.ctx.memory(|m| m.focused()).expect("the button has the focus");
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Space);
        harness.run_steps(2);
        assert!(!harness.state().app.is_playing(), "Shift+Space does not play in Keysounds");
        harness.key_press(egui::Key::Space);
        harness.run_steps(2);
        assert!(harness.state().app.is_playing(), "Space plays in Keysounds");
        assert_eq!(harness.state().app.preferences().compact_toolbar, compact, "Space does not press the focused button");
        assert_eq!(harness.ctx.memory(|m| m.focused()), Some(button), "the same button keeps its focus");
    }

    /// Space in a text field types a space and does not play.
    #[test]
    fn space_in_a_text_field_types_and_does_not_play() {
        let scratch = Scratch::new("kittest-space-in-text");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        harness.state_mut().app.set_simulated_playing_for_tests(Some(false));
        harness.state_mut().app.update_preferences(|p| p.show_browser = true);
        harness.run_steps(2);
        // The Browser's search field: a text field in the editor with no dialog open.
        harness.query_all_by_role(Role::TextInput).next().expect("a text field in the editor").focus();
        harness.run_steps(2);
        assert!(harness.ctx.text_edit_focused(), "a text field has the keyboard");
        harness.key_press(egui::Key::Space);
        harness.event(egui::Event::Text(" ".into()));
        harness.run_steps(2);
        assert!(!harness.state().app.is_playing(), "Space in a text field does not play");
        let text = harness.query_all_by_role(Role::TextInput).next().and_then(|n| n.value()).unwrap_or_default();
        assert_eq!(text, " ", "the text field gets the space");
        assert!(harness.ctx.text_edit_focused(), "the text field keeps the keyboard");
    }

    /// Keysounds on Studio keeps toolbar buttons expanded (labeled, not collapsed to icons) at
    /// 1600 px and 1920 px, following the same logic as Hitsounds and Drums.
    #[test]
    fn keysounds_studio_keeps_toolbar_buttons_expanded_at_1600_and_1920() {
        for width in [1600.0, 1920.0] {
            let scratch = Scratch::new(&format!("kittest-keysounds-studio-expanded-{width}"));
            let (source, _) = copy_synthetic_multi_diff(&scratch);
            let mut harness = crate::smoke_tests::build_harness_with_size(&scratch, egui::vec2(width, 900.0));
            harness.state_mut().app.set_workspace_preset(WorkspacePreset::Studio);
            open_copied_map(&mut harness, source);
            harness.run_steps(8);

            let btn_width = |h: &egui_kittest::Harness<'_, crate::Native>, label: &str| h.get_by_role_and_label(Role::Button, label).rect().width();

            // Hitsounds on Studio: expanded labels.
            for label in ["Hitsounds", "Drums", "Keysounds", "Select", "Draw", "Erase", "Audition"] {
                let w = btn_width(&harness, label);
                assert!(w > 40.0, "{width} Studio Hitsounds: {label:?} should stay expanded, got width {w}");
            }
            assert!(harness.query_by_label(crate::ribbon::MORE_TOOLBAR).is_none(), "{width} Studio Hitsounds: no overflow menu");

            // Drums on Studio: expanded labels.
            harness.get_by_role_and_label(Role::Button, "Drums").click();
            harness.run_steps(8);
            for label in ["Hitsounds", "Drums", "Keysounds", "Select", "Draw", "Erase", "Audition"] {
                let w = btn_width(&harness, label);
                assert!(w > 40.0, "{width} Studio Drums: {label:?} should stay expanded, got width {w}");
            }
            assert!(harness.query_by_label(crate::ribbon::MORE_TOOLBAR).is_none(), "{width} Studio Drums: no overflow menu");

            // Keysounds on Studio: expanded labels just like Hitsounds and Drums.
            harness.get_by_role_and_label(Role::Button, "Keysounds").click();
            harness.run_steps(8);
            assert!(harness.state().keys_mode, "{width}: Keysounds tab active");
            for label in ["Hitsounds", "Drums", "Keysounds", "Track instrument", "Select", "Scissor", "Draw", "Erase", "Audition"] {
                let w = btn_width(&harness, label);
                assert!(w > 40.0, "{width} Studio Keysounds: {label:?} should stay expanded, got width {w}");
            }
            assert!(harness.query_by_label("Open plugin editor").is_some(), "{width} Studio Keysounds: Open plugin editor renders in expanded mode");
            assert!(harness.query_by_label(crate::ribbon::MORE_TOOLBAR).is_none(), "{width} Studio Keysounds: no overflow menu");
            if width >= 1920.0 {
                for label in ["Ghosts", "Typing", "Object lines"] {
                    let w = btn_width(&harness, label);
                    assert!(w > 40.0, "{width} Studio Keysounds: {label:?} should show full label, got width {w}");
                }
            }
        }
    }
}
