use super::*;

#[test]
fn fine_grid_fits_below_ms_labels_and_tracks_zoom() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-grid"));
    session.demo();
    let doc = session.song.as_ref().unwrap();
    let strip = Rect::from_min_size(Pos2::ZERO, vec2(648., 132.));
    let wave = plot(strip);
    let marks = |zoom| {
        let mut ticks = Vec::new();
        grid_marks(doc, wave, Scale::new(zoom), 6500., 16, |rect, color| ticks.push((rect, color)));
        ticks
    };
    let ticks = marks(0);
    assert_eq!(ticks.len(), 3);
    for ((rect, color), delta) in ticks.iter().zip([-31.25, 0., 31.25]) {
        assert_eq!(rect.center().x, x(wave, delta));
        assert_eq!(*color, crate::theme::tick_color(if delta == 0. { 1 } else { 16 }));
        assert!(rect.top() >= wave.bottom() + 17. && strip.contains_rect(*rect));
        assert_eq!(rect.bottom(), ticks[0].0.bottom());
    }
    assert!(ticks[1].0.height() > ticks[0].0.height());
    assert_eq!(marks(1), vec![ticks[1]]);
}

#[test]
fn close_up_drag_ignores_enabled_grid() {
    use egui::{Event, Modifiers, PointerButton};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-grid-drag"));
    session.demo();
    let doc = session.song.as_mut().unwrap();
    doc.analysis.attacks.iter_mut().find(|a| a.time_ms == 6500.).unwrap().time_ms = 6514.5;
    session.seek(6500.);
    let mut view = Timeline::default();
    view.set_divisor(16);
    let mut h = Harness::builder().with_size(vec2(570., 440.)).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, (session, view, rect): &mut (Session, Timeline, Rect)| {
            *rect = ui.available_rect_before_wrap();
            view.show(ui, session);
        },
        (session, view, Rect::NOTHING),
    );
    let wave = plot(Area::new(h.state().2).detail.unwrap());
    let reset = h.get_by_label("Reset detail zoom").rect();
    assert!(reset.width() <= 32. && reset.left() > h.get_by_label("Section").rect().right());
    for (pos, pressed) in [(wave.center(), true), (pos2(x(wave, 12.), wave.center().y), false)] {
        h.event(Event::PointerMoved(pos));
        h.step();
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    assert!(h.state().1.snap_enabled);
    let doc = h.state().0.song.as_ref().unwrap();
    assert!((edit_beat(doc, 6500.).unwrap().time_ms - 6514.5).abs() < 0.01);
}
