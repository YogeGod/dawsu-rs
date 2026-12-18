//! Custom slider-tick sounds through Save, reopen and crash recovery: the restore line after a
//! tick puts back what Save writes, and a recovery copy brings saved and unsaved tick sounds back.

use super::*;
use std::fs;

/// One slider from 1000 to 3000 ms with ticks at 1500, 2000 and 2500 ms; the red line's volume is 60.
const LONG_SLIDER: &str = concat!(
    "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
    "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
    "100,100,1000,2,0,L|660:100,1,560,0|0,0:0|0:0,0:0:0:0:\n",
);

fn app_in(scratch: &Scratch) -> Application {
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    app.shell.preferences.default_samples = scratch.path("defaults");
    app
}

fn open_map(scratch: &Scratch, folder: &str) -> (PathBuf, Application) {
    let path = scratch.path(folder).join("Map.osu");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, LONG_SLIDER).unwrap();
    let mut app = app_in(scratch);
    open(&mut app, path.clone());
    assert_eq!(app.slider_body_info(0).unwrap().tick_times_ms, [1500.0, 2000.0, 2500.0]);
    (path, app)
}

fn save(app: &mut Application) {
    app.save();
    wait(app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        wait(app);
    }
    assert!(app.shell.error.is_none() && !app.is_dirty(), "{:?}", app.shell.error);
}

fn body_volume(app: &mut Application, volume: i32) {
    let whistle = app.slider_body_info(0).unwrap().whistle;
    app.edit_slider_body_at(0, None, None, whistle, volume).unwrap();
}

fn timing_lines(path: &Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap();
    let section = text.split("[TimingPoints]").nth(1).unwrap().split("[HitObjects]").next().unwrap();
    section.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

/// The timing lines of a Save that only changed the slider body volume to 80.
fn volume_only_save(scratch: &Scratch) -> (PathBuf, Vec<String>) {
    let (path, mut app) = open_map(scratch, "volume-only");
    body_volume(&mut app, 80);
    save(&mut app);
    let lines = timing_lines(&path);
    assert!(lines.iter().any(|l| l.starts_with("1000,") && l.contains(",80,")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("3000,") && l.contains(",60,")), "the slider end puts 60 back: {lines:?}");
    (path, lines)
}

fn with_tick_lines(mut lines: Vec<String>, tick: &str, restore: &str) -> Vec<String> {
    let at = lines.iter().position(|l| l.starts_with("1000,")).unwrap() + 1;
    lines.splice(at..at, [tick.to_owned(), restore.to_owned()]);
    lines
}

#[test]
fn a_tick_sound_after_a_body_volume_change_restores_the_saved_volume() {
    let scratch = Scratch::new("tick-restore-saved-volume");
    let (_, volume_only) = volume_only_save(&scratch);
    let (path, mut app) = open_map(&scratch, "tick");
    body_volume(&mut app, 80);
    app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 2))).unwrap();
    save(&mut app);
    let expected = with_tick_lines(volume_only, "1500,-100.000000,4,3,2,80,0,0", "1505,-100.000000,4,2,1,80,0,0");
    assert_eq!(timing_lines(&path), expected, "the restore line puts back the saved volume 80, and the slider end still puts back 60");
}

#[test]
fn a_saved_tick_sound_follows_a_later_body_volume_change() {
    let scratch = Scratch::new("tick-restore-later-volume");
    let (_, volume_only) = volume_only_save(&scratch);
    let (path, mut app) = open_map(&scratch, "tick");
    app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 2))).unwrap();
    save(&mut app);
    drop(app);
    let mut reopened = app_in(&scratch);
    open(&mut reopened, path.clone());
    body_volume(&mut reopened, 80);
    save(&mut reopened);
    let expected = with_tick_lines(volume_only, "1500,-100.000000,4,3,2,60,0,0", "1505,-100.000000,4,2,1,80,0,0");
    assert_eq!(timing_lines(&path), expected, "the tick keeps its own volume; its restore line puts back the new body volume");
}

