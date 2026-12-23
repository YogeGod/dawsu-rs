//! "Keep my edits": osu! saved the map while dawsu! had unsaved hits. They go onto osu!'s version,
//! nothing is there twice, and Save works after it.

use super::drum_round_trip::{KICK, SNARE, fixture, voices};
use super::osu_saved::{in_osu, other_volume};
use super::*;
use crate::tests::moved_in_osu;
use dawsu_hitsounding::{MomentId, Place};
use std::fs;

mod random;

const AWAY: &str = "300,50,9000,1,0,0:0:0:0:\n";
const HEAD: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:Hard\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n";

fn clap() -> SampleIdentity {
    skin(SampleSet::Normal, Hitsound::Clap)
}

fn until(app: &mut Application, what: &str, done: impl Fn(&Application) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(app) {
        app.poll();
        assert!(Instant::now() < deadline, "{what}: {} {:?}", app.shell.status, app.shell.error);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// osu! saves the open map, and dawsu! says so.
fn osu_saves(app: &mut Application, path: &Path, change: impl FnOnce(String) -> String) {
    std::thread::sleep(Duration::from_millis(35));
    in_osu(path, change);
    app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
    until(app, "the notice", |app| app.external_osu_changed());
}

fn keep(app: &mut Application) {
    let generation = app.document_generation();
    app.keep_my_edits();
    until(app, "the merge", |app| app.document_generation() != generation);
    assert!(!app.external_osu_changed());
}

fn save(app: &mut Application, scratch: &Scratch) {
    save_through_summary(app, scratch.path("backups"));
    assert!(!app.is_dirty());
}

fn edit(app: &mut Application, change: impl FnOnce(&mut Hitsounds)) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Edit", change);
}

fn draw(app: &mut Application, time: f64, lane: &str, volume: i32) {
    edit(app, |hits| {
        let id = hits.add_moment(SongTime::from_ms(time), volume);
        hits.add_hit_with_volume(id, project::lane_identity(lane).unwrap(), volume);
    });
}

fn at(app: &Application, time: f64) -> MomentId {
    let hits = app.document().unwrap().composer.hitsounds();
    MomentId(hits.moments().iter().position(|m| m.time().ms() == time && m.hits().next().is_some()).unwrap_or_else(|| panic!("nothing at {time}")))
}

fn loose(app: &Application) -> Vec<f64> {
    let hits = app.document().unwrap().composer.hitsounds();
    hits.moments().iter().filter(|m| m.place() == Place::NoObject && m.hits().next().is_some()).map(|m| m.time().ms()).collect()
}

/// The time of every object in the map, in the order of the file.
fn objects(path: &Path) -> Vec<i64> {
    let text = fs::read_to_string(path).unwrap();
    let (_, objects) = text.split_once("[HitObjects]").unwrap();
    objects.lines().filter_map(|line| line.split(',').nth(2)?.parse().ok()).collect()
}

/// osu! saves the open map, and its version comes in with the button or with Live Sync.
fn merge(app: &mut Application, path: &Path, button: bool, change: impl FnOnce(String) -> String) {
    if button {
        osu_saves(app, path, change);
        return keep(app);
    }
    in_osu(path, change);
    let generation = app.document_generation();
    app.spawn_live_sync_disk_parse();
    until(app, "the merge", |app| app.document_generation() != generation);
}

/// What plays before the circles that osu! added.
fn mine(app: &Application) -> Vec<(i64, String, i32)> {
    voices(app).into_iter().filter(|voice| voice.0 < 9000).collect()
}

/// The first moment with a hit on `lane`.
fn with(app: &Application, lane: &str) -> MomentId {
    let lane = project::lane_identity(lane).unwrap();
    MomentId(app.document().unwrap().composer.hitsounds().moments().iter().position(|m| m.has_hit(&lane)).unwrap())
}

fn erase(app: &mut Application, lane: &str) {
    let id = with(app, lane);
    edit(app, |hits| hits.remove_hit(id, &project::lane_identity(lane).unwrap()));
}

fn cold(scratch: &Scratch, path: &Path) -> Application {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.to_path_buf());
    app
}

fn plain(scratch: &Scratch, objects: &str) -> (Application, PathBuf) {
    let folder = scratch.path("map");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("test [Hard].osu");
    fs::write(&path, format!("{HEAD}{objects}")).unwrap();
    (cold(scratch, &path), path)
}

