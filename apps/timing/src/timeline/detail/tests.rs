use super::*;
use dawsu_timing_session::Attack;
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

#[test]
fn detail_names_the_map_beat_beside_an_active_local_count() {
    use dawsu_timing_session::{MeterChange, MeterTrack, Signature};

    let mut session = Session::silent(std::env::temp_dir().join(format!("timing-detail-count-{}", std::process::id())));
    session.demo();
    let attacks = &mut session.song.as_mut().unwrap().analysis.attacks;
    attacks.iter_mut().find(|hit| hit.time_ms == 3000.).unwrap().time_ms = 2999.9;
    let seven = Signature::plain(7, 8);
    let later = MeterTrack { whole: None, changes: vec![MeterChange { time_ms: 4000., signature: seven.clone() }] };
    let whole = MeterTrack { whole: Some(seven), changes: vec![] };
    for (track, title) in [(later, "Beat detail"), (whole, "Map beat")] {
        session.set_meter_track(track).unwrap();
        let doc = session.song.as_ref().unwrap();
        if title == "Map beat" {
            assert_eq!((doc.count.bar_at(3000.).unwrap().number, doc.count.beat_number(3000.)), (2, Some(4)));
        }
        for (width, height, inspector) in [(1000., 600., 288.), (1600., 900., 310.)] {
            let strip = Area::new(Rect::from_min_max(pos2(8., 97.), pos2(width - inspector - 8., height - 40.))).detail.unwrap();
            let mut view = Timeline::default();
            view.zoom_time(View::Detail, 4);
            view.zoom_gain(View::Detail, -2);
            let mut h = Harness::builder().with_size([width, height]).with_context_setup(crate::theme::apply).build_ui(|ui| {
                let _ = view.detail(ui, strip, doc, 3000., None);
            });
            h.run();
            let mut edge = strip.left();
            for label in [title, "2.2   00:03.000", "X16× Y0.25×", "Mix attack  -0.1 ms early"] {
                let rect = h
                    .output()
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label}"));
                assert!(strip.contains_rect(rect) && rect.left() > edge, "{label} at {width}");
                edge = rect.right();
            }
        }
    }
}

#[test]
fn narrow_detail_defaults_to_local_edits_and_reset_leaves_grid_alone() {
    let mut session = Session::silent(std::env::temp_dir().join(format!("timing-scope-{}", std::process::id())));
    session.demo();
    session.seek(6500.);
    let mut h = Harness::builder().with_size(vec2(570., 440.)).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, (session, view, rect): &mut (Session, Timeline, Rect)| {
            *rect = ui.available_rect_before_wrap();
            view.show(ui, session);
        },
        (session, Timeline::default(), Rect::NOTHING),
    );
    let area = Area::new(h.state().2);
    let strip = area.detail.unwrap();
    let wave = plot(strip);
    for label in ["One beat", "Section", "Reset detail zoom"] {
        let rect = h.get_by_label(label).rect();
        assert!(strip.contains_rect(rect) && rect.bottom() <= wave.top());
    }
    let move_center = |h: &mut Harness<'_, (Session, Timeline, Rect)>| {
        for (pos, pressed) in [(wave.center(), true), (pos2(x(wave, 14.5), wave.center().y), false)] {
            h.event(Event::PointerMoved(pos));
            h.step();
            h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.step();
        }
    };
    move_center(&mut h);
    let doc = h.state().0.song.as_ref().unwrap();
    assert!(doc.sheet.marks.is_empty());
    for at in [500., 6000., 6514.5, 7000.] {
        assert!((edit_beat(doc, at).unwrap().time_ms - at).abs() < 0.01);
    }
    h.state_mut().0.undo();
    h.run();
    h.get_by_label("Section").click();
    h.run();
    move_center(&mut h);
    assert!((edit_beat(h.state().0.song.as_ref().unwrap(), 500.).unwrap().time_ms - 514.5).abs() < 0.01);
    h.state_mut().0.undo();
    h.state_mut().1.detail_zoom = 3;
    h.state_mut().1.zoom_in();
    h.run();
    h.get_by_label("Reset detail zoom").click();
    h.run();
    assert_eq!((h.state().1.detail_zoom, h.state().1.grid.scale), (0, 2));
    assert!(!h.state().0.can_undo());
    assert_eq!(h.state().0.player.position_ms(), 6500.);
}

