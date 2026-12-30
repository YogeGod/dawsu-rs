//! Step through parts: on one selected slider, the arrows go from its head over each repeat to its
//! tail, and W, E and R change only the part that is lit. A circle at the same time stays as it was.

use super::{CTRL, DEFAULT_WITH_OVERVIEW, build_harness_with_size, open_copied_map, settle_jobs};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_hitsounding::Place;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

const CLAP: Hitsound = Hitsound::Clap;
const FINISH: Hitsound = Hitsound::Finish;

/// A circle, a slider with two repeats and a 5% tail, a circle at the time of repeat 2, and one more.
const MAP: &str = concat!(
    "osu file format v14\r\n\r\n",
    "[General]\r\nAudioFilename: song.wav\r\nMode: 0\r\nSampleSet: Soft\r\n\r\n",
    "[Metadata]\r\nTitle:Slider parts\r\nArtist:Example\r\nCreator:Mapper\r\nVersion:Hard\r\n\r\n",
    "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n",
    "[Colours]\r\nCombo1 : 56,134,148\r\n\r\n",
    "[TimingPoints]\r\n0,500,4,2,0,75,1,0\r\n2500,-100,4,2,0,65,0,0\r\n3000,-100,4,2,0,60,0,0\r\n3500,-100,4,2,0,5,0,0\r\n4000,-100,4,2,0,80,0,0\r\n\r\n",
    "[HitObjects]\r\n",
    "100,100,1000,1,0,0:0:0:0:\r\n",
    "100,100,2000,2,0,L|240:100,3,140,0|0|0|0,0:0|0:0|0:0|0:0,0:0:0:0:\r\n",
    "300,300,3000,1,0,0:0:0:0:\r\n",
    "300,100,4500,1,0,0:0:0:0:\r\n",
);

fn open(scratch: &Scratch) -> (Harness<'static, crate::Native>, PathBuf) {
    open_text(scratch, MAP)
}

fn open_text(scratch: &Scratch, text: &str) -> (Harness<'static, crate::Native>, PathBuf) {
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    super::media_browser::write_wav(&folder.join("song.wav"), 44_100, 1, 16, 44_100 * 6);
    let map = folder.join("Example - Slider parts (Mapper) [Hard].osu");
    fs::write(&map, text).unwrap();
    (reopen(scratch, &map), map)
}

fn reopen(scratch: &Scratch, map: &std::path::Path) -> Harness<'static, crate::Native> {
    let mut h = build_harness_with_size(scratch, DEFAULT_WITH_OVERVIEW);
    h.state_mut().preview.skin = crate::skin::Skin::argon_for_tests();
    open_copied_map(&mut h, map.to_path_buf());
    h.state_mut().app.reset_fresh_open_for_tests();
    super::step_until(&mut h, std::time::Duration::from_secs(8), |n| !n.app.active_waveform().is_empty());
    settle_jobs(&mut h, "opening");
    h.run_steps(3);
    h
}

/// Every added whistle, finish and clap as (object, slider part, sound). A circle has no part.
fn additions(h: &Harness<'_, crate::Native>) -> BTreeSet<(usize, Option<usize>, Hitsound)> {
    let document = h.state().app.document().unwrap();
    let objects = document.file.hit_objects();
    let mut out = BTreeSet::new();
    for moment in document.composer.hitsounds().moments() {
        let (object, node) = match moment.place() {
            Place::Circle(object) | Place::SpinnerEnd(object) => (object, None),
            Place::SliderNode { object, node } => (object, Some(node)),
            Place::NoObject => continue,
        };
        let index = objects.iter().position(|o| o.line() == object.line()).unwrap();
        out.extend(moment.hits().filter_map(|lane| match lane {
            SampleIdentity::Standard { sound: Sound::Hit(sound), .. } if *sound != Hitsound::Normal => Some((index, node, *sound)),
            _ => None,
        }));
    }
    out
}

fn song_pos(h: &Harness<'_, crate::Native>, ms: f64) -> egui::Pos2 {
    let view = &h.state().view;
    let top = view.drop_geom.timeline.top() + crate::timeline::RULER_H;
    egui::pos2(view.drop_geom.time_left + view.x_of(ms), top + view.song_height * 0.5)
}