#[test]
fn a_hitsounds_difficulty_has_one_circle_at_each_time() {
    // With the button and with Live Sync, which uses the same merge.
    for (button, deleted) in [(true, false), (true, true), (false, false), (false, true)] {
        let scratch = Scratch::new("keep-one-circle");
        let (mut app, path) = fixture(&scratch, "1000,Snare,100\n1500,Ride Bow,70", false);
        save(&mut app, &scratch);
        assert_eq!(objects(&path), [1000, 1500]);
        draw(&mut app, 2000., KICK, 80);
        if deleted {
            let id = at(&app, 1000.);
            edit(&mut app, |hits| hits.remove_hit(id, &project::lane_identity(SNARE).unwrap()));
        }
        let expected = voices(&app);
        if button {
            osu_saves(&mut app, &path, |text| text + AWAY);
            keep(&mut app);
        } else {
            in_osu(&path, |text| text + AWAY);
            let generation = app.document_generation();
            app.spawn_live_sync_disk_parse();
            until(&mut app, "the merge", |app| app.document_generation() != generation);
        }
        let mine = |app: &Application| voices(app).into_iter().filter(|voice| voice.0 < 9000).collect::<Vec<_>>();
        assert_eq!(mine(&app), expected, "button {button}, deleted {deleted}");
        assert!(app.is_dirty());
        save(&mut app, &scratch);
        let times: &[i64] = if deleted { &[1500, 2000, 9000] } else { &[1000, 1500, 2000, 9000] };
        assert_eq!(objects(&path), times, "button {button}, deleted {deleted}");
        assert_eq!(mine(&cold(&scratch, &path)), expected, "button {button}, deleted {deleted}");
    }
}

#[test]
fn a_circle_of_this_session_that_osu_moved_on_the_screen_is_no_second_hit() {
    // Dragged somewhere else, or one ms later.
    for moved in ["100,100,1000,", "256,192,1001,"] {
        let scratch = Scratch::new("keep-own-dragged");
        let (mut app, path) = fixture(&scratch, "1000,Snare,100\n1500,Ride Bow,70", false);
        save(&mut app, &scratch);
        draw(&mut app, 2000., KICK, 80);
        let sounds = |app: &Application| voices(app).into_iter().map(|voice| (voice.1, voice.2)).collect::<Vec<_>>();
        let expected = sounds(&app);
        osu_saves(&mut app, &path, |text| text.replace("256,192,1000,", moved));
        keep(&mut app);
        assert!(!app.shell.status.contains("no object"), "{moved} {}", app.shell.status);
        save(&mut app, &scratch);
        assert_eq!(objects(&path).len(), 3, "{moved}");
        assert!(fs::read_to_string(&path).unwrap().contains(moved), "the circle stays where osu! has it");
        assert_eq!(sounds(&cold(&scratch, &path)), expected, "{moved}");
        // It is the mapper's now: emptied, it stays in the map.
        let time = if moved.contains("1001") { 1001. } else { 1000. };
        let id = at(&app, time);
        edit(&mut app, |hits| hits.remove_hit(id, &project::lane_identity(SNARE).unwrap()));
        save(&mut app, &scratch);
        assert_eq!(objects(&path).len(), 3, "{moved}");
    }
}

#[test]
fn two_hits_in_one_millisecond_move_with_the_map_after_reopening() {
    let scratch = Scratch::new("keep-one-ms-moved");
    let (mut app, path) = fixture(&scratch, "1000,Snare,100\n1500,Ride Bow,70\n2500,Kick R,35\n3700,Kick R,60", false);
    draw(&mut app, 3000., KICK, 80);
    draw(&mut app, 3000.25, KICK, 40);
    save(&mut app, &scratch);
    drop(app);
    let mut app = cold(&scratch, &path);
    draw(&mut app, 8000., KICK, 80);
    osu_saves(&mut app, &path, |text| moved_in_osu(&text, 10));
    keep(&mut app);
    save(&mut app, &scratch);
    assert_eq!(objects(&path), [1010, 1510, 2510, 3010, 3710, 8000]);
    let both: Vec<_> = voices(&cold(&scratch, &path)).into_iter().filter(|voice| voice.0 == 3010).collect();
    assert_eq!(both, [(3010, KICK.into(), 40), (3010, KICK.into(), 80)]);
}

#[test]
fn a_hit_whose_own_circle_is_gone_still_has_to_be_saved() {
    let scratch = Scratch::new("keep-own-deleted");
    let (mut app, path) = fixture(&scratch, "1000,Snare,100\n1500,Ride Bow,70", false);
    save(&mut app, &scratch);
    draw(&mut app, 2000., KICK, 80);
    let id = at(&app, 2000.);
    edit(&mut app, |hits| hits.remove_hit(id, &project::lane_identity(KICK).unwrap()));
    assert!(app.is_dirty());
    osu_saves(&mut app, &path, |text| text.lines().filter(|line| !line.starts_with("256,192,1000,")).map(|line| format!("{line}\n")).collect());
    keep(&mut app);
    assert!(app.is_dirty(), "{}", app.shell.status);
    save(&mut app, &scratch);
    assert_eq!(objects(&path), [1000, 1500]);
}

