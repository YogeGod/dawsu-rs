//! What dawsu! stored about a map follows it when osu! saves the map. Opening stores nothing, and
//! what osu! changed stays as osu! saved it.

use super::drum_round_trip::{KICK, RIDE, SNARE, fixture, voices};
use super::*;
use crate::tests::{forget_circle_times, later_part_moved_in_osu, moved_in_osu};
use dawsu_foundation::digest::sha256_hex;
use std::fs;

/// Five layered or remapped hits: enough to say by how much the whole map moved.
const CLICKS: &str = "1000,Snare,100\n1500,Ride Bow,70\n2500,Snare,35\n2500,Ride Bow,70\n3000,Kick R,80\n3000,Snare,40\n3500,Kick R,60\n3500,Ride Bow,30";
const AWAY: &str = "300,50,9000,1,0,0:0:0:0:\n";

type Voices = Vec<(i64, String, i32)>;

fn cold(scratch: &Scratch, path: &Path) -> Application {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.to_path_buf());
    app
}

/// The map as a dawsu! that knows nothing about it reads it.
fn as_osu_saved(scratch: &Scratch, path: &Path) -> Voices {
    let mut app = Application::headless_with_projects(scratch.path("unrelated"));
    open(&mut app, path.to_path_buf());
    voices(&app)
}

fn before(voices: Voices, time: i64) -> Voices {
    voices.into_iter().filter(|voice| voice.0 < time).collect()
}

fn at(voices: &Voices, time: i64) -> Voices {
    voices.iter().filter(|voice| voice.0 == time).cloned().collect()
}

/// `clicks` drawn and saved, with dawsu! closed again: the map and the hits as drawn.
fn saved(scratch: &Scratch, clicks: &str) -> (PathBuf, Voices) {
    let (mut app, path) = fixture(scratch, clicks, false);
    let expected = voices(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    drop(app);
    assert_eq!(voices(&cold(scratch, &path)), expected, "nothing changed, everything is there");
    (path, expected)
}

pub(super) fn in_osu(path: &Path, change: impl FnOnce(String) -> String) {
    let text = fs::read_to_string(path).unwrap();
    let changed = change(text.clone());
    assert_ne!(text, changed);
    fs::write(path, changed).unwrap();
}

fn line_at(text: &str, time: i64) -> String {
    let start = format!("256,192,{time},");
    let mut lines = text.split_inclusive('\n').filter(|line| line.starts_with(&start));
    let line = lines.next().unwrap_or_else(|| panic!("no circle at {time}: {text}"));
    assert!(lines.next().is_none(), "two circles at {time}");
    line.to_owned()
}

/// The hit at `time` one percent louder or quieter, as a volume change in osu! writes it.
pub(super) fn other_volume(text: String, time: i64) -> String {
    let line = line_at(&text, time);
    let mut parts: Vec<_> = line.trim_end().split(':').map(str::to_owned).collect();
    let volume: i32 = parts[3].parse().unwrap();
    parts[3] = if volume > 50 { volume - 1 } else { volume + 1 }.to_string();
    text.replace(&line, &format!("{}\r\n", parts.join(":")))
}

fn files_in(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(files_in(&path));
        } else {
            let bytes = fs::read(&path).unwrap();
            files.push((path, bytes));
        }
    }
    files.sort();
    files
}

fn session_file(scratch: &Scratch, path: &Path) -> PathBuf {
    project::Project::files(&scratch.path("data/projects"), &path.canonicalize().unwrap())[0].clone()
}

/// The kept pairs whose map is `map`, as the session each one holds.
fn kept_pairs(scratch: &Scratch, map: &[u8]) -> Vec<serde_json::Value> {
    let Ok(pairs) = fs::read_dir(scratch.path("data/projects/source-moments")) else { return Vec::new() };
    pairs
        .flatten()
        .filter(|pair| fs::read(pair.path().join("map.osu")).is_ok_and(|bytes| bytes == map))
        .map(|pair| serde_json::from_slice(&fs::read(pair.path().join("project.json")).unwrap()).unwrap())
        .collect()
}

