use super::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_test_support::Scratch;
use std::fs;

const HEAD: &str = "osu file format v14\n\n[General]\nAudioFilename: song.mp3\nMode: 0\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:";
const TAIL: &str = "\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

fn clap(index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(index) }
}

/// Hard plays soft-hitclap2, Easy soft-hitclap3, the storyboard sb/boom and Easy's song is easy.mp3.
fn mapset(name: &str) -> (Scratch, Application) {
    let scratch = Scratch::new(name);
    let dir = scratch.path("mapset");
    fs::create_dir_all(dir.join("sb")).unwrap();
    fs::write(dir.join("hard.osu"), format!("{HEAD}Hard{TAIL}256,192,1000,1,8,2:2:2:0:\n256,192,1500,1,0,0:0:0:0:voice.wav\n")).unwrap();
    fs::write(dir.join("easy.osu"), format!("{HEAD}Easy{TAIL}256,192,1000,1,8,2:2:3:0:\n").replace("song.mp3", "easy.mp3")).unwrap();
    fs::write(dir.join("t.osb"), "[Events]\nSample,1000,0,\"sb\\boom.wav\",80\n").unwrap();
    let wav = crate::sample_checks::encode_pcm16_wav(&[0.3; 2_400], 44_100, 1).unwrap();
    for file in [
        "song.mp3",
        "easy.mp3",
        "soft-hitclap2.wav",
        "soft-hitclap3.wav",
        "soft-hitclap4.wav",
        "soft-hitwhistle2.wav",
        "voice.wav",
        "old kick.wav",
        "sb/boom.wav",
        "sb/bang.wav",
        "combobreak.wav",
    ] {
        fs::write(dir.join(file), &wav).unwrap();
    }
    fs::write(dir.join("bg.jpg"), b"x").unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.open_now(crate::OpenSource::Map(dir.join("hard.osu")));
    settle(&mut app);
    (scratch, app)
}

fn settle(app: &mut Application) {
    crate::tests::until(app, "the jobs", |app| app.document().is_some() && !app.is_busy() && !app.has_active_background_jobs());
}

fn find(app: &Application) -> UnusedSounds {
    find_unused_sounds(app.unused_sounds_request().unwrap()).unwrap()
}

fn names(found: &UnusedSounds) -> Vec<String> {
    found.files.iter().map(|f| f.name.replace('\\', "/")).collect()
}

#[test]
fn only_files_nothing_in_the_mapset_plays_are_listed_and_the_check_changes_nothing() {
    let (scratch, app) = mapset("unused-list");
    let before = dawsu_osu_format::list_folder(&scratch.path("mapset")).unwrap();
    // soft-hitwhistle2 shares index 2 with a played clap, but nothing plays it.
    assert_eq!(names(&find(&app)), ["old kick.wav", "sb/bang.wav", "soft-hitclap4.wav", "soft-hitwhistle2.wav"]);
    assert_eq!(dawsu_osu_format::list_folder(&scratch.path("mapset")).unwrap(), before);
}

/// Save puts a blank hitnormal beside a clap that is alone. No lane has it, but osu! plays it.
#[test]
fn a_blank_hitnormal_counts_as_played_after_a_save_and_after_reopening() {
    let (_scratch, mut app) = mapset("unused-blank");
    let map = app.document().unwrap().path.clone();
    app.doc_session.document.as_mut().unwrap().composer.apply("Clap only", |hits| {
        hits.set_moment_state(dawsu_hitsounding::MomentId(0), 70, [(clap(4), 70)]);
    });
    app.save();
    settle(&mut app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        settle(&mut app);
    }
    assert!(app.error().is_none() && !app.is_dirty(), "{:?}", app.error());
    for when in ["saved", "reopened"] {
        let played = app.played_files();
        assert!(played.contains("soft-hitnormal4.wav") && played.contains("soft-hitclap4.wav"), "{when}: {played:?}");
        assert!(!played.contains("soft-hitwhistle2.wav"), "{when}: {played:?}");
        app.open_now(crate::OpenSource::Map(map.clone()));
        settle(&mut app);
    }
}

/// A picked slider tick is in no hit and no lane, and before Save not in the file on disk.
#[test]
fn an_unsaved_slider_tick_keeps_its_file() {
    let scratch = Scratch::new("unused-tick");
    let dir = scratch.path("mapset");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("hard.osu"), format!("{HEAD}Hard{TAIL}100,100,1000,2,0,L|380:100,1,280\n")).unwrap();
    fs::write(dir.join("soft-slidertick2.wav"), crate::sample_checks::encode_pcm16_wav(&[0.3; 2_400], 44_100, 1).unwrap()).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.open_now(crate::OpenSource::Map(dir.join("hard.osu")));
    settle(&mut app);
    let file = "soft-slidertick2.wav".to_owned();
    assert!(!app.played_files().contains(&file) && names(&find(&app)).contains(&file));
    let tick = app.document().unwrap().composer.hitsounds().bodies()[0].ticks()[0].ms();
    app.set_slider_tick_override(0, tick, Some((SampleSet::Soft, 2))).unwrap();
    assert!(app.played_files().contains(&file) && !names(&find(&app)).contains(&file));
}

