use super::*;
use egui::{Event, Modifiers, PointerButton, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

#[test]
fn detail_expands_without_changing_zoom_and_restores_exact_layout() {
    let mut h = fixture();
    let rect = h.state().rect;
    let original = Area::new(rect);
    h.get_by_label("Expand beat detail").click();
    h.run();
    for height in [28., 42., 56., 84.] {
        for size in [rect, Rect::from_min_size(Pos2::ZERO, vec2(696., 462.))] {
            let area = Area::with_height(size, height).resized(h.state().view.detail_height);
            assert!(area.count >= 2);
            let strip = area.detail.unwrap();
            assert!(area.rows.bottom() <= strip.top() + 0.001);
            assert!((192. ..=232.001).contains(&strip.height()));
        }
    }
    h.get_by_label("Collapse beat detail").click();
    h.run();
    let restored = Area::new(rect).resized(h.state().view.detail_height);
    assert_eq!((original.rows, original.detail), (restored.rows, restored.detail));
    assert_eq!(h.state().view.time_zoom(View::Detail), 1);
}

#[test]
fn divider_drag_owns_pointer_and_popup_discards_preview() {
    for menu in [false, true] {
        let mut h = fixture();
        let strip = Area::new(h.state().rect).detail.unwrap();
        let start = strip.center_top() + vec2(0., 3.);
        let end = start - vec2(0., 60.);
        let now = h.state().session.player.position_ms();
        pointer(&mut h, start, true, Modifiers::SHIFT);
        wheel(&mut h, end, Modifiers::ALT, vec2(0., 1.));
        assert!(h.state().view.resize.is_some());
        h.state_mut().menu = menu;
        pointer(&mut h, end, false, Modifiers::SHIFT);
        let s = h.state();
        assert!(s.view.resize.is_none());
        assert_eq!(s.view.detail_height, (!menu).then_some(strip.height() + 60.));
        assert_eq!(s.view.selection, None);
        assert_eq!(s.session.player.position_ms(), now);
        assert!(!s.session.can_undo());
        assert_eq!(s.view.time_zoom(View::Rows), 1);
        assert_eq!(s.view.time_zoom(View::Detail), 1);
    }
}

#[test]
fn escape_or_lost_pointer_discards_divider_drag() {
    for lost in [false, true] {
        let mut h = fixture();
        let start = Area::new(h.state().rect).detail.unwrap().center_top() + vec2(0., 3.);
        pointer(&mut h, start, true, Modifiers::NONE);
        h.event(Event::PointerMoved(start - vec2(0., 50.)));
        h.step();
        assert!(h.state().view.resize.is_some());
        if lost {
            h.event(Event::PointerGone);
        } else {
            h.key_press_modifiers(Modifiers::NONE, egui::Key::Escape);
        }
        h.step();
        assert!(h.state().view.resize.is_none());
        assert_eq!(h.state().view.detail_height, None);
    }
}

struct State {
    session: Session,
    view: Timeline,
    rect: Rect,
    menu: bool,
}

impl State {
    fn point(&self, ms: f64) -> Pos2 {
        let i = self.view.grid.index(ms);
        let lane = Area::new(self.rect).lane(i - self.view.top);
        pos2(x_at(lane, self.view.grid.row(i), ms), lane.center().y)
    }
}

fn fixture() -> Harness<'static, State> {
    let mut session = Session::silent(std::env::temp_dir().join(format!("timing-grid-{}-{:?}", std::process::id(), std::thread::current().id())));
    session.demo();
    let mut view = Timeline::default();
    assert!(!view.snap_enabled);
    assert_eq!(view.divisor(), 4);
    view.set_divisor(3);
    view.set_divisor(11);
    Harness::builder().with_size(vec2(700., 600.)).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, state: &mut State| {
            if state.menu {
                egui::Popup::open_id(ui.ctx(), egui::Id::unique("test-menu"));
            }
            state.rect = ui.available_rect_before_wrap();
            state.view.show(ui, &mut state.session);
        },
        State { session, view, rect: Rect::NOTHING, menu: false },
    )
}