/// How many sounds the hits of `record`, out of a kept pair, were layered from. All are kept with
/// it: nothing in the map names those files any more.
fn kept_sounds(scratch: &Scratch, record: &serde_json::Value) -> usize {
    let moments = record["moments"].as_array().unwrap();
    let sounds: Vec<_> = moments.iter().flat_map(|moment| moment["sources"].as_array().unwrap()).collect();
    for sound in &sounds {
        let digest = sound["digest"].as_str().unwrap();
        let bytes = fs::read(scratch.path("data/projects/source-moments").join(digest)).unwrap_or_else(|error| panic!("{sound}: {error}"));
        assert_eq!(sha256_hex(&bytes), digest);
    }
    sounds.len()
}

fn says(app: &Application, text: &str) -> bool {
    app.warnings().iter().any(|warning| warning.contains(text))
}

#[test]
fn layers_stay_when_osu_adds_a_far_circle() {
    let scratch = Scratch::new("osu-far-circle");
    let (path, expected) = saved(&scratch, CLICKS);
    in_osu(&path, |text| text + AWAY);
    let (map, stored) = (files_in(&scratch.path("map")), files_in(&scratch.path("data/projects")));
    let mut app = cold(&scratch, &path);
    assert_eq!(before(voices(&app), 9000), expected);
    assert!(app.warnings().is_empty(), "{:?}", app.warnings());
    assert!(!app.is_dirty());
    assert_eq!(files_in(&scratch.path("map")), map, "opening writes nothing into the map folder");
    assert_eq!(files_in(&scratch.path("data/projects")), stored, "and stores nothing");

    // A session write, as every close makes one, does not touch what the last Save stored either.
    app.editor_view.zoom = 0.5;
    app.save_session().unwrap();
    let recovery = |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).unwrap()["settings"]["gain_recovery"].clone();
    let session = session_file(&scratch, &path);
    let old = stored.iter().find(|(file, _)| *file == session).unwrap();
    assert_eq!(recovery(&fs::read(&session).unwrap()), recovery(&old.1));

    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(files_in(&scratch.path("map")), map, "an unchanged Save makes no new sound and leaves the map alone");
    assert_eq!(before(voices(&app), 9000), expected);
    drop(app);
    let app = cold(&scratch, &path);
    assert_eq!(before(voices(&app), 9000), expected);
    let digest = sha256_hex(&fs::read(&path).unwrap());
    assert_eq!(recovery(&fs::read(&session).unwrap())["current"]["map_digest"], digest, "the Save stored it for the map of now");
    assert!(kept_pairs(&scratch, &fs::read(&path).unwrap()).is_empty(), "nothing was lost, so nothing is kept aside");
}

#[test]
fn only_the_hits_that_osu_changed_play_what_osu_saved_and_are_named() {
    let scratch = Scratch::new("osu-some-changed");
    let (path, expected) = saved(&scratch, CLICKS);
    let session = session_file(&scratch, &path);
    let old: serde_json::Value = serde_json::from_slice(&fs::read(&session).unwrap()).unwrap();
    in_osu(&path, |text| {
        let deleted = line_at(&text, 1500);
        let text = text.replace(&deleted, "");
        let first = line_at(&text, 1000);
        let text = text.replace(&first, &format!("100,100,500,1,0,0:0:0:0:\r\n{first}"));
        other_volume(text, 3000)
    });
    let osu = fs::read(&path).unwrap();
    let mixed = as_osu_saved(&scratch, &path);
    let mut app = cold(&scratch, &path);
    let now = voices(&app);
    for time in [1000, 2500, 3500] {
        assert_eq!(at(&now, time), at(&expected, time), "{time}");
    }
    assert_eq!(at(&now, 3000), at(&mixed, 3000));
    assert_ne!(at(&now, 3000), at(&expected, 3000));
    assert!(at(&now, 1500).is_empty());
    let text = "2 hits changed in osu! They now play what osu! saved, without your layers: 00:01.500, 00:03.000. All other hits are as you left them.";
    assert_eq!(app.warnings(), [text]);

    // The Save settles it: the version with every layer is kept for good, and nothing is said again.
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(fs::read(&path).unwrap(), osu, "the map did not change");
    let kept = kept_pairs(&scratch, &osu);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0]["settings"]["gain_recovery"], old["settings"]["gain_recovery"]);
    drop(app);
    let app = cold(&scratch, &path);
    assert_eq!(voices(&app), now);
    assert!(app.warnings().is_empty(), "{:?}", app.warnings());
}

