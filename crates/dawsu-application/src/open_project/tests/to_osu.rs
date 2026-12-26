//! Tasks 13 to 15 of the project file plan, through the steps of the window: save first, choose the
//! folder, export, and open the map in osu!'s folder afterwards.

use super::*;
use crate::project_file::to_osu::State;

/// Waits for the check of what the window shows now.
fn check(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        app.poll();
        let window = app.to_osu().expect("the window is open");
        if !window.is_checking() && (window.plan().is_some() || window.error().is_some()) {
            return;
        }
        assert!(Instant::now() < deadline, "not checked");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn polls(app: &mut Application) {
    for _ in 0..20 {
        app.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn save(app: &mut Application) {
    app.save();
    settle(app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        settle(app);
    }
    assert!(!app.is_dirty(), "{}", app.status());
}

fn export(app: &mut Application) {
    app.open_to_osu();
    check(app);
    assert!(app.can_export_to_osu(), "{:?} {:?}", app.to_osu().unwrap().plan(), app.to_osu().unwrap().error());
    app.export_to_osu();
    settle(app);
    check(app);
    let window = app.to_osu().unwrap();
    assert_eq!(window.error(), None);
    assert!(window.done().is_some());
    assert_eq!(window.plan().unwrap().changed_difficulties(), 0, "osu! has it now");
}

#[test]
fn export_writes_the_saved_project_into_osu() {
    let desk = Desk::new("open-project-to-osu");
    let mut app = desk.project();
    let easy = std::fs::read(desk.map.with_file_name("easy.osu")).unwrap();
    add_clap(&mut app);
    app.open_to_osu();
    polls(&mut app);
    let window = app.to_osu().unwrap();
    assert_eq!(window.folder(), Some(desk.map.parent().unwrap().canonicalize().unwrap().as_path()), "the map the project was made from");
    assert!(window.plan().is_none() && !window.is_checking() && !app.can_export_to_osu(), "unsaved work is saved first");

    save(&mut app);
    check(&mut app);
    let plan = app.to_osu().unwrap().plan().unwrap();
    assert_eq!(plan.difficulties.iter().map(|row| (row.state, row.changes)).collect::<Vec<_>>(), [(State::Same, false), (State::Same, true)]);
    export(&mut app);
    let working = app.document().unwrap().path.clone();
    assert_eq!(std::fs::read(&desk.map).unwrap(), std::fs::read(&working).unwrap());
    assert_eq!(std::fs::read(desk.map.with_file_name("easy.osu")).unwrap(), easy);
    // The new sound is the silent hitnormal under the clap.
    assert!(app.status().contains("Exported 1 difficulty, 1 new sound to") && app.status().contains("Ctrl+L"), "{}", app.status());
    assert!(!app.is_dirty(), "an Export is no change to the project");

    name_lane(&mut app, "Snare");
    app.export_to_osu();
    assert!(!app.is_busy() && app.is_dirty(), "a change right before the click is not left out silently");
    app.poll();
    assert_eq!(app.to_osu().unwrap().done(), None, "and the window does not say any more that all is exported");

    app.close_to_osu();
    assert!(app.to_osu().is_none());
    app.open_to_osu();
    app.close_document();
    assert!(app.to_osu().is_none(), "the window goes with its project");
}

#[test]
fn a_choice_starts_a_new_check() {
    let desk = Desk::new("open-project-to-osu-choice");
    let mut app = desk.project();
    app.open_to_osu();
    check(&mut app);
    app.choose_for_osu("easy.osu", false);
    assert!(!app.can_export_to_osu(), "not what the window showed");
    app.poll();
    check(&mut app);
    assert!(!app.to_osu().unwrap().plan().unwrap().difficulties[0].chosen);
    app.choose_for_osu("hard.osu", false);
    app.poll();
    check(&mut app);
    assert!(!app.can_export_to_osu(), "nothing is chosen");
}

/// Checks again after something changed in osu!.
fn check_again(app: &mut Application) {
    app.check_to_osu_again();
    app.poll();
    check(app);
}

fn hard(app: &Application) -> &crate::project_file::to_osu::Row {
    app.to_osu().unwrap().plan().unwrap().difficulties.iter().find(|row| row.file == "hard.osu").unwrap()
}

#[test]
fn using_the_projects_hits_counts_for_one_export() {
    let desk = Desk::new("open-project-to-osu-replace");
    let mut app = desk.project();
    add_clap(&mut app);
    save(&mut app);
    export(&mut app);
    let ours = std::fs::read_to_string(&desk.map).unwrap();
    let clapped = ours.replace("256,192,1500,1,0,", "256,192,1500,1,8,");
    assert_ne!(clapped, ours);
    std::fs::write(&desk.map, &clapped).unwrap();
    check_again(&mut app);
    assert_eq!((hard(&app).kept, hard(&app).changes), (1, false));
    export(&mut app);
    assert_eq!(app.status(), "Nothing was written to osu!. 1 hit changed in osu! stays.");
    assert_eq!(std::fs::read_to_string(&desk.map).unwrap(), clapped);

    app.replace_in_osu("hard.osu", true);
    app.poll();
    check(&mut app);
    assert!(hard(&app).replaced && hard(&app).changes);
    app.replace_in_osu("hard.osu", false);
    app.poll();
    check(&mut app);
    assert!(!hard(&app).replaced && hard(&app).kept == 1, "the mapper can take it back");
    app.replace_in_osu("hard.osu", true);
    app.poll();
    export(&mut app);
    assert!(app.status().starts_with("Exported 1 difficulty to ") && !app.status().contains("stay"), "{}", app.status());
    assert!(std::fs::read_to_string(&desk.map).unwrap().contains("256,192,1500,1,0,"));

    let again = std::fs::read_to_string(&desk.map).unwrap().replace("256,192,1500,1,0,", "256,192,1500,1,8,");
    std::fs::write(&desk.map, &again).unwrap();
    check_again(&mut app);
    assert!(!hard(&app).replaced && hard(&app).kept == 1, "what changes afterwards stays again");
    export(&mut app);
    assert_eq!(std::fs::read_to_string(&desk.map).unwrap(), again);
}

#[test]
fn a_timed_sample_that_stays_away_is_named_after_the_export() {
    let desk = Desk::new("open-project-to-osu-timed-away");
    let sample = "Sample,1200,0,\"soft-hitclap2.wav\",70\r\n";
    let map = MAP.replace("[TimingPoints]", &format!("[Events]\r\n{sample}\r\n[TimingPoints]"));
    std::fs::write(&desk.map, &map).unwrap();
    let mut app = desk.project();
    std::fs::write(&desk.map, map.replace(sample, "")).unwrap();
    export(&mut app);
    assert_eq!(app.status(), "Nothing was written to osu!. 1 timed sample that is gone in osu! stays away.");
    app.replace_in_osu("hard.osu", true);
    app.poll();
    export(&mut app);
    assert!(app.status().starts_with("Exported 1 difficulty to "), "{}", app.status());
    assert!(std::fs::read_to_string(&desk.map).unwrap().contains(sample));
}

#[test]
fn a_difficulty_that_dawsu_cannot_judge_is_named_after_the_export() {
    let desk = Desk::new("open-project-to-osu-unsure");
    let mut app = desk.project();
    let id = app.doc_session.project_file.as_ref().unwrap().state.origin.project_id.clone();
    std::fs::remove_dir_all(desk.scratch.path("data/project-links").join(id)).unwrap();
    add_clap(&mut app);
    save(&mut app);
    let theirs = std::fs::read_to_string(&desk.map).unwrap().replace("256,192,1500,1,0,", "256,192,1500,1,8,");
    std::fs::write(&desk.map, &theirs).unwrap();
    app.open_to_osu();
    check(&mut app);
    assert!(hard(&app).unsure && !hard(&app).chosen);
    export(&mut app);
    assert_eq!(app.status(), "Nothing was written to osu!. Hard stays as it is.");
    assert_eq!(std::fs::read_to_string(&desk.map).unwrap(), theirs);

    app.choose_for_osu("hard.osu", true);
    app.poll();
    export(&mut app);
    assert!(!std::fs::read_to_string(&desk.map).unwrap().contains("256,192,1500,1,8,"));
    assert!(app.to_osu().unwrap().choices.difficulties.is_empty(), "the choice was for that Export");
    assert!(hard(&app).chosen && !hard(&app).unsure, "dawsu! knows it now");
}

/// Switching a difficulty off and on again is no answer to a question that comes later.
#[test]
fn a_switch_from_before_does_not_replace_hitsounds_that_dawsu_cannot_judge() {
    let desk = Desk::new("open-project-to-osu-switch");
    let mut app = desk.project();
    app.open_to_osu();
    check(&mut app);
    for on in [false, true] {
        app.choose_for_osu("hard.osu", on);
        app.poll();
        check(&mut app);
        assert_eq!(hard(&app).chosen, on);
    }
    add_clap(&mut app);
    save(&mut app);
    let ours = std::fs::read_to_string(&desk.map).unwrap();
    // Other circles, near enough for the project's hits.
    let guest = |late: u32| {
        let (head, _) = ours.split_once("[HitObjects]").unwrap();
        let circles: String = [1000, 1500, 1800].map(|time| format!("{},40,{},1,8,0:0:0:0:\n", time / 50, time + late)).concat();
        std::fs::write(&desk.map, format!("{head}[HitObjects]\n{circles}")).unwrap();
    };
    guest(3);
    check_again(&mut app);
    assert!(hard(&app).unsure && !hard(&app).chosen);

    // Nor is adding it, once it is in osu!.
    std::fs::remove_file(&desk.map).unwrap();
    check_again(&mut app);
    app.choose_for_osu("hard.osu", true);
    app.poll();
    export(&mut app);
    guest(4);
    check_again(&mut app);
    assert!(hard(&app).unsure && !hard(&app).chosen);
}

/// Nor is switching it off and on while the check still runs.
#[test]
fn a_switch_during_the_check_does_not_replace_hitsounds_that_dawsu_cannot_judge() {
    let desk = Desk::new("open-project-to-osu-quick-switch");
    let mut app = desk.project();
    app.open_to_osu();
    check(&mut app);
    app.choose_for_osu("hard.osu", false);
    app.poll();
    let window = app.to_osu().unwrap();
    assert!(window.is_checking() && window.plan().is_none(), "the check of the first click still runs");
    app.choose_for_osu("hard.osu", true);
    app.poll();
    check(&mut app);
    assert!(hard(&app).chosen);
    add_clap(&mut app);
    save(&mut app);
    // Other circles, near enough for the project's hits.
    let ours = std::fs::read_to_string(&desk.map).unwrap();
    let (head, _) = ours.split_once("[HitObjects]").unwrap();
    let circles: String = [1000, 1500, 1800].map(|time| format!("{},40,{},1,8,0:0:0:0:\n", time / 50, time + 3)).concat();
    std::fs::write(&desk.map, format!("{head}[HitObjects]\n{circles}")).unwrap();
    check_again(&mut app);
    assert!(hard(&app).unsure && !hard(&app).chosen, "the Export would replace the hitsounds of the other circles");
}

#[test]
fn agreeing_to_replace_a_sound_counts_for_one_export() {
    let desk = Desk::new("open-project-to-osu-agree");
    let mut app = desk.project();
    add_clap(&mut app);
    save(&mut app);
    // Save gives the clap a number of its own.
    let sound = desk.map.with_file_name("soft-hitclap3.wav");
    app.open_to_osu();
    for theirs in [3000, 4000] {
        std::fs::write(&sound, wave(theirs)).unwrap();
        app.check_to_osu_again();
        app.poll();
        check(&mut app);
        let plan = app.to_osu().unwrap().plan().unwrap();
        assert!(plan.blocked(), "the mapper is asked every time, also for {theirs}: {plan:?}");
        app.export_to_osu();
        assert_eq!(std::fs::read(&sound).unwrap(), wave(theirs));
        app.agree_in_osu(true);
        app.poll();
        check(&mut app);
        assert!(app.can_export_to_osu());
        app.export_to_osu();
        settle(&mut app);
        check(&mut app);
        assert_eq!(app.to_osu().unwrap().error(), None);
        assert_eq!(std::fs::read(&sound).unwrap(), wave(2000));
    }
    // One that stops counts, too: the mapper did not see the newest sound.
    std::fs::write(&sound, wave(5000)).unwrap();
    app.check_to_osu_again();
    app.poll();
    check(&mut app);
    app.agree_in_osu(true);
    app.poll();
    check(&mut app);
    std::fs::write(&sound, wave(6000)).unwrap();
    app.export_to_osu();
    settle(&mut app);
    check(&mut app);
    let window = app.to_osu().unwrap();
    assert!(window.error().unwrap().contains("changed since the check"), "{:?}", window.error());
    assert!(window.plan().unwrap().blocked());
    assert_eq!(std::fs::read(&sound).unwrap(), wave(6000));
}

/// So the first Export does not take them for the mapper's own.
#[test]
fn a_new_project_remembers_the_timed_samples_that_osu_has() {
    let desk = Desk::new("open-project-to-osu-timed");
    let events = "[Events]\r\nSample,1200,0,\"soft-hitclap2.wav\",70\r\n\r\n[TimingPoints]";
    std::fs::write(&desk.map, MAP.replace("[TimingPoints]", events)).unwrap();
    let app = desk.project();
    let id = app.doc_session.project_file.as_ref().unwrap().state.origin.project_id.clone();
    let exported = links::read(&desk.scratch.path("data"), &id).unwrap().exported.unwrap();
    assert_eq!(exported.difficulties["hard.osu"].timed.len(), 1);
    assert!(exported.difficulties["easy.osu"].timed.is_empty());
}

#[test]
fn a_new_project_remembers_each_difficulty_as_osu_has_it() {
    let desk = Desk::new("open-project-to-osu-versions");
    let app = desk.project();
    let id = app.doc_session.project_file.as_ref().unwrap().state.origin.project_id.clone();
    for name in ["hard.osu", "easy.osu"] {
        let bytes = std::fs::read(desk.map.with_file_name(name)).unwrap();
        let sha256 = dawsu_foundation::digest::sha256_hex(&bytes);
        let (file, own) = links::known(&desk.scratch.path("data"), &id, &sha256).unwrap().expect(name);
        assert_eq!(file.to_bytes(), bytes);
        assert!(own.is_empty());
    }
}

#[test]
fn a_project_without_a_known_map_asks_for_the_folder_once() {
    let desk = Desk::new("open-project-to-osu-folder");
    let mut app = desk.project();
    let songs = desk.map.parent().unwrap();
    let moved = desk.scratch.path("Songs/moved");
    std::fs::rename(songs, &moved).unwrap();
    app.open_to_osu();
    polls(&mut app);
    let window = app.to_osu().unwrap();
    assert!(window.folder().is_none() && window.plan().is_none() && window.error().is_none());

    app.set_to_osu_folder(&desk.scratch.path("data"));
    assert!(app.to_osu().unwrap().error().unwrap().contains("own folders"));
    app.set_to_osu_folder(&desk.scratch.path("Projects"));
    app.poll();
    check(&mut app);
    assert!(app.to_osu().unwrap().error().unwrap().contains("no difficulty"));
    assert!(!app.can_export_to_osu());
    app.set_to_osu_folder(&moved);
    assert_eq!(app.to_osu().unwrap().error(), None);
    export(&mut app);
    app.close_to_osu();
    app.open_to_osu();
    assert_eq!(app.to_osu().unwrap().folder(), Some(moved.canonicalize().unwrap().as_path()), "it is known now");
}

/// Two sounds that one hit cannot play without a mix.
fn clack() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(3) }
}

fn tap_and_clack(app: &mut Application, at: MomentId, volume: i32) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Tap and Clack", |hits| {
        for sound in [clap(), clack()] {
            hits.add_hit(at, sound);
        }
        hits.set_hit_volume(at, &clack(), volume);
    });
}

