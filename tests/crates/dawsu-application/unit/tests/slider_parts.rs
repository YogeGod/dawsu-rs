//! W, E and R on one part of a slider: the parts are told apart by the slider and its node, never by
//! their time.

use super::*;
use dawsu_hitsounding::Place;
use std::collections::BTreeSet;

const HEADER: &str = "osu file format v14\r\n\r\n[General]\r\nMode: 0\r\nSampleSet: Soft\r\n\r\n[Metadata]\r\nTitle:Parts\r\nArtist:Example\r\nCreator:Mapper\r\nVersion:Hard\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:2\r\n\r\n";
const LINE: &str = "0,500,4,2,0,80,1,0\r\n";
/// Two repeats: head 2000, repeats 2500 and 3000, tail 3500.
const SLIDER: &str = "100,100,2000,2,0,L|240:100,3,140,0|0|0|0,0:0|0:0|0:0|0:0,0:0:0:0:";

fn start(scratch: &Scratch, timing: &str, objects: &[&str]) -> (Application, PathBuf) {
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("Example - Parts (Mapper) [Hard].osu");
    std::fs::write(&map, format!("{HEADER}[TimingPoints]\r\n{timing}\r\n[HitObjects]\r\n{}\r\n", objects.join("\r\n"))).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map.clone());
    (app, map)
}

/// Every moment's part, sounds and volumes: (object, node, sounds with their volume).
type Parts = Vec<(usize, Option<usize>, Vec<(SampleIdentity, i32)>)>;

fn parts(app: &Application) -> Parts {
    let document = app.document().unwrap();
    let objects = document.file.hit_objects();
    let mut out: Parts = document
        .composer
        .hitsounds()
        .moments()
        .iter()
        .map(|moment| {
            let (object, node) = match moment.place() {
                Place::Circle(object) | Place::SpinnerEnd(object) => (object, None),
                Place::SliderNode { object, node } => (object, Some(node)),
                Place::NoObject => panic!("every hit has its object"),
            };
            let index = objects.iter().position(|o| o.line() == object.line()).unwrap();
            (index, node, moment.hits().map(|lane| (lane.clone(), moment.hit_volume(lane))).collect())
        })
        .collect();
    out.sort_by_key(|part| (part.0, part.1));
    out
}

/// The places whose sounds or volumes are not the same in both.
fn changed(before: &Parts, after: &Parts) -> Vec<(usize, Option<usize>)> {
    assert_eq!(before.len(), after.len());
    before.iter().zip(after).filter(|(a, b)| a != b).map(|(a, _)| (a.0, a.1)).collect()
}

fn names(app: &mut Application) -> Vec<String> {
    app.go_to_slider_part(0).unwrap();
    let mut names = vec![app.slider_part().unwrap().name()];
    loop {
        app.step_slider_part(1).unwrap();
        let name = app.slider_part().unwrap().name();
        if names.last() == Some(&name) {
            return names;
        }
        names.push(name);
    }
}

#[test]
fn the_parts_are_the_head_the_real_repeats_and_the_tail() {
    let scratch = Scratch::new("slider-parts-names");
    let plain = "100,100,1000,2,0,L|240:100,1,140";
    let (mut app, _) = start(&scratch, LINE, &[plain, SLIDER, "300,300,5000,1,0,0:0:0:0:"]);
    app.select_song_object(0, false);
    assert!(app.can_step_slider_parts() && app.slider_part().is_none());
    // The ticks at 1250, 2250, 2750 and 3250 are not parts.
    assert_eq!(names(&mut app), ["Head", "Tail"]);
    app.select_song_object(1, false);
    assert!(app.slider_part().is_none(), "another object ends the stepping");
    assert_eq!(names(&mut app), ["Head", "Repeat 1 of 2", "Repeat 2 of 2", "Tail"]);
    app.go_to_slider_part(0);
    app.step_slider_part(-1);
    assert_eq!(app.slider_part().unwrap().node, 0);
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([1]));

    app.select_song_object(0, true);
    assert!(!app.can_step_slider_parts() && app.slider_part().is_none(), "two sliders");
    app.select_song_object(2, false);
    assert!(!app.can_step_slider_parts() && app.go_to_slider_part(0).is_none(), "a circle");
}

