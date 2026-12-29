use super::*;
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::{Harness, kittest::Queryable};

#[test]
fn gain_scales_signed_pcm_before_compression_and_keeps_silence_empty() {
    let wave = Rect::from_min_size(Pos2::ZERO, vec2(100., 100.));
    let hit = wave::Column { min: -0.25, max: 0.0625, rms: 0.04, ..Default::default() };
    let mesh = scaled_trace(wave, &[hit, hit], 1., CYAN, 4.);
    let points = &mesh.vertices[4..10];
    assert_eq!(points[1].pos.y, 25.5);
    assert_eq!(points[4].pos.y, 98.5);
    assert!((points[2].pos.y - 30.3).abs() < 0.001);
    assert!((points[3].pos.y - 69.7).abs() < 0.001);
    let clipped = scaled_trace(wave, &[hit, hit], 1., CYAN, 16.);
    assert!(clipped.vertices.iter().all(|v| wave.contains(v.pos)));
    assert!(scaled_trace(wave, &[wave::Column::default(); 2], 1., CYAN, 16.).vertices.is_empty());
}

#[test]
fn both_detail_resets_restore_both_axes_only_in_detail() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-detail-gain"));
    session.demo();
    session.seek(1000.);
    let mut h = Harness::builder().with_size(vec2(900., 650.)).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, (session, view, center): &mut (Session, Timeline, Pos2)| {
            *center = plot(Area::new(ui.available_rect_before_wrap()).detail.unwrap()).center();
            view.show(ui, session);
        },
        (session, Timeline::default(), Pos2::ZERO),
    );
    h.state_mut().1.zoom_gain(View::Rows, 1);
    for button in [true, false] {
        h.state_mut().1.zoom_time(View::Detail, 2);
        h.state_mut().1.zoom_gain(View::Detail, -1);
        if button {
            h.get_by_label("Reset detail zoom").click();
            h.run();
        } else {
            let pos = h.state().2;
            h.event(Event::PointerMoved(pos));
            for pressed in [true, false] {
                h.event(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
                h.step();
            }
        }
        let view = &h.state().1;
        assert_eq!((view.time_zoom(View::Detail), view.wave_gain(View::Detail)), (1, 1.));
        assert_eq!(view.wave_gain(View::Rows), 2.);
        assert!(!h.state().0.can_undo());
    }
}
