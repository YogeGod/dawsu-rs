use super::*;

fn view(zoom: f32, scroll: f64) -> View {
    View { zoom, scroll }
}

#[test]
fn the_frame_over_the_song_can_be_grabbed_moved_and_resized() {
    // 4x from a quarter of the song: 250 px to 500 px on a 1000 px strip.
    let v = view(4.0, 0.25);
    assert_eq!(grab(252.0, 0.0, 1000.0, &v), Drag::Start(0.5));
    assert_eq!(grab(498.0, 0.0, 1000.0, &v), Drag::End(0.25));
    let inside = grab(300.0, 0.0, 1000.0, &v);
    assert!(matches!(inside, Drag::Frame(hold) if (hold - 0.05).abs() < 1e-6), "{inside:?}");
    assert_eq!(grab(900.0, 0.0, 1000.0, &v), Drag::Frame(0.125), "beside the frame: it jumps, held in the middle");
    {
        let v = view(4.0, 0.25);
        let near = |a: View, zoom: f32, scroll: f64| assert!((a.zoom - zoom).abs() < 1e-3 && (a.scroll - scroll).abs() < 1e-6, "{a:?}");
        near(moved(Drag::Frame(0.1), 0.6, v), 4.0, 0.5);
        near(moved(Drag::Frame(0.1), 2.0, v), 4.0, 0.75);
        near(moved(Drag::Start(0.5), 0.0, v), 2.0, 0.0);
        near(moved(Drag::End(0.25), 1.0, v), 1.0 / 0.75, 0.25);
        // An end dragged past the other one stops at 8x.
        near(moved(Drag::Start(0.5), 0.9, v), 8.0, 0.375);
        near(moved(Drag::End(0.25), 0.1, v), 8.0, 0.25);
    }
}