#[test]
fn clearing_a_reopened_tick_sound_gives_the_volume_only_save() {
    let scratch = Scratch::new("tick-reopen-clear");
    let (volume_only_path, _) = volume_only_save(&scratch);
    let (path, mut app) = open_map(&scratch, "tick");
    body_volume(&mut app, 80);
    app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 2))).unwrap();
    save(&mut app);
    drop(app);
    let mut reopened = app_in(&scratch);
    open(&mut reopened, path.clone());
    assert_eq!(reopened.slider_tick_override_at(1500.0), Some((SampleSet::Drum, 2)));
    reopened.set_slider_tick_override(0, 1500.0, None).unwrap();
    assert_eq!(reopened.slider_tick_override_at(1500.0), None);
    save(&mut reopened);
    assert_eq!(fs::read_to_string(&path).unwrap(), fs::read_to_string(&volume_only_path).unwrap(), "both tick lines are gone, nothing else changes");
}

/// Writes a recovery copy as a crash would leave it, then restores it in a new session.
fn crash_and_restore(scratch: &Scratch, mut app: Application) -> Application {
    app.refresh_recovery_edit();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    drop(app);
    let mut restored = app_in(scratch);
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    restored
}

fn hit_volumes(app: &Application) -> Vec<i32> {
    app.document().unwrap().composer.hitsounds().moments().iter().filter(|m| m.hits().next().is_some()).map(|m| m.volume()).collect()
}

#[test]
fn recovery_undo_restores_both_saved_and_unsaved_tick_changes() {
    let scratch = Scratch::new("recover-tick-undo");
    let (_, mut app) = open_map(&scratch, "map");
    app.set_slider_tick_override(0, 1500., Some((SampleSet::Soft, 3))).unwrap();
    save(&mut app);
    app.set_slider_tick_override(0, 1500., None).unwrap();
    app.set_slider_tick_override(0, 2500., Some((SampleSet::Drum, 4))).unwrap();
    let mut restored = crash_and_restore(&scratch, app);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    restored.command("undo");
    assert_eq!(restored.slider_tick_override_at(1500.), Some((SampleSet::Soft, 3)));
    assert_eq!(restored.slider_tick_override_at(2500.), None);
    restored.command("redo");
    assert_eq!(restored.slider_tick_override_at(1500.), None);
    assert_eq!(restored.slider_tick_override_at(2500.), Some((SampleSet::Drum, 4)));
}

#[test]
fn recovery_custom_tick_is_staged_and_avoids_sibling_indexes() {
    let scratch = Scratch::new("recover-tick-import");
    let (path, mut app) = open_map(&scratch, "map");
    let root = path.parent().unwrap();
    fs::write(root.join("Other.osu"), LONG_SLIDER.replace("4,2,1,60", "4,2,2,60")).unwrap();
    let source = scratch.path("tick.wav");
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    fs::write(&source, wav).unwrap();
    let (_, index, name) = app.import_custom_slidertick_sample(0, 1500., SampleSet::Soft, &source).unwrap();
    assert_ne!(index, 2);
    assert!(!root.join(&name).exists());
    save(&mut app);
    assert_eq!(fs::read(root.join(&name)).unwrap(), wav);
}

#[test]
fn recovery_keeps_slider_body_edits_before_and_after_save() {
    for saved in [false, true] {
        let scratch = Scratch::new("recover-slider-body");
        let (_, mut app) = open_map(&scratch, "body");
        body_volume(&mut app, 80);
        if saved {
            save(&mut app);
            body_volume(&mut app, 35);
        }
        let expected = app.document().unwrap().composer.hitsounds().bodies()[0].state();
        let mut restored = crash_and_restore(&scratch, app);
        assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
        assert_eq!(restored.document().unwrap().composer.hitsounds().bodies()[0].state(), expected);
        if saved {
            restored.command("undo");
            assert_eq!(restored.slider_body_info(0).unwrap().volume, 80);
        }
    }
}

#[test]
fn a_recovery_copy_made_after_a_save_restores_with_or_without_a_tick_sound() {
    for tick_before_save in [false, true] {
        let scratch = Scratch::new(if tick_before_save { "tick-recovery-after-save" } else { "tick-recovery-after-save-control" });
        let (_, mut app) = open_map(&scratch, "map");
        if tick_before_save {
            app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 2))).unwrap();
        } else {
            app.command("selectAll");
            app.selection_volume(45, false);
        }
        save(&mut app);
        app.command("selectAll");
        app.selection_volume(50, false);
        let restored = crash_and_restore(&scratch, app);
        assert!(restored.shell.error.is_none(), "tick sound saved: {tick_before_save}: {:?}", restored.shell.error);
        assert!(restored.is_dirty(), "the edit after the Save is unsaved again");
        assert!(!hit_volumes(&restored).is_empty() && hit_volumes(&restored).iter().all(|&v| v == 50), "{:?}", hit_volumes(&restored));
        let expected = tick_before_save.then_some((SampleSet::Drum, 2));
        assert_eq!(restored.slider_tick_override_at(1500.0), expected);
    }
}

