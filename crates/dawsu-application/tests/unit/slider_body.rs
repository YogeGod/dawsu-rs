use super::*;
use crate::tests::{open, wait};
use dawsu_test_support::{Scratch, wav16};
use std::fs;

#[test]
fn a_slider_body_volume_under_5_percent_becomes_5() {
    let map = concat!(
        "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
        "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
        "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\n",
    );
    let (_fixture, _path, mut app) = open_tick_map("slider-body-volume-floor", map);
    app.command("selectAll");
    let whistle = app.document().unwrap().composer.hitsounds().bodies()[0].whistle();
    app.edit_slider_body_at(0, None, None, whistle, 2).unwrap();

    let hits = app.document().unwrap().composer.hitsounds();
    assert_eq!(hits.bodies()[0].volume(), 5, "typing 2 gives 5");
    let object = hits.bodies()[0].object();
    let head = hits.moments().iter().find(|m| m.place() == Place::SliderNode { object, node: 0 }).expect("the slider has a head");
    assert_eq!(head.volume(), 5, "the head moves with the body and stops at 5");
    assert!(head.hits().all(|lane| head.hit_volume(lane) >= 5));
}

#[test]
fn undoing_a_slider_body_sound_change_removes_the_lane_it_added() {
    let (_fixture, _path, mut app) = open_tick_map("slider-body-undo-lane", TICK_MAP);
    let lanes_before = app.document().unwrap().composer.lanes.clone();
    let set_before = app.slider_body_info(0).unwrap().set;

    assert_eq!(app.toggle_slider_slide_lane(0, SampleSet::Soft).unwrap(), SampleSet::Drum);
    let lanes_after = app.document().unwrap().composer.lanes.clone();
    assert!(lanes_after.len() > lanes_before.len(), "the changed body sound adds its lane: {lanes_after:?}");

    app.command("undo");
    assert_eq!(app.slider_body_info(0).unwrap().set, set_before, "Undo puts the body sound back");
    assert_eq!(app.document().unwrap().composer.lanes, lanes_before, "Undo removes the lane the body sound change added");

    app.command("redo");
    assert_eq!(app.slider_body_info(0).unwrap().set, Some(SampleSet::Drum), "Redo changes the body sound again");
    assert_eq!(app.document().unwrap().composer.lanes, lanes_after, "Redo shows the lane again");

    // A History panel jump back removes it too.
    let at = app.document().unwrap().composer.history.position();
    app.go_to_history(at - 1);
    assert_eq!(app.document().unwrap().composer.lanes, lanes_before, "a History jump back removes the added lane");
    app.go_to_history(at);
    assert_eq!(app.document().unwrap().composer.lanes, lanes_after, "a History jump forward shows it again");
}

#[test]
fn two_body_sound_changes_in_a_row_undo_and_redo_their_own_lanes() {
    let (_fixture, _path, mut app) = open_tick_map("slider-body-undo-two-lanes", TICK_MAP);
    let lanes_start = app.document().unwrap().composer.lanes.clone();

    // Two double-clicks on the bar: Soft -> Drum -> Normal.
    assert_eq!(app.toggle_slider_slide_lane(0, SampleSet::Soft).unwrap(), SampleSet::Drum);
    let lanes_one = app.document().unwrap().composer.lanes.clone();
    assert_eq!(app.toggle_slider_slide_lane(0, SampleSet::Drum).unwrap(), SampleSet::Normal);
    let lanes_two = app.document().unwrap().composer.lanes.clone();
    assert!(lanes_one.len() > lanes_start.len() && lanes_two.len() > lanes_one.len(), "each change adds its lane: {lanes_two:?}");

    app.command("undo");
    assert_eq!(app.document().unwrap().composer.lanes, lanes_one, "the first Undo removes only the second change's lane");
    app.command("undo");
    assert_eq!(app.document().unwrap().composer.lanes, lanes_start, "the second Undo removes the first change's lane");
    assert_eq!(app.slider_body_info(0).unwrap().set, Some(SampleSet::Soft));

    app.command("redo");
    assert_eq!(app.document().unwrap().composer.lanes, lanes_one, "the first Redo shows the first lane again");
    app.command("redo");
    assert_eq!(app.document().unwrap().composer.lanes, lanes_two, "the second Redo shows both lanes again");
    assert_eq!(app.slider_body_info(0).unwrap().set, Some(SampleSet::Normal));
}

