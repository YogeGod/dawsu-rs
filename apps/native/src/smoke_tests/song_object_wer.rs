//! Headless `egui_kittest` user journey for Stage 1:
//! - Left-click a Song Object in `Song · objects` to select it (without scrubbing).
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
        "300,100,2000,1,0,0:0:0:0:\r\n",
    );
    fs::write(&map, raw).unwrap();
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);

    // Click object 0 (1000 ms) in `Song · objects` row.
    let click_pos = {
        let s = h.state();
        let timeline = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let song_top = timeline.top() + crate::timeline::RULER_H + crate::slider_lanes::height(&s.app, false);
        let x = time_left + s.view.x_of(1000.0);
        egui::pos2(x, song_top + s.view.song_height * 0.5)
    };
    h.input_mut().events.push(Event::PointerMoved(click_pos));
    h.input_mut().events.push(Event::PointerButton { pos: click_pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos: click_pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([0]));

    // Shift+Right extends selection to {0, 1}.
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([0, 1]));

    // Press W -> Whistle placed on both 1000 ms and 1500 ms (and NOT 2000 ms).
    h.key_press(egui::Key::W);
    h.run_steps(2);
    assert!(has_addition(&h.state().app, 1000.0, Hitsound::Whistle));
    assert!(has_addition(&h.state().app, 1500.0, Hitsound::Whistle));
    assert!(!has_addition(&h.state().app, 2000.0, Hitsound::Whistle));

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
}