#[test]
fn a_hit_without_its_circle_has_to_be_saved_after_a_second_keep_and_after_undo() {
    for second in [true, false] {
        let scratch = Scratch::new("keep-own-deleted-later");
        let (mut app, path) = fixture(&scratch, "1000,Snare,100\n1500,Ride Bow,70", false);
        save(&mut app, &scratch);
        draw(&mut app, 2000., KICK, 80);
        if second {
            let id = at(&app, 2000.);
            edit(&mut app, |hits| hits.remove_hit(id, &project::lane_identity(KICK).unwrap()));
        }
        osu_saves(&mut app, &path, |text| text.lines().filter(|line| !line.starts_with("256,192,1000,")).map(|line| format!("{line}\n")).collect());
        keep(&mut app);
        assert!(app.is_dirty(), "{}", app.shell.status);
        if second {
            osu_saves(&mut app, &path, |text| text + AWAY);
            keep(&mut app);
        } else {
            app.command("undo");
        }
        assert!(app.is_dirty(), "second {second}: {}", app.shell.status);
        save(&mut app, &scratch);
        let times: &[i64] = if second { &[1000, 1500, 9000] } else { &[1000, 1500] };
        assert_eq!(objects(&path), times, "second {second}");
    }
}

#[test]
fn undo_after_keep_brings_back_a_hit_that_was_drawn_again_in_the_same_millisecond() {
    let scratch = Scratch::new("keep-undo-same-ms");
    let (mut app, path) = fixture(&scratch, "1000,Snare,100\n1500,Ride Bow,70", false);
    save(&mut app, &scratch);
    drop(app);
    let mut app = cold(&scratch, &path);
    let first_take = voices(&app);
    let id = at(&app, 1000.);
    edit(&mut app, |hits| hits.remove_hit(id, &project::lane_identity(SNARE).unwrap()));
    draw(&mut app, 1000.25, SNARE, 60);
    osu_saves(&mut app, &path, |text| text + AWAY);
    keep(&mut app);
    app.command("undo");
    app.command("undo");
    assert_eq!(voices(&app).into_iter().filter(|voice| voice.0 < 9000).collect::<Vec<_>>(), first_take);
    draw(&mut app, 2000., KICK, 80);
    save(&mut app, &scratch);
    assert_eq!(objects(&path), [1000, 1500, 2000, 9000]);
}

#[test]
fn undo_after_a_second_keep_has_the_first_of_two_hits_in_one_millisecond() {
    let scratch = Scratch::new("keep-undo-one-ms");
    let (mut app, path) = fixture(&scratch, "1000,Snare,100", false);
    draw(&mut app, 3000., KICK, 80);
    draw(&mut app, 3000.25, KICK, 40);
    save(&mut app, &scratch);
    draw(&mut app, 2000., KICK, 80);
    osu_saves(&mut app, &path, |text| text + AWAY);
    keep(&mut app);
    osu_saves(&mut app, &path, |text| text.replace("300,50,9000", "300,50,9500"));
    keep(&mut app);
    while voices(&app).contains(&(3000, KICK.into(), 40)) {
        app.command("undo");
    }
    assert!(voices(&app).contains(&(3000, KICK.into(), 80)), "{:?}", voices(&app));
    save(&mut app, &scratch);
    assert_eq!(objects(&path), [1000, 3000, 9500]);
}

#[test]
fn a_hit_drawn_again_beside_a_second_circle_of_dawsu_stays_the_only_change() {
    // Both hits erased, only the first, and only the first with a Save before osu! saves.
    for (both, saved) in [(true, false), (false, false), (false, true)] {
        let what = format!("both {both}, saved {saved}");
        let scratch = Scratch::new("keep-two-own-circles");
        let (mut app, path) = fixture(&scratch, "1000,Snare,100\n1500,Ride Bow,70", false);
        save(&mut app, &scratch);
        drop(app);
        let mut app = cold(&scratch, &path);
        draw(&mut app, 1000.25, KICK, 100);
        save(&mut app, &scratch);
        assert_eq!(objects(&path), [1000, 1000, 1500], "two circles in one ms");
        drop(app);
        let mut app = cold(&scratch, &path);
        let first_take = mine(&app);
        let erased: &[&str] = if both { &[SNARE, KICK] } else { &[SNARE] };
        erased.iter().for_each(|lane| erase(&mut app, lane));
        draw(&mut app, 1000.1, SNARE, 60);
        if saved {
            save(&mut app, &scratch);
            let id = with(&app, KICK);
            edit(&mut app, |hits| hits.set_hit_volume(id, &project::lane_identity(KICK).unwrap(), 40));
        }
        let expected = mine(&app);
        merge(&mut app, &path, true, |text| text + AWAY);
        assert_eq!(mine(&app), expected, "{what}");
        let edits = erased.len() + 1 + usize::from(saved);
        (0..edits).for_each(|_| app.command("undo"));
        assert_eq!(mine(&app), first_take, "{what}");
        (0..edits).for_each(|_| app.command("redo"));
        save(&mut app, &scratch);
        assert_eq!(mine(&cold(&scratch, &path)), expected, "{what}");
    }
}