#[test]
fn edited_slider_cues_load_and_play_new_slide_whistle_and_tick_samples() {
    let fixture = Scratch::new("slider-preview-cues");
    let path = fixture.path("Slider.osu");
    let map = concat!(
        "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
        "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
        "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\n",
    );
    fs::write(&path, map).unwrap();
    for (name, amplitude) in [
        ("soft-sliderslide.wav", 4096i16),
        ("soft-slidertick.wav", 4096),
        ("drum-sliderslide.wav", 8192),
        ("soft-sliderwhistle.wav", 16384),
        ("normal-sliderwhistle.wav", 4096),
        ("drum-sliderwhistle.wav", 20480),
        ("drum-slidertick.wav", 24576),
    ] {
        fs::write(fixture.path(name), wav16(48_000, 1, &[amplitude])).unwrap();
    }
    let mut app = Application::headless();
    app.shell.preferences.default_samples = fixture.path("defaults");
    open(&mut app, path);
    app.command("selectAll");
    app.edit_slider_body_at(0, Some(SampleSet::Drum), None, true, 80).unwrap();

    let doc = app.document().unwrap();
    let end = doc.composer.hitsounds().bodies()[0].end().ms();
    let cues = app.scheduled_sounds(doc);
    for amplitude in [0.25, 0.5] {
        assert!(
            cues.iter().any(|cue| cue.at_ms == 1000.0 && cue.end_ms == Some(end) && cue.gain == 0.8 && cue.clip.samples == [amplitude]),
            "missing {amplitude} loop"
        );
    }
    assert!(cues.iter().any(|cue| cue.at_ms > 1000.0 && cue.end_ms.is_none() && cue.clip.samples == [0.75]), "missing changed tick");

    for (choice, amplitude) in [(Some(SampleSet::Normal), 0.125), (None, 0.625)] {
        app.edit_slider_body_at(0, None, Some(choice), true, 80).unwrap();
        let doc = app.document().unwrap();
        assert_eq!(doc.composer.hitsounds().bodies()[0].whistle_set(), choice);
        assert!(
            app.scheduled_sounds(doc).iter().any(|cue| cue.at_ms == 1000.0 && cue.end_ms == Some(end) && cue.gain == 0.8 && cue.clip.samples == [amplitude])
        );
    }
    app.command("undo");
    let choice = app.document().unwrap().composer.hitsounds().bodies()[0].whistle_set();
    assert_eq!(choice, Some(SampleSet::Normal));
}

#[test]
fn slider_body_info_direct_edit_bounds_check_and_uncached_audition() {
    let fixture = Scratch::new("slider-body-direct-edit");
    let path = fixture.path("Slider.osu");
    let map = concat!(
        "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
        "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
        "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\n",
    );
    fs::write(&path, map).unwrap();
    fs::write(fixture.path("soft-sliderwhistle.wav"), wav16(48_000, 1, &[8192])).unwrap();

    let mut app = Application::headless();
    app.shell.preferences.default_samples = fixture.path("defaults");
    open(&mut app, path);

    assert_eq!(app.slider_body_for_object(0), Some(0));
    assert_eq!(app.slider_body_for_object(99), None);
    let info = app.slider_body_info(0).expect("slider body 0");
    assert_eq!(info.object, 0);
    assert_eq!(info.volume, 60);
    assert!(!info.whistle);
    assert!(!info.tick_times_ms.is_empty());

    // Bounds check returns Err instead of panicking.
    assert!(app.edit_slider_body_at(99, None, None, false, 60).is_err());

    // Direct edit without selection succeeds.
    app.edit_slider_body_at(0, Some(SampleSet::Drum), Some(Some(SampleSet::Soft)), true, 75).unwrap();
    let after = app.slider_body_info(0).unwrap();
    assert_eq!(after.set, Some(SampleSet::Drum));
    assert!(after.whistle);
    assert_eq!(after.whistle_set, Some(SampleSet::Soft));
    assert_eq!(after.volume, 75);

    // Audition decodes an uncached whistle clip cleanly without error.
    app.audition_slider_body(0, SliderBodyPreview::Whistle).unwrap();
    assert!(app.audition_slider_body(99, SliderBodyPreview::Slide).is_err());
}

