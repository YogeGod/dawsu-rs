//! Headless `egui_kittest` user journey for Stage 1:
//! - Left-click a Song Object to select it and seek to the clicked point without scrubbing.
//! - `→` / `Shift+→` step & extend multi-object selection.
//! - `W` (Whistle), `E` (Finish), `R` (Clap) toggle additions across all selected objects in one Undo step.
//! - `Esc` clears Song Object selection so `→` returns to normal timeline behavior.

use super::{DEFAULT_WITH_OVERVIEW, build_harness_with_size, open_copied_map};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, PointerButton};
use std::collections::BTreeSet;
use std::fs;

fn has_addition(app: &dawsu_application::Application, time_ms: f64, addition: Hitsound) -> bool {
    let hits = app.document().unwrap().composer.hitsounds();
    let target = Sound::Hit(addition);
    hits.moments()
        .iter()
        .filter(|m| (m.time().ms() - time_ms).abs() < 1.0)
        .any(|m| m.hits().any(|l| matches!(l, SampleIdentity::Standard { sound, .. } if *sound == target)))
}

#[test]
fn song_object_circles_stay_visible_at_the_same_time_on_hover() {
    let scratch = Scratch::new("design-c-song-ticks");
    let (source, _) = super::copy_synthetic_multi_diff(&scratch);
    super::media_browser::write_wav(&source.parent().unwrap().join("song.wav"), 44_100, 1, 16, 44_100 * 5);
    let raw = fs::read_to_string(&source).unwrap().replace("audio.mp3", "song.wav");
    fs::write(&source, raw).unwrap();
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    // This test checks a vector circle. A saved skin can load a sprite between frames.
    h.state_mut().preview.skin = crate::skin::Skin::argon_for_tests();
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    super::step_until(&mut h, std::time::Duration::from_secs(8), |n| !n.app.active_waveform().is_empty());
    h.run_steps(3);
    let n = h.state();
    let (_, ms, object) = n.song.points[0];
    let top = n.view.drop_geom.timeline.top() + crate::timeline::RULER_H;
    let x = n.view.drop_geom.time_left + n.view.x_of(ms);
    let pos = egui::pos2(x, top + n.view.song_height / 2.);
    let circle = |h: &egui_kittest::Harness<'_, crate::Native>| {
        h.output().shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Circle(c) if c.center.distance(pos)<1. && c.radius>3.))
    };
    assert!(circle(&h), "idle circle at {pos:?}");
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.run_steps(2);
    assert!(circle(&h));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(3);
    assert!(h.state().app.selected_song_objects().contains(&object));
    assert_eq!(h.state().app.position_ms(), ms);
}

#[test]
fn song_object_click_arrow_step_and_wer_toggle_end_to_end() {
    let scratch = Scratch::new("kittest-song-object-wer");
    let map = scratch.path("WerJourney.osu");
    let raw = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Metadata]\r\nTitle:Wer\r\nArtist:Test\r\nVersion:Hard\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,2,0,80,1,0\r\n",
        "[HitObjects]\r\n",
        "100,100,1000,1,0,0:0:0:0:\r\n",
        "200,100,1500,1,0,0:0:0:0:\r\n",
        "100,100,2037,2,0,L|240:100,1,140\r\n",
        "300,100,3200,1,0,0:0:0:0:\r\n",
    );
    fs::write(&map, raw).unwrap();
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);

    // Click slightly off centre. The slider head and tail share one object but have different times.
    for (ms, object) in [(2037.0, 2), (2537.0, 2), (1000.0, 0)] {
        let s = h.state();
        let timeline = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let song_top = timeline.top() + crate::timeline::RULER_H;
        let pos = egui::pos2(time_left + s.view.x_of(ms) + 2.0, song_top + s.view.song_height * 0.5);
        h.input_mut().events.push(Event::PointerMoved(pos));
        for pressed in [true, false] {
            h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.run_steps(2);
        assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([object]));
        assert_eq!(h.state().app.position_ms(), ms);
        assert!(!h.state().view.ruler_scrubbing);
    }

    // Shift+Right extends selection to {0, 1}.
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([0, 1]));

    // Press W -> Whistle placed only on the two selected circles.
    h.key_press(egui::Key::W);
    h.run_steps(2);
    assert!(has_addition(&h.state().app, 1000.0, Hitsound::Whistle));
    assert!(has_addition(&h.state().app, 1500.0, Hitsound::Whistle));
    assert!(!has_addition(&h.state().app, 2037.0, Hitsound::Whistle));

    // Press E (Finish) and R (Clap).
    h.key_press(egui::Key::E);
    h.key_press(egui::Key::R);
    h.run_steps(2);
    assert!(has_addition(&h.state().app, 1000.0, Hitsound::Finish));
    assert!(has_addition(&h.state().app, 1500.0, Hitsound::Clap));

    // Escape clears Song Object selection.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!h.state().app.has_song_object_selection());
    assert!(h.state().view.selected_song_points.is_empty());
}