#[test]
fn an_erased_hit_leaves_the_one_beside_it_alone_and_comes_back_with_undo() {
    // A snare and a kick of one stroke. The snare is recorded again, or only erased.
    for (again, button) in [(false, true), (false, false), (true, true), (true, false)] {
        let what = format!("again {again}, button {button}");
        let scratch = Scratch::new("keep-one-stroke");
        let (mut app, path) = fixture(&scratch, "1000,Snare,100\n1001,Kick R,80", false);
        save(&mut app, &scratch);
        drop(app);
        let mut app = cold(&scratch, &path);
        let first_take = mine(&app);
        erase(&mut app, SNARE);
        if again {
            draw(&mut app, 1000.25, SNARE, 60);
        }
        save(&mut app, &scratch);
        draw(&mut app, 2000., KICK, 80);
        let expected = mine(&app);
        merge(&mut app, &path, button, |text| text + AWAY);
        assert_eq!(mine(&app), expected, "{what}");
        save(&mut app, &scratch);
        assert_eq!(mine(&cold(&scratch, &path)), expected, "{what}");
        // Live Sync's version is a step of its own.
        (0..2 + usize::from(again) + usize::from(!button)).for_each(|_| app.command("undo"));
        assert_eq!(mine(&app), first_take, "{what}");
        save(&mut app, &scratch);
        assert_eq!(objects(&path), [1000, 1001, 9000], "{what}");
        assert_eq!(mine(&cold(&scratch, &path)), first_take, "{what}");
    }
}

#[test]
fn live_sync_brings_no_hitnormal_that_nobody_drew() {
    // The circle of the snare has a hitnormal as well. That is no change in osu!.
    for changed in [false, true] {
        let scratch = Scratch::new("sync-no-hitnormal");
        let (mut app, path) = fixture(&scratch, "1000,Snare,100\n1500,Ride Bow,70", false);
        save(&mut app, &scratch);
        drop(app);
        let mut app = cold(&scratch, &path);
        save(&mut app, &scratch);
        draw(&mut app, 2000., KICK, 80);
        if changed {
            let id = with(&app, SNARE);
            edit(&mut app, |hits| hits.set_hit_volume(id, &project::lane_identity(SNARE).unwrap(), 40));
        }
        let expected = mine(&app);
        merge(&mut app, &path, false, |text| text + AWAY);
        assert!(!app.edit_disputed(), "{}", app.shell.status);
        assert_eq!(mine(&app), expected, "changed {changed}");
        save(&mut app, &scratch);
        assert_eq!(mine(&cold(&scratch, &path)), expected, "changed {changed}");
    }
}

#[test]
fn both_hits_of_one_millisecond_can_be_erased_after_reopening() {
    let scratch = Scratch::new("erase-one-ms");
    let (mut app, path) = fixture(&scratch, "1000,Kick R,60", false);
    draw(&mut app, 3000., KICK, 80);
    draw(&mut app, 3000.25, SNARE, 40);
    save(&mut app, &scratch);
    drop(app);
    let mut app = cold(&scratch, &path);
    let hits = app.document().unwrap().composer.hitsounds().moments().iter().enumerate();
    let both: Vec<_> = hits.filter(|(_, m)| m.time().ms() >= 3000.).flat_map(|(index, m)| m.hits().map(move |lane| (MomentId(index), lane.clone()))).collect();
    assert_eq!(both.len(), 2);
    edit(&mut app, |hits| both.iter().for_each(|(id, lane)| hits.remove_hit(*id, lane)));
    save(&mut app, &scratch);
    assert_eq!(objects(&path), [1000]);
}

#[test]
fn an_unsaved_volume_line_leaves_the_volumes_of_osu_alone() {
    use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};
    let scratch = Scratch::new("keep-volume-line");
    let (mut app, path) = plain(&scratch, TWO);
    let point = |time_ms, volume| VolumePoint { time_ms, volume, curve: CurveKind::Step };
    assert!(app.apply_editor_volume_line(VolumeEnvelope::new(vec![point(1000, 70), point(2000, 40)]), "Volume line"));
    osu_saves(&mut app, &path, |text| text + "300,50,9000,1,0,0:0:0:90:\n");
    keep(&mut app);
    let expected = voices(&app);
    assert!(expected.iter().any(|voice| voice.0 == 2000 && voice.2 == 40), "{expected:?}");
    assert!(expected.iter().any(|voice| voice.0 == 9000 && voice.2 == 90), "{expected:?}");
    save(&mut app, &scratch);
    assert_eq!(voices(&cold(&scratch, &path)), expected);
}

#[test]
fn a_crash_after_keep_brings_the_hits_back() {
    let scratch = Scratch::new("keep-crash");
    let (mut app, path) = fixture(&scratch, "1500,Ride Bow,70", false);
    draw(&mut app, 1000.25, KICK, 80);
    save(&mut app, &scratch);
    draw(&mut app, 2000., KICK, 80);
    osu_saves(&mut app, &path, |text| text + AWAY);
    keep(&mut app);
    let expected = voices(&app);
    app.autosave_recovery_now();
    let id = app.recovery.autosave_id.clone().unwrap();
    drop(app);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.restore_recovery(&id).unwrap();
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(voices(&app), expected);
}

#[test]
fn undo_after_the_merge_has_no_second_circle_either() {
    let scratch = Scratch::new("keep-undo");
    let (mut app, path) = fixture(&scratch, "1000,Snare,100", false);
    save(&mut app, &scratch);
    draw(&mut app, 2000., KICK, 80);
    osu_saves(&mut app, &path, |text| text + AWAY);
    keep(&mut app);
    // Back to before the first hit was drawn.
    while app.document().unwrap().composer.history.can_undo() {
        app.command("undo");
    }
    save(&mut app, &scratch);
    assert_eq!(objects(&path), [9000]);
}

