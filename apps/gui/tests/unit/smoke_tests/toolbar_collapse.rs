//! R-TOOLBAR-COLLAPSE: as the window narrows, the top bar and the ribbon collapse step by step
//! (labels to icons, a shorter snap slider, then the `…` menus). On the Hitsounds, Drums (with an
//! instrument loaded) and Keysounds tabs, at 1745, 1600, 1280, 1024 and 800 points wide, every
//! control is fully inside the window, no control lies under another one, and the layout stays the
//! same from frame to frame and after a resize.

use super::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
use dawsu_application::WorkspacePreset;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable, by};

/// The top bar's height; the ribbon follows it.
const HEADER_H: f32 = 52.0;

/// Every button, slider, number field and text label in the top bar and the ribbon, with its label
/// and rect, and the whole transport (its BPM, TIME and SELECTION readouts lie inside it).
fn toolbar_controls(harness: &egui_kittest::Harness<'_, crate::Native>) -> Vec<(String, egui::Rect)> {
    use egui::accesskit::Role;
    let mut controls: Vec<(String, egui::Rect)> = [Role::Button, Role::Slider, Role::SpinButton, Role::Label]
        .into_iter()
        .flat_map(|role| harness.query_all(by().role(role)).collect::<Vec<_>>())
        .filter(|n| n.rect().center().y < HEADER_H + crate::ribbon::ribbon_height(harness.state().view.sizes.client_width(&harness.ctx)))
        .map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect()))
        .collect();
    let transport = crate::top_bar::last_transport_rect(&harness.ctx).expect("transport drawn");
    // The transport's own buttons lie inside it; compare the whole transport with the others.
    controls.retain(|(_, r)| !transport.contains_rect(*r));
    controls.push(("transport".into(), transport));
    controls
}

fn assert_fits(width: f32, what: &str, controls: &[(String, egui::Rect)]) {
    assert!(controls.iter().any(|(l, _)| l == "Snap divisor"), "{what} {width}: the snap slider stays in the toolbar");
    for (label, rect) in controls {
        assert!(rect.left() >= 0.0 && rect.right() <= width, "{what} {width}: {label:?} {rect:?} is not fully inside the window");
    }
    for (i, (a, ra)) in controls.iter().enumerate() {
        for (b, rb) in &controls[i + 1..] {
            let same_row = ra.top() + 0.5 < rb.bottom() && rb.top() + 0.5 < ra.bottom();
            let overlap = ra.left() + 0.5 < rb.right() && rb.left() + 0.5 < ra.right();
            assert!(!(same_row && overlap), "{what} {width}: {a:?} {ra:?} lies under {b:?} {rb:?}");
        }
    }
}

/// The editor tab a sweep runs on. `Drums` loads a drum instrument first, so the `Kit ▾` slot shows.
#[derive(Clone, Copy, Debug)]
enum Tab {
    Hitsounds,
    Drums,
    Keysounds,
}

/// The editor at `size`, on `tab` with `preset`, a few frames after it opened.
fn open_at(scratch: &Scratch, size: egui::Vec2, preset: WorkspacePreset, tab: Tab) -> egui_kittest::Harness<'static, crate::Native> {
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let mut harness = build_harness_with_size(scratch, size);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.set_workspace_preset(preset);
    if matches!(tab, Tab::Drums) {
        super::ux_wave3::install_silent_drum_vst(&mut harness.state_mut().app, true);
    }
    harness.run_steps(3);
    match tab {
        Tab::Hitsounds => {}
        Tab::Drums => harness.get_by_role_and_label(egui::accesskit::Role::Button, "Drums").click(),
        Tab::Keysounds => harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click(),
    }
    harness.run_steps(10);
    harness
}

fn check(preset: WorkspacePreset, tab: Tab) {
    let what = format!("{preset:?} {tab:?}");
    for width in [1745.0, 1600.0, 1280.0, 1024.0, 960.0, 800.0, 601.0] {
        let scratch = Scratch::new(&format!("kittest-toolbar-collapse-{preset:?}-{tab:?}-{width}"));
        let mut harness = open_at(&scratch, egui::vec2(width, 900.0), preset, tab);
        match tab {
            Tab::Drums => assert!(harness.query_by_label("Kit ▾").is_some(), "{what} {width}: the drum kit slot shows"),
            Tab::Keysounds => assert!(harness.state().keys_mode, "{what} {width}: the Keysounds tab is open"),
            Tab::Hitsounds => {}
        }
        let settled = toolbar_controls(&harness);
        assert_fits(width, &what, &settled);
        assert_menu_comes_last(width, &what, &settled);
        // No control jumps at one width: more frames give the same layout.
        harness.run_steps(6);
        assert_eq!(toolbar_controls(&harness), settled, "{what} {width}: the toolbar moved between frames");
        // With every note selected, the SELECTION readout grows; the toolbar still fits.
        harness.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::A);
        harness.run_steps(10);
        // The Keysounds tab keeps its own selection; the stamp is the Hitsounds/Drums one.
        if !matches!(tab, Tab::Keysounds) {
            assert!(harness.state().selection_stamp.is_some(), "{what} {width}: Ctrl+A selected the notes");
        }
        assert_fits(width, &format!("{what} (all selected)"), &toolbar_controls(&harness));
    }
}