/// Restores a crash copy of `app` and saves it; the `.osu` must equal what `app` itself saves.
fn restore_saves_like_the_session(scratch: &Scratch, path: &Path, mut app: Application, check: impl Fn(&Application)) {
    app.refresh_recovery_edit();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let on_disk = fs::read(path).unwrap();
    save(&mut app);
    let expected = fs::read_to_string(path).unwrap();
    drop(app);
    fs::write(path, on_disk).unwrap();
    let mut restored = app_in(scratch);
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    assert!(restored.is_dirty(), "unsaved tick sounds are unsaved again");
    check(&restored);
    save(&mut restored);
    assert_eq!(fs::read_to_string(path).unwrap(), expected, "Save after the restore writes what the session would have");
}

#[test]
fn unsaved_tick_sound_changes_after_a_save_come_back_with_a_recovery_copy() {
    let scratch = Scratch::new("tick-recovery-unsaved-after-save");
    let (path, mut app) = open_map(&scratch, "map");
    app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 2))).unwrap();
    save(&mut app);
    app.set_slider_tick_override(0, 2000.0, Some((SampleSet::Drum, 3))).unwrap();
    app.set_slider_tick_override(0, 1500.0, None).unwrap();
    restore_saves_like_the_session(&scratch, &path, app, |restored| {
        assert_eq!(restored.slider_tick_override_at(1500.0), None, "the cleared saved tick sound stays cleared");
        assert_eq!(restored.slider_tick_override_at(2000.0), Some((SampleSet::Drum, 3)));
    });
}

#[test]
fn a_tick_sound_set_before_any_save_comes_back_with_a_recovery_copy() {
    let scratch = Scratch::new("tick-recovery-unsaved");
    let (path, mut app) = open_map(&scratch, "map");
    app.set_slider_tick_override(0, 2500.0, Some((SampleSet::Soft, 4))).unwrap();
    restore_saves_like_the_session(&scratch, &path, app, |restored| {
        assert_eq!(restored.slider_tick_override_at(2500.0), Some((SampleSet::Soft, 4)));
    });
}

#[test]
fn tick_undo_and_redo_after_saves_that_rewrote_its_restore_line() {
    let scratch = Scratch::new("tick-undo-redo-stale");
    let (volume_only_path, _) = volume_only_save(&scratch);
    let volume_only = fs::read_to_string(volume_only_path).unwrap();
    let (path, mut app) = open_map(&scratch, "tick");
    body_volume(&mut app, 80);
    app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 2))).unwrap();
    save(&mut app);
    let with_tick = fs::read_to_string(&path).unwrap();
    app.command("undo");
    assert_eq!(app.slider_tick_override_at(1500.0), None);
    save(&mut app);
    assert_eq!(fs::read_to_string(&path).unwrap(), volume_only, "Undo then Save gives the volume-only Save");
    app.command("redo");
    assert_eq!(app.slider_tick_override_at(1500.0), Some((SampleSet::Drum, 2)));
    save(&mut app);
    assert_eq!(fs::read_to_string(&path).unwrap(), with_tick, "Redo then Save gives the first Save back");
}

const TONE: &[u8] = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";

fn hitnormal(index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(index) }
}