#[test]
fn slider_lane_toggles_and_custom_tick_greenline_override_round_trip() {
    let (_fixture, _path, mut app) = open_tick_map("slider-lanes-and-tick-override", TICK_MAP);

    // Toggle slide lane: Soft -> Drum (cycling since already Soft), Undo restores Soft.
    assert_eq!(app.toggle_slider_slide_lane(0, SampleSet::Soft).unwrap(), SampleSet::Drum);
    assert_eq!(app.slider_body_info(0).unwrap().set, Some(SampleSet::Drum));
    app.command("undo");
    assert_eq!(app.slider_body_info(0).unwrap().set, Some(SampleSet::Soft));

    // Toggle whistle lane ON then OFF.
    assert!(app.toggle_slider_whistle_lane(0, SampleSet::Normal).unwrap());
    assert!(app.slider_body_info(0).unwrap().whistle);
    assert_eq!(app.slider_body_info(0).unwrap().whistle_set, Some(SampleSet::Normal));
    assert!(!app.toggle_slider_whistle_lane(0, SampleSet::Normal).unwrap());
    assert!(!app.slider_body_info(0).unwrap().whistle);

    // Custom +5 ms green-line tick override marks beatmap dirty and supports Undo/Redo.
    let tick_ms = app.slider_body_info(0).unwrap().tick_times_ms[0];
    assert_eq!(app.slider_tick_override_at(tick_ms), None);
    app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
    assert!(app.has_dirty_beatmap(), "custom tick override must mark beatmap dirty");
    assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)));
    app.command("undo");
    assert_eq!(app.slider_tick_override_at(tick_ms), None, "Undo must revert custom tick override");
    app.command("redo");
    assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)), "Redo must restore custom tick override");
    app.set_slider_tick_override(0, tick_ms, None).unwrap();
    assert_eq!(app.slider_tick_override_at(tick_ms), None);

    // A History panel jump undoes and redoes the override like Undo and Redo do.
    app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
    let at = app.document().unwrap().composer.history.position();
    app.go_to_history(at - 1);
    assert_eq!(app.slider_tick_override_at(tick_ms), None, "History jump back must revert the tick override");
    app.go_to_history(at);
    assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)), "History jump forward must restore it");

    // An undone override whose redo branch is replaced by another edit never comes back.
    app.command("undo");
    assert_eq!(app.slider_tick_override_at(tick_ms), None);
    app.toggle_slider_slide_lane(0, SampleSet::Normal).unwrap();
    app.command("undo");
    app.command("redo");
    assert_eq!(app.slider_tick_override_at(tick_ms), None, "an unrelated redo must not put the dropped override back");
}

#[test]
fn clearing_a_saved_tick_override_removes_its_green_lines_from_the_osu() {
    let (_fixture, path, mut app) = open_tick_map("slider-tick-override-after-save", TICK_MAP);
    let custom_lines = |path: &std::path::Path| {
        let text = fs::read_to_string(path).unwrap();
        let timing = text.split("[TimingPoints]").nth(1).unwrap().split("\n\n").next().unwrap().to_owned();
        timing.lines().filter(|l| l.split(',').nth(4).and_then(|i| i.trim().parse::<i32>().ok()).is_some_and(|i| i >= 2)).count()
    };

    let tick_ms = app.slider_body_info(0).unwrap().tick_times_ms[0];
    app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
    save_now(&mut app);
    assert_eq!(custom_lines(&path), 1, "the saved .osu holds the override line");

    app.set_slider_tick_override(0, tick_ms, None).unwrap();
    assert_eq!(app.slider_tick_override_at(tick_ms), None, "clearing after Save removes the override");
    save_now(&mut app);
    assert_eq!(custom_lines(&path), 0, "the next Save leaves no override line in the .osu");
}

const TICK_MAP: &str = concat!(
    "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
    "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
    "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n",
);

/// [`TICK_MAP`] with the mapper's own green lines at its tick: SV, kiai and custom index 2.
const MAPPER_SV_MAP: &str = concat!(
    "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
    "[TimingPoints]\n0,500,4,2,1,60,1,0\n1500,-50,4,3,2,60,0,1\n1505,-100,4,2,1,60,0,0\n\n[HitObjects]\n",
    "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n",
);