/// The narrow single row keeps Select as a short label. Other overflow layouts use icons.
fn assert_menu_comes_last(width: f32, what: &str, controls: &[(String, egui::Rect)]) {
    let in_ribbon = |label: &str| controls.iter().find(|(l, r)| l == label && r.center().y > HEADER_H).map(|(_, r)| *r);
    if in_ribbon(crate::ribbon::MORE_TOOLBAR).is_none() {
        return;
    }
    let select = in_ribbon("Select").expect("Select stays in the toolbar");
    if (600.0..crate::ribbon::STACK_WIDTH).contains(&width) {
        assert_eq!(select.width(), 66., "{what} {width}: Select icon and label");
    } else if (935.0..1000.).contains(&width) && what.ends_with("Hitsounds") {
        assert!(select.width() >= 62., "{what} {width}: labelled Select {select:?}");
    } else {
        assert!(select.width() <= 30.0, "{what} {width}: Select is an icon before the menu shows ({select:?})");
    }
    let snap = in_ribbon("Snap divisor").expect("the snap slider stays in the toolbar");
    let target = if (600.0..crate::ribbon::STACK_WIDTH).contains(&width) { crate::snap::COMPACT_SLIDER_WIDTH } else { crate::snap::NARROW_SLIDER_WIDTH };
    assert!((snap.width() - target).abs() < 0.5, "{what} {width}: the snap slider is short before the menu shows ({snap:?})");
}

#[test]
fn studio_toolbar_fits_every_width() {
    for tab in [Tab::Hitsounds, Tab::Drums, Tab::Keysounds] {
        check(WorkspacePreset::Studio, tab);
    }
}

#[test]
fn focus_toolbar_fits_every_width() {
    for tab in [Tab::Hitsounds, Tab::Drums, Tab::Keysounds] {
        check(WorkspacePreset::Focus, tab);
    }
}

#[test]
fn design_c_panels_overlay_switch_and_restore() {
    use egui::accesskit::Role::Button;
    let scratch = Scratch::new("design-c-overlays");
    let mut h = open_at(&scratch, egui::vec2(1936., 1048.), WorkspacePreset::Studio, Tab::Hitsounds);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.show_inspector = true;
    });
    h.state_mut().mixer.open();
    h.state_mut().app.update_preferences(|p| p.show_controller = true);
    h.run_steps(12);
    let grid = |n: &crate::Native| n.view.drop_geom.timeline.right() - n.view.drop_geom.time_left;
    let hits = super::total_hits(h.state());
    // The test harness adds an eight-point margin around the client.
    h.set_size(egui::vec2(617., 948.));
    h.run_steps(10);
    assert!(h.state().zones.left_inspector.is_none() && h.state().zones.right_zone.is_none());
    for (open, left) in [("Left Inspector", true), ("Side Panel", false)] {
        h.get_by_role_and_label(Button, open).click();
        h.run_steps(6);
        let z = h.state().zones;
        assert_eq!((z.left_inspector.is_some(), z.right_zone.is_some()), (left, !left), "{open}");
        let r = z.left_inspector.or(z.right_zone).unwrap();
        assert!(h.ctx.content_rect().contains_rect(r));
        let mixer = h.state().view.mixer_rect.unwrap();
        assert!((r.bottom() - mixer.top()).abs() <= 1., "{open} {r:?} overlaps {mixer:?}");
        h.state_mut().mixer.compact_expanded = true;
        h.run_steps(4);
        let n = h.state();
        let overlay = n.zones.left_inspector.or(n.zones.right_zone).unwrap();
        assert!((overlay.bottom() - n.view.mixer_rect.unwrap().top()).abs() <= 1.);
        h.state_mut().mixer.compact_expanded = false;
        h.run_steps(4);
        assert!((grid(h.state()) - 461.).abs() <= 1.);
    }
    for label in ["History", "Bookmarks", "Difficulty", "Media"] {
        h.get_by_role_and_label(egui::accesskit::Role::Tab, label).click();
        h.run_steps(3);
        assert_eq!(h.state().app.preferences().right_zone_tab, label.to_lowercase());
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().zones.right_zone.is_none());
    assert!(h.get_by_role_and_label(Button, "Side Panel").is_focused());
    assert_eq!(super::total_hits(h.state()), hits);
    h.set_size(egui::vec2(976., 948.));
    h.run_steps(10);
    for (open, left, right) in [("Left Inspector", true, false), ("Side Panel", false, true), ("Side Panel", false, false)] {
        h.get_by_role_and_label(Button, open).click();
        h.run_steps(6);
        let z = h.state().zones;
        assert_eq!((z.left_inspector.is_some(), z.right_zone.is_some()), (left, right));
        assert!((grid(h.state()) - if left || right { 625. } else { 820. }).abs() <= 1.);
    }
    h.set_size(egui::vec2(1936., 1048.));
    h.run_steps(12);
    assert!(h.state().app.preferences().show_inspector && h.state().app.preferences().show_browser);
    assert!((grid(h.state()) - 1138.).abs() <= 1.);
}