fn pointer(h: &mut Harness<'_, State>, pos: Pos2, pressed: bool, modifiers: Modifiers) {
    h.event_modifiers(Event::PointerMoved(pos), modifiers);
    h.step();
    h.event_modifiers(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }, modifiers);
    h.step();
}

#[test]
fn snap_survives_source_refresh_and_alt_click_seeks_freely() {
    let mut h = fixture();
    assert!(h.state().view.snap_enabled);
    assert_eq!(h.state().view.divisor(), 3);
    let overview = Area::new(h.state().rect).overview;
    for p in [h.state().point(680.), pos2(overview.left() + overview.width() * 680. / 16000., overview.center().y)] {
        for (mods, expected) in [(Modifiers::NONE, 500. + 500. / 3.), (Modifiers::ALT, 680.)] {
            pointer(&mut h, p, true, mods);
            pointer(&mut h, p, false, mods);
            assert!((h.state().session.player.position_ms() - expected).abs() < 0.02);
        }
    }
    assert!(!h.state().session.can_undo());
}

#[test]
fn subdivision_inside_the_beat_handle_seeks_instead_of_moving_the_beat() {
    let mut h = fixture();
    h.state_mut().view.set_divisor(16);
    let a = h.state().point(2519.);
    let b = h.state().point(2560.);
    assert!(a.distance(h.state().point(2500.)) < 6.);
    pointer(&mut h, a, true, Modifiers::NONE);
    pointer(&mut h, b, false, Modifiers::NONE);
    assert!(!h.state().session.can_undo());
    assert!((h.state().session.player.position_ms() - 2562.5).abs() < 0.02);
}

#[test]
fn alt_drag_ignores_grid_and_locks_at_the_pointer() {
    let mut h = fixture();
    let a = h.state().point(2500.);
    let b = h.state().point(2542.);
    pointer(&mut h, a, true, Modifiers::ALT);
    pointer(&mut h, b, false, Modifiers::ALT);
    assert!(h.state().session.song.as_ref().unwrap().sheet.marks.iter().any(|m| m.locked && (m.time_ms - 2542.).abs() < 0.01));
}

#[test]
fn reverse_selection_uses_each_tempo_and_alt_shift_bypasses_both_ends() {
    let mut h = fixture();
    let a = h.state().point(8645.);
    let b = h.state().point(8320.);
    for (mods, start, end) in [(Modifiers::SHIFT, 8500. - 500. / 3., 8500. + 400. / 3.), (Modifiers::ALT | Modifiers::SHIFT, 8320., 8645.)] {
        pointer(&mut h, a, true, mods);
        pointer(&mut h, b, false, mods);
        let (lo, hi) = h.state().view.selection.unwrap();
        assert!((lo - start).abs() < 0.01 && (hi - end).abs() < 0.01);
    }
}

#[test]
fn triplet_drag_commits_only_on_release_and_a_popup_cancels_capture() {
    for menu in [false, true] {
        let mut h = fixture();
        let a = h.state().point(2500.);
        let b = h.state().point(2670.);
        pointer(&mut h, a, true, Modifiers::NONE);
        h.event(Event::PointerMoved(b));
        h.step();
        assert!(!h.state().session.can_undo());
        h.state_mut().menu = menu;
        pointer(&mut h, b, false, Modifiers::NONE);
        let s = &h.state().session;
        assert_eq!(s.can_undo(), !menu, "{}", s.message);
        if !menu {
            assert!(s.song.as_ref().unwrap().sheet.marks.iter().any(|m| !m.locked && (m.time_ms - (2500. + 500. / 3.)).abs() < 1e-8));
        }
    }
}