#[test]
fn the_map_in_osu_opens_with_the_lanes_hits_and_volumes_of_the_project() {
    let desk = Desk::new("open-project-to-osu-open");
    std::fs::write(desk.map.with_file_name("soft-hitclap3.wav"), wave(-1500)).unwrap();
    // Without the video, which a project leaves out, the two folders list the same files.
    std::fs::remove_file(desk.map.with_file_name("video.mp4")).unwrap();
    let mut app = desk.project();
    let mut layout = app.document().unwrap().lane_layout.clone().unwrap_or_default();
    layout.lane_names.insert(lane_key(&clap()), "Tap".into());
    layout.lane_names.insert(lane_key(&clack()), "Clack".into());
    app.set_lane_layout(layout).unwrap();
    for (moment, volume) in [(MomentId(0), 35), (MomentId(1), 50)] {
        tap_and_clack(&mut app, moment, volume);
        save(&mut app);
        export(&mut app);
        // Compared with the project as it opens again: every map that has a mix lists the mix's own
        // sound then, too.
        drop(app);
        app = desk.open(&desk.target);
        for time in ["first", "second"] {
            let there = desk.open(&desk.map);
            assert!(there.project_file().is_none(), "the map in osu!, not the project");
            let (ours, theirs) = (app.document().unwrap(), there.document().unwrap());
            assert!(ours.composer.hitsounds().moment(moment).has_hit(&clack()), "both sounds are hits");
            assert_eq!(theirs.composer.hitsounds(), ours.composer.hitsounds(), "the {time} time");
            assert_eq!(theirs.composer.lanes, ours.composer.lanes, "no extra lanes, the {time} time");
            assert_eq!(theirs.lane_layout(), ours.lane_layout());
            assert!(!there.is_dirty());
            assert!(there.recovery_offers().unwrap().is_empty());
        }
    }
}