#[test]
fn design_c_four_layouts_keep_grid_and_controls_stable() {
    let scratch = Scratch::new("design-c-four-layouts");
    let mut h = open_at(&scratch, egui::vec2(1936., 1048.), WorkspacePreset::Studio, Tab::Hitsounds);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().app.update_preferences(|p| {
        p.show_inspector = true;
        p.show_browser = true;
        p.show_controller = true;
    });
    h.state_mut().mixer.open();
    for scale in [1.0, 1.25, 1.5] {
        h.set_pixels_per_point(scale);
        // egui rescales the previous frame's rectangle on a zoom change, overriding
        // any simultaneous resize. Apply the logical client dimensions afterwards.
        h.step();
        for (width, height, mixer, grid, mixer_height) in
            [(1920., 1032., 300., 1138., 300.), (1920., 1032., 420., 1138., 420.), (960., 932., 220., 625., 208.), (601., 932., 160., 461., 58.)]
        {
            h.state_mut().view.sizes.mixer = Some(mixer);
            h.set_size(egui::vec2(width + 16., height + 16.));
            h.run_steps(12);
            assert!((h.state().view.sizes.client_width(&h.ctx) - width).abs() <= 0.5, "client width {width} at {scale}x");
            let controls = toolbar_controls(&h);
            assert_fits(width + 16., "Design C", &controls);
            for _ in 0..6 {
                h.step();
                let n = h.state();
                let geom = n.view.drop_geom;
                assert_eq!(h.ctx.pixels_per_point(), scale);
                assert!((n.view.sizes.client_width(&h.ctx) - width).abs() <= 0.5);
                assert!((geom.timeline.right() - geom.time_left - grid).abs() <= 1.);
                assert!((n.mixer_rect.unwrap().height() - mixer_height).abs() <= 1.);
                assert_eq!(controls, toolbar_controls(&h));
            }
        }
    }
}

/// Narrowing and widening one window gives the same toolbar at each width both ways.
#[test]
fn resizing_gives_the_same_toolbar_at_each_width_both_ways() {
    let scratch = Scratch::new("kittest-toolbar-collapse-resize");
    let mut harness = open_at(&scratch, egui::vec2(1745.0, 900.0), WorkspacePreset::Studio, Tab::Drums);
    let widths = [1745.0, 1280.0, 1024.0, 976.0, 800.0, 617.0];
    let mut down = Vec::new();
    for width in widths {
        harness.set_size(egui::vec2(width, 900.0));
        harness.run_steps(10);
        let controls = toolbar_controls(&harness);
        assert_fits(width, "resize down", &controls);
        down.push(controls);
    }
    for (width, before) in widths.into_iter().zip(down).rev() {
        harness.set_size(egui::vec2(width, 900.0));
        harness.run_steps(10);
        assert_eq!(toolbar_controls(&harness), before, "{width}: the toolbar differs after widening the window again");
    }
}

/// What the narrow window moves out stays one click away: the drum instrument in the toolbar's
/// `…` menu, and Overview, the selection and Go to start / Go to end in the top bar's `…` menu.
#[test]
fn moved_controls_work_from_the_menus() {
    let scratch = Scratch::new("kittest-toolbar-collapse-menus");
    let mut harness = open_at(&scratch, egui::vec2(800.0, 900.0), WorkspacePreset::Studio, Tab::Drums);
    assert!(harness.query_by_label("GGD P5 ▾").is_none(), "the drum instrument moved to the menu at 800");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, crate::ribbon::MORE_TOOLBAR).click();
    harness.run_steps(3);
    harness.get_by_label("GGD P5 ▾").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("VST3 instruments").is_some(), "the drum instrument's list opens from the menu");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);

    harness.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::A);
    harness.set_size(egui::vec2(640.0, 900.0));
    harness.run_steps(10);
    assert!(harness.query_by_label("Go to start (Z; twice: the song's start)").is_none(), "the transport left out Go to start at 640");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, crate::header::MORE_TOP_BAR).click();
    harness.run_steps(3);
    let stamp = harness.state().selection_stamp.clone().expect("every note is selected");
    let copy = format!("Copy {stamp}");
    for item in ["Overview", "Go to start", "Go to end", copy.as_str()] {
        assert!(harness.query_by_label(item).is_some(), "the top bar's … menu holds {item:?}");
    }
    harness.get_by_label("Overview").click();
    harness.run_steps(3);
    assert!(matches!(harness.state().overview.screen, crate::overview_screen::Screen::Overview), "Overview opens from the menu");
}

