use super::*;
use crate::tests::open;
use dawsu_editor_composer::HitKey;
use dawsu_test_support::Scratch;

// New combo at 1000 (1) and 1500 (2), new combo at 2000 (1), a slider at 3000 (2).
const MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nMode:0\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,5,0,0:0:0:0:\r\n256,192,1500,1,0,0:0:0:0:\r\n256,192,2000,5,0,0:0:0:0:\r\n100,100,3000,2,0,L|200:100,1,140\r\n";

fn opened(name: &str) -> (Scratch, Application) {
    let scratch = Scratch::new(name);
    let path = scratch.path("map.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut app = Application::headless();
    open(&mut app, path);
    assert!(app.document().is_some(), "{:?}", app.shell.error);
    (scratch, app)
}

/// Selects one hit on each moment at these times.
fn select_at(app: &mut Application, times: &[f64]) {
    let document = app.doc_session.document.as_mut().unwrap();
    let keys: Vec<HitKey> = document
        .composer
        .hitsounds()
        .moments()
        .iter()
        .enumerate()
        .filter(|(_, moment)| times.contains(&moment.time().ms()))
        .filter_map(|(index, moment)| moment.hits().next().map(|lane| HitKey { moment: index, lane: lane.clone() }))
        .collect();
    assert_eq!(keys.len(), times.len(), "a hit at each time");
    document.composer.selected.replace(keys);
}

#[test]
fn formats_several_one_and_no_combo_numbers() {
    assert_eq!(modding_timestamp(42_123.0, &[1, 2]), "00:42:123 (1,2) -");
    assert_eq!(modding_timestamp(62_005.7, &[3]), "01:02:005 (3) -");
    assert_eq!(modding_timestamp(29_582.0, &[]), "00:29:582 -");
    assert_eq!(modding_timestamp(-5.0, &[]), "00:00:000 -");
}

#[test]
fn the_selection_lists_its_objects_combo_numbers_in_time_order() {
    let (_scratch, mut app) = opened("modding-stamp-order");
    assert_eq!(selection_timestamp(&app), None, "nothing selected");
    select_at(&mut app, &[2000.0, 1500.0, 1000.0]);
    assert_eq!(selection_timestamp(&app).as_deref(), Some("00:01:000 (1,2,1) -"));
    select_at(&mut app, &[1500.0]);
    assert_eq!(selection_timestamp(&app).as_deref(), Some("00:01:500 (2) -"));
}

#[test]
fn a_slider_selected_at_head_and_tail_counts_once() {
    let (_scratch, mut app) = opened("modding-stamp-slider");
    let tail = app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.time().ms()).fold(0.0, f64::max);
    assert!(tail > 3000.0, "the slider has a tail moment");
    select_at(&mut app, &[3000.0, tail]);
    assert_eq!(selection_timestamp(&app).as_deref(), Some("00:03:000 (2) -"));
    select_at(&mut app, &[tail]);
    assert_eq!(selection_timestamp(&app).as_deref(), Some("00:03:000 (2) -"), "a tail alone stamps the slider's start");
}