#[test]
fn two_hits_within_one_millisecond_are_still_two() {
    let scratch = Scratch::new("keep-one-ms");
    let (mut app, path) = fixture(&scratch, "1000,Snare,100", false);
    draw(&mut app, 3000., KICK, 80);
    draw(&mut app, 3000.25, KICK, 40);
    save(&mut app, &scratch);
    draw(&mut app, 2000., KICK, 80);
    let expected = voices(&app);
    osu_saves(&mut app, &path, |text| text + AWAY);
    keep(&mut app);
    save(&mut app, &scratch);
    assert!(app.document().unwrap().left_out.is_empty());
    assert_eq!(objects(&path), [1000, 2000, 3000, 9000]);
    let app = cold(&scratch, &path);
    assert_eq!(voices(&app).into_iter().filter(|voice| voice.0 < 9000).collect::<Vec<_>>(), expected);
    assert!(app.document().unwrap().project_save_block.is_none());
}

#[test]
fn saved_hits_go_with_a_map_that_moved_and_one_unsaved_hit_stays() {
    let scratch = Scratch::new("keep-moved-map");
    let circles: String = (0..300).map(|n| format!("100,100,{},1,0,0:0:0:0:\n", 1000 + n * 200)).collect();
    let (mut app, path) = plain(&scratch, &circles);
    edit(&mut app, |hits| (0..300).for_each(|index| hits.add_hit(MomentId(index), clap())));
    save(&mut app, &scratch);
    edit(&mut app, |hits| hits.add_hit(MomentId(5), skin(SampleSet::Normal, Hitsound::Whistle)));
    osu_saves(&mut app, &path, |text| moved_in_osu(&text, 10));
    keep(&mut app);
    assert_eq!(loose(&app), [2000.]);
    let status = &app.shell.status;
    assert!(status.contains("1 of your hits has no object any more. It stays at its old time, 00:02.000."), "{status}");
    assert!(status.contains("299 saved hits went with objects that moved or are gone."), "{status}");
    save(&mut app, &scratch);
    assert_eq!(objects(&path).len(), 300);
    assert_eq!(loose(&cold(&scratch, &path)), [2000.]);
    app.command("undo");
    app.command("undo");
    assert!(loose(&app).len() <= 1, "the saved hits do not come back beside the moved objects");
}

#[test]
fn hits_on_circles_of_their_own_move_with_the_map() {
    let scratch = Scratch::new("keep-moved-circles");
    let clicks = "1000,Snare,100\n1500,Ride Bow,70\n2500,Snare,35\n2500,Ride Bow,70\n3000,Kick R,80\n3700,Kick R,60";
    let (mut app, path) = fixture(&scratch, clicks, false);
    save(&mut app, &scratch);
    let mut expected: Vec<_> = voices(&app).into_iter().map(|(time, lane, volume)| (time + 10, lane, volume)).collect();
    draw(&mut app, 8000., KICK, 80);
    expected.push((8000, KICK.into(), 80));
    osu_saves(&mut app, &path, |text| moved_in_osu(&text, 10));
    keep(&mut app);
    assert_eq!(voices(&app), expected);
    save(&mut app, &scratch);
    assert_eq!(objects(&path), [1010, 1510, 2510, 3010, 3710, 8000]);
    assert_eq!(voices(&cold(&scratch, &path)), expected);
}

#[test]
fn a_saved_layered_hit_keeps_its_lanes_and_its_mix_gets_no_row() {
    let scratch = Scratch::new("keep-layers");
    let files = || fs::read_dir(scratch.path("map")).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
    let (mut app, path) = fixture(&scratch, "2500,Snare,35\n2500,Ride Bow,70", false);
    let before = files();
    save(&mut app, &scratch);
    let mixes: Vec<_> = files().into_iter().filter(|name| !before.contains(name)).collect();
    assert!(!mixes.is_empty());
    draw(&mut app, 4000., KICK, 80);
    let expected = voices(&app);
    osu_saves(&mut app, &path, |text| text + AWAY);
    keep(&mut app);
    assert_eq!(voices(&app).into_iter().filter(|voice| voice.0 < 9000).collect::<Vec<_>>(), expected);
    let hits = app.document().unwrap().composer.hitsounds();
    let rows: Vec<_> = hits.lanes().iter().map(|lane| &lane.identity).filter(|lane| !hits.is_lane_hidden(lane)).map(project::lane_key).collect();
    assert!(!rows.iter().any(|row| mixes.iter().any(|mix| row.ends_with(mix.as_str()))), "{mixes:?} {rows:?}");
    // What counts as saved did not turn into the mix, so a second time gives the same.
    osu_saves(&mut app, &path, |text| moved_in_osu(&text, 10));
    keep(&mut app);
    assert_eq!(loose(&app), [4000.], "only the unsaved hit stays at its old time");
}