#[test]
fn an_osz_of_a_project_names_the_video_it_does_not_have() {
    let desk = Desk::new("open-project-osz");
    let mut app = desk.project();
    app.request_export_osz(desk.scratch.path("Song.osz"));
    settle(&mut app);
    assert!(app.status().contains("Exported Song.osz") && app.status().contains("not in it: video.mp4"), "{}", app.status());
    let mut app = desk.open(&desk.map);
    app.request_export_osz(desk.scratch.path("Map.osz"));
    settle(&mut app);
    assert!(!app.status().contains("video"), "{}", app.status());
}

#[test]
fn a_recovery_copy_that_does_not_restore_leaves_no_question() {
    let desk = Desk::new("open-project-no-restore");
    let mut app = desk.project();
    add_clap(&mut app);
    app.refresh_recovery_edit();
    app.write_recovery_copy().unwrap().expect("a copy");
    let map = app.document().unwrap().path.clone();
    drop(app);
    // The copy was made of another state of the difficulty.
    std::fs::write(&map, MAP.replace("256,192,1500", "300,192,1500")).unwrap();

    let mut app = desk.window();
    let offer = app.recovery_offers().unwrap().remove(0);
    app.restore_recovery(&offer.id).unwrap();
    wait(&mut app);
    assert!(app.document().is_none() && app.error().is_some());
    app.set_error(None);
    app.discard_recovery(&offer.id).unwrap();
    app.request_open(desk.target.clone());
    settle(&mut app);
    assert_eq!(app.project_question(), None);
    assert_eq!(app.project_file(), Some(desk.target.as_path()));
}