/// The drum instrument list inside the toolbar's `…` menu works: "Lane samples" switches the
/// loaded VST3 off.
#[test]
fn drum_instrument_list_in_the_menu_picks() {
    let scratch = Scratch::new("kittest-toolbar-collapse-submenu");
    let mut harness = open_at(&scratch, egui::vec2(800.0, 900.0), WorkspacePreset::Studio, Tab::Drums);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, crate::ribbon::MORE_TOOLBAR).click();
    harness.run_steps(3);
    harness.get_by_label("GGD P5 ▾").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("VST3 instruments").is_some(), "the drum instrument's list opens from the menu");
    harness.get_by_label("Lane samples").click();
    harness.run_steps(3);
    assert!(harness.state().app.drum_vst().is_some_and(|v| !v.is_enabled()), "Lane samples switches the loaded VST3 off");
}

/// Typing in the drum instrument filter inside the toolbar's `…` menu keeps the list open and
/// filters it. The plug-ins come from a scan cache in the app's data folder (no plug-in loads).
#[test]
fn drum_instrument_filter_in_the_menu_types() {
    let scratch = Scratch::new("kittest-toolbar-collapse-filter");
    let data = scratch.path("data");
    std::fs::create_dir_all(&data).expect("create the data folder");
    let plugin = |name: &str| {
        format!(
            r#"{{"pluginPath":"C:/fake-vst3/{name}.vst3","binaryPath":"C:/fake-vst3/{name}.vst3","binarySize":1,"modifiedNanos":1,"plugins":[{{"path":"C:/fake-vst3/{name}.vst3","uid":"fake-{name}","name":"{name}","vendor":"","is_instrument":true,"is_effect":false}}]}}"#
        )
    };
    let cache = format!(r#"{{"version":1,"entries":[{},{}]}}"#, plugin("Fake Kit Alpha"), plugin("Fake Kit Beta"));
    std::fs::write(data.join("vst3-scan-cache.json"), cache).expect("write the scan cache");
    let mut harness = open_at(&scratch, egui::vec2(800.0, 900.0), WorkspacePreset::Studio, Tab::Drums);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, crate::ribbon::MORE_TOOLBAR).click();
    harness.run_steps(3);
    harness.get_by_label("GGD P5 ▾").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Fake Kit Alpha").is_some(), "the scanned instruments show in the list");
    let heading = harness.get_by_label("VST3 instruments").rect();
    let filter = harness
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .find(|node| node.rect().top() >= heading.bottom())
        .expect("the instrument filter shows below the VST3 instruments heading");
    filter.click();
    harness.run_steps(2);
    harness.get_all_by_role(egui::accesskit::Role::TextInput).find(|node| node.rect().top() >= heading.bottom()).expect("filter").type_text("Beta");
    harness.run_steps(4);
    assert!(harness.query_by_label("VST3 instruments").is_some(), "typing in the filter keeps the list open");
    assert!(harness.query_by_label("Fake Kit Beta").is_some(), "the filter keeps the match");
    assert!(harness.query_by_label("Fake Kit Alpha").is_none(), "the filter hides the other instrument");
}

/// A new "VST3 drum kit" Hitsound diff opens the drum instrument list by itself (PR #174), also
/// when the narrow window keeps the drum slot in the toolbar's `…` menu.
#[test]
fn new_vst3_kit_diff_opens_the_instrument_list_in_a_narrow_window() {
    for width in [1745.0, 800.0] {
        let scratch = Scratch::new(&format!("kittest-toolbar-collapse-starter-{width}"));
        let (_, reference) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness_with_size(&scratch, egui::vec2(width, 900.0));
        let created = harness.state().app.create_hitsound_diff(&reference, Some(dawsu_application::HsStarterMode::Vst3Kit)).expect("create the Hitsound diff");
        harness.state_mut().app.set_workspace_preset(WorkspacePreset::Studio);
        open_copied_map(&mut harness, created);
        harness.run_steps(10);
        assert!(!harness.state().drum_ui.force_open_picker, "{width}: the open request was used");
        assert!(harness.query_by_label("VST3 instruments").is_some(), "{width}: the drum instrument list opened by itself");
        let slot = harness.get_by_label("Lane samples ▾").rect();
        let in_menu = slot.top() > HEADER_H + crate::ribbon::RIBBON_HEIGHT;
        assert_eq!(in_menu, width < 1000.0, "{width}: the slot {slot:?} is in the toolbar's … menu only in the narrow window");
        harness.run_steps(6);
        assert!(harness.query_by_label("VST3 instruments").is_some(), "{width}: the drum instrument list stays open");
        harness.key_press(egui::Key::Escape);
        harness.run_steps(6);
        assert!(harness.query_by_label("VST3 instruments").is_none(), "{width}: Esc closes the drum instrument list");
        assert!(!harness.state().drum_ui.picker_wanted(), "{width}: the closed list no longer holds the slot");
        assert!(harness.query_by_label("Lane samples ▾").is_none(), "{width}: the slot goes away again (no drum map, no VST3)");
    }
}