#[test]
fn one_beat_needs_two_playable_neighbors() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-neighbors"));
    session.demo();
    let doc = session.song.as_mut().unwrap();
    let beat = edit_beat(doc, 1000.).unwrap();
    doc.duration_ms = 1500.;
    doc.beats = [-1., 500., 1000., 1500., 1501.].map(|time_ms| Beat { time_ms, ..beat }).to_vec();
    assert!(!has_neighbors(doc, 500.));
    assert!(has_neighbors(doc, 1000.));
    assert!(!has_neighbors(doc, 1500.));
}

#[test]
fn tiny_click_on_stacked_beat_seeks_exactly() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-seek"));
    session.demo();
    let mut h = Harness::builder().with_size(vec2(900., 650.)).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, (session, view, rect): &mut (Session, Timeline, Rect)| {
            *rect = ui.available_rect_before_wrap();
            view.show(ui, session);
        },
        (session, Timeline::default(), Rect::NOTHING),
    );
    let (_, view, rect) = h.state();
    let i = view.grid.index(1000.);
    let lane = Area::new(*rect).lane(i - view.top);
    let start = pos2(x_at(lane, view.grid.row(i), 1000.) + 2., lane.center().y);
    for (pos, pressed) in [(start, true), (start + vec2(1., 0.), false)] {
        h.event(Event::PointerMoved(pos));
        h.step();
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    assert_eq!(h.state().0.player.position_ms(), 1000.);
    assert!(!h.state().0.can_undo());
}

#[test]
fn shared_edit_target_avoids_pre_and_post_roll_but_preserves_nearby_marks() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-target"));
    session.demo();
    let doc = session.song.as_mut().unwrap();
    let beat = crate::timeline::edit_beat(doc, 8480.).unwrap();
    assert_eq!((beat.bar, beat.index, beat.time_ms), (5, 0, 8500.));
    doc.duration_ms = 1000.;
    doc.beats = [-10., 490., 990., 1002.].map(|time_ms| Beat { time_ms, ..beat }).to_vec();
    doc.sheet.marks.push(dawsu_timing_session::Mark { time_ms: 492., locked: false });
    for (at, expected, command) in [(0., 490., 490.), (492., 490., 492.), (800., 990., 800.), (1000., 990., 990.)] {
        assert_eq!(edit_beat(doc, at).unwrap().time_ms, expected);
        assert_eq!(crate::timeline::edit_time(doc, at), command);
    }
    doc.beats.clear();
    assert!(edit_beat(doc, 21.).is_none());
    assert_eq!(edit_time(doc, 21.), 21.);
}

#[test]
fn snap_outside_ruler_is_blocked_unless_bypassed() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-edge"));
    session.demo();
    let doc = session.song.as_mut().unwrap();
    for sign in [-1., 1.] {
        let raw = 1000. + sign * 59.;
        doc.analysis.attacks = vec![Attack { time_ms: 1000. + sign * 61., strength: 1. }];
        assert_eq!(drag_target(doc, 1000., raw, false), None);
        assert_eq!(drag_target(doc, 1000., raw, true), Some((raw, "Lock")));
        doc.analysis.attacks[0].time_ms = 1000. + sign * 60.;
        assert_eq!(drag_target(doc, 1000., raw, false), Some((1000. + sign * 60., "Mix snap")));
    }
}

#[test]
fn height_change_cancels_captured_drag() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-resize"));
    session.demo();
    let doc = session.song.take().unwrap();
    let strip = Rect::from_min_size(Pos2::ZERO, vec2(700., 110.));
    let mut h = Harness::builder().with_context_setup(crate::theme::apply).build_ui_state(
        move |ui, (view, rect): &mut (Timeline, Rect)| {
            let _ = view.detail(ui, *rect, &doc, 1000., Some(plot(*rect).center()));
        },
        (Timeline::default(), strip),
    );
    h.event_modifiers(
        Event::PointerButton { pos: plot(strip).center(), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
        Modifiers::NONE,
    );
    h.step();
    assert!(h.state().0.detail_drag.is_some());
    h.state_mut().1.max.y += 1.;
    h.step();
    assert!(h.state().0.detail_drag.is_none());
}