fn open_tick_map(name: &str, map: &str) -> (Scratch, std::path::PathBuf, Application) {
    let fixture = Scratch::new(name);
    let path = fixture.path("TickUndo.osu");
    fs::write(&path, map).unwrap();
    let mut app = Application::headless();
    app.shell.preferences.default_samples = fixture.path("defaults");
    open(&mut app, path.clone());
    (fixture, path, app)
}

fn save_now(app: &mut Application) {
    app.save();
    wait(app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        wait(app);
    }
    assert!(app.shell.error.is_none() && !app.is_dirty(), "{:?}", app.shell.error);
}

fn osu_text(app: &Application) -> String {
    String::from_utf8(app.document().unwrap().file.to_bytes()).unwrap()
}

fn hit_object_lines(text: &str) -> Vec<String> {
    text.split("[HitObjects]").nth(1).unwrap().lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

#[test]
fn tick_sample_undo_and_redo_keep_working_after_a_save() {
    let (_fixture, path, mut app) = open_tick_map("tick-undo-after-save", TICK_MAP);
    let tick_ms = app.slider_body_info(0).unwrap().tick_times_ms[0];

    app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
    save_now(&mut app);
    app.command("undo");
    assert_eq!(app.slider_tick_override_at(tick_ms), None, "Undo after Save removes the tick sample");
    assert!(app.is_dirty(), "the undone tick sample is an unsaved change");
    save_now(&mut app);
    assert!(!fs::read_to_string(&path).unwrap().contains(",4,3,2,"), "the undone tick line is gone from the .osu");
    app.command("redo");
    assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)), "Redo after Save puts it back");

    // Clearing after a Save can be undone too.
    save_now(&mut app);
    app.set_slider_tick_override(0, tick_ms, None).unwrap();
    save_now(&mut app);
    app.command("undo");
    assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)), "Undo after Save brings a cleared tick sample back");
}

#[test]
fn undoing_a_tick_sample_after_a_save_keeps_what_the_save_wrote() {
    let (_fixture, path, mut app) = open_tick_map("tick-undo-keeps-save", TICK_MAP);
    let tick_ms = app.slider_body_info(0).unwrap().tick_times_ms[0];
    assert!(app.toggle_slider_whistle_lane(0, SampleSet::Normal).unwrap());
    app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
    save_now(&mut app);
    let saved = hit_object_lines(&fs::read_to_string(&path).unwrap());
    assert_ne!(saved, hit_object_lines(TICK_MAP), "the Save wrote the slider whistle");

    app.command("undo");
    assert_eq!(app.slider_tick_override_at(tick_ms), None);
    assert_eq!(hit_object_lines(&osu_text(&app)), saved, "Undo of the tick sample must not roll back what Save wrote");
}

#[test]
fn switching_a_saved_tick_to_the_slider_set_can_be_undone() {
    let (_fixture, _path, mut app) = open_tick_map("tick-native-set-undo", TICK_MAP);
    let tick_ms = app.slider_body_info(0).unwrap().tick_times_ms[0];
    let set_before = app.slider_body_info(0).unwrap().set;
    app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
    save_now(&mut app);
    app.set_slider_tick_native_set(0, tick_ms, SampleSet::Normal).unwrap();
    assert_eq!(app.slider_tick_override_at(tick_ms), None);
    assert_eq!(app.slider_body_info(0).unwrap().set, Some(SampleSet::Normal));
    save_now(&mut app);
    app.command("undo");
    assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)), "Undo brings the tick sample back");
    assert_eq!(app.slider_body_info(0).unwrap().set, set_before, "Undo restores the slider's own set");
}