/// The owner's rule: `Vol` (Insert volume with its presets) stays in the toolbar row at every
/// width, also at 1024 and 800.
#[test]
fn vol_stays_in_the_row_in_a_narrow_window() {
    for width in [1024.0, 800.0, 601.0] {
        for tab in [Tab::Hitsounds, Tab::Drums] {
            let scratch = Scratch::new(&format!("kittest-toolbar-collapse-vol-{tab:?}-{width}"));
            let harness = open_at(&scratch, egui::vec2(width, 900.0), WorkspacePreset::Studio, tab);
            let presets = harness.get_by_label("Insert volume presets").rect();
            assert!(
                presets.left() >= 0.0
                    && presets.right() <= width
                    && presets.center().y > HEADER_H
                    && presets.center().y < HEADER_H + crate::ribbon::ribbon_height(width),
                "{tab:?} {width}: Vol presets full & visible in the toolbar row ({presets:?})"
            );
        }
    }
}

/// Every group a narrow-window step takes out of the row is in the `…` menu, at every step, in
/// Studio and Focus, on the Hitsounds, Drums and Keysounds tabs.
#[test]
fn every_hidden_group_is_in_the_menu() {
    use crate::workspace_preset::ribbon_visibility;
    for level in 0..crate::ribbon::FIT_LEVELS {
        let fit = crate::ribbon::RibbonFit::at(level);
        for preset in [WorkspacePreset::Studio, WorkspacePreset::Focus] {
            for (drums_view, keys_mode, has_vst) in [(false, false, false), (true, false, true), (false, true, false), (true, false, false)] {
                let vis = ribbon_visibility(preset, drums_view, keys_mode, has_vst, false);
                let (shown, more) = fit.apply(vis);
                let at = format!("level {level} {preset:?} drums {drums_view} keys {keys_mode}");
                for (group, had, kept, moved) in [
                    ("drum instrument", vis.drum_instrument, shown.drum_instrument, more.drum_instrument),
                    ("Event Color", vis.event_color, shown.event_color, more.event_color),
                    ("Object lines", vis.object_lines, shown.object_lines, more.object_lines),
                    ("Playhead", vis.playhead, shown.playhead, more.playhead),
                    ("Audition", vis.audition, shown.audition, more.audition),
                ] {
                    assert!(!had || kept || moved, "{at}: {group} left the row but is not in the … menu");
                    assert!(!(kept && moved), "{at}: {group} is in the row and in the … menu");
                }
                assert_eq!(more.compact_toggle, fit.overflow >= 5, "{at}: the Compact toolbar button moves to the … menu at overflow step 5");
                assert_eq!(shown.keysound_instrument, vis.keysound_instrument, "{at}: the Keysounds instrument stays in the row");
                // Default hitsounding (Hitsounds/Drums) and Ghosts / Typing (Keysounds) leave the row only through the menu.
                assert!(!more.default_mode || !vis.keysound_instrument, "{at}: Default hitsounding is not a Keysounds group");
                assert!(!more.keysound_toggles || vis.keysound_instrument, "{at}: Ghosts / Typing are Keysounds groups");
            }
        }
    }
}

/// At 800 px on the Keysounds tab, Ghosts and Studio's extras are in the row or in the `…` menu.
#[test]
fn keysounds_groups_are_reachable_at_800() {
    let scratch = Scratch::new("kittest-toolbar-collapse-keys-800");
    let mut harness = open_at(&scratch, egui::vec2(800.0, 900.0), WorkspacePreset::Studio, Tab::Keysounds);
    let labels = ["Ghosts", "Event Color", "Object lines", "Audition", "Follow"];
    let in_row: Vec<bool> = labels.iter().map(|l| harness.query_by_label(l).is_some()).collect();
    if let Some(button) = harness.query_by_role_and_label(egui::accesskit::Role::Button, crate::ribbon::MORE_TOOLBAR) {
        button.click();
        harness.run_steps(3);
    }
    for (label, was_in_row) in labels.iter().zip(in_row) {
        assert!(was_in_row || harness.query_by_label(label).is_some(), "800 Keysounds: {label:?} is in the row or the … menu");
    }
    assert!(harness.state().keys_mode, "the Keysounds tab is open");
    assert!(harness.query_by_label("Focus").is_none());
}