#[test]
fn when_every_layered_hit_changed_it_is_said_once_and_the_next_save_settles_it() {
    let scratch = Scratch::new("osu-all-changed");
    let (path, _) = saved(&scratch, "1000,Kick R,80\n1000,Snare,40\n2000,Kick R,60\n2000,Ride Bow,30");
    in_osu(&path, |text| other_volume(other_volume(text, 1000), 2000));
    let osu = fs::read(&path).unwrap();
    let mixed = as_osu_saved(&scratch, &path);
    let mut app = cold(&scratch, &path);
    assert_eq!(voices(&app), mixed);
    let text = "Your layered hits were not put back. These hits are different in osu! now, so dawsu! plays what osu! saved. A copy of your version is kept when you Save.";
    assert_eq!(app.warnings(), [text]);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(fs::read(&path).unwrap(), osu);
    let kept = kept_pairs(&scratch, &osu);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept_sounds(&scratch, &kept[0]["settings"]["gain_recovery"]["current"]), 4);
    drop(app);
    let app = cold(&scratch, &path);
    assert_eq!(voices(&app), mixed);
    assert!(app.warnings().is_empty(), "{:?}", app.warnings());
}

#[test]
fn layers_move_with_a_new_offset() {
    for ms in [6, -6, 1] {
        let scratch = Scratch::new("osu-offset");
        let (path, expected) = saved(&scratch, CLICKS);
        in_osu(&path, |text| moved_in_osu(&text, ms));
        let osu = fs::read(&path).unwrap();
        let expected: Voices = expected.into_iter().map(|(time, lane, volume)| (time + ms, lane, volume)).collect();
        let mut app = cold(&scratch, &path);
        assert_eq!(voices(&app), expected, "{ms} ms");
        assert!(app.warnings().is_empty(), "{:?}", app.warnings());
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(fs::read(&path).unwrap(), osu);
        assert_eq!(voices(&cold(&scratch, &path)), expected, "{ms} ms");
    }
}

#[test]
fn layers_move_with_a_small_offset_also_when_osu_added_an_object_before_them() {
    let scratch = Scratch::new("osu-offset-and-object");
    let (path, expected) = saved(&scratch, CLICKS);
    in_osu(&path, |text| {
        let first = line_at(&text, 1000);
        moved_in_osu(&text.replace(&first, &format!("100,100,500,1,0,0:0:0:0:\r\n{first}")), 6)
    });
    let app = cold(&scratch, &path);
    let expected: Voices = expected.into_iter().map(|(time, lane, volume)| (time + 6, lane, volume)).collect();
    let now: Voices = voices(&app).into_iter().filter(|voice| voice.0 != 506).collect();
    assert_eq!(now, expected);
    assert!(app.warnings().is_empty(), "{:?}", app.warnings());
}