#[test]
fn a_sound_goes_on_that_part_only_and_each_one_is_an_undo_step() {
    let scratch = Scratch::new("slider-parts-undo");
    // A circle and another slider's head stand at the time of repeat 2.
    let (mut app, _) = start(&scratch, LINE, &[SLIDER, "300,300,3000,1,0,0:0:0:0:", "50,50,3000,2,0,L|190:50,1,140"]);
    app.select_song_object(0, false);
    let start = parts(&app);
    app.go_to_slider_part(2);
    assert!(app.toggle_song_objects_addition(Hitsound::Clap));
    let clap = parts(&app);
    assert_eq!(changed(&start, &clap), [(0, Some(2))]);
    assert!(app.slider_part().unwrap().clap);
    app.step_slider_part(1);
    assert!(app.toggle_song_objects_addition(Hitsound::Finish));
    let both = parts(&app);
    assert_eq!(changed(&clap, &both), [(0, Some(3))]);

    app.command("undo");
    assert_eq!(parts(&app), clap);
    app.command("undo");
    assert_eq!(parts(&app), start);
    app.command("redo");
    app.command("redo");
    assert_eq!(parts(&app), both);

    // Off again, on that part only.
    app.go_to_slider_part(2);
    assert!(app.toggle_song_objects_addition(Hitsound::Clap));
    assert_eq!(changed(&start, &parts(&app)), [(0, Some(3))]);

    app.end_slider_parts();
    assert!(app.toggle_song_objects_addition(Hitsound::Clap));
    assert_eq!(changed(&start, &parts(&app)), [(0, Some(0)), (0, Some(1)), (0, Some(2)), (0, Some(3))], "the whole slider again");
}

#[test]
fn two_parts_in_the_same_millisecond_are_two_parts() {
    let scratch = Scratch::new("slider-parts-rounded");
    // A very short slider: 2000, 2000.36 and 2000.71 ms, with a circle at 2000 ms.
    let (mut app, map) = start(&scratch, LINE, &["300,300,2000,1,0,0:0:0:0:", "100,100,2000,2,0,L|240:100,2,0.1,0|0|0,0:0|0:0|0:0,0:0:0:0:"]);
    let start = parts(&app);
    app.select_song_object(1, false);
    let times: Vec<f64> = (0..3).map(|node| app.go_to_slider_part(node).unwrap()).collect();
    assert!(times[0] < times[1] && times[0].round() == times[1].round(), "{times:?}");
    app.go_to_slider_part(1);
    assert!(app.toggle_song_objects_addition(Hitsound::Clap));
    let edited = parts(&app);
    assert_eq!(changed(&start, &edited), [(1, Some(1))]);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(parts(&reopen(&app, &map)), edited);
}

#[test]
fn a_refused_repeat_volume_leaves_the_entire_slider_line_intact() {
    use dawsu_hitsounding::{Compiled, MomentId, Placement, ProblemKind, compile};
    let scratch = Scratch::new("slider-parts-long-entry");
    let slider = SLIDER.replace("0:0|0:0|0:0|0:0", "0:0|0:0|2:0:3:40|0:0");
    let (mut app, _) = start(&scratch, LINE, &[&slider]);
    app.set_default_hitsound_mode(false);
    app.select_song_object(0, false);
    app.go_to_slider_part(2).unwrap();
    assert_eq!(app.slider_part().unwrap().volume, 40);
    assert!(app.toggle_song_objects_addition(Hitsound::Clap));
    let doc = app.document().unwrap();
    let mut hits = doc.composer.hitsounds().clone();
    let repeat = hits.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 2, .. })).unwrap();
    // A green line cannot override a volume stored in the repeat's own entry.
    hits.set_volume(MomentId(repeat), 90);
    let Compiled::Done { file, problems } = compile(&doc.file, &hits, Placement::GreenLines, &|| false, &mut |_, _| {}) else { panic!("cancelled") };
    assert_eq!(problems.iter().map(|p| &p.kind).collect::<Vec<_>>(), [&ProblemKind::LineRefused]);
    assert!(file.change_summary().is_empty());
}