#[test]
fn nearest_playable_skips_preroll_and_past_end() {
    assert_eq!(nearest::<f64>(&[], 0., 100., |t| *t), None);
    assert_eq!(nearest(&[-1., 101.], 0., 100., |t| *t), None);
    assert_eq!(nearest(&[-1., 20., 101.], 0., 100., |t| *t), Some(20.));
    assert_eq!(nearest(&[-1., 20., 101.], 100., 100., |t| *t), Some(20.));
}

#[test]
fn nearest_original_attack_has_signed_distance_and_inclusive_edges() {
    let hits = [40., 105., 115.].map(|time_ms| Attack { time_ms, strength: 1. });
    assert_eq!(offset(&hits, 100., 250.), Some(5.));
    assert_eq!(offset(&hits, 110., 250.), Some(-5.));
    assert_eq!(offset(&hits, 115., 250.), Some(0.));
    assert_eq!(offset(&hits, 175., 250.), Some(-60.));
    assert_eq!(offset(&hits, 175.01, 250.), None);
    assert_eq!(offset(&hits, 100., 100.), Some(-60.));
}

#[test]
fn strip_leaves_whole_rows_and_center_is_zero() {
    for h in [430., 585., 760.] {
        let area = Area::new(Rect::from_min_size(Pos2::ZERO, egui::vec2(690., h)));
        let strip = area.detail.unwrap();
        assert!(area.count >= 7);
        assert!(area.lane(area.count - 1).bottom() <= strip.top());
        let wave = plot(strip);
        assert_eq!(x(wave, 0.), strip.center().x);
        assert_eq!(x(wave, -60.), wave.left());
        assert_eq!(x(wave, 60.), wave.right());
    }
    assert!(Area::new(Rect::from_min_size(Pos2::ZERO, egui::vec2(690., 250.))).detail.is_none());
}

#[test]
fn only_center_drag_commits_and_alt_bypasses_snap_in_one_undo() {
    let mut session = Session::silent(std::env::temp_dir().join(format!("timing-detail-{}", std::process::id())));
    session.demo();
    session.seek(1000.);
    let mut h = Harness::builder().with_size(egui::vec2(900., 650.)).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, (session, view, wave, blocked): &mut (Session, Timeline, Rect, bool)| {
            if *blocked {
                ui.disable();
            }
            *wave = plot(Area::new(ui.available_rect_before_wrap()).detail.unwrap());
            view.show(ui, session);
        },
        (session, Timeline::default(), Rect::NOTHING, false),
    );
    h.get_by_label("Section").click();
    h.run();
    let wave = h.state().2;
    let a = wave.center();
    let b = pos2(x(wave, 5.), a.y);
    let mut drag = |from, to, modifiers, blocked, cancel, playing| {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
        for event in [Event::PointerMoved(from), button(from, true), Event::PointerMoved(to)] {
            h.event_modifiers(event, modifiers);
            h.step();
        }
        assert!(!h.state().0.can_undo());
        h.state_mut().3 = blocked;
        h.state_mut().0.player.play(playing);
        if cancel {
            h.key_press(egui::Key::Escape);
            h.step();
        }
        h.event_modifiers(button(to, false), modifiers);
        h.step();
        h.state_mut().3 = false;
        h.state_mut().0.player.play(false);
        h.step();
        let session = &mut h.state_mut().0;
        let mark = session.song.as_ref().unwrap().sheet.marks.first().copied();
        if mark.is_some() {
            assert!(session.can_undo());
            session.undo();
            h.step();
        }
        assert!(!h.state().0.can_undo());
        mark
    };
    let alt = Modifiers::ALT;
    assert!(drag(a, a, alt, false, false, false).is_none());
    assert!(drag(b, a, alt, false, false, false).is_none());
    assert!(drag(a, b, alt, true, false, false).is_none());
    assert!(drag(a, b, alt, false, true, false).is_none());
    assert!(drag(a, b, alt, false, false, true).is_none());
    let snapped = drag(a, b, Modifiers::NONE, false, false, false).unwrap();
    assert!(!snapped.locked && snapped.time_ms == 1000.);
    let free = drag(a, b, alt, false, false, false).unwrap();
    assert!(free.locked && (free.time_ms - 1005.).abs() < 0.01);
}

