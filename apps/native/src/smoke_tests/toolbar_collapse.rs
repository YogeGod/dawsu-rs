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
        .filter(|n| n.rect().center().y < HEADER_H + crate::ribbon::RIBBON_HEIGHT)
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
            let same_row = (ra.center().y < HEADER_H) == (rb.center().y < HEADER_H);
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
    for width in [1745.0, 1600.0, 1280.0, 1024.0, 800.0] {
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

/// When the toolbar's `…` menu shows, the labels are already icons and the snap slider is short.
fn assert_menu_comes_last(width: f32, what: &str, controls: &[(String, egui::Rect)]) {
    let in_ribbon = |label: &str| controls.iter().find(|(l, r)| l == label && r.center().y > HEADER_H).map(|(_, r)| *r);
    if in_ribbon(crate::ribbon::MORE_TOOLBAR).is_none() {
        return;
    }
    let select = in_ribbon("Select").expect("Select stays in the toolbar");
    assert!(select.width() <= 30.0, "{what} {width}: Select is an icon before the menu shows ({select:?})");
    let snap = in_ribbon("Snap divisor").expect("the snap slider stays in the toolbar");
    assert!((snap.width() - crate::snap::NARROW_SLIDER_WIDTH).abs() < 0.5, "{what} {width}: the snap slider is short before the menu shows ({snap:?})");
}

/// The owner's rule: the `Focus | Studio` switch stays in the top bar, right of the transport, at
/// every width (in a narrow window it only gets shorter), never in a `…` menu. At 800 px on the
/// Drums tab a click on Focus switches the preset and a click on Studio switches it back.
#[test]
fn workspace_switch_stays_in_the_top_bar_at_800() {
    let scratch = Scratch::new("kittest-toolbar-collapse-switch-800");
    let mut harness = open_at(&scratch, egui::vec2(800.0, 900.0), WorkspacePreset::Studio, Tab::Drums);
    for (click, want) in [("Focus", WorkspacePreset::Focus), ("Studio", WorkspacePreset::Studio)] {
        for label in ["Focus", "Studio"] {
            let rect = harness.get_by_role_and_label(egui::accesskit::Role::Button, label).rect();
            assert!(rect.left() >= 0.0 && rect.right() <= 800.0 && rect.center().y < HEADER_H, "800 Drums: {label:?} {rect:?} is in the top bar");
            assert!(rect.width() < 30.0, "800 Drums: {label:?} {rect:?} is short (F | S) in a narrow window");
        }
        let transport = crate::top_bar::last_transport_rect(&harness.ctx).expect("transport drawn");
        let focus = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Focus").rect();
        assert!(focus.left() >= transport.right(), "800 Drums: the switch {focus:?} sits right of the transport {transport:?}");
        harness.get_by_role_and_label(egui::accesskit::Role::Button, click).click();
        harness.run_steps(10);
        assert_eq!(harness.state().app.preferences().workspace_preset, want, "800 Drums: {click} switches the preset");
    }
    // The `…` menu holds no second switch.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, crate::ribbon::MORE_TOOLBAR).click();
    harness.run_steps(3);
    assert_eq!(harness.query_all_by_label("Focus").count(), 1, "800 Drums: the … menu holds no Focus | Studio switch");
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

/// Narrowing and widening one window gives the same toolbar at each width both ways.
#[test]
fn resizing_gives_the_same_toolbar_at_each_width_both_ways() {
    let scratch = Scratch::new("kittest-toolbar-collapse-resize");
    let mut harness = open_at(&scratch, egui::vec2(1745.0, 900.0), WorkspacePreset::Studio, Tab::Drums);
    let widths = [1745.0, 1280.0, 1024.0, 800.0];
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
        let created =
            harness.state().app.create_hitsound_diff(&reference, false, Some(dawsu_application::HsStarterMode::Vst3Kit)).expect("create the Hitsound diff");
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
    for width in [1024.0, 800.0] {
        for tab in [Tab::Hitsounds, Tab::Drums] {
            let scratch = Scratch::new(&format!("kittest-toolbar-collapse-vol-{tab:?}-{width}"));
            let harness = open_at(&scratch, egui::vec2(width, 900.0), WorkspacePreset::Studio, tab);
            let presets = harness.get_by_label("Insert volume presets").rect();
            assert!(
                presets.left() >= 0.0
                    && presets.right() <= width
                    && presets.center().y > HEADER_H
                    && presets.center().y < HEADER_H + crate::ribbon::RIBBON_HEIGHT,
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
    let labels = ["Ghosts", "Event Color", "Object lines", "Audition", "Follow", "Focus", "Studio"];
    let in_row: Vec<bool> = labels.iter().map(|l| harness.query_by_label(l).is_some()).collect();
    if let Some(button) = harness.query_by_role_and_label(egui::accesskit::Role::Button, crate::ribbon::MORE_TOOLBAR) {
        button.click();
        harness.run_steps(3);
    }
    for (label, was_in_row) in labels.iter().zip(in_row) {
        assert!(was_in_row || harness.query_by_label(label).is_some(), "800 Keysounds: {label:?} is in the row or the … menu");
    }
    assert!(harness.state().keys_mode, "the Keysounds tab is open");
    harness.get_by_label("Focus").click();
    harness.run_steps(3);
    assert_eq!(harness.state().app.preferences().workspace_preset, WorkspacePreset::Focus, "800 Keysounds: Focus switches the preset");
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
    for preset in [WorkspacePreset::Focus, WorkspacePreset::Studio] {
        for tab in [Tab::Hitsounds, Tab::Drums] {
            for width in [1650.0, 1600.0, 1500.0, 1400.0, 1280.0, 1264.0, 1190.0, 1150.0, 1024.0, 900.0, 800.0] {
                let fresh_scratch = Scratch::new(&format!("kittest-toolbar-collapse-fresh-{preset:?}-{tab:?}-{width}"));
                let fresh = open_at(&fresh_scratch, egui::vec2(width, 900.0), preset, tab);
                let resized_scratch = Scratch::new(&format!("kittest-toolbar-collapse-resized-{preset:?}-{tab:?}-{width}"));
                let mut resized = open_at(&resized_scratch, egui::vec2(2400.0, 900.0), preset, tab);
                resized.set_size(egui::vec2(width, 900.0));
                resized.run_steps(10);
                assert_eq!(
                    toolbar_controls(&resized),
                    toolbar_controls(&fresh),
                    "{preset:?} {tab:?} {width}: the resized window's toolbar differs from a fresh one"
                );
            }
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

/// The `Focus | Studio` switch shows full names in a wide window and `F | S` in a narrow one; the
/// mode in use is the lit half at both sizes, and it never collides with the transport.
#[test]
fn the_top_bar_switch_shortens_to_f_s_in_a_narrow_window() {
    for (width, short) in [(1600.0, false), (800.0, true)] {
        let scratch = Scratch::new(&format!("kittest-toolbar-collapse-switch-{width}"));
        let harness = open_at(&scratch, egui::vec2(width, 900.0), WorkspacePreset::Studio, Tab::Hitsounds);
        let focus = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Focus");
        let studio = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Studio");
        assert_eq!(focus.rect().width() < 30.0, short, "{width}: the switch is short ({:?})", focus.rect());
        assert!(studio.rect().center().y < HEADER_H, "{width}: the switch is in the top bar");
        assert_eq!(studio.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "{width}: Studio is the lit half");
        assert_eq!(focus.accesskit_node().toggled(), Some(egui::accesskit::Toggled::False), "{width}: Focus is not lit");
        let transport = crate::top_bar::last_transport_rect(&harness.ctx).expect("transport drawn");
        assert!(focus.rect().left() >= transport.right(), "{width}: the switch sits right of the transport");
    }
}