fn wheel(h: &mut Harness<'_, State>, p: Pos2, modifiers: Modifiers, delta: egui::Vec2) {
    h.event_modifiers(Event::PointerMoved(p), modifiers);
    h.event_modifiers(
        Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, modifiers, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel },
        modifiers,
    );
    h.step();
}

#[test]
fn wheel_targets_one_axis_and_pane_even_after_pointer_moves() {
    let mut h = fixture();
    let area = Area::new(h.state().rect);
    let at = [area.overview.center(), area.rows.center(), area.detail.unwrap().center()];
    let views = [View::Overview, View::Rows, View::Detail];
    for (i, p) in at.into_iter().enumerate() {
        wheel(&mut h, p, Modifiers::SHIFT, vec2(1., 0.));
        assert_eq!(views.map(|v| h.state().view.time_zoom(v)), [1; 3]);
        assert_eq!(h.state().view.wave_gain(views[i]), 2.);
        assert_eq!(h.state().view.top, 0);
    }
    for (i, m) in [Modifiers::ALT, Modifiers::CTRL, Modifiers::NONE].into_iter().enumerate() {
        wheel(&mut h, at[i], m, vec2(0., 1.));
        h.event(Event::PointerMoved(at[(i + 1) % 3]));
        h.run();
        assert_eq!(views.map(|v| h.state().view.time_zoom(v)), std::array::from_fn(|j| if j <= i { 2 } else { 1 }));
    }
    assert_eq!(views.map(|v| h.state().view.wave_gain(v)), [2.; 3]);
    assert!(!h.state().session.can_undo());
}

#[test]
fn zoomed_overview_preserves_anchor_pans_and_selects_in_sound_time() {
    let mut h = fixture();
    h.state_mut().view.snap_enabled = false;
    let r = Area::new(h.state().rect).overview;
    let at = |f: f32| pos2(r.left() + r.width() * f, r.center().y);
    wheel(&mut h, at(0.75), Modifiers::ALT, vec2(0., 1.));
    let (a, b) = h.state().view.overview_span(16000.);
    assert!((a - 6000.).abs() < 0.01 && (b - 14000.).abs() < 0.01);
    wheel(&mut h, at(0.75), Modifiers::NONE, vec2(0., -1.));
    let (lo, hi) = h.state().view.overview_span(16000.);
    assert!(lo > a && hi <= 16000. && h.state().view.top == 0);
    for (from, to) in [(0.75, 0.25), (0.25, 0.75)] {
        pointer(&mut h, at(from), true, Modifiers::SHIFT);
        pointer(&mut h, at(to), false, Modifiers::SHIFT);
        let (start, end) = h.state().view.selection.unwrap();
        assert!((start - lo - 2000.).abs() < 0.01 && (end - lo - 6000.).abs() < 0.01);
    }
    pointer(&mut h, at(0.5), true, Modifiers::NONE);
    pointer(&mut h, at(0.5), false, Modifiers::NONE);
    assert!((h.state().session.player.position_ms() - lo - 4000.).abs() < 0.01);
}

#[test]
fn ctrl_shortcuts_reset_only_target_and_ignore_menus_and_drags() {
    use egui::Key;
    let mut h = fixture();
    let area = Area::new(h.state().rect);
    h.event(Event::PointerGone);
    h.key_press_modifiers(Modifiers::CTRL, Key::ArrowRight);
    h.run();
    assert_eq!(h.state().view.time_zoom(View::Rows), 2);
    h.event(Event::PointerMoved(area.overview.center()));
    for key in [Key::ArrowRight, Key::ArrowUp, Key::Num0] {
        h.key_press_modifiers(Modifiers::CTRL, key);
        h.run();
        let v = &h.state().view;
        assert_eq!(v.time_zoom(View::Overview), if key == Key::Num0 { 1 } else { 2 });
        assert_eq!(v.wave_gain(View::Overview), if key == Key::ArrowUp { 2. } else { 1. });
        assert_eq!(v.time_zoom(View::Rows), 2);
    }
    pointer(&mut h, area.overview.center(), true, Modifiers::SHIFT);
    h.key_press_modifiers(Modifiers::CTRL, Key::ArrowUp);
    h.run();
    assert_eq!(h.state().view.wave_gain(View::Overview), 1.);
    pointer(&mut h, area.overview.center(), false, Modifiers::SHIFT);
    h.state_mut().menu = true;
    h.key_press_modifiers(Modifiers::CTRL, Key::ArrowUp);
    h.step();
    assert_eq!(h.state().view.wave_gain(View::Overview), 1.);
    assert_eq!(h.state().view.wave_gain(View::Rows), 1.);
}