#[test]
fn another_slide_set_for_several_sliders_keeps_automatic_whistles_automatic() {
    let map = format!("{TICK_MAP}100,100,3000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n100,100,5000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n");
    let (_fixture, _path, mut app) = open_tick_map("slide-batch-whistles", &map);
    app.set_slider_bodies_whistle_batch(&[0, 1], true, None).unwrap();
    // The third slider's whistle is set to Soft by hand.
    app.edit_slider_body_at(2, None, Some(Some(SampleSet::Soft)), true, 60).unwrap();
    let whistle_sets = |app: &Application| [0, 1, 2].map(|i| app.slider_body_info(i).unwrap().whistle_set);
    assert_eq!(whistle_sets(&app), [None, None, Some(SampleSet::Soft)]);

    app.set_slider_bodies_slide_batch(&[0, 1, 2], SampleSet::Drum).unwrap();

    assert!([0, 1, 2].iter().all(|&i| app.slider_body_info(i).unwrap().set == Some(SampleSet::Drum)));
    assert_eq!(whistle_sets(&app), [None, None, Some(SampleSet::Soft)], "Auto stays Auto, and a whistle set by hand stays");
    let played = [0, 1, 2].map(|i| app.slider_body_info(i).unwrap().whistle_label);
    assert!(played[0].starts_with("drum-") && played[1].starts_with("drum-") && played[2].starts_with("soft-"), "{played:?}");
}

#[test]
fn switching_a_tick_to_another_slider_set_plays_and_shows_the_new_slide() {
    let (fixture, _path, mut app) = open_tick_map("tick-native-set-slide", TICK_MAP);
    let tick_ms = app.slider_body_info(0).unwrap().tick_times_ms[0];
    app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
    let lanes_before = app.document().unwrap().composer.lanes.clone();
    let mut wave = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
    wave.extend(8192i16.to_le_bytes());
    fs::create_dir_all(fixture.path("defaults")).unwrap();
    fs::write(fixture.path("defaults").join("normal-sliderslide.wav"), wave).unwrap();

    app.set_slider_tick_native_set(0, tick_ms, SampleSet::Normal).unwrap();

    let doc = app.document().unwrap();
    let slide = doc.composer.hitsounds().bodies()[0].slide().clone();
    assert!(doc.composer.lanes.contains(&slide), "the Normal slide has a lane: {:?}", doc.composer.lanes);
    let cues = app.scheduled_sounds(doc);
    assert!(cues.iter().any(|cue| cue.at_ms == 1000.0 && cue.end_ms.is_some() && cue.clip.samples == [0.25]), "the Normal slide plays");

    app.command("undo");
    assert_eq!(app.document().unwrap().composer.lanes, lanes_before, "Undo takes the lane away");
    assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)), "Undo brings the tick sample back");
}

fn timing_lines(text: &str) -> Vec<String> {
    let section = text.split("[TimingPoints]").nth(1).unwrap().split("[HitObjects]").next().unwrap();
    section.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

#[test]
fn undoing_a_tick_sample_after_a_save_that_wrote_a_green_line_keeps_that_line() {
    let (_fixture, path, mut app) = open_tick_map("tick-undo-keeps-save-volume", TICK_MAP);
    let tick_ms = app.slider_body_info(0).unwrap().tick_times_ms[0];
    let whistle = app.slider_body_info(0).unwrap().whistle;
    app.edit_slider_body_at(0, None, None, whistle, 80).unwrap();
    save_now(&mut app);
    let volume_only = timing_lines(&fs::read_to_string(&path).unwrap());
    assert!(volume_only.iter().any(|line| line.starts_with("1000,") && line.contains(",80,")), "the Save wrote the body volume line: {volume_only:?}");
    app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
    save_now(&mut app);
    app.command("undo");
    assert_eq!(app.slider_tick_override_at(tick_ms), None);
    save_now(&mut app);
    assert_eq!(timing_lines(&fs::read_to_string(&path).unwrap()), volume_only, "Undo removes only the tick sample, never the Save's volume line");
}

#[test]
fn a_mapper_line_1_ms_after_a_tick_sample_does_not_hide_it() {
    let map = concat!(
        "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
        "[TimingPoints]\n0,500,4,2,1,60,1,0\n1501,-100,4,2,1,70,0,0\n\n[HitObjects]\n",
        "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n",
    );
    let (_fixture, _path, mut app) = open_tick_map("tick-mapper-line-1ms-after", map);
    let before = osu_text(&app);
    app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 2))).unwrap();
    assert_eq!(app.slider_tick_override_at(1500.0), Some((SampleSet::Drum, 2)));
    app.command("undo");
    assert_eq!(osu_text(&app), before);
}