#[test]
fn detail_zoom_keeps_zero_and_restricts_snap_to_visible_audio() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-scale"));
    session.demo();
    let doc = session.song.as_mut().unwrap();
    let wave = Rect::from_min_size(pos2(24., 31.), vec2(640., 72.));
    for (zoom, radius) in [60., 30., 15., 7.5, 3.75].into_iter().enumerate() {
        let scale = Scale::new(zoom as u8);
        assert_eq!(scale.radius, radius);
        assert_eq!(scale.x(wave, 0.), wave.center().x);
        for sign in [-1., 1.] {
            assert_eq!(scale.x(wave, sign * radius), if sign < 0. { wave.left() } else { wave.right() });
            let edge = 1000. + sign * radius;
            doc.analysis.attacks = vec![Attack { time_ms: edge + sign, strength: 1. }];
            assert_eq!(scale.drag_target(doc, 1000., edge, false), None);
            assert_eq!(scale.drag_target(doc, 1000., edge + sign, true), Some((edge, "Lock")));
        }
    }
}

#[test]
fn detail_wheel_does_not_move_rows_or_song_and_is_blocked_by_drag() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-wheel"));
    session.demo();
    session.seek(1000.);
    let mut h = Harness::builder().with_size(vec2(900., 650.)).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, (session, view, center): &mut (Session, Timeline, Pos2)| {
            *center = plot(Area::new(ui.available_rect_before_wrap()).detail.unwrap()).center();
            view.show(ui, session);
        },
        (session, Timeline::default(), Pos2::ZERO),
    );
    let center = h.state().2;
    let wheel = || Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0., 1.),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    h.event(Event::PointerMoved(center));
    h.event(wheel());
    h.step();
    assert_eq!(h.state().1.detail_zoom, 1);
    h.event(Event::PointerButton { pos: center, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    assert!(h.state().1.detail_drag.is_some());
    h.event(wheel());
    h.step();
    assert_eq!(h.state().1.detail_zoom, 1);
    assert_eq!(h.state().1.grid.scale, 1);
    assert!(!h.state().1.manual);
    assert_eq!(h.state().0.player.position_ms(), 1000.);
    assert!(!h.state().0.can_undo());
    h.event(Event::PointerButton { pos: center, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: center, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    assert_eq!(h.state().1.detail_zoom, 0);
    assert!(!h.state().0.can_undo());
}

#[test]
fn trace_preserves_polarity_silence_and_onset_color() {
    let wave = Rect::from_min_size(Pos2::ZERO, vec2(20., 80.));
    for sample in [-0.5_f32, 0.5] {
        let hit = wave::Column { min: sample, max: sample, rms: sample.abs(), tint: Some((TEAL, 1.)), onset: true };
        let mesh = trace(wave, &[hit, hit], 1., CYAN);
        assert!(mesh.vertices.iter().all(|v| (wave.center().y - v.pos.y) * sample > 0.));
        assert!(mesh.vertices.iter().any(|v| v.color == TEAL));
        assert!(mesh.is_valid());
    }
    assert!(trace(wave, &[wave::Column::default()], 1., CYAN).vertices.is_empty());
}

#[test]
fn steep_samples_keep_coverage_across_zero_in_plain_and_tinted_traces() {
    // Measure interpolated opacity across a steep edge, independent of vertex layout.
    let coverage = |mesh: &egui::Mesh, point: Pos2| {
        mesh.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| {
                let [a, b, c] = [0_usize, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
                let cross = |u: egui::Vec2, v: egui::Vec2| u.x * v.y - u.y * v.x;
                let area = cross(b.pos - a.pos, c.pos - a.pos);
                let u = cross(point - a.pos, c.pos - a.pos) / area;
                let v = cross(b.pos - a.pos, point - a.pos) / area;
                let w = 1. - u - v;
                if u >= 0. && v >= 0. && w >= 0. { w * f32::from(a.color.a()) + u * f32::from(b.color.a()) + v * f32::from(c.color.a()) } else { 0. }
            })
            .fold(0., f32::max)
    };
    for pixel in [1., 0.5] {
        let wave = Rect::from_min_size(Pos2::ZERO, vec2(5. * pixel, 80.));
        for tint in [None, Some((TEAL, 1.))] {
            let columns = [0.81_f32, -0.81, 0.81, -0.81, 0.81].map(|s| wave::Column { min: s, max: s, rms: s.abs(), tint, onset: false });
            let mesh = trace(wave, &columns, pixel, CYAN);
            for i in 1..5 {
                for dx in [-0.4, 0., 0.4] {
                    assert!(coverage(&mesh, pos2(i as f32 * pixel + dx, 40.)) > 150.);
                }
            }
        }
    }
}
