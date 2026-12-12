//! R-TOOLBAR-COLLAPSE: as the window narrows, the top bar and the ribbon collapse step by step
//! (labels to icons, a shorter snap slider, then the `…` menu). At 1745, 1600, 1280, 1024 and
//! 800 points wide every control is fully inside the window, no control lies under another one,
//! and the layout stays the same from frame to frame at one width.

use super::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
use dawsu_application::WorkspacePreset;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable, by};

/// The top bar's height; the ribbon follows it.
const HEADER_H: f32 = 52.0;

/// Every button and slider in the top bar and the ribbon, with its label and rect, and the whole
/// transport (its BPM, TIME and SELECTION readouts are labels, not buttons).
fn toolbar_controls(harness: &egui_kittest::Harness<'_, crate::Native>) -> Vec<(String, egui::Rect)> {
    let mut controls: Vec<(String, egui::Rect)> = [egui::accesskit::Role::Button, egui::accesskit::Role::Slider]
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

fn check(what: &str, preset: WorkspacePreset) {
    for width in [1745.0, 1600.0, 1280.0, 1024.0, 800.0] {
        let scratch = Scratch::new(&format!("kittest-toolbar-collapse-{what}-{width}"));
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness_with_size(&scratch, egui::vec2(width, 900.0));
        open_copied_map(&mut harness, source);
        harness.state_mut().app.set_workspace_preset(preset);
        harness.run_steps(10);
        let settled = toolbar_controls(&harness);
        assert_fits(width, what, &settled);
        // No control jumps at one width: more frames give the same layout.
        harness.run_steps(6);
        assert_eq!(toolbar_controls(&harness), settled, "{what} {width}: the toolbar moved between frames");
    }
}

#[test]
fn studio_toolbar_fits_every_width() {
    check("studio", WorkspacePreset::Studio);
}

#[test]
fn focus_toolbar_fits_every_width() {
    check("focus", WorkspacePreset::Focus);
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
    assert_eq!(last.overflow, 3, "the last level moves the most groups");
}