/// The Compact toolbar button flips the preference also at 1024 px, where the narrow window already
/// shows icons on its own.
#[test]
fn compact_toolbar_button_flips_the_preference_at_1024() {
    let scratch = Scratch::new("kittest-toolbar-collapse-compact-1024");
    let mut harness = open_at(&scratch, egui::vec2(1024.0, 900.0), WorkspacePreset::Studio, Tab::Hitsounds);
    let before = harness.state().app.preferences().compact_toolbar;
    for want in [!before, before] {
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "Compact toolbar").click();
        harness.run_steps(6);
        assert_eq!(harness.state().app.preferences().compact_toolbar, want, "1024: Compact toolbar flips the preference");
        assert_fits(1024.0, "compact toggled", &toolbar_controls(&harness));
        super::assert_label_in_viewport(&harness, "Insert volume presets", "1024 Compact toolbar toggled: Vol presets full & visible");
    }
}

/// A window opened at a width and a window resized to it show the same toolbar, also across the
/// 1680 and 1200 px label switches (Insert Vol / Vol, Event Color swatch, Default hitsounding), the
/// top bar's menu fold (1500) and down to 800, on the Hitsounds and Drums tabs.
#[test]
fn fresh_open_and_resize_give_the_same_toolbar() {
    for tab in [Tab::Hitsounds, Tab::Drums] {
        for width in [1650.0, 1600.0, 1500.0, 1400.0, 1280.0, 1264.0, 1190.0, 1150.0, 1024.0, 900.0, 800.0] {
            let fresh_scratch = Scratch::new(&format!("kittest-toolbar-collapse-fresh-{tab:?}-{width}"));
            let fresh = open_at(&fresh_scratch, egui::vec2(width, 900.0), WorkspacePreset::Studio, tab);
            let resized_scratch = Scratch::new(&format!("kittest-toolbar-collapse-resized-{tab:?}-{width}"));
            let mut resized = open_at(&resized_scratch, egui::vec2(2400.0, 900.0), WorkspacePreset::Studio, tab);
            resized.set_size(egui::vec2(width, 900.0));
            resized.run_steps(10);
            assert_eq!(toolbar_controls(&resized), toolbar_controls(&fresh), "{tab:?} {width}: the resized window's toolbar differs from a fresh one");
        }
    }
}

/// At 800 px on the Drums tab the Compact toolbar button either stays in the row or moves into
/// the `…` menu; either way clicking it flips the preference, the toolbar fits, and a second click
/// flips it back.
#[test]
fn compact_toolbar_in_the_menu_flips_the_preference_at_800() {
    compact_toolbar_toggle_case(800.0, false);
}

/// Below the 800 px minimum the Compact toolbar button moves into the `…` menu (toolbar row only).
#[test]
fn compact_toolbar_in_the_menu_flips_the_preference_at_760() {
    compact_toolbar_toggle_case(760.0, true);
}

fn compact_toolbar_toggle_case(width: f32, require_in_menu: bool) {
    let scratch = Scratch::new(&format!("kittest-toolbar-collapse-compact-{width}"));
    let mut harness = open_at(&scratch, egui::vec2(width, 900.0), WorkspacePreset::Studio, Tab::Drums);
    let in_row = harness.query_by_role_and_label(egui::accesskit::Role::Button, "Compact toolbar").is_some();
    if require_in_menu {
        assert!(!in_row, "{width} Drums: Compact toolbar left the row");
    }
    let before = harness.state().app.preferences().compact_toolbar;
    for want in [!before, before] {
        if let Some(btn) = harness.query_by_role_and_label(egui::accesskit::Role::Button, "Compact toolbar") {
            btn.click();
            harness.run_steps(10);
        } else {
            harness.get_by_role_and_label(egui::accesskit::Role::Button, crate::ribbon::MORE_TOOLBAR).click();
            harness.run_steps(3);
            harness.get_by_label("Compact toolbar").click();
            harness.run_steps(10);
            harness.key_press(egui::Key::Escape);
            harness.run_steps(6);
        }
        assert_eq!(harness.state().app.preferences().compact_toolbar, want, "{width} Drums: Compact toolbar flips the preference");
        let controls = toolbar_controls(&harness);
        let checked: Vec<_> = if width < 800.0 { controls.into_iter().filter(|(_, r)| r.center().y > HEADER_H).collect() } else { controls };
        assert_fits(width, &format!("{width} Drums compact toggled"), &checked);
    }
}