#[test]
fn a_stem_an_unsaved_hit_and_a_recovery_copy_keep_their_files_in_subfolders_too() {
    let (scratch, mut app) = mapset("unused-kept");
    assert!(names(&find(&app)).contains(&"sb/bang.wav".into()));
    app.playback.drum_stem_path = Some(scratch.path("mapset").join("Old Kick.wav"));
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(1000.0, SampleIdentity::File("sb\\bang.wav".into()), 70, 1.0);
    let left = names(&find(&app));
    assert!(!left.contains(&"sb/bang.wav".into()) && !left.contains(&"old kick.wav".into()), "{left:?}");

    let rules = KeepRules {
        used: &BTreeSet::new(),
        other_mode_indexes: &BTreeSet::new(),
        projects: &[],
        own_project: None,
        copies: &[SampleIdentity::File("sb/bang.wav".into())],
    };
    assert!(is_kept_by_rules("sb/bang.wav", "sb/bang.wav", &rules, false, false));

    let dir = scratch.path("mapset");
    let request = app.unused_sounds_request().unwrap();
    let _other = pending::Presence::enter(&scratch.path("data"), &dir.canonicalize().unwrap()).unwrap();
    assert_eq!(find_unused_sounds(request).unwrap_err(), OTHER_SESSION);
}

#[test]
fn chosen_files_go_with_a_copy_kept_and_the_rest_stays() {
    let (scratch, mut app) = mapset("unused-remove");
    let found = find(&app);
    app.remove_unused_sounds(&found, &[], &["old kick.wav".into(), "voice.wav".into()]).unwrap();
    let left = |name: &str| scratch.path("mapset").join(name).is_file();
    assert!(!left("old kick.wav") && left("soft-hitclap4.wav"));
    assert!(left("voice.wav"), "a file that was not listed is never removed");
    let copies = fs::read_dir(scratch.path("data/removed-unused")).unwrap().flatten().next().unwrap().path();
    assert_eq!(dawsu_osu_format::list_folder(&copies).unwrap(), ["old kick.wav"], "a copy under its own name");
    assert!(app.remove_unused_sounds(&found, &[], &["old kick.wav".into()]).is_err(), "already gone");
}

#[test]
fn a_lane_without_hits_goes_in_one_undo_step_and_a_played_one_is_not_listed() {
    let (_scratch, mut app) = mapset("unused-lanes");
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(1000.0, clap(4), 70, 1.0);
    let place = |app: &Application| app.document().unwrap().composer.hitsounds().moments().iter().position(|m| m.has_hit(&clap(4)));
    let moment = place(&app).unwrap();
    assert!(!find(&app).files.iter().any(|f| f.name == "soft-hitclap4.wav"), "an unsaved hit plays it");
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.apply("Delete", |hits| hits.remove_hit(dawsu_hitsounding::MomentId(moment), &clap(4)));

    let found = find(&app);
    let lanes: Vec<_> = found.lanes.iter().map(|l| l.lane.clone()).collect();
    assert!(lanes.contains(&clap(4)) && !lanes.contains(&clap(2)), "{lanes:?}");
    let file = found.files.iter().find(|f| f.name == "soft-hitclap4.wav").unwrap();
    assert!(file.undo_only, "Undo brings its hit back");
    app.remove_unused_sounds(&found, &[clap(4)], &[]).unwrap();
    let hidden = |app: &Application| app.document().unwrap().composer.hitsounds().is_lane_hidden(&clap(4));
    assert!(hidden(&app));
    app.doc_session.document.as_mut().unwrap().composer.history.undo();
    assert!(!hidden(&app));
}

#[test]
fn a_map_that_changed_after_the_check_removes_nothing() {
    let (scratch, mut app) = mapset("unused-stale");
    let found = find(&app);
    let easy = scratch.path("mapset/easy.osu");
    fs::write(&easy, fs::read_to_string(&easy).unwrap() + "256,192,2000,1,0,0:0:0:0:old kick.wav\n").unwrap();
    let error = app.remove_unused_sounds(&found, &[], &["old kick.wav".into()]).unwrap_err();
    assert!(error.contains("changed since the check"), "{error}");
    assert!(scratch.path("mapset/old kick.wav").is_file());
    assert!(!names(&find(&app)).contains(&"old kick.wav".to_owned()));
}

#[test]
fn a_name_that_starts_with_a_space_never_removes_the_played_file_without_it() {
    let (scratch, mut app) = mapset("unused-space");
    let dir = scratch.path("mapset");
    fs::copy(dir.join("voice.wav"), dir.join(" voice.wav")).unwrap();
    let found = find(&app);
    assert!(names(&found).contains(&" voice.wav".to_owned()));
    app.remove_unused_sounds(&found, &[], &[" voice.wav".into()]).unwrap();
    let left = dawsu_osu_format::list_folder(&dir).unwrap();
    assert!(left.contains(&"voice.wav".into()) && !left.contains(&" voice.wav".into()), "{left:?}");
    let voice = SampleIdentity::File("voice.wav".into());
    assert!(app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.has_hit(&voice)), "its hit stays");
}