#[test]
fn a_part_that_osu_cannot_play_alone_does_not_change_its_neighbours() {
    let scratch = Scratch::new("slider-parts-refused");
    // The head and repeat 1 read the same timing line, so repeat 1 cannot have an index of its own.
    let (mut app, map) =
        start(&scratch, "0,500,4,2,1,80,1,0\r\n", &["100,100,2000,2,0,L|240:100,2,0.1,0|0|0,0:0|0:0|0:0,0:0:0:0:", "300,300,4000,1,0,0:0:0:0:"]);
    app.set_default_hitsound_mode(true);
    let start = parts(&app);
    app.select_song_object(0, false);
    app.go_to_slider_part(1);
    assert!(app.toggle_song_objects_addition(Hitsound::Clap));
    let edited = parts(&app);
    assert_eq!(changed(&start, &edited), [(0, Some(1))]);
    save_through_summary(&mut app, scratch.path("backups"));
    let saved = std::fs::read_to_string(&map).unwrap();
    assert!(saved.contains("\r\n300,300,4000,1,0,0:0:0:0:\r\n"), "{saved}");
    let again = parts(&reopen(&app, &map));
    assert_eq!(changed(&edited, &again), [], "{saved}");
}

#[test]
fn save_and_reopen_keep_each_part_the_quiet_tail_the_ticks_and_the_other_lines() {
    let scratch = Scratch::new("slider-parts-save");
    let timing = format!("{LINE}3500,-100,4,2,0,5,0,0\r\n4000,-100,4,2,0,80,0,0\r\n");
    let others = ["100,100,1000,1,0,0:0:0:0:", "300,300,3000,1,0,0:0:0:0:", "50,50,4000,2,0,L|190:50,1,140"];
    let (mut app, map) = start(&scratch, &timing, &[others[0], SLIDER, others[1], others[2]]);
    let ticks = |app: &Application| app.document().unwrap().composer.hitsounds().bodies().iter().map(|b| (b.ticks().to_vec(), b.volume())).collect::<Vec<_>>();
    let ticks_before = ticks(&app);
    assert!(ticks_before.iter().all(|(ticks, _)| !ticks.is_empty()), "{ticks_before:?}");
    app.select_song_object(1, false);
    app.go_to_slider_part(2);
    assert!(app.toggle_song_objects_addition(Hitsound::Clap));
    app.go_to_slider_part(3);
    assert_eq!(app.slider_part().unwrap().volume, 5);
    assert!(app.toggle_song_objects_addition(Hitsound::Finish));
    assert_eq!(app.slider_part().unwrap().volume, 5);
    let edited = parts(&app);

    save_through_summary(&mut app, scratch.path("backups"));
    let bytes = std::fs::read(&map).unwrap();
    let saved = String::from_utf8(bytes.clone()).unwrap();
    assert!(saved.contains(&SLIDER.replace("0|0|0|0,0:0|0:0|0:0|0:0", "0|0|8|4,0:0|0:0|2:0|2:0")), "{saved}");
    assert!(saved.contains(&format!("[TimingPoints]\r\n{timing}")), "{saved}");
    assert!(others.iter().all(|line| saved.contains(&format!("\r\n{line}\r\n"))), "{saved}");

    let mut again = reopen(&app, &map);
    assert_eq!(parts(&again), edited);
    assert_eq!(ticks(&again), ticks_before);
    save_through_summary(&mut again, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), bytes, "an unchanged Save writes the same file");
}