fn click_song(h: &mut Harness<'_, crate::Native>, ms: f64) {
    let pos = song_pos(h, ms);
    super::click_now(h, pos, Modifiers::NONE);
    h.run_steps(2);
}

fn click(h: &mut Harness<'_, crate::Native>, label: &str) {
    let pos = h.get_by_label(label).rect().center();
    super::click_now(h, pos, Modifiers::NONE);
    h.run_steps(2);
}

fn press(h: &mut Harness<'_, crate::Native>, key: Key) {
    h.key_press(key);
    h.run_steps(2);
}

fn shows(h: &Harness<'_, crate::Native>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// The x of each yellow circle in the Song row, and how many yellow outlines go around a whole slider.
fn lit(h: &Harness<'_, crate::Native>) -> (BTreeSet<i64>, usize) {
    let (yellow, y) = (crate::song_objects_ui::SELECTED_OUTLINE, song_pos(h, 0.0).y);
    let (mut circles, mut outlines) = (BTreeSet::new(), 0);
    for clipped in &h.output().shapes {
        match &clipped.shape {
            egui::Shape::Circle(c) if c.stroke.color == yellow && (c.center.y - y).abs() < 1.0 => {
                circles.insert(c.center.x.round() as i64);
            }
            egui::Shape::Rect(r) if r.stroke.color == yellow && (r.rect.center().y - y).abs() < 1.0 => outlines += 1,
            _ => {}
        }
    }
    (circles, outlines)
}

fn only(h: &Harness<'_, crate::Native>, ms: f64) -> (BTreeSet<i64>, usize) {
    (BTreeSet::from([song_pos(h, ms).x.round() as i64]), 0)
}

#[test]
fn stepping_starts_on_the_topmost_clicked_node_even_when_all_round_together() {
    let scratch = Scratch::new("kittest-slider-parts-overlap");
    let text = MAP.replace("3,140,0|0|0|0,0:0|0:0|0:0|0:0", "2,0.05,0|0|0,0:0|0:0|0:0");
    let (mut h, _) = open_text(&scratch, &text);
    // Reverse paint order selects the topmost point, the tail.
    click_song(&mut h, 2000.0);
    click(&mut h, "Step through parts");
    assert_eq!(h.state().app.slider_part_node(), Some((1, 2)));
    press(&mut h, Key::ArrowLeft);
    let song = crate::timeline::song(&h.state().app);
    let at = crate::song_objects_ui::parts::lit_point(&h.state().app, &song).unwrap();
    assert_eq!(song.points[at].1, h.state().app.slider_part().unwrap().time_ms);
    assert_eq!(song.points[at].1.round(), song.points[at - 1].1.round());
    press(&mut h, Key::W);
    assert_eq!(additions(&h), BTreeSet::from([(1, Some(1), Hitsound::Whistle)]));
}

#[test]
fn mapper_06_slider_parts() {
    let scratch = Scratch::new("kittest-slider-parts");
    let (mut h, map) = open(&scratch);
    assert!(!shows(&h, "Step through parts"), "nothing is selected");
    click_song(&mut h, 1000.0);
    assert!(!shows(&h, "Step through parts"), "a circle has no parts");

    click_song(&mut h, 2250.0);
    click(&mut h, "Step through parts");
    assert!(shows(&h, "Head"));
    assert_eq!(lit(&h), only(&h, 2000.0));

    // The first part is an end: the circle before the slider is not selected.
    press(&mut h, Key::ArrowLeft);
    assert!(shows(&h, "Head"));
    press(&mut h, Key::ArrowRight);
    assert!(shows(&h, "Repeat 1 of 2"));
    press(&mut h, Key::ArrowRight);
    assert!(shows(&h, "Repeat 2 of 2"));
    assert_eq!(lit(&h), only(&h, 3000.0));

    press(&mut h, Key::R);
    let clap = BTreeSet::from([(1, Some(2), CLAP)]);
    assert_eq!(additions(&h), clap, "only repeat 2, not the circle at the same time");
    assert!(shows(&h, "00:03.000") && shows(&h, "60%"));
    let states = [0, 1, 2, 3].map(|node| {
        let part = h.state().app.slider_part_at(node).unwrap();
        (part.volume, part.clap)
    });
    assert_eq!(states, [(75, false), (65, false), (60, true), (5, false)]);
    h.input_mut().events.push(egui::Event::PointerGone);
    h.state_mut().view.ms_per_px = 2.0;
    h.state_mut().view.start_ms = 1660.0;
    h.run_steps(3);
    assert_eq!(lit(&h), only(&h, 3000.0));
    super::project_file::shoot(&mut h, "mapper-06");

    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::ArrowRight);
    assert!(shows(&h, "Tail") && shows(&h, "5%"), "the tail is the last part");
    assert_eq!(lit(&h), only(&h, 3500.0));
    press(&mut h, Key::E);
    let both = BTreeSet::from([(1, Some(2), CLAP), (1, Some(3), FINISH)]);
    assert_eq!(additions(&h), both);

    // Each change is one Undo step, and the same part stays lit.
    h.key_press_modifiers(CTRL, Key::Z);
    h.run_steps(2);
    assert_eq!(additions(&h), clap);
    assert!(shows(&h, "Tail"));
    press(&mut h, Key::E);
    assert_eq!(additions(&h), both);

    // Shift and an arrow would add a neighbour to the selection: not while stepping.
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([1]));

    // Esc ends the stepping and keeps the slider; the keys are for the whole slider again.
    press(&mut h, Key::Escape);
    assert!(shows(&h, "Step through parts") && !shows(&h, "Next part"));
    assert_eq!(lit(&h).1, 1, "the whole slider is lit");
    press(&mut h, Key::W);
    let whistles = additions(&h).iter().filter(|(object, _, sound)| *object == 1 && *sound == Hitsound::Whistle).count();
    assert_eq!(whistles, 4);
    press(&mut h, Key::W);
    assert_eq!(additions(&h), both);
    press(&mut h, Key::ArrowRight);
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([2]), "the arrows go to the next object again");

    h.key_press_modifiers(CTRL, Key::S);
    h.run_steps(2);
    settle_jobs(&mut h, "save");
    assert!(h.state().app.error().is_none(), "{:?}", h.state().app.error());
    let saved = fs::read_to_string(&map).unwrap();
    assert!(saved.contains("100,100,2000,2,0,L|240:100,3,140,0|0|8|4,"), "{saved}");
    drop(h);
    assert_eq!(additions(&reopen(&scratch, &map)), both);
}