#[test]
fn a_circle_of_this_session_that_osu_changed_keeps_the_hits_here() {
    let scratch = Scratch::new("keep-own-changed");
    let (mut app, path) = fixture(&scratch, "1000,Snare,80", false);
    save(&mut app, &scratch);
    draw(&mut app, 2000., KICK, 80);
    let expected = voices(&app);
    osu_saves(&mut app, &path, |text| other_volume(text, 1000));
    keep(&mut app);
    assert!(app.shell.status.contains("1 hit was changed in both. Yours is kept."), "{}", app.shell.status);
    assert!(!app.edit_disputed());
    save(&mut app, &scratch);
    assert_eq!(voices(&cold(&scratch, &path)), expected);
}

#[test]
fn a_layered_hit_that_osu_changed_is_asked_about() {
    for take_osu in [false, true] {
        let scratch = Scratch::new("keep-asks");
        let (mut app, path) = fixture(&scratch, "2500,Snare,35\n2500,Ride Bow,70", false);
        save(&mut app, &scratch);
        drop(app);
        let mut app = cold(&scratch, &path);
        draw(&mut app, 4000., KICK, 80);
        let expected = voices(&app);
        osu_saves(&mut app, &path, |text| other_volume(text, 2500));
        keep(&mut app);
        assert!(app.edit_disputed());
        assert_eq!(voices(&app), expected, "nothing is dropped before the answer");
        let bytes = fs::read(&path).unwrap();
        app.save();
        assert!(!app.is_busy() && app.take_error().is_some());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        app.resolve_live_sync_conflicts(take_osu);
        save(&mut app, &scratch);
        assert_eq!(voices(&cold(&scratch, &path)) == expected, !take_osu);
        assert_eq!(objects(&path), [2500, 4000]);
    }
}

#[test]
fn a_hit_saved_here_that_osu_did_not_have_yet_is_asked_about() {
    let scratch = Scratch::new("keep-old-copy");
    let (mut app, path) = plain(&scratch, "100,100,1000,1,0,0:0:0:0:\n100,100,2000,1,0,0:0:0:0:\n");
    let old = fs::read_to_string(&path).unwrap();
    edit(&mut app, |hits| hits.add_hit(MomentId(0), clap()));
    save(&mut app, &scratch);
    edit(&mut app, |hits| hits.add_hit(MomentId(1), clap()));
    osu_saves(&mut app, &path, |_| old + AWAY);
    keep(&mut app);
    let has_clap = |app: &Application, index| app.document().unwrap().composer.hitsounds().moment(MomentId(index)).has_hit(&clap());
    assert!(has_clap(&app, 0) && has_clap(&app, 1) && app.edit_disputed());
    app.resolve_live_sync_conflicts(false);
    save(&mut app, &scratch);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("100,100,1000,1,8,") && text.contains("100,100,2000,1,8,") && text.contains("300,50,9000,"), "{text}");
}

#[test]
fn a_plain_saved_hit_takes_what_osu_changed() {
    let scratch = Scratch::new("keep-takes-osu");
    let (mut app, path) = plain(&scratch, "100,100,1000,1,0,0:0:0:0:\n100,100,2000,1,0,0:0:0:0:\n");
    edit(&mut app, |hits| hits.add_hit(MomentId(1), clap()));
    osu_saves(&mut app, &path, |text| text.replace("1000,1,0", "1000,1,4"));
    keep(&mut app);
    assert!(!app.edit_disputed());
    save(&mut app, &scratch);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("100,100,1000,1,4,") && text.contains("100,100,2000,1,8,"), "{text}");
}

const TWO: &str = "100,100,1000,1,0,0:0:0:0:\n100,100,2000,1,0,0:0:0:0:\n";

/// A map with an unsaved clap on the first of two circles.
fn unsaved_clap(scratch: &Scratch) -> (Application, PathBuf) {
    let (mut app, path) = plain(scratch, TWO);
    edit(&mut app, |hits| hits.add_hit(MomentId(0), clap()));
    (app, path)
}

fn has_clap(app: &Application, time: f64) -> bool {
    app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.time().ms() == time && m.has_hit(&clap()))
}

#[test]
fn an_unsaved_clap_and_a_circle_from_osu_are_both_in_the_file() {
    let scratch = Scratch::new("keep-both");
    let (mut app, path) = unsaved_clap(&scratch);
    osu_saves(&mut app, &path, |text| text + AWAY);
    let theirs = fs::read(&path).unwrap();
    keep(&mut app);
    assert_eq!(app.shell.status, "Your edits are on the new version now. Save to write them.");
    assert_eq!(fs::read(&path).unwrap(), theirs, "nothing is written before Save");
    save(&mut app, &scratch);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("100,100,1000,1,8,") && text.contains("300,50,9000,"), "{text}");
    let mut folders = vec![scratch.path("backups")];
    let mut kept = false;
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
            if entry.is_dir() { folders.push(entry) } else { kept |= fs::read(entry).unwrap() == theirs }
        }
    }
    assert!(kept, "the backup has osu!'s version");
}