/// Labels become icons before the snap slider shortens, and both happen before any group moves
/// to the `…` menu.
#[test]
fn labels_collapse_before_anything_moves_to_the_menu() {
    let mut last = crate::ribbon::RibbonFit::at(0);
    assert!(!last.icons && !last.narrow_snap && last.overflow == 0, "level 0 is the full toolbar");
    for level in 1..crate::ribbon::FIT_LEVELS {
        let fit = crate::ribbon::RibbonFit::at(level);
        assert!(fit.icons, "level {level}: labels are icons");
        if fit.overflow > 0 {
            assert!(fit.icons && fit.narrow_snap, "level {level}: the menu comes only after icons and the short snap slider");
        }
        assert!(fit.overflow >= last.overflow && (fit.narrow_snap || !last.narrow_snap), "level {level}: each step only collapses more");
        last = fit;
    }
    assert_eq!(last.overflow, 5, "the last level moves the most groups");
}

#[test]
fn studio_only_transport_meter_opens_time_signatures() {
    use egui::accesskit::Role::Button;
    for width in [1920., 960., 601.] {
        let scratch = Scratch::new(&format!("studio-only-{width}"));
        let mut h = open_at(&scratch, egui::vec2(width + 16., 948.), WorkspacePreset::Focus, Tab::Hitsounds);
        for name in ["Focus", "Studio"] {
            assert!(h.query_by_role_and_label(Button, name).is_none(), "{name} still on the bar at {width}");
        }
        h.get_by_role_and_label(Button, "Time signatures").click();
        h.run_steps(5);
        assert!(h.query_by_label_contains("Enter one change per line").is_some(), "meter must open its editor at {width}");
    }
}
#[test]
fn design_c_named_actions_and_modes_fit() {
    use egui::accesskit::Role::Button;
    let scratch = Scratch::new("design-c-toolbar-labels");
    let mut h = open_at(&scratch, egui::vec2(1936., 1048.), WorkspacePreset::Studio, Tab::Hitsounds);
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::A);
    h.run_steps(6);
    let stamp = h.state().selection_stamp.clone().expect("selected fixture hits");
    for width in [1920., 960., 601.] {
        h.set_size(egui::vec2(width + 16., 948.));
        h.run_steps(12);
        let button = |label: &str| h.get_by_role_and_label(Button, label).rect();
        assert!(button("Save").width() >= 48., "{width}: Save must have a text label");
        for name in ["Hitsounds", "Drums", "Keysounds"] {
            let rect = button(name);
            assert!(rect.width() >= if width < 720. { 22. } else { 55. } && rect.height() >= 28., "{width}: {name} {rect:?}");
        }
        if width == 1920. {
            assert!(button("Live Sync").width() > 50.);
            assert!(button("Select").height() >= 28.);
        }
        if width == 960. {
            let copy = button(&format!("Copy selection {stamp}"));
            assert!(copy.right() <= button("Left Inspector").left());
            assert_eq!(copy.center().y, button("Side Panel").center().y);
        }
        if width == 601. {
            assert_eq!(crate::ribbon::ribbon_height(width), 44.);
            assert!(button("Hitsounds").width() >= 80. && button("Select").width() >= 55.);
            assert!((button("Hitsounds").center().y - button("Insert volume presets").center().y).abs() <= 1.);
            let copy = button(&format!("Copy selection {stamp}"));
            assert!(copy.right() <= button("Save").left());
            h.get_by_role_and_label(Button, &format!("Copy selection {stamp}")).click();
            h.step();
            assert!(h.output().platform_output.commands.iter().any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t == &stamp)));
        }
        assert_fits(width + 16., "Design C names", &toolbar_controls(&h));
    }
}

#[test]
fn kittest_whole_bar_fits_the_snap_toolbar() {
    for tab in [Tab::Hitsounds, Tab::Drums, Tab::Keysounds] {
        let scratch = Scratch::new(&format!("kittest-whole-bar-{tab:?}"));
        let mut h = open_at(&scratch, egui::vec2(1936., 932.), WorkspacePreset::Studio, tab);
        h.state_mut().app.set_snap_options(true, 4, 1, dawsu_editor::tempo::SnapMode::Grid);
        h.hover_at(egui::pos2(5., 5.));
        for width in [1936., 1600., 1280., 1024., 960., 951., 800., 736., 617., 601.] {
            h.set_size(egui::vec2(width, 932.));
            h.run_steps(8);
            super::project_file::shoot(&mut h, &format!("whole-bar-{tab:?}-{width}"));
            assert_fits(width, &format!("{tab:?} Whole Bar"), &toolbar_controls(&h));
            assert!(h.query_by_label("Snap Whole Bar").is_some(), "{tab:?} {width}");
            if let Some(more) = h.query_by_label(crate::ribbon::MORE_TOOLBAR) {
                let center = crate::tour_targets::get(&h.ctx, crate::tour_targets::TourTarget::RibbonCenter).unwrap();
                assert!(center.contains_rect(more.rect()), "{tab:?} {width}: {:?} clipped by {center:?}", more.rect());
            }
        }
    }
}