#[test]
fn a_tick_sound_beside_a_sample_mix_saves_and_comes_back_with_a_recovery_copy() {
    let scratch = Scratch::new("tick-beside-mix");
    let defaults = scratch.path("defaults");
    fs::create_dir_all(&defaults).unwrap();
    for name in ["normal-hitnormal.wav", "normal-hitclap.wav"] {
        fs::write(defaults.join(name), TONE).unwrap();
    }
    let with_project = |scratch: &Scratch| {
        let mut app = app_in(scratch);
        app.doc_session.project_root = Some(scratch.path("projects"));
        app
    };
    let path = scratch.path("map").join("Map.osu");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, LONG_SLIDER.replace("0,500,4,2,1,60,1,0", "0,500,4,1,0,60,1,0")).unwrap();
    let mut app = with_project(&scratch);
    open(&mut app, path.clone());
    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &hitnormal(0)).unwrap();
    app.command("addNumberedLayer");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    // The slider head plays the skin's hitnormal and layer 2 at 40: Save writes a sample mix there.
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), hitnormal(2));
        hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &hitnormal(2), 40);
    });
    app.set_slider_tick_override(0, 1500.0, Some((SampleSet::Drum, 2))).unwrap();
    save_through_summary(&mut app, scratch.path("backups"));
    let lines = timing_lines(&path);
    let mix = lines.iter().find(|l| l.starts_with("1000,")).expect("the mix line on the slider head").split(',').nth(4).unwrap().to_owned();
    assert_ne!(mix, "0", "{lines:?}");
    assert_eq!(lines.last().map(String::as_str), Some("1505,-100.000000,4,1,0,60,0,0"), "the restore line puts back what Save wrote: {lines:?}");
    app.command("selectAll");
    app.selection_volume(50, false);
    app.refresh_recovery_edit();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    drop(app);
    let mut restored = with_project(&scratch);
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    assert_eq!(restored.slider_tick_override_at(1500.0), Some((SampleSet::Drum, 2)));
}

#[test]
fn a_tick_sound_on_the_ms_of_a_mappers_sv_line_keeps_that_sv_and_volume() {
    // Beat length 500.6: the first tick is at 1500.6 ms and its line goes to 1501, where the
    // mapper's line changes SV and volume.
    let map = LONG_SLIDER.replace("0,500,4,2,1,60,1,0\n", "0,500.6,4,2,1,60,1,0\n1501,-50,4,2,1,90,0,0\n");
    let scratch = Scratch::new("tick-on-mapper-sv-ms");
    let path = scratch.path("map").join("Map.osu");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, map).unwrap();
    let mut app = app_in(&scratch);
    open(&mut app, path.clone());
    let tick = app.slider_body_info(0).unwrap().tick_times_ms[0];
    assert!((tick - 1500.6).abs() < 1e-6, "{tick}");
    app.set_slider_tick_override(0, tick, Some((SampleSet::Drum, 2))).unwrap();
    save(&mut app);
    let lines = timing_lines(&path);
    assert_eq!(lines.last().map(String::as_str), Some("1506,-50.000000,4,2,1,90,0,0"), "the mapper's SV and volume stay in force: {lines:?}");
}

#[test]
fn undo_and_redo_of_a_tick_sound_on_the_ms_of_a_mappers_kiai_line_across_saves() {
    // The tick at 1500.6 ms goes to 1501, where the mapper's line sets SV, volume and kiai. Save
    // folds the two lines at 1501 into the tick line, which keeps that SV and kiai in force.
    let map = LONG_SLIDER.replace("0,500,4,2,1,60,1,0\n", "0,500.6,4,2,1,60,1,0\n1501,-50,4,2,1,90,0,1\n");
    let scratch = Scratch::new("tick-on-mapper-kiai-ms-undo");
    let path = scratch.path("map").join("Map.osu");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, &map).unwrap();
    let mut app = app_in(&scratch);
    open(&mut app, path.clone());
    let tick = app.slider_body_info(0).unwrap().tick_times_ms[0];
    app.set_slider_tick_override(0, tick, Some((SampleSet::Drum, 2))).unwrap();
    save(&mut app);
    let with_tick = ["0,500.6,4,2,1,60,1,0", "1501,-50.000000,4,3,2,60,0,1", "1506,-50.000000,4,2,1,90,0,1"];
    assert_eq!(timing_lines(&path), with_tick, "SV -50 and kiai stay in force at 1501 and after the restore line");
    app.command("undo");
    save(&mut app);
    assert_eq!(fs::read_to_string(&path).unwrap(), map, "Undo then Save puts the mapper's line back as it was");
    assert_eq!(app.slider_tick_override_at(tick), None);
    app.command("redo");
    assert_eq!(app.slider_tick_override_at(tick), Some((SampleSet::Drum, 2)));
    save(&mut app);
    assert_eq!(timing_lines(&path), with_tick, "Redo then Save gives the first Save back");
}