#[test]
fn a_clap_whose_circle_moved_or_is_gone_stays_at_its_old_time() {
    for (name, new) in [("moved", "100,100,1100,1,0,0:0:0:0:\n"), ("gone", "")] {
        let scratch = Scratch::new(&format!("keep-{name}"));
        let (mut app, path) = unsaved_clap(&scratch);
        osu_saves(&mut app, &path, |text| text.replace("100,100,1000,1,0,0:0:0:0:\n", new));
        keep(&mut app);
        assert_eq!(loose(&app), [1000.], "{name}");
        assert!(app.shell.status.contains("1 of your hits has no object any more. It stays at its old time, 00:01.000."), "{}", app.shell.status);
        save(&mut app, &scratch);
        let app = cold(&scratch, &path);
        assert_eq!(loose(&app), [1000.], "{name}");
        assert!(has_clap(&app, 1000.), "{name}");
    }
}

#[test]
fn a_hit_changed_on_both_sides_is_written_as_drawn_here() {
    let scratch = Scratch::new("keep-changed-both");
    let (mut app, path) = unsaved_clap(&scratch);
    osu_saves(&mut app, &path, |text| text.replace("1000,1,0", "1000,1,4"));
    keep(&mut app);
    assert_eq!(app.shell.status, "Your edits are on the new version now. Save to write them. 1 hit was changed in both. Yours is kept.");
    save(&mut app, &scratch);
    assert!(fs::read_to_string(&path).unwrap().contains("100,100,1000,1,8,"));
}

#[test]
fn a_version_that_has_the_same_edits_leaves_nothing_to_save() {
    let scratch = Scratch::new("keep-nothing-left");
    let (mut app, path) = unsaved_clap(&scratch);
    osu_saves(&mut app, &path, |text| text.replace("1000,1,0", "1000,1,8"));
    keep(&mut app);
    assert_eq!(app.shell.status, "The new version already has all your edits.");
    assert!(!app.is_dirty());
}

#[test]
fn the_notice_goes_away_when_osu_wrote_the_old_version_back() {
    let scratch = Scratch::new("keep-back");
    let (mut app, path) = unsaved_clap(&scratch);
    let old = fs::read_to_string(&path).unwrap();
    osu_saves(&mut app, &path, |text| text + AWAY);
    fs::write(&path, old).unwrap();
    app.keep_my_edits();
    assert!(!app.can_keep_my_edits(), "one at a time");
    until(&mut app, "the notice goes", |app| !app.external_osu_changed());
    assert!(has_clap(&app, 1000.) && app.is_dirty());
    save(&mut app, &scratch);
}

#[test]
fn a_half_written_file_changes_nothing_and_the_button_works_again() {
    let scratch = Scratch::new("keep-half");
    let (mut app, path) = unsaved_clap(&scratch);
    osu_saves(&mut app, &path, |text| text[..5].into());
    let before = voices(&app);
    app.keep_my_edits();
    until(&mut app, "the answer", |app| app.can_keep_my_edits());
    assert!(app.external_osu_changed());
    assert_eq!(app.shell.status, "The new version could not be read yet. Try again.");
    assert_eq!(voices(&app), before);
    fs::write(&path, format!("{HEAD}{TWO}{AWAY}")).unwrap();
    keep(&mut app);
    save(&mut app, &scratch);
}

#[test]
fn the_edits_win_when_live_sync_is_already_reading_the_file() {
    let scratch = Scratch::new("keep-while-reading");
    let (mut app, path) = unsaved_clap(&scratch);
    osu_saves(&mut app, &path, |text| text.replace("1000,1,0", "1000,1,4"));
    app.spawn_live_sync_disk_parse();
    keep(&mut app);
    assert!(!app.edit_disputed() && has_clap(&app, 1000.));
    save(&mut app, &scratch);
}

#[test]
fn a_refused_save_shows_the_notice_at_once() {
    let scratch = Scratch::new("keep-refused");
    let (mut app, path) = unsaved_clap(&scratch);
    app.doc_session.osu_watch.set_timings(Duration::from_secs(3600), Duration::ZERO);
    app.doc_session.osu_watch.reset_for(&path);
    in_osu(&path, |text| text + AWAY);
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    let error = app.take_error().unwrap();
    assert_eq!(error, "This difficulty changed on disk, so nothing was saved. Press Keep my edits or Reload from disk at the bottom, then save.");
    keep(&mut app);
    save(&mut app, &scratch);
}

#[test]
fn reload_ends_the_choice() {
    let scratch = Scratch::new("keep-then-reload");
    let (mut app, path) = unsaved_clap(&scratch);
    osu_saves(&mut app, &path, |text| text + AWAY);
    app.keep_my_edits();
    app.reload_from_disk();
    wait(&mut app);
    assert!(!app.is_dirty() && !has_clap(&app, 1000.) && !app.keeping_my_edits());
    // The next change is asked about as always.
    edit(&mut app, |hits| hits.add_hit(MomentId(0), clap()));
    osu_saves(&mut app, &path, |text| text.replace("300,50,9000", "300,50,9500"));
    assert!(app.can_keep_my_edits() && has_clap(&app, 1000.));
}

