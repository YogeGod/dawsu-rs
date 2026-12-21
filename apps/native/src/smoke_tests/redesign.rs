//! App redesign (2026-12-12): the hit placement pop, resizable side panels and the shared
//! dialog and popover frames, driven through real pointer input.

use super::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map, palette_lock, total_hits};
use crate::panel_sizes::{INSPECTOR, PanelSizes, SIDE};
use dawsu_editor::tools::ToolKind;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn press(h: &mut Harness<'_, crate::Native>, pos: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    h.step();
}

fn drag(h: &mut Harness<'_, crate::Native>, from: egui::Pos2, to: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(from));
    h.step();
    press(h, from, true);
    h.input_mut().events.push(egui::Event::PointerMoved(to));
    h.step();
    press(h, to, false);
    h.run_steps(2);
}

/// Opens the fixture map with the Draw tool and returns an empty painted lane point at 1000 ms.
fn draw_ready(scratch: &Scratch, reduced: bool) -> (Harness<'static, crate::Native>, egui::Pos2) {
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let mut h = build_harness(scratch);
    open_copied_map(&mut h, source);
    // kittest turns animations off (`animation_time` 0); the app treats that as reduced motion.
    h.ctx.all_styles_mut(|s| s.animation_time = 0.1);
    h.state_mut().app.update_preferences(|p| p.reduced_motion = reduced);
    h.get_by_label("Draw").click();
    h.run_steps(2);
    assert_eq!(h.state().app.tool(), ToolKind::Draw);
    let state = h.state();
    let (_, header) = state
        .view
        .header_rects
        .iter()
        .copied()
        .find(|&(idx, _)| state.lanes.rows.get(idx).is_some_and(|r| !r.hits_ms.iter().any(|&t| (t - 1000.0).abs() < 2.0)))
        .expect("an empty painted lane at 1000 ms");
    let at = egui::pos2(header.right() + state.view.x_of(1000.0), header.center().y);
    (h, at)
}

/// Places a hit with a real click; returns whether a pop ran in the frame the hit appeared.
fn place(h: &mut Harness<'_, crate::Native>, at: egui::Pos2) -> bool {
    let before = total_hits(h.state());
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.step();
    press(h, at, true);
    let after_press = h.state().view.motion.is_active();
    press(h, at, false);
    let after_release = h.state().view.motion.is_active();
    // The lanes rebuild at the top of the frame after the edit, so the pop can start one frame later.
    h.step();
    let next = h.state().view.motion.is_active();
    assert_eq!(total_hits(h.state()), before + 1, "the click places one hit");
    after_press || after_release || next
}

/// Half-width of the painted hit diamond whose centre is closest to `near` (diamonds are batched
/// into one mesh as `[top, right, bottom, left]` quads; text quads are axis-aligned and skipped).
fn diamond_half_width(h: &Harness<'_, crate::Native>, near: egui::Pos2) -> Option<f32> {
    fn walk(shape: &egui::Shape, near: egui::Pos2, best: &mut Option<(f32, f32)>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, near, best)),
            egui::Shape::Mesh(m) => {
                for [t, r, b, l] in m.vertices.as_chunks::<4>().0.iter().map(|q| q.map(|v| v.pos)) {
                    let diamond = t.x == b.x && r.y == l.y && t.y < r.y && r.x > t.x && l.x < t.x;
                    let d = (egui::pos2(t.x, r.y) - near).length();
                    if diamond && d < 12.0 && best.is_none_or(|(bd, _)| d < bd) {
                        *best = Some((d, r.x - t.x));
                    }
                }
            }
            _ => {}
        }
    }
    let mut best = None;
    h.output().shapes.iter().for_each(|cs| walk(&cs.shape, near, &mut best));
    best.map(|(_, w)| w)
}

#[test]
fn placing_a_hit_pops_briefly_then_stops_repainting() {
    let scratch = Scratch::new("redesign-hit-pop");
    let (mut h, at) = draw_ready(&scratch, false);
    assert!(!h.state().view.motion.is_active(), "nothing animates before the click");
    assert!(place(&mut h, at), "a placed hit pops");
    let mid_pop = diamond_half_width(&h, at).expect("the placed diamond is painted mid-pop");
    // The harness steps at about 60 fps; the pop is 120 ms, so 12 steps outlast it.
    h.run_steps(12);
    assert!(!h.state().view.motion.is_active(), "the pop ends and no animation keeps the frame loop busy");
    let settled = diamond_half_width(&h, at).expect("the placed diamond is painted");
    assert!(mid_pop >= settled, "the diamond should never paint smaller mid-pop ({mid_pop} px) than settled ({settled} px)");
}