#[test]
fn recovery_after_deleting_an_owned_circle_keeps_original_ownership() {
    let scratch = Scratch::new("recovery-hs-ownership");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("test.osu");
    let original = include_bytes!("../../tests/project-fixture.osu");
    std::fs::write(&map, original).unwrap();
    let lane = SampleIdentity::File("voice.wav".into());
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    std::fs::write(folder.join("voice.wav"), wav).unwrap();

    let launch = || {
        let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut app, map.clone());
        app
    };
    let mut app = launch();
    app.set_hs_mode(true);
    // It rounds to the original, also centered circle's file time.
    app.doc_session.document.as_mut().unwrap().composer.add(1000.25, lane.clone(), 67, 0.0);
    save(&mut app);
    assert_eq!(app.document().unwrap().file.hit_objects().len(), 2);
    drop(app);

    let erase = |app: &mut Application| {
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let id = composer.hitsounds().moments().iter().position(|m| m.has_hit(&lane)).unwrap();
        composer.apply("Erase owned hit", |hits| hits.remove_hit(dawsu_hitsounding::MomentId(id), &lane));
    };
    let mut reopened = launch();
    erase(&mut reopened);
    save(&mut reopened);
    assert_eq!(std::fs::read(&map).unwrap(), original);
    reopened.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 33));
    reopened.refresh_recovery_edit();
    let offer = reopened.write_recovery_copy().unwrap().unwrap();
    drop(reopened);
    let mut restored = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    restored.doc_session.project_root = Some(scratch.path("projects"));
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    assert_eq!(restored.document().unwrap().owned_hs_circles.len(), 1);
    save(&mut restored);
    assert_eq!(restored.document().unwrap().file.hit_objects().len(), 1);
}

#[test]
fn imported_tick_on_mapper_kiai_line_survives_save_and_sweep() {
    for clean in [false, true] {
        let scratch = Scratch::new("tick-import-kiai");
        let path = scratch.path("map/Map.osu");
        let root = path.parent().unwrap();
        fs::create_dir_all(root).unwrap();
        let map = LONG_SLIDER.replace("0,500,4,2,1,60,1,0\n", "0,500.6,4,2,1,60,1,0\n1501,-50,4,2,1,90,0,1\n");
        fs::write(&path, map).unwrap();
        let source = scratch.path("tick.wav");
        wav(&source, 1234);
        let mut app = app_in(&scratch);
        app.doc_session.project_root = Some(scratch.path("projects"));
        app.shell.preferences.clean_redundant_greenlines = clean;
        open(&mut app, path.clone());
        let tick = app.slider_body_info(0).unwrap().tick_times_ms[0];
        assert!((tick - 1500.6).abs() < 0.001);
        let (set, index, name) = app.import_custom_slidertick_sample(0, tick, SampleSet::Drum, &source).unwrap();
        assert_eq!(name, format!("drum-slidertick{index}.wav"));
        let doc = app.document().unwrap();
        assert!(!doc.files.contains(&name));
        assert!(doc.pending.get(&name).is_some());
        assert!(app.custom_slidertick_samples().contains(&(set, index, name.clone())));
        save(&mut app);
        let doc = app.document().unwrap();
        assert_eq!(fs::read(root.join(&name)).unwrap(), fs::read(&source).unwrap());
        assert!(doc.files.contains(&name));
        assert!(doc.pending.get(&name).is_none());
        drop(app);
        let mut reopened = app_in(&scratch);
        reopened.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut reopened, path.clone());
        reopened.start_sweep(false);
        assert!(reopened.jobs.sweep.is_some());
        wait(&mut reopened);
        assert!(reopened.jobs.sweep.is_none());
        assert!(root.join(name).is_file());
    }
}

#[test]
fn check_written_refuses_an_omitted_custom_tick() {
    let scratch = Scratch::new("tick-omitted");
    let (path, mut app) = open_map(&scratch, "map");
    app.set_slider_tick_override(0, 1500., Some((SampleSet::Drum, 2))).unwrap();
    save(&mut app);
    let doc = app.document().unwrap();
    let editor = ["drum-slidertick2.wav".to_owned()];
    let check = |writes: &[String]| crate::pending::check_written(&doc.file, path.parent().unwrap(), writes, &editor, &doc.pending);
    assert_eq!(check(&[]).unwrap_err(), "Save would leave drum-slidertick2.wav out of the mapset while the difficulty plays it. Nothing was saved.");
    check(&[editor[0].to_ascii_uppercase()]).unwrap();
}