#[test]
fn layers_and_own_circles_stay_in_the_part_that_osu_did_not_move() {
    for (from, ms) in [(2500, 10), (2500, 300), (1500, -10)] {
        let scratch = Scratch::new("osu-later-part");
        // The kick at 2000 needs no layers: only its time says that dawsu! made the circle.
        let (path, expected) = saved(&scratch, &format!("{CLICKS}\n2000,Kick R,100"));
        let own_circles = |app: &Application| app.document().unwrap().owned_hs_circles.len();
        let made = own_circles(&cold(&scratch, &path));
        in_osu(&path, |text| later_part_moved_in_osu(&text, from, ms));
        let osu = fs::read(&path).unwrap();
        let expected: Voices = expected.into_iter().map(|(time, lane, volume)| (if time < from { time } else { time + ms }, lane, volume)).collect();
        let mut app = cold(&scratch, &path);
        assert_eq!(voices(&app), expected, "from {from} by {ms} ms");
        assert_eq!(own_circles(&app), made, "from {from} by {ms} ms");
        assert!(app.warnings().is_empty(), "{:?}", app.warnings());
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(fs::read(&path).unwrap(), osu);
        assert!(kept_pairs(&scratch, &osu).is_empty(), "nothing was lost, so nothing is kept aside");
        assert_eq!(voices(&cold(&scratch, &path)), expected, "from {from} by {ms} ms");
    }
}

#[test]
fn a_changed_hit_is_named_where_it_is_when_only_a_later_part_moved() {
    let scratch = Scratch::new("osu-later-part-changed");
    let (path, _) = saved(&scratch, CLICKS);
    in_osu(&path, |text| later_part_moved_in_osu(&other_volume(other_volume(text, 1000), 3000), 2500, 300));
    let app = cold(&scratch, &path);
    assert!(says(&app, "2 hits changed in osu!") && says(&app, ": 00:01.000, 00:03.300. All"), "{:?}", app.warnings());
}

/// Sliders a second apart. `end` is what osu! writes behind those at an even second.
fn sliders(seconds: std::ops::Range<i32>, end: &str) -> String {
    seconds.map(|n| format!("100,100,{n}000,2,0,L|200:100,1,140{}\r\n", if n % 2 == 0 { end } else { "" })).collect()
}

/// The slider ends at 2.5, 4.5 and 6.5 s have a green line so close behind them that Save leaves
/// every sound out that the slider does not have yet.
fn map_with(objects: &str) -> String {
    let green: String = [2505, 4505, 6505].map(|time| format!("{time},-100,4,1,0,70,0,0\r\n")).concat();
    format!(
        "osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n\
         [TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n{green}\r\n[HitObjects]\r\n{objects}"
    )
}

/// Draws two claps on each of those three ends and saves `before`. Then osu! saves `after`.
fn left_out_claps_then(name: &str, before: &str, after: &str) {
    let scratch = Scratch::new(name);
    fs::create_dir(scratch.path("map")).unwrap();
    let path = scratch.path("map/a.osu");
    fs::write(&path, map_with(before)).unwrap();
    let mut app = cold(&scratch, &path);
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Claps", |hits| {
        for time in [2500., 4500., 6500.] {
            let id = dawsu_hitsounding::MomentId(hits.moments().iter().position(|m| m.time().ms() == time).unwrap());
            hits.add_hit(id, skin(SampleSet::Soft, Hitsound::Clap));
            hits.add_hit(id, skin(SampleSet::Drum, Hitsound::Clap));
        }
    });
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(app.document().unwrap().left_out.len(), 3);
    drop(app);
    assert_eq!(fs::read_to_string(&path).unwrap(), map_with(before), "all three were left out");
    fs::write(&path, map_with(after)).unwrap();
    let app = cold(&scratch, &path);
    assert_eq!(voices(&app), as_osu_saved(&scratch, &path), "{name}: no clap on another slider");
    for time in ["00:02.500", "00:04.500", "00:06.500"] {
        assert!(says(&app, time), "{name}: {:?}", app.warnings());
    }
}

#[test]
fn left_out_hits_whose_spots_osu_changed_do_not_land_on_other_sliders() {
    let finish = ",0|4,0:0|0:0,0:0:0:0:";
    left_out_claps_then("osu-left-out-changed", &sliders(2..8, ""), &sliders(2..8, finish));
    // One object less before them gives the next slider the number of the changed one.
    left_out_claps_then("osu-left-out-changed-and-moved-up", &sliders(1..8, ""), &sliders(2..8, finish));
}