#[test]
fn reduced_motion_places_a_hit_without_a_pop() {
    let scratch = Scratch::new("redesign-hit-reduced");
    let (mut h, at) = draw_ready(&scratch, true);
    assert!(!place(&mut h, at), "Reduce motion: the hit appears at full size at once");
    assert!(!h.state().view.motion.is_active());
}

#[test]
fn side_panel_widths_are_clamped_and_saved() {
    let scratch = Scratch::new("redesign-side-widths");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.update_preferences(|p| p.show_browser = true);
    h.run_steps(3);
    let left = h.state().zones.left_inspector.expect("Left Inspector shown");
    let right = h.state().zones.right_zone.expect("Side Panel shown");
    // Far past both limits: the Inspector stops at its maximum, the Side Panel at its minimum.
    let from = left.right_center() - egui::vec2(3.0, 0.0);
    drag(&mut h, from, from + egui::vec2(600.0, 0.0));
    let from = right.left_center() + egui::vec2(3.0, 0.0);
    drag(&mut h, from, from + egui::vec2(600.0, 0.0));
    h.run_steps(2);
    let n = h.state();
    assert!((n.zones.left_inspector.unwrap().width() - INSPECTOR.1).abs() < 2.0, "Inspector clamps to {} px", INSPECTOR.1);
    assert!((n.zones.right_zone.unwrap().width() - SIDE.0).abs() < 2.0, "Side Panel clamps to {} px", SIDE.0);
    let saved = PanelSizes::read(n.app.data_root());
    assert_eq!((saved.inspector, saved.side), (INSPECTOR.1, SIDE.0), "the release saves the clamped widths");
    assert!(!n.app.is_dirty(), "a panel size is not a map edit");
    // A double-click on the edge gives the default width back.
    let edge = n.zones.left_inspector.unwrap().right_center() - egui::vec2(3.0, 0.0);
    h.input_mut().events.push(egui::Event::PointerMoved(edge));
    h.step();
    for _ in 0..2 {
        press(&mut h, edge, true);
        press(&mut h, edge, false);
    }
    h.run_steps(2);
    assert!((h.state().zones.left_inspector.unwrap().width() - INSPECTOR.2).abs() < 2.0, "double-click resets to {} px", INSPECTOR.2);
}

/// True when the frame painted a rect with this fill, edge colour and corner radius.
fn painted_surface(h: &Harness<'_, crate::Native>, fill: egui::Color32, edge: egui::Color32, radius: u8) -> bool {
    // A frame with a shadow paints as `Shape::Vec([shadow, rect])`.
    fn find(shape: &egui::Shape, f: &dyn Fn(&egui::epaint::RectShape) -> bool) -> bool {
        match shape {
            egui::Shape::Rect(r) => f(r),
            egui::Shape::Vec(v) => v.iter().any(|s| find(s, f)),
            _ => false,
        }
    }
    let wanted =
        |r: &egui::epaint::RectShape| r.fill == fill && r.stroke.color == edge && r.corner_radius == egui::CornerRadius::same(radius) && r.rect.width() > 60.0;
    h.output().shapes.iter().any(|cs| find(&cs.shape, &wanted))
}

#[test]
fn dialogs_and_popovers_use_the_shared_frames() {
    let _lock = palette_lock();
    let p = crate::theme::palette();
    let scratch = Scratch::new("redesign-shared-frames");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.run_steps(2);
    assert!(!painted_surface(&h, p.panel, p.major, crate::theme::DIALOG), "no dialog before the menu click");

    h.get_by_label("Grid options").click();
    h.run_steps(2);
    assert!(painted_surface(&h, p.panel, p.major, crate::theme::POPOVER), "Grid options opens on the shared popover surface");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    click_menu_item(&mut h, "File", "Preferences…");
    h.run_steps(3);
    assert!(painted_surface(&h, p.panel, p.major, crate::theme::DIALOG), "Preferences opens in the shared dialog frame");
}