#[test]
fn taller_rows_keep_detail_and_hit_the_drawn_lane_and_reset_source_span() {
    let mut h = fixture();
    let rect = h.state().rect;
    for height in [28, 42, 56, 84] {
        h.state_mut().view.set_row_height(height);
        h.step();
        let area = Area::with_height(rect, height as f32);
        assert_eq!(area.detail, Area::new(rect).detail);
        let s = h.state();
        let hit = s.view.hit(area, s.session.song.as_ref().unwrap(), area.lane(1).center(), false).unwrap();
        assert_eq!(hit.lane, Some(1));
    }
    let v = &mut h.state_mut().view;
    v.zoom_time(View::Overview, 100);
    v.zoom_time(View::Rows, 100);
    v.zoom_gain(View::Detail, -100);
    assert_eq!(v.time_zoom(View::Overview), 64);
    v.reset_song();
    assert_eq!(v.overview_span(16000.), (0., 16000.));
    assert_eq!((v.row_height(), v.time_zoom(View::Rows), v.wave_gain(View::Detail)), (84, 16, 0.25));
    v.reset_view(View::Rows);
    assert_eq!((v.row_height(), v.time_zoom(View::Rows), v.wave_gain(View::Detail)), (28, 1, 0.25));
}

#[test]
fn row_reset_under_pointer_resumes_follow_even_after_enlarging_rows() {
    let mut h = fixture();
    h.state_mut().session.seek(14500.);
    let p = Area::new(h.state().rect).lane(0).center();
    for keyboard in [true, false] {
        wheel(&mut h, p, Modifiers::ALT, vec2(0., 1.));
        assert!(h.state().view.manual);
        if keyboard {
            h.key_press_modifiers(Modifiers::CTRL, egui::Key::Num0);
        } else {
            h.state_mut().view.reset_zoom();
        }
        h.run();
        assert!(!h.state().view.manual);
        assert_eq!(h.state().view.time_zoom(View::Rows), 1);
        h.state_mut().view.set_row_height(84);
        h.step();
        let s = h.state();
        let count = Area::with_height(s.rect, 84.).count;
        assert!((s.view.top..s.view.top + count).contains(&s.view.grid.index(14500.)));
    }
}

#[test]
fn wheel_back_to_one_stays_manual_until_follow_centers_the_playhead() {
    let mut h = fixture();
    h.state_mut().view.set_row_height(84);
    h.step();
    let area = Area::with_height(h.state().rect, 84.);
    let p = area.lane(0).center();
    for d in [1., -1.] {
        wheel(&mut h, p, Modifiers::ALT, vec2(0., d));
        assert!(h.state().view.manual);
    }
    wheel(&mut h, p, Modifiers::NONE, vec2(0., -1.));
    let top = h.state().view.top;
    let ms = h.state().view.grid.row(top + area.count - 1).time(0.5);
    h.state_mut().session.seek(ms);
    h.step();
    assert_eq!(h.state().view.top, top);
    h.state_mut().view.follow();
    h.step();
    let v = &h.state().view;
    assert_eq!(v.top, v.grid.index(ms).saturating_sub(area.count / 2).min(v.grid.len().saturating_sub(area.count)));
}