#[test]
fn clicking_slider_head_or_tail_highlights_only_that_circle_in_yellow() {
    let scratch = Scratch::new("kittest-song-object-slider-endpoint");
    let map = scratch.path("SliderEndpoint.osu");
    let raw = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Metadata]\r\nTitle:Endpoint\r\nArtist:Test\r\nVersion:Hard\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,2,0,80,1,0\r\n",
        "[HitObjects]\r\n",
        "100,100,1000,1,0,0:0:0:0:\r\n",
        "100,100,2037,2,0,L|240:100,1,140\r\n",
    );
    fs::write(&map, raw).unwrap();
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);

    let click_song_ms = |h: &mut egui_kittest::Harness<'static, crate::Native>, ms: f64| {
        let pos = {
            let s = h.state();
            let timeline = s.view.drop_geom.timeline;
            let time_left = s.view.drop_geom.time_left;
            let song_top = timeline.top() + crate::timeline::RULER_H;
            egui::pos2(time_left + s.view.x_of(ms), song_top + s.view.song_height * 0.5)
        };
        h.input_mut().events.push(Event::PointerMoved(pos));
        for pressed in [true, false] {
            h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.run_steps(2);
    };

    let yellow_shapes = |h: &egui_kittest::Harness<'static, crate::Native>| -> (Vec<f32>, usize) {
        let sel = crate::song_objects_ui::SELECTED_OUTLINE;
        let s = h.state();
        let song_top = s.view.drop_geom.timeline.top() + crate::timeline::RULER_H;
        let song_bottom = song_top + s.view.song_height;
        let in_song_row = |y: f32| y >= song_top && y <= song_bottom;
        let mut circle_xs = Vec::new();
        let mut rect_strokes = 0;
        for clipped in &h.output().shapes {
            match &clipped.shape {
                egui::Shape::Circle(c) if c.stroke.color == sel && in_song_row(c.center.y) => circle_xs.push(c.center.x),
                egui::Shape::Rect(r) if r.stroke.color == sel && in_song_row(r.rect.center().y) => rect_strokes += 1,
                _ => {}
            }
        }
        (circle_xs, rect_strokes)
    };

    let (head_x, tail_x) = {
        let s = h.state();
        let time_left = s.view.drop_geom.time_left;
        (time_left + s.view.x_of(2037.0), time_left + s.view.x_of(2537.0))
    };

    // 1. Click slider head -> seeks to 2037, only head circle has yellow outline, no stadium outline.
    click_song_ms(&mut h, 2037.0);
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([1]));
    assert_eq!(h.state().app.position_ms(), 2037.0);
    assert_eq!(h.state().view.selected_song_points, BTreeSet::from([(1, 2037)]));
    let (xs, rects) = yellow_shapes(&h);
    assert_eq!(rects, 0, "clicking slider head must not paint full-slider stadium outline");
    assert!(!xs.is_empty() && xs.iter().all(|&x| (x - head_x).abs() < 1.0), "only head circle must be yellow: {xs:?} vs {head_x}");
    assert!(xs.iter().all(|&x| (x - tail_x).abs() > 10.0), "tail circle must not be yellow");

    // 2. Click slider tail -> seeks to 2537, only tail circle has yellow outline, no stadium outline.
    click_song_ms(&mut h, 2537.0);
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([1]));
    assert_eq!(h.state().app.position_ms(), 2537.0);
    assert_eq!(h.state().view.selected_song_points, BTreeSet::from([(1, 2537)]));
    let (xs, rects) = yellow_shapes(&h);
    assert_eq!(rects, 0, "clicking slider tail must not paint full-slider stadium outline");
    assert!(!xs.is_empty() && xs.iter().all(|&x| (x - tail_x).abs() < 1.0), "only tail circle must be yellow: {xs:?} vs {tail_x}");
    assert!(xs.iter().all(|&x| (x - head_x).abs() > 10.0), "head circle must not be yellow");

    // 3. Click slider body midpoint -> seeks to head (2037), clears point selection, draws yellow stadium outline.
    click_song_ms(&mut h, 2287.0);
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([1]));
    assert_eq!(h.state().app.position_ms(), 2037.0);
    assert!(h.state().view.selected_song_points.is_empty());
    let (xs, rects) = yellow_shapes(&h);
    assert_eq!(rects, 1, "clicking slider body draws the yellow stadium outline");
    assert!(xs.is_empty(), "body selection leaves individual endpoint borders unreplaced");
}