const SLIDERS: &str = "100,100,1000,1,0,0:0:0:0:\n100,100,2000,2,0,L|660:100,1,560\n100,100,6000,2,0,L|240:100,1,140\n";

#[test]
fn an_unsaved_slider_sound_without_a_slider_asks_first() {
    for tick in [false, true] {
        let scratch = Scratch::new("keep-slider-asks");
        let (mut app, path) = plain(&scratch, SLIDERS);
        edit(&mut app, |hits| hits.add_hit(MomentId(0), clap()));
        if tick {
            wav(&scratch.path("map/soft-slidertick3.wav"), 5000);
            app.set_slider_tick_override(0, 2500., Some((SampleSet::Soft, 3))).unwrap();
        } else {
            edit(&mut app, |hits| hits.set_body_whistle(0, true));
        }
        osu_saves(&mut app, &path, |text| text.replace("100,100,2000,", "100,100,2100,"));
        for go_on in [false, true] {
            let (before, generation) = (voices(&app), app.document_generation());
            app.keep_my_edits();
            until(&mut app, "the question", |app| app.keep_edits_question().is_some());
            let question = app.keep_edits_question().unwrap();
            assert_eq!((question.sliders, question.times.as_str()), (1, "00:02.000"), "tick {tick}");
            assert!(!app.can_keep_my_edits() && app.external_osu_changed());
            assert_eq!((voices(&app), app.document_generation()), (before, generation), "nothing merges before the answer");
            app.answer_keep_edits(go_on);
            assert!(app.keep_edits_question().is_none());
            assert_eq!(app.can_keep_my_edits(), !go_on, "Cancel leaves the notice");
        }
        until(&mut app, "the merge", |app| !app.external_osu_changed());
        assert!(has_clap(&app, 1000.));
        save(&mut app, &scratch);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("100,100,1000,1,8,") && text.contains("100,100,2100,2,0,"), "{text}");
    }
}

#[test]
fn a_slider_sound_that_was_saved_is_no_question() {
    let scratch = Scratch::new("keep-slider-saved");
    let (mut app, path) = plain(&scratch, SLIDERS);
    edit(&mut app, |hits| hits.set_body_whistle(0, true));
    save(&mut app, &scratch);
    edit(&mut app, |hits| hits.add_hit(MomentId(0), clap()));
    let slider = fs::read_to_string(&path).unwrap().lines().find(|line| line.starts_with("100,100,2000,")).unwrap().to_owned();
    osu_saves(&mut app, &path, |text| text.lines().filter(|line| *line != slider).map(|line| format!("{line}\n")).collect());
    keep(&mut app);
    assert!(app.keep_edits_question().is_none() && has_clap(&app, 1000.));
    save(&mut app, &scratch);
}

#[test]
fn an_unsaved_slider_sound_stays_on_its_slider() {
    let scratch = Scratch::new("keep-slider-stays");
    let (mut app, path) = plain(&scratch, SLIDERS);
    edit(&mut app, |hits| hits.set_body_set(1, SampleSet::Drum));
    save(&mut app, &scratch);
    // Back to how the map was opened: an edit, though it looks like none.
    edit(&mut app, |hits| hits.set_body_set(1, SampleSet::Normal));
    osu_saves(&mut app, &path, |text| text + AWAY);
    keep(&mut app);
    let set = |app: &Application| app.document().unwrap().composer.hitsounds().bodies()[1].set();
    assert_eq!(set(&app), Some(SampleSet::Normal));
    save(&mut app, &scratch);
    assert_eq!(set(&cold(&scratch, &path)), Some(SampleSet::Normal));
}

#[test]
fn unsaved_keysounds_stay_as_they_are() {
    let scratch = Scratch::new("keep-keysounds");
    let (mut app, path) = plain(&scratch, SLIDERS);
    let notes = |app: &Application| app.keysound.keysounds.document.tracks.iter().flat_map(|t| &t.notes).map(|n| n.start_ms).collect::<Vec<_>>();
    app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    let id = app.keysound.keysounds.document.tracks[0].id;
    app.keysounds_action(&serde_json::json!({ "kind": "add_note", "trackId": id, "startMs": 1500.0, "endMs": 1700.0, "pitch": 60, "velocity": 100 })).unwrap();
    edit(&mut app, |hits| hits.add_hit(MomentId(0), clap()));
    osu_saves(&mut app, &path, |text| text + AWAY);
    keep(&mut app);
    assert!(app.has_dirty_keysounds() && notes(&app) == [1500.0]);

    // A crash now brings back both, on osu!'s version.
    app.autosave_recovery_now();
    drop(app);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let offer = app.recovery_offers().unwrap().remove(0);
    app.restore_recovery(&offer.id).unwrap();
    wait(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());
    assert!(has_clap(&app, 1000.) && notes(&app) == [1500.0]);
    save(&mut app, &scratch);
    assert!(app.recovery_offers().unwrap().is_empty() && objects(&path).contains(&9000));
    drop(app);
    assert_eq!(notes(&cold(&scratch, &path)), [1500.0]);
}