#[test]
fn narrow_toolbar_keeps_object_snap_and_panel_switches_separate() {
    use egui::accesskit::Role::Button;
    for tab in [Tab::Hitsounds, Tab::Drums, Tab::Keysounds] {
        let scratch = Scratch::new(&format!("design-c-toolbar-objects-{tab:?}"));
        let mut h = open_at(&scratch, egui::vec2(601., 932.), WorkspacePreset::Studio, tab);
        h.state_mut().app.set_snap_options(true, 1, 16, dawsu_editor::tempo::SnapMode::Objects);
        h.run_steps(8);
        let menu = h.get_by_role_and_label(Button, crate::ribbon::MORE_TOOLBAR).rect();
        let inspector = h.get_by_role_and_label(Button, "Left Inspector").rect();
        assert!(menu.bottom() <= inspector.top() || menu.right() <= inspector.left(), "{tab:?}: {menu:?} overlaps {inspector:?}");
        assert_fits(601., "Objects", &toolbar_controls(&h));
        h.get_by_role_and_label(Button, "Objects").click();
        h.run_steps(3);
        assert!(h.query_by_role_and_label(Button, "Grid").is_some());
    }
}

#[test]
fn design_c_panel_shortcuts_share_the_difficulty_row() {
    use egui::accesskit::Role::Button;
    let scratch = Scratch::new("design-c-panel-strip");
    let mut h = open_at(&scratch, egui::vec2(976., 948.), WorkspacePreset::Studio, Tab::Hitsounds);
    for width in [960., 601.] {
        h.set_size(egui::vec2(width + 16., 948.));
        h.run_steps(8);
        let difficulty = h.get_by_role_and_label(Button, "Switch difficulty").rect();
        let mut edge = difficulty.right();
        for name in ["Left Inspector", "Side Panel", "Difficulty panel", "Volume and Mixer"] {
            let r = h.get_by_role_and_label(Button, name).rect();
            assert!(
                difficulty.y_range().contains(r.top()) && difficulty.y_range().contains(r.bottom()) && r.left() >= edge && r.width() >= 66.,
                "{name} {r:?} difficulty {difficulty:?}"
            );
            edge = r.right();
        }
        h.get_by_role_and_label(Button, "Difficulty panel").click();
        h.run_steps(6);
        assert!(h.state().zones.right_zone.is_some());
        assert_eq!(h.state().app.preferences().right_zone_tab, "difficulty");
        h.get_by_role_and_label(Button, "Side Panel").click();
        h.run_steps(6);
        assert!(h.state().zones.right_zone.is_some());
        assert_eq!(h.state().app.preferences().right_zone_tab, "media");
    }
}

#[test]
fn design_c_compact_toolbar_spacing() {
    use egui::accesskit::Role::Button;
    let scratch = Scratch::new("compact-visual-targets");
    let mut h = open_at(&scratch, egui::vec2(976., 948.), WorkspacePreset::Studio, Tab::Hitsounds);
    h.state_mut().app.set_snap_options(true, 1, 16, dawsu_editor::tempo::SnapMode::Grid);
    for width in [960., 601.] {
        h.set_size(egui::vec2(width + 16., 948.));
        h.run_steps(9);
        let button = |label: &str| h.get_by_role_and_label(Button, label).rect();
        let select = button("Select");
        let target = if width == 960. { 329. } else { 153. };
        assert!((select.left() - 8. - target).abs() <= 16., "{width} Select {select:?}");
        assert!(select.width() >= 65.);
        assert!(button("Hitsounds").width() >= 90.);
        let clip = crate::tour_targets::get(&h.ctx, crate::tour_targets::TourTarget::RibbonCenter).unwrap();
        let more = button(crate::ribbon::MORE_TOOLBAR);
        assert!(more.right() <= clip.right() - 1., "{width}: {more:?} clipped by {clip:?}");
        assert_fits(width + 16., "Studio Hitsounds", &toolbar_controls(&h));
    }
}

#[test]
fn design_c_close_toolbar_popup_without_deselecting_hits() {
    use egui::accesskit::Role::Button;
    let scratch = Scratch::new("compact-escape");
    let mut h = open_at(&scratch, egui::vec2(976., 948.), WorkspacePreset::Studio, Tab::Hitsounds);
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::A);
    h.run_steps(5);
    let count = super::selection_count(h.state());
    assert!(count > 1);
    for width in [960., 601.] {
        h.set_size(egui::vec2(width + 16., 948.));
        h.run_steps(9);
        h.get_by_role_and_label(Button, crate::ribbon::MORE_TOOLBAR).click();
        h.run_steps(4);
        assert!(egui::Popup::is_any_open(&h.ctx));
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        assert!(!egui::Popup::is_any_open(&h.ctx));
        assert_eq!(super::selection_count(h.state()), count);
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(super::selection_count(h.state()), 0);
}