#[test]
fn a_tick_sample_beside_a_mappers_sv_line_at_the_same_time_can_be_undone() {
    let (_fixture, _path, mut app) = open_tick_map("tick-beside-mapper-sv", MAPPER_SV_MAP);
    let before = osu_text(&app);
    app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 3))).unwrap();
    assert_eq!(app.slider_tick_override_at(1500.0), Some((SampleSet::Drum, 3)), "the later line at the same time plays, as in osu!");
    app.command("undo");
    assert_eq!(osu_text(&app), before, "Undo removes dawsu!'s tick line and keeps the mapper's SV line");
}

#[test]
fn a_mappers_tick_green_line_with_sv_or_kiai_is_never_removed() {
    let (_fixture, _path, mut app) = open_tick_map("tick-mapper-line-kept", MAPPER_SV_MAP);
    assert!(app.slider_body_info(0).unwrap().tick_times_ms.iter().any(|&t| (t - 1500.0).abs() < 1.0));
    let before = osu_text(&app);
    let position = app.document().unwrap().composer.history.position();

    app.set_slider_tick_override(0, 1500.0, None).unwrap();
    assert_eq!(osu_text(&app), before, "clearing must keep the mapper's SV and kiai lines byte-identical");
    assert_eq!(app.document().unwrap().composer.history.position(), position, "a clear that removes nothing adds no History step");
    assert!(!app.is_dirty());

    app.set_slider_tick_native_set(0, 1500.0, SampleSet::Normal).unwrap();
    assert!(osu_text(&app).contains("1500,-50,4,3,2,60,0,1") && osu_text(&app).contains("1505,-100,4,2,1,60,0,0"));
}

#[test]
fn a_mappers_index_2_line_at_a_tick_is_not_shown_or_auditioned_as_a_custom_tick() {
    let (_fixture, _path, mut app) = open_tick_map("tick-mapper-line-not-custom", MAPPER_SV_MAP);
    let tick_ms = *app.slider_body_info(0).unwrap().tick_times_ms.iter().find(|&&t| (t - 1500.0).abs() < 1.0).expect("a tick at 1500 ms");

    // Display: neither the Inspector nor the SliderSamples lanes call the mapper's line custom.
    assert_eq!(app.slider_tick_override_at(tick_ms), None, "the mapper's SV/kiai line is not a dawsu! tick sample");
    assert!(app.slider_drawer_snapshot().tick_overrides.is_empty(), "the lanes show no custom tick for the mapper's line");

    // Audition plays the slider's own (soft) tick, never the mapper's drum-slidertick2 line.
    let loaded_before: Vec<SampleIdentity> = app.playback.samples.keys().cloned().collect();
    app.audition_slider_tick_at(0, tick_ms).unwrap();
    let drum_tick_loaded =
        app.playback.samples.keys().any(|id| {
            !loaded_before.contains(id) && matches!(id, SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Slider(SliderSound::Tick), .. })
        });
    assert!(!drum_tick_loaded, "audition must not play the mapper's line as a custom tick");

    // A tick sample dawsu! writes at the same tick is shown as custom.
    app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Soft, 3))).unwrap();
    assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Soft, 3)));
    let snapshot = app.slider_drawer_snapshot();
    assert_eq!(snapshot.tick_overrides.get(&(tick_ms.round() as i64)), Some(&(SampleSet::Soft, 3)));
    assert_eq!(snapshot.tick_overrides.len(), 1, "only dawsu!'s tick sample is listed");
}

#[test]
fn clearing_a_tick_sample_keeps_a_mapper_line_right_after_it() {
    let map = concat!(
        "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
        "[TimingPoints]\n0,500,4,2,1,60,1,0\n1504,-50,4,2,1,60,0,1\n\n[HitObjects]\n",
        "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n",
    );
    let (_fixture, _path, mut app) = open_tick_map("tick-mapper-line-after", map);
    let before = osu_text(&app);
    app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 2))).unwrap();
    save_now(&mut app);
    app.set_slider_tick_override(0, 1500.0, None).unwrap();
    assert_eq!(app.slider_tick_override_at(1500.0), None);
    assert_eq!(osu_text(&app), before, "only dawsu!'s own tick line goes; the mapper's SV/kiai line 4 ms later stays");
}