#[test]
fn left_out_hits_of_a_part_that_osu_deleted_do_not_land_on_the_next_part() {
    left_out_claps_then("osu-left-out-deleted", &sliders(2..14, ""), &sliders(8..14, ""));
}

#[test]
fn a_left_out_hit_on_a_slider_end_that_osu_rounded_survives_a_save_that_is_cut_off() {
    let scratch = Scratch::new("osu-rounded-then-cut-off");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    let drawn = tail_hits(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    in_osu(&map, |text| text.replace(",1,140\r\n", ",1,140.1\r\n"));
    let mut opened = reopen(&app, &map);
    assert_eq!(tail_hits(&opened), drawn, "{:?}", opened.warnings());
    // What a Save stores before it writes the map. Then the power goes out.
    let project = opened.doc_session.project.as_mut().unwrap();
    let mut settings = project.settings.clone();
    settings.unwritten.as_mut().unwrap().stage(&fs::read(&map).unwrap(), Default::default());
    project.save(settings).unwrap();
    drop(opened);
    let again = reopen(&app, &map);
    assert_eq!(tail_hits(&again), drawn, "{:?}", again.warnings());
}

#[test]
fn two_hits_are_too_little_to_say_that_the_whole_map_moved() {
    let scratch = Scratch::new("osu-offset-few");
    let (path, _) = saved(&scratch, "1000,Kick R,80\n1000,Snare,40\n2300,Kick R,60\n2300,Ride Bow,30");
    in_osu(&path, |text| moved_in_osu(&text, 6));
    let app = cold(&scratch, &path);
    assert_eq!(voices(&app), as_osu_saved(&scratch, &path));
    assert!(says(&app, "Your layered hits were not put back"), "{:?}", app.warnings());
}

#[test]
fn a_hit_that_osu_moved_alone_is_not_followed() {
    let scratch = Scratch::new("osu-one-moved");
    let (path, expected) = saved(&scratch, CLICKS);
    in_osu(&path, |text| text.replace("256,192,2500,", "256,192,2540,"));
    let app = cold(&scratch, &path);
    let now = voices(&app);
    for time in [1000, 1500, 3000, 3500] {
        assert_eq!(at(&now, time), at(&expected, time), "{time}");
    }
    assert_eq!(at(&now, 2540), at(&as_osu_saved(&scratch, &path), 2540));
    assert!(says(&app, "1 hit changed in osu!") && says(&app, "00:02.500"), "{:?}", app.warnings());
}

#[test]
fn of_two_stacked_circles_with_one_sound_neither_is_guessed() {
    let scratch = Scratch::new("osu-stacked");
    let (path, expected) = saved(&scratch, CLICKS);
    in_osu(&path, |text| {
        let line = line_at(&text, 2500);
        text.replace(&line, &format!("{line}{}", line.replace("256,192,", "64,64,")))
    });
    let app = cold(&scratch, &path);
    let now = voices(&app);
    assert_eq!(at(&now, 2500), at(&as_osu_saved(&scratch, &path), 2500));
    assert_eq!(at(&now, 3000), at(&expected, 3000));
    assert!(says(&app, "00:02.500"), "{:?}", app.warnings());
}

#[test]
fn unsaved_hits_come_back_after_a_crash_on_a_map_that_osu_saved() {
    for with_times in [true, false] {
        let scratch = Scratch::new("osu-then-crash");
        let (mut app, path) = fixture(&scratch, "2500,Snare,35\n2500,Ride Bow,70\n3000,Kick R,80\n3000,Snare,40", false);
        app.doc_session.document.as_mut().unwrap().composer.apply("Between two milliseconds", |hits| {
            let id = hits.add_moment(SongTime::from_ms(1086.2), 80);
            hits.add_hit_with_volume(id, project::lane_identity(SNARE).unwrap(), 80);
            hits.add_hit_with_volume(id, project::lane_identity(RIDE).unwrap(), 40);
        });
        let exact = |app: &Application| {
            let hits = app.document().unwrap().composer.hitsounds();
            let mut rows: Vec<_> = hits
                .moments()
                .iter()
                .flat_map(|m| m.hits().map(|lane| (m.time().ms().to_bits(), project::lane_key(lane), m.hit_volume(lane))).collect::<Vec<_>>())
                .filter(|row| f64::from_bits(row.0) < 9000.)
                .collect();
            rows.sort();
            rows
        };
        let expected = exact(&app);
        assert!(expected.iter().any(|row| f64::from_bits(row.0) == 1086.2));
        save_through_summary(&mut app, scratch.path("backups"));
        drop(app);
        if !with_times {
            forget_circle_times(&session_file(&scratch, &path));
        }
        in_osu(&path, |text| text + AWAY);
        let mut app = cold(&scratch, &path);
        assert_eq!(exact(&app), expected);
        app.doc_session.document.as_mut().unwrap().composer.apply("Unsaved", |hits| {
            let id = hits.add_moment(SongTime::from_ms(4000.), 90);
            hits.add_hit_with_volume(id, project::lane_identity(KICK).unwrap(), 90);
        });
        let drawn = exact(&app);
        app.poll();
        let offer = app.write_recovery_copy().unwrap().unwrap();
        drop(app);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.restore_recovery(&offer.id).unwrap();
        wait(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert_eq!(exact(&app), drawn, "times {with_times}");
        app.command("undo");
        assert_eq!(exact(&app), expected, "Undo goes back to the layered hits");
        app.command("redo");
        save_through_summary(&mut app, scratch.path("backups"));
        drop(app);
        assert_eq!(exact(&cold(&scratch, &path)), drawn);
    }
}

#[test]
fn a_missing_source_sound_pauses_save_and_does_not_say_that_the_rest_is_fine() {
    let scratch = Scratch::new("osu-source-gone");
    let (path, _) = saved(&scratch, CLICKS);
    in_osu(&path, |text| other_volume(text, 3000));
    fs::remove_file(scratch.path("map").join(RIDE.split_once('|').unwrap().1)).unwrap();
    let stored = files_in(&scratch.path("data/projects"));
    let osu = fs::read(&path).unwrap();
    let mut app = cold(&scratch, &path);
    assert!(app.document().unwrap().project_save_block.is_some());
    assert!(says(&app, "Save paused to protect editable hits"), "{:?}", app.warnings());
    assert!(!says(&app, "changed in osu!") && !says(&app, "as you left them"), "{:?}", app.warnings());
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.error().is_some());
    assert_eq!(fs::read(&path).unwrap(), osu);
    assert_eq!(files_in(&scratch.path("data/projects")), stored);
}

/// [`CLICKS`] and a circle at 4 s that plays `tap.wav`, a file with a name of its own.
fn saved_with_tap(scratch: &Scratch) -> (PathBuf, Voices, PathBuf) {
    let (mut app, path) = fixture(scratch, CLICKS, false);
    let tap = scratch.path("map/tap.wav");
    wav(&tap, 5000);
    app.register_added_samples(vec![("tap.wav".into(), dawsu_audio::decode(&tap).unwrap())]);
    app.doc_session.document.as_mut().unwrap().composer.apply("Played by hand", |hits| {
        let lane = SampleIdentity::File("tap.wav".into());
        let id = hits.add_moment(SongTime::from_ms(4000.), 80);
        hits.add_hit_with_volume(id, lane.clone(), 80);
        assert!(hits.set_strike(id, &lane, dawsu_hitsounding::model::DrumStrike { velocity: 68, row_id: None }));
    });
    let expected = voices(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    (path, expected, tap)
}

#[test]
fn a_missing_sound_that_a_hit_played_itself_pauses_save_too() {
    let scratch = Scratch::new("osu-own-sound-gone");
    let (path, expected, tap) = saved_with_tap(&scratch);
    let bytes = fs::read(&tap).unwrap();
    in_osu(&path, |text| text + AWAY);
    fs::remove_file(&tap).unwrap();
    let app = cold(&scratch, &path);
    let block = app.document().unwrap().project_save_block.clone();
    let block = block.unwrap_or_else(|| panic!("osu! did not change the hit: {:?}", app.warnings()));
    assert!(block.contains("tap.wav") && block.contains("00:04.000"), "it says which sound is missing: {block}");
    assert!(!says(&app, "changed in osu!"));
    drop(app);
    fs::write(&tap, bytes).unwrap();
    assert_eq!(before(voices(&cold(&scratch, &path)), 9000), expected, "with the sound back, everything is there");
}

#[test]
fn a_sound_that_osu_took_off_its_hit_may_be_deleted() {
    let scratch = Scratch::new("osu-own-sound-replaced");
    let (path, expected, tap) = saved_with_tap(&scratch);
    in_osu(&path, |text| text.replace("tap.wav", ""));
    fs::remove_file(&tap).unwrap();
    let mut app = cold(&scratch, &path);
    assert_eq!(app.document().unwrap().project_save_block, None);
    assert!(says(&app, "1 hit changed in osu!") && says(&app, "00:04.000"), "{:?}", app.warnings());
    assert_eq!(before(voices(&app), 4000), before(expected, 4000));
    save_through_summary(&mut app, scratch.path("backups"));
}

#[test]
fn a_message_names_five_times_and_counts_the_rest() {
    let scratch = Scratch::new("osu-many-changed");
    let clicks: Vec<_> = (1..=8).map(|n| format!("{n}000,Kick R,80\n{n}000,Snare,40")).collect();
    let (path, _) = saved(&scratch, &clicks.join("\n"));
    in_osu(&path, |text| (2..=8).fold(text, |text, n| other_volume(text, n * 1000)));
    let app = cold(&scratch, &path);
    assert!(says(&app, "7 hits changed in osu!"), "{:?}", app.warnings());
    assert!(says(&app, ": 00:02.000, 00:03.000, 00:04.000, 00:05.000, 00:06.000 and 2 more. All"), "{:?}", app.warnings());
}

#[test]
fn a_circle_dawsu_made_is_still_removed_when_emptied_and_one_of_the_mapper_never_is() {
    for ms in [0, 6] {
        let scratch = Scratch::new("osu-own-circles");
        // The kick at 2000 needs no layers: only its time says that dawsu! made the circle.
        let (path, _) = saved(&scratch, &format!("{CLICKS}\n2000,Kick R,100"));
        in_osu(&path, |text| {
            let text = if ms == 0 { text } else { moved_in_osu(&text, ms) };
            // The mapper's own circles, one of them in the middle of the screen, too.
            format!("{text}256,192,5000,1,0,0:0:0:0:\r\n300,50,9000,1,0,0:0:0:0:\r\n")
        });
        let mut app = cold(&scratch, &path);
        app.doc_session.document.as_mut().unwrap().composer.apply("Empty both", |hits| {
            for time in [2000. + ms as f64, 5000.] {
                let id = dawsu_hitsounding::MomentId(hits.moments().iter().position(|m| m.time().ms() == time).unwrap());
                for lane in hits.moment(id).hits().cloned().collect::<Vec<_>>() {
                    hits.remove_hit(id, &lane);
                }
            }
        });
        save_through_summary(&mut app, scratch.path("backups"));
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains(&format!("256,192,{},", 2000 + ms)), "{text}");
        assert!(text.contains("256,192,5000,"), "{text}");
    }
}

#[test]
fn a_circle_time_that_two_circles_share_is_not_taken_for_one_of_dawsu() {
    let scratch = Scratch::new("osu-own-circle-twice");
    let (path, _) = saved(&scratch, "2000,Kick R,100\n3000,Kick R,100");
    in_osu(&path, |text| format!("{text}256,192,2000,1,0,0:0:0:0:\r\n"));
    let mut app = cold(&scratch, &path);
    assert_eq!(app.document().unwrap().owned_hs_circles.len(), 1, "only the one at 3000");
    app.doc_session.document.as_mut().unwrap().composer.apply("Empty all at 2000", |hits| {
        for id in (0..hits.moments().len()).map(dawsu_hitsounding::MomentId) {
            if hits.moment(id).time().ms() == 2000. {
                for lane in hits.moment(id).hits().cloned().collect::<Vec<_>>() {
                    hits.remove_hit(id, &lane);
                }
            }
        }
    });
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(fs::read_to_string(&path).unwrap().matches("256,192,2000,").count(), 2);
}

#[test]
fn a_save_that_was_cut_off_before_osu_saved_is_not_guessed_at() {
    for first_save in [false, true] {
        let scratch = Scratch::new("osu-after-cut-off");
        let (path, _) = saved(&scratch, CLICKS);
        let session = session_file(&scratch, &path);
        let mut data: serde_json::Value = serde_json::from_slice(&fs::read(&session).unwrap()).unwrap();
        let record = &mut data["settings"]["gain_recovery"];
        let another = serde_json::json!("0".repeat(64));
        if first_save {
            record["pending"] = record["current"].take();
            record["before"] = another;
        } else {
            record["pending"] = record["current"].clone();
            record["pending"]["map_digest"] = another;
            record["before"] = record["current"]["map_digest"].clone();
        }
        fs::write(&session, serde_json::to_vec(&data).unwrap()).unwrap();
        in_osu(&path, |text| text + AWAY);
        let mut app = cold(&scratch, &path);
        assert_eq!(voices(&app), as_osu_saved(&scratch, &path));
        assert!(says(&app, "Your layered hits were not put back"), "{:?}", app.warnings());
        save_through_summary(&mut app, scratch.path("backups"));
        let kept = kept_pairs(&scratch, &fs::read(&path).unwrap());
        assert_eq!(kept_sounds(&scratch, &kept[0]["settings"]["gain_recovery"]["pending"]), 8, "first Save {first_save}");
    }
}

#[test]
fn a_first_save_cut_off_before_it_wrote_the_map_is_no_change_in_osu() {
    let scratch = Scratch::new("osu-first-cut-off");
    let (path, _) = saved(&scratch, CLICKS);
    let session = session_file(&scratch, &path);
    let mut data: serde_json::Value = serde_json::from_slice(&fs::read(&session).unwrap()).unwrap();
    let old = "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,2,0,100,1,0\n[HitObjects]\n64,64,1000,1,0,0:0:0:0:\n";
    let record = &mut data["settings"]["gain_recovery"];
    record["pending"] = record["current"].take();
    record["before"] = serde_json::json!(sha256_hex(old.as_bytes()));
    fs::write(&session, serde_json::to_vec(&data).unwrap()).unwrap();
    fs::write(&path, old).unwrap();
    let app = cold(&scratch, &path);
    assert!(!says(&app, "osu!"), "{:?}", app.warnings());
}

#[test]
fn layers_and_left_out_hits_come_back_together() {
    let scratch = Scratch::new("osu-layers-and-left-out");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Layers", |hits| {
        let id = hits.add_moment(SongTime::from_ms(3500.), 80);
        hits.add_hit_with_volume(id, skin(SampleSet::Drum, Hitsound::Normal), 80);
        hits.add_hit_with_volume(id, skin(SampleSet::Soft, Hitsound::Finish), 30);
    });
    let (drawn, expected) = (tail_hits(&app), voices(&app));
    save_through_summary(&mut app, scratch.path("backups"));
    in_osu(&map, |text| text + AWAY);
    let mut reopened = reopen(&app, &map);
    assert_eq!(tail_hits(&reopened), drawn);
    assert_eq!(before(voices(&reopened), 9000), expected);
    assert!(reopened.warnings().is_empty(), "{:?}", reopened.warnings());
    save_through_summary(&mut reopened, scratch.path("backups"));
    let again = reopen(&app, &map);
    assert_eq!(before(voices(&again), 9000), expected);
    assert!(again.warnings().is_empty(), "{:?}", again.warnings());
}