#[test]
fn a_click_goes_to_that_part_and_the_buttons_do_what_the_keys_do() {
    let scratch = Scratch::new("kittest-slider-parts-mouse");
    let (mut h, _) = open(&scratch);
    // The tail was clicked: the stepping starts there.
    click_song(&mut h, 3500.0);
    click(&mut h, "Step through parts");
    assert!(shows(&h, "Tail"));

    click_song(&mut h, 2500.0);
    assert!(shows(&h, "Repeat 1 of 2"), "a click on another part of the slider goes there");
    assert_eq!(h.state().app.position_ms(), 2500.0);
    click(&mut h, "Clap · R");
    assert_eq!(additions(&h), BTreeSet::from([(1, Some(1), CLAP)]));
    click(&mut h, "Previous part");
    // The button must not keep the keyboard.
    press(&mut h, Key::E);
    assert_eq!(additions(&h), BTreeSet::from([(1, Some(0), FINISH), (1, Some(1), CLAP)]));
    click(&mut h, "Next part");
    press(&mut h, Key::ArrowRight);
    assert!(shows(&h, "Repeat 2 of 2"));

    click(&mut h, "Done");
    assert!(!shows(&h, "Next part"));
    click(&mut h, "Step through parts");
    // Another object ends it.
    click_song(&mut h, 4500.0);
    assert!(!shows(&h, "Next part") && !shows(&h, "Step through parts"));
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([3]));
}
