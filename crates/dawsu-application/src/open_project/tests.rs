//! Tasks 7 to 12 of the project file plan: opening, unsaved work, saving, crashes, missing
//! plug-ins and files, and the osu! features.

use super::*;
use crate::project::{DrumVstSession, LaneLayout, lane_key};
use crate::project_file::{links, save_id, working};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::MomentId;
use dawsu_test_support::Scratch;
use std::collections::BTreeMap;

mod lanes;
mod to_osu;

const MAP: &str = "osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.wav\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:Hard\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,1500,1,0,0:0:0:0:\r\n";

/// A 16-bit mono WAV of 200 equal samples.
fn wave(value: i16) -> Vec<u8> {
    let mut wav = b"RIFF\xb4\x01\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x90\x01\0\0".to_vec();
    wav.extend((0..200).flat_map(|_| value.to_le_bytes()));
    wav
}

fn clap() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(2) }
}

/// One computer with a map in its osu! folder.
struct Desk {
    scratch: Scratch,
    map: PathBuf,
    target: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let folder = scratch.path("Songs/1 Artist - Song");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(scratch.path("Projects")).unwrap();
        std::fs::write(folder.join("hard.osu"), MAP).unwrap();
        std::fs::write(folder.join("easy.osu"), MAP.replace("Hard", "Easy")).unwrap();
        std::fs::write(folder.join("audio.wav"), wave(100)).unwrap();
        std::fs::write(folder.join("soft-hitclap2.wav"), wave(2000)).unwrap();
        std::fs::write(folder.join("video.mp4"), b"video").unwrap();
        let (map, target) = (folder.join("hard.osu"), scratch.path("Projects/Thrash.dawsuhs"));
        Self { scratch, map, target }
    }

    fn window(&self) -> Application {
        Application::headless_with_projects(self.scratch.path("data"))
    }

    fn open(&self, path: &Path) -> Application {
        let mut app = self.window();
        app.request_open(path.to_path_buf());
        settle(&mut app);
        app
    }

    /// The map saved as a project, which is open.
    fn project(&self) -> Application {
        let mut app = self.open(&self.map);
        app.save_project_as(self.target.clone());
        settle(&mut app);
        assert_eq!(app.project_file(), Some(self.target.as_path()));
        assert!(!app.is_dirty(), "{:?}", app.status());
        app
    }
}

fn wait(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        app.poll();
        if !app.is_mapset_busy() && !app.is_song_loading() {
            return;
        }
        assert!(Instant::now() < deadline, "a job timed out: {}", app.status());
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn settle(app: &mut Application) {
    wait(app);
    assert!(app.error().is_none(), "{:?}", app.error());
}

fn draw(app: &mut Application, time: f64) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| {
        let moment = hits.add_moment(SongTime::from_ms(time), 60);
        hits.add_hit(moment, clap());
    });
}

fn add_clap(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Clap", |hits| {
        hits.add_hit(MomentId(0), clap());
    });
    assert!(app.has_dirty_beatmap());
}

fn has_clap(app: &Application) -> bool {
    app.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit(&clap())
}

fn name_lane(app: &mut Application, name: &str) {
    let mut layout = app.document().unwrap().lane_layout.clone().unwrap_or_default();
    layout.lane_names.insert(lane_key(&clap()), name.into());
    app.set_lane_layout(layout).unwrap();
}

fn lane_name(app: &Application) -> Option<String> {
    app.document().unwrap().lane_layout.as_ref().and_then(|layout| layout.lane_names.get(&lane_key(&clap())).cloned())
}

fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
        if entry.file_type().unwrap().is_dir() {
            out.extend(tree(&entry.path()));
        } else {
            // Windows lets nobody read the lock of an open project.
            let lock = entry.path().extension().is_some_and(|e| e == "lock");
            out.insert(entry.path(), if lock { Vec::new() } else { std::fs::read(entry.path()).unwrap() });
        }
    }
    out
}

// Task 7: opening.

#[test]
fn a_project_opens_like_a_map_and_shows_its_own_name() {
    let desk = Desk::new("open-project-open");
    drop(desk.project());
    let mut app = desk.open(&desk.target);
    assert_eq!(app.project_name().as_deref(), Some("Thrash.dawsuhs"));
    assert!(working::containing(&desk.scratch.path("data"), &app.document().unwrap().path).is_some(), "the map is in the working folder");
    assert_eq!(app.preferences().recent, std::slice::from_ref(&desk.target), "Recent never shows the working folder");
    assert!(!app.is_dirty(), "opening is not a change");

    let easy = app.document().unwrap().path.with_file_name("easy.osu");
    app.request_open(easy);
    settle(&mut app);
    assert_eq!(app.document().unwrap().version(), "Easy");
    assert_eq!(app.project_file(), Some(desk.target.as_path()), "another difficulty stays in the project");
    assert_eq!(app.preferences().recent, std::slice::from_ref(&desk.target));
    assert!(!app.is_dirty(), "looking at another difficulty is not a change");

    app.request_open(desk.map.clone());
    settle(&mut app);
    assert_eq!(app.project_file(), None, "a map outside leaves it");
    assert_eq!(app.preferences().recent.len(), 2);
}

#[test]
fn a_second_window_cannot_open_the_same_project() {
    let desk = Desk::new("open-project-two-windows");
    let first = desk.project();
    let mut second = desk.window();
    second.request_open(desk.target.clone());
    wait(&mut second);
    assert_eq!(second.error(), Some("This project is open in another dawsu! window."));
    second.set_error(None);
    second.request_open(first.document().unwrap().path.clone());
    wait(&mut second);
    assert_eq!(second.error(), Some("This project is open in another dawsu! window."), "nor its map directly");
    assert!(second.document().is_none());

    second.set_error(None);
    second.request_open(desk.map.clone());
    settle(&mut second);
    second.save_project_as(desk.target.clone());
    wait(&mut second);
    assert!(second.error().unwrap().contains("is open in another dawsu! window"), "{:?}", second.error());
    drop(first);
    second.set_error(None);
    second.request_open(desk.target.clone());
    settle(&mut second);
    assert_eq!(second.project_file(), Some(desk.target.as_path()));
}

#[test]
fn a_file_that_does_not_open_changes_nothing() {
    let desk = Desk::new("open-project-refused");
    let mut app = desk.project();
    let open = app.document().unwrap().path.clone();
    let data = desk.scratch.path("data/open-projects");
    let before = tree(&data);
    let bad = desk.scratch.path("Projects/Bad.dawsuhs");
    std::fs::write(&bad, b"not a zip").unwrap();
    app.request_open(bad);
    wait(&mut app);
    assert!(app.error().is_some());
    assert_eq!((app.project_file(), &app.document().unwrap().path), (Some(desk.target.as_path()), &open));
    assert_eq!(tree(&data).keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>());
}

// Task 8: unsaved work.

#[test]
fn each_kind_of_change_is_unsaved_work_and_the_view_is_not() {
    let desk = Desk::new("open-project-unsaved");
    let mut app = desk.project();
    type Change = Box<dyn Fn(&mut Application)>;
    let layout = |change: fn(&mut LaneLayout)| -> Change {
        Box::new(move |app: &mut Application| {
            let mut layout = app.document().unwrap().lane_layout.clone().unwrap_or_default();
            change(&mut layout);
            app.set_lane_layout(layout).unwrap();
        })
    };
    let key = lane_key(&clap());
    let view: Vec<(&str, Change)> = vec![
        ("zoom", Box::new(|app| app.editor_view.zoom = 1.5)),
        ("row height", Box::new(|app| app.editor_view.row_height = 44.0)),
        ("scroll", Box::new(|app| app.set_view_start(400.0))),
        ("locators", Box::new(|app| (app.editor_view.locator_left, app.editor_view.locator_right) = (100.0, 900.0))),
        ("active lane", Box::new(|app| app.editor_view.active_lane = 1)),
        ("tool", Box::new(|app| app.set_tool(dawsu_editor::tools::ToolKind::ALL[1]))),
        ("song offset", Box::new(|app| app.set_song_offset(-12.0))),
        ("waveform height", Box::new(|app| app.set_wave_gain(2.0))),
    ];
    for (name, change) in &view {
        change(&mut app);
        app.check_project_now();
        assert!(!app.project_unsaved(), "{name} is not work");
    }
    let work: Vec<(&str, Change)> = vec![
        ("lane name", layout(|l| _ = l.lane_names.insert("Skin|soft-hitclap2".into(), "Snare".into()))),
        ("lane color", layout(|l| _ = l.lane_colours.insert("Skin|soft-hitclap2".into(), "#ff8800".into()))),
        ("lane order", layout(|l| l.lane_order = vec!["Skin|soft-hitclap2".into(), "Skin|normal-hitnormal".into()])),
        ("fader", Box::new(|app| app.set_lane_gain(clap(), 0.5))),
        ("bookmark", Box::new(|app| app.add_bookmark_at(2.0, Some("Kiai".into())).unwrap())),
        ("Shared Base", Box::new(|app| _ = app.shared_base_capture_current().unwrap())),
        (
            "kit",
            Box::new(|app| {
                let kit = DrumVstSession { plugin_path: "Kit.vst3".into(), plugin_uid: None, enabled: true, state_b64: None };
                app.plugins.drum_vst_saved = Some(kit);
            }),
        ),
        (
            "effect",
            Box::new(|app| {
                let session: crate::MixerFxSession = serde_json::from_value(serde_json::json!({"strips": {"master": [{
                    "slot_id": "one", "plugin_path": "Reverb.vst3", "plugin_uid": null, "name": "Reverb", "bypassed": false, "wet_dry": 1.0,
                }]}}))
                .unwrap();
                app.restore_mixer_fx_from_session(Some(session));
            }),
        ),
        (
            "volume curve",
            Box::new(|app| {
                let folder = app.document().unwrap().path.parent().unwrap().to_path_buf();
                let path = crate::mapset_overview::volume_curves::storage_path(app.doc_session.project_root.as_ref().unwrap(), &folder);
                std::fs::write(path, br#"{"version": 1, "curves": {}}"#).unwrap();
            }),
        ),
        (
            "keysounds saved on their own",
            Box::new(|app| {
                app.keysounds_add_track("Lead", None);
                crate::keysound_session::save_dawsuks_to(app, None, false).unwrap();
                assert!(!app.has_dirty_keysounds());
            }),
        ),
        (
            "what the last Export wrote",
            Box::new(|app| {
                let easy = app.document().unwrap().path.with_file_name("easy.osu");
                let record = crate::export::last_export::encode(&std::fs::read(&easy).unwrap(), &Default::default()).unwrap();
                crate::export::last_export::save(&app.shell.data_root, &easy, &record).unwrap();
            }),
        ),
        (
            "another difficulty's file",
            Box::new(|app| {
                let easy = app.document().unwrap().path.with_file_name("easy.osu");
                std::fs::write(easy, MAP.replace("Hard", "Easy").replace("256,192,1500", "256,200,1500 ")).unwrap();
            }),
        ),
    ];
    for (name, change) in &work {
        change(&mut app);
        app.check_project_now();
        assert!(app.project_unsaved() && app.is_dirty(), "{name} is work ({key})");
        app.save();
        settle(&mut app);
        assert!(!app.is_dirty(), "{name} is saved: {}", app.status());
    }
}

#[test]
fn a_change_is_noticed_by_itself_and_going_back_clears_it() {
    let desk = Desk::new("open-project-noticed");
    let mut app = desk.project();
    let until = |app: &mut Application, unsaved: bool| {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.project_unsaved() != unsaved {
            assert!(Instant::now() < deadline, "not noticed");
            assert!(app.has_active_background_jobs(), "the window would stop drawing before it is noticed");
            app.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    name_lane(&mut app, "Snare");
    until(&mut app, true);
    let mut layout = app.document().unwrap().lane_layout.clone().unwrap();
    layout.lane_names.clear();
    app.set_lane_layout(layout).unwrap();
    app.doc_session.document.as_mut().unwrap().lane_layout = None;
    until(&mut app, false);
}

#[test]
fn leaving_with_unsaved_work_asks_first() {
    let desk = Desk::new("open-project-asks");
    let mut app = desk.project();
    name_lane(&mut app, "Snare");
    let easy = app.document().unwrap().path.with_file_name("easy.osu");
    app.request_open(easy);
    settle(&mut app);
    assert!(!app.has_pending_open(), "lane names stay when only the difficulty changes");
    assert!(app.project_unsaved(), "and are still not in the file");

    app.request_open(desk.map.clone());
    wait(&mut app);
    assert!(app.has_pending_open(), "the question shows");
    app.save();
    settle(&mut app);
    assert_eq!(app.project_file(), None, "saved, and then the map opened");
    let app = desk.open(&desk.target);
    assert_eq!(app.document().unwrap().version(), "Easy");
}

// Task 9: Save and Save project as….

#[test]
fn save_project_as_leaves_the_map_alone_and_takes_unsaved_edits_along() {
    let desk = Desk::new("open-project-save-as");
    let mut app = desk.open(&desk.map);
    add_clap(&mut app);
    draw(&mut app, 1250.0);
    name_lane(&mut app, "Snare");
    app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    assert!(app.has_dirty_keysounds());
    let songs = desk.scratch.path("Songs");
    let before = tree(&songs);
    app.save_project_as(desk.target.clone());
    settle(&mut app);
    assert_eq!(tree(&songs), before, "the map in osu! stays byte for byte the same");
    assert_eq!(app.project_file(), Some(desk.target.as_path()));
    assert!(!app.is_dirty() && has_clap(&app), "{}", app.status());
    assert!(app.status().starts_with("Saved Thrash.dawsuhs."), "{}", app.status());
    assert!(app.recovery_offers().unwrap().is_empty(), "the copy that carried the edits is gone");
    drop(app);

    let app = desk.open(&desk.target);
    assert!(has_clap(&app));
    assert!(app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.time().ms() == 1250.0), "the loose hit too");
    assert_eq!(lane_name(&app).as_deref(), Some("Snare"));
    assert!(app.keysound.keysounds.document.tracks.iter().any(|track| track.name == "Lead"));
    drop(app);

    let app = desk.open(&desk.map);
    assert!(!has_clap(&app), "the osu! map keeps its last saved state");
    let links = links::read(&desk.scratch.path("data"), &open_id(&desk)).unwrap();
    assert_eq!(links.map_folder, Some(desk.map.parent().unwrap().canonicalize().unwrap()));
    drop(app);
}

fn open_id(desk: &Desk) -> String {
    project_file::ids(&desk.target).unwrap().project
}

#[test]
fn save_writes_the_project_and_keeps_the_version_before() {
    let desk = Desk::new("open-project-save");
    let mut app = desk.project();
    let first = save_id(&desk.target).unwrap();
    add_clap(&mut app);
    let (osu, output) = (app.beatmap_save_revision(), app.output_save_revision());
    app.save();
    let mut packed = false;
    while !packed {
        assert!(app.is_mapset_busy() && app.is_busy(), "closing has to wait for the whole sequence");
        app.poll();
        packed = app.doc_session.project_save.is_none();
        std::thread::sleep(Duration::from_millis(1));
    }
    settle(&mut app);
    assert!(!app.is_dirty());
    assert_eq!(app.beatmap_save_revision(), osu, "osu! has nothing to reload");
    assert_eq!(app.output_save_revision(), output + 1, "one message");
    let second = save_id(&desk.target).unwrap();
    assert_ne!(first, second);
    let backups = tree(&desk.scratch.path("data/backups/projects"));
    assert!(backups.keys().any(|path| save_id(path).is_ok_and(|id| id == first)), "{:?}", backups.keys());
    drop(app);
    assert!(has_clap(&desk.open(&desk.target)));
}

#[test]
fn a_file_changed_meanwhile_is_not_replaced_and_a_missing_one_is_made_again() {
    let desk = Desk::new("open-project-changed");
    let mut app = desk.project();
    let other = {
        let elsewhere = Desk::new("open-project-changed-other");
        drop(elsewhere.project());
        std::fs::read(&elsewhere.target).unwrap()
    };
    std::fs::write(&desk.target, &other).unwrap();
    add_clap(&mut app);
    app.save();
    wait(&mut app);
    assert!(app.error().unwrap().contains("Save project as…"), "{:?}", app.error());
    assert_eq!(std::fs::read(&desk.target).unwrap(), other);
    assert!(app.is_dirty() && has_clap(&app), "the title still shows unsaved work");

    app.set_error(None);
    std::fs::remove_file(&desk.target).unwrap();
    app.save();
    settle(&mut app);
    assert!(desk.target.is_file() && !app.is_dirty());
}

#[test]
fn a_blocked_target_keeps_the_old_file_and_the_work() {
    let desk = Desk::new("open-project-blocked");
    let mut app = desk.project();
    let before = std::fs::read(&desk.target).unwrap();
    add_clap(&mut app);
    // Saving goes through a temporary file beside the target.
    std::fs::rename(desk.scratch.path("Projects"), desk.scratch.path("Unplugged")).unwrap();
    app.save();
    wait(&mut app);
    assert!(app.error().unwrap().starts_with("Thrash.dawsuhs was not saved"), "{:?}", app.error());
    assert!(app.is_dirty());
    std::fs::rename(desk.scratch.path("Unplugged"), desk.scratch.path("Projects")).unwrap();
    assert_eq!(std::fs::read(&desk.target).unwrap(), before);
    app.set_error(None);
    let other = desk.scratch.path("Projects/Second");
    app.save_project_as(other.clone());
    settle(&mut app);
    let other = other.with_extension("dawsuhs");
    assert_eq!(app.project_file(), Some(other.as_path()), "the ending is added");
    assert!(has_clap(&app) && !app.is_dirty());
    assert_eq!(std::fs::read(&desk.target).unwrap(), before, "the first project keeps what its file holds");
    drop(app);
    let app = desk.open(&desk.target);
    assert!(!has_clap(&app) && app.project_question().is_none(), "and its work, which went along, is not offered");
}

#[test]
fn bad_places_for_a_project_are_refused() {
    let desk = Desk::new("open-project-places");
    let mut app = desk.project();
    let inside = app.document().unwrap().path.clone();
    for target in
        [inside.with_file_name("In.dawsuhs"), inside.parent().unwrap().with_file_name("In.dawsuhs"), desk.scratch.path("data/open-projects/In.dawsuhs")]
    {
        app.save_project_as(target.clone());
        assert!(app.error().is_some() && !app.is_busy(), "{target:?}");
        app.set_error(None);
    }
    app.request_open(desk.map.clone());
    settle(&mut app);
    app.save_project_as(desk.map.with_file_name("In.dawsuhs"));
    assert_eq!(app.error(), Some("Save the project outside the map's own folder."));
}

// Task 10: crash, close, discard.

#[test]
fn work_after_a_crash_is_offered_inside_the_project() {
    let desk = Desk::new("open-project-crash");
    let mut app = desk.project();
    name_lane(&mut app, "Snare");
    app.save_session().unwrap();
    app.check_project_now();
    assert!(app.project_unsaved());
    drop(app);

    let mut app = desk.window();
    app.request_open(desk.target.clone());
    wait(&mut app);
    assert!(app.document().is_none());
    assert_eq!(app.project_question().map(|q| q.file.clone()), Some(desk.target.clone()));
    app.answer_project_question(None);
    assert!(app.project_question().is_none() && app.document().is_none());
    app.request_open(desk.target.clone());
    wait(&mut app);
    app.answer_project_question(Some(true));
    settle(&mut app);
    assert_eq!(lane_name(&app).as_deref(), Some("Snare"));
    assert!(app.is_dirty(), "it is still not in the file");
    app.save();
    settle(&mut app);
    drop(app);
    let app = desk.open(&desk.target);
    assert_eq!(lane_name(&app).as_deref(), Some("Snare"));
}

#[test]
fn unsaved_hits_after_a_crash_come_back_inside_the_project() {
    let desk = Desk::new("open-project-crash-hits");
    for from_the_card in [true, false] {
        let mut app = if desk.target.exists() { desk.open(&desk.target) } else { desk.project() };
        add_clap(&mut app);
        app.refresh_recovery_edit();
        app.write_recovery_copy().unwrap().expect("a copy");
        drop(app);
        let mut app = desk.window();
        if from_the_card {
            let offer = app.recovery_offers().unwrap().remove(0);
            app.restore_recovery(&offer.id).unwrap();
        } else {
            app.request_open(desk.target.clone());
            wait(&mut app);
            app.answer_project_question(Some(true));
        }
        settle(&mut app);
        assert!(has_clap(&app), "card: {from_the_card}");
        assert_eq!(app.project_file(), Some(desk.target.as_path()));
        assert!(app.is_dirty());
        app.drop_project_work();
        app.close_document();
        assert!(app.recovery_offers().unwrap().is_empty(), "dropped work is not offered again");
        assert_eq!(desk.open(&desk.target).project_question(), None);
    }
}

/// The window is gone in the middle of a Save. Then the file is opened again, with the work.
fn crash_and_continue(desk: &Desk, mut app: Application) -> Application {
    // A crash ends the worker, too.
    if let Some(ProjectSave::Packing(receive, _)) = app.doc_session.project_save.take() {
        app.jobs.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = receive.recv();
    }
    drop(app);
    let mut app = desk.window();
    app.request_open(desk.target.clone());
    wait(&mut app);
    assert!(app.project_question().is_some(), "{:?}", app.error());
    app.answer_project_question(Some(true));
    settle(&mut app);
    assert_eq!(app.project_file(), Some(desk.target.as_path()));
    app
}

fn save_until(app: &mut Application, stop: impl Fn(&Application) -> bool) {
    app.save();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !stop(app) {
        assert!(Instant::now() < deadline, "{}", app.status());
        app.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn is_packing(app: &Application) -> bool {
    matches!(app.doc_session.project_save, Some(ProjectSave::Packing(..)))
}

#[test]
fn work_that_stopped_between_save_and_pack_is_offered() {
    let desk = Desk::new("open-project-crash-between");
    let mut app = desk.project();
    add_clap(&mut app);
    app.refresh_recovery_edit();
    // The Save writes the edits of this copy into the map, so it does not fit the map any more.
    app.write_recovery_copy().unwrap().expect("a copy");
    save_until(&mut app, |app| !matches!(app.doc_session.project_save, Some(ProjectSave::Saving { done: false })));
    assert!(!app.has_dirty_beatmap(), "the map in the working folder is written");
    let mut app = crash_and_continue(&desk, app);
    assert!(has_clap(&app) && app.is_dirty());
    app.save();
    settle(&mut app);
    assert!(!app.is_dirty());
}

#[test]
fn work_goes_on_after_a_crash_right_after_the_file_was_written() {
    let desk = Desk::new("open-project-crash-after");
    let mut app = desk.project();
    let first = save_id(&desk.target).unwrap();
    add_clap(&mut app);
    save_until(&mut app, is_packing);
    let state = app.doc_session.project_file.as_ref().unwrap().folder.path().join("state.json");
    let deadline = Instant::now() + Duration::from_secs(60);
    // Not polled: the window never hears that the file is written.
    let knows_the_new_file = || save_id(&desk.target).is_ok_and(|now| now != first && std::fs::read_to_string(&state).is_ok_and(|text| text.contains(&now)));
    while !knows_the_new_file() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The worker ends with that. Nothing is left to ask about.
    app.doc_session.project_save = None;
    drop(app);
    let mut app = desk.open(&desk.target);
    assert!(app.project_question().is_none() && has_clap(&app));
    draw(&mut app, 1250.0);
    app.save();
    settle(&mut app);
    assert!(!app.is_dirty(), "{}", app.status());
}

#[test]
fn a_recording_goes_on_in_the_project_that_the_map_is_saved_as() {
    let desk = Desk::new("open-project-save-as-recording");
    let mut app = desk.open(&desk.map);
    app.toggle_tap_recording().unwrap();
    assert!(app.tap_lane(0));
    app.save_project_as(desk.target.clone());
    settle(&mut app);
    assert_eq!(app.project_file(), Some(desk.target.as_path()));
    assert_eq!(app.toggle_tap_recording().unwrap().committed_taps, 1, "in the same difficulty");
}

#[test]
fn another_difficulty_of_the_project_waits_for_what_was_recorded() {
    let desk = Desk::new("open-project-recording-asks");
    let mut app = desk.project();
    app.toggle_tap_recording().unwrap();
    assert!(app.tap_lane(0));
    let easy = app.document().unwrap().path.with_file_name("easy.osu");
    app.request_open(easy);
    settle(&mut app);
    assert!(app.has_pending_open() && app.has_unsaved_map(), "{:?}", app.error());
    assert_eq!(app.toggle_tap_recording().unwrap().committed_taps, 0, "it is in the open difficulty already");
}

#[test]
fn a_save_as_that_fails_leaves_the_file_that_was_there() {
    let desk = Desk::new("open-project-save-as-fails");
    let nothing_left = |app: &Application| {
        assert_eq!(std::fs::read(&desk.target).unwrap(), b"an older file");
        assert_eq!(std::fs::read_dir(desk.target.parent().unwrap()).unwrap().count(), 1, "nothing beside it");
        assert!(app.recovery_offers().unwrap().is_empty());
        assert!(app.project_file().is_none() && has_clap(app), "the edits are still open");
    };
    let mut app = desk.open(&desk.map);
    std::fs::write(&desk.target, b"an older file").unwrap();
    add_clap(&mut app);
    app.save_project_as(desk.target.clone());
    app.cancel_job();
    wait(&mut app);
    assert!(app.error().is_some(), "cancelled");
    nothing_left(&app);

    app.set_error(None);
    std::fs::write(&desk.map, MAP.replace("256,192,1500", "256,200,1500")).unwrap();
    app.save_project_as(desk.target.clone());
    wait(&mut app);
    assert!(app.error().unwrap().contains("changed on disk"), "{:?}", app.error());
    nothing_left(&app);

    // The last step: the old file can't be kept, because a file has the name of the backup folder.
    app.set_error(None);
    std::fs::write(&desk.map, MAP).unwrap();
    let blocked = desk.scratch.path("data/backups/projects");
    std::fs::create_dir_all(blocked.parent().unwrap()).unwrap();
    std::fs::write(&blocked, b"").unwrap();
    app.save_project_as(desk.target.clone());
    wait(&mut app);
    assert!(app.error().unwrap().starts_with("The project was not saved"), "{:?}", app.error());
    nothing_left(&app);
}

#[test]
fn dropped_hits_stay_dropped_beside_an_unreadable_copy() {
    let desk = Desk::new("open-project-drop-unreadable");
    let mut app = desk.project();
    add_clap(&mut app);
    app.refresh_recovery_edit();
    app.write_recovery_copy().unwrap().expect("a copy");
    drop(app);
    std::fs::write(desk.scratch.path("data/recovery/x.json"), b"{}").unwrap();
    let mut app = desk.window();
    app.request_open(desk.target.clone());
    wait(&mut app);
    assert!(app.project_question().is_some());
    app.answer_project_question(Some(false));
    settle(&mut app);
    drop(app);
    assert!(desk.open(&desk.target).project_question().is_none());
}

#[test]
fn a_project_that_is_replaced_goes_to_its_own_backups() {
    let desk = Desk::new("open-project-replaced");
    drop(desk.project());
    let (old, id) = (std::fs::read(&desk.target).unwrap(), open_id(&desk));
    let mut app = desk.open(&desk.map);
    app.save_project_as(desk.target.clone());
    settle(&mut app);
    assert_ne!(open_id(&desk), id, "a map outside a project makes a new one");
    let backups = tree(&desk.scratch.path("data/backups/projects").join(id));
    assert!(backups.values().any(|kept| *kept == old));
}

#[test]
fn dropped_work_stays_dropped_when_the_next_project_has_a_question() {
    let desk = Desk::new("open-project-two-questions");
    let second = desk.scratch.path("Projects/Second.dawsuhs");
    let mut app = desk.open(&desk.map);
    app.save_project_as(second.clone());
    settle(&mut app);
    name_lane(&mut app, "Snare");
    app.save_session().unwrap();
    app.check_project_now();
    drop(app);

    let mut app = desk.project();
    name_lane(&mut app, "Kick");
    app.request_open(second.clone());
    assert!(app.has_pending_open());
    app.discard_and_open();
    wait(&mut app);
    assert!(app.project_question().is_some());
    app.answer_project_question(Some(true));
    settle(&mut app);
    assert_eq!((app.project_file(), lane_name(&app).as_deref()), (Some(second.as_path()), Some("Snare")));
    drop(app);
    assert_eq!(lane_name(&desk.open(&desk.target)), None, "and opens without a question");
}

#[test]
fn an_unreadable_recovery_copy_does_not_stop_a_project() {
    let desk = Desk::new("open-project-unreadable-copy");
    let mut app = desk.project();
    name_lane(&mut app, "Snare");
    app.save_session().unwrap();
    app.check_project_now();
    let broken = desk.scratch.path("data/recovery/x.json");
    std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
    std::fs::write(&broken, b"{}").unwrap();
    let app = crash_and_continue(&desk, app);
    assert_eq!(lane_name(&app).as_deref(), Some("Snare"));
    assert!(app.shell.warnings.iter().any(|warning| warning.contains("x.json")), "{:?}", app.shell.warnings);
    assert!(broken.is_file());
}

#[test]
fn a_crash_before_the_first_save_of_a_new_project_loses_nothing() {
    let desk = Desk::new("open-project-crash-first");
    let mut app = desk.open(&desk.map);
    add_clap(&mut app);
    app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    app.save_project_as(desk.target.clone());
    // Until the map in the working folder is saved, which puts the recovery copy away.
    while matches!(app.doc_session.project_save, Some(ProjectSave::Opening | ProjectSave::Saving { done: false })) {
        app.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(app.project_file().is_some(), "{:?}", app.error());
    assert_eq!(app.preferences().recent.first(), Some(&desk.target));
    let mut app = crash_and_continue(&desk, app);
    assert!(has_clap(&app));
    assert!(app.keysound.keysounds.document.tracks.iter().any(|track| track.name == "Lead"));
    app.save();
    settle(&mut app);
    assert!(!app.is_dirty());
}

#[test]
fn a_copy_of_the_file_does_not_take_the_work_of_the_original() {
    let desk = Desk::new("open-project-copied");
    let mut app = desk.project();
    name_lane(&mut app, "Snare");
    app.save_session().unwrap();
    app.check_project_now();
    drop(app);
    let copy = desk.scratch.path("Projects/Copy.dawsuhs");
    std::fs::copy(&desk.target, &copy).unwrap();
    let app = desk.open(&copy);
    assert!(app.project_question().is_none() && lane_name(&app).is_none());
    drop(app);
    std::fs::rename(&desk.target, desk.scratch.path("Projects/Renamed.dawsuhs")).unwrap();
    let mut app = desk.window();
    app.request_open(desk.scratch.path("Projects/Renamed.dawsuhs"));
    wait(&mut app);
    assert!(app.project_question().is_some(), "a renamed file is the same one");
}

#[test]
fn a_change_while_the_file_is_written_is_not_forgotten() {
    let desk = Desk::new("open-project-change-meanwhile");
    let mut app = desk.project();
    add_clap(&mut app);
    save_until(&mut app, is_packing);
    // The worker got the session before it started.
    app.set_lane_gain(clap(), 0.5);
    wait(&mut app);
    app.check_project_now();
    assert!(app.project_unsaved());
}

#[test]
fn a_map_asked_for_during_the_export_after_a_save_opens_once_the_file_is_written() {
    let desk = Desk::new("open-project-export-then-open");
    let mut app = desk.project();
    app.set_export_on_save(true);
    add_clap(&mut app);
    save_until(&mut app, Application::exports_after_save);
    app.request_open(desk.map.clone());
    settle(&mut app);
    assert_eq!(app.project_file(), None, "{}", app.status());
    assert_eq!(app.document().unwrap().path, desk.map.canonicalize().unwrap());
    assert!(has_clap(&desk.open(&desk.target)), "and the project was saved first");
}

#[test]
fn dropping_the_edits_of_one_difficulty_keeps_the_other_work() {
    let desk = Desk::new("open-project-drop-one");
    let mut app = desk.project();
    name_lane(&mut app, "Snare");
    add_clap(&mut app);
    app.refresh_recovery_edit();
    app.write_recovery_copy().unwrap().expect("a copy");
    app.save_session().unwrap();
    app.check_project_now();
    let mut app = crash_and_continue(&desk, app);
    assert!(has_clap(&app));
    let easy = app.document().unwrap().path.with_file_name("easy.osu");
    app.request_open(easy);
    assert!(app.has_pending_open(), "the clap is not saved");
    app.discard_and_open();
    settle(&mut app);
    assert!(app.recovery_offers().unwrap().is_empty(), "the clap is dropped for good");
    assert!(app.project_unsaved());
    let app = crash_and_continue(&desk, app);
    assert_eq!(app.document().unwrap().version(), "Easy");
}

#[test]
fn dropped_work_is_not_offered_again() {
    let desk = Desk::new("open-project-dropped");
    let mut app = desk.project();
    name_lane(&mut app, "Snare");
    app.request_open(desk.map.clone());
    assert!(app.has_pending_open());
    app.discard_and_open();
    settle(&mut app);
    assert_eq!(app.project_file(), None);
    app.request_open(desk.target.clone());
    settle(&mut app);
    assert!(app.project_question().is_none());
    assert_eq!(lane_name(&app), None);

    // Opening the file instead of the older work drops that work, too.
    name_lane(&mut app, "Snare");
    add_clap(&mut app);
    app.refresh_recovery_edit();
    app.write_recovery_copy().unwrap().expect("a copy");
    app.check_project_now();
    drop(app);
    let mut app = desk.window();
    app.request_open(desk.target.clone());
    wait(&mut app);
    app.answer_project_question(Some(false));
    settle(&mut app);
    assert!(lane_name(&app).is_none() && !has_clap(&app));
    assert!(app.recovery_offers().unwrap().is_empty(), "nor on the start screen");
    drop(app);
    assert!(desk.open(&desk.target).project_question().is_none());
}

#[test]
fn a_failed_open_keeps_the_dropped_work() {
    let desk = Desk::new("open-project-keep");
    let mut app = desk.project();
    name_lane(&mut app, "Snare");
    app.request_open(desk.scratch.path("Songs/gone.osu"));
    assert!(app.has_pending_open());
    app.discard_and_open();
    wait(&mut app);
    assert!(app.error().is_some());
    assert_eq!(lane_name(&app).as_deref(), Some("Snare"));
    drop(app);
    let mut app = desk.window();
    app.request_open(desk.target.clone());
    wait(&mut app);
    assert!(app.project_question().is_some(), "the work is offered after all");
}

// Task 11: missing plug-ins and files.

#[test]
fn missing_plug_ins_and_files_are_named_and_keep_their_settings() {
    let desk = Desk::new("open-project-missing");
    let mut app = desk.open(&desk.map);
    let stem = desk.scratch.path("Stems/Drums.wav");
    std::fs::create_dir_all(stem.parent().unwrap()).unwrap();
    std::fs::write(&stem, wave(500)).unwrap();
    app.load_drum_stem(stem.clone());
    let kit = if cfg!(windows) { r"C:\VST3\Kit.vst3" } else { "/vst3/Kit.vst3" };
    app.plugins.drum_vst_saved = Some(DrumVstSession { plugin_path: kit.into(), plugin_uid: None, enabled: true, state_b64: Some("a2l0".into()) });
    app.save_project_as(desk.target.clone());
    settle(&mut app);
    drop(app);

    // The same file on another computer: neither the kit nor the stem is there.
    let there = Desk::new("open-project-missing-there");
    let mut app = there.open(&desk.target);
    let named = app.shell.warnings.iter().find(|w| w.starts_with("Not on this computer")).expect("a warning");
    assert!(named.contains("Kit") && named.contains("Drums.wav"), "{named}");
    assert!(!app.is_dirty(), "a missing plug-in is not a change");
    add_clap(&mut app);
    app.save();
    settle(&mut app);
    drop(app);

    // Back here, where the stem is.
    let app = desk.open(&desk.target);
    assert_eq!(app.playback.drum_stem_path.as_deref(), Some(stem.as_path()), "the stem is found again");
    let settings = app.session_settings(None, None, None, None).unwrap();
    assert_eq!(settings.drum_vst.unwrap().state_b64.as_deref(), Some("a2l0"), "the kit kept its settings");
}

#[test]
fn a_plug_in_that_a_scan_finds_is_loaded_again() {
    let desk = Desk::new("open-project-scan");
    let mut app = desk.project();
    let kit =
        |path: &str| DrumVstSession { plugin_path: path.into(), plugin_uid: Some("0123456789ABCDEF0123456789ABCDEF".into()), enabled: true, state_b64: None };
    app.plugins.vst3 = crate::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(desk.scratch.path("no-host.exe"));
    app.plugins.drum_vst_saved = Some(kit("Kit.vst3"));
    app.find_project_plugins();
    assert_eq!(app.plugins.drum_vst_saved, Some(kit("Kit.vst3")), "still missing");
    let here = desk.scratch.path("VST3/Kit.vst3");
    let found = crate::vst3::Vst3PluginInfo {
        path: here.clone(),
        uid: "0123456789ABCDEF0123456789ABCDEF".into(),
        name: "Kit".into(),
        vendor: String::new(),
        is_instrument: true,
        is_effect: false,
    };
    let report =
        crate::vst3::Vst3ScanReport { discovered_paths: vec![here.clone()], plugins: vec![found], skipped: vec![], blocked: vec![], sidecar_available: true };
    app.plugins.vst3.apply_scan_result(&report, Default::default(), false);
    app.find_project_plugins();
    assert_eq!(app.plugins.drum_vst_saved, Some(kit(&here.to_string_lossy())));
    assert!(app.plugins.drum_vst_loading, "it loads without opening the project again");
}

/// Run by hand: `cargo test -p dawsu-application --lib measure_ctrl_s_in_a_project -- --ignored --nocapture`.
/// Shows how long Ctrl+S takes, and the longest time that it holds one frame.
#[test]
#[ignore = "a measurement with 300 MB of files"]
fn measure_ctrl_s_in_a_project() {
    for megabytes in [100_usize, 300] {
        let desk = Desk::new("open-project-measure");
        let folder = desk.map.parent().unwrap();
        // Noise, the worst case for compressing, in as many files as a big mapset has.
        let mut state = 1u64;
        for i in 0..200 {
            let noise: Vec<u8> = std::iter::repeat_with(|| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                (state >> 33) as u8
            })
            .take((megabytes << 20) / 200)
            .collect();
            std::fs::write(folder.join(format!("sound{i}.ogg")), noise).unwrap();
        }
        let mut app = desk.open(&desk.map);
        let mut timed = |what: &str, run: &mut dyn FnMut(&mut Application)| {
            let (start, mut frame) = (Instant::now(), (Duration::ZERO, String::new()));
            let mut step = |app: &mut Application, run: &mut dyn FnMut(&mut Application)| {
                let begin = Instant::now();
                run(app);
                if begin.elapsed() > frame.0 {
                    frame = (begin.elapsed(), app.status().to_owned());
                }
            };
            step(&mut app, run);
            while app.is_mapset_busy() {
                step(&mut app, &mut |app| app.poll());
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(app.error().is_none(), "{:?}", app.error());
            println!("{megabytes} MB, {what}: {:.1} s, longest frame {} ms ({})", start.elapsed().as_secs_f64(), frame.0.as_millis(), frame.1);
        };
        timed("Save project as", &mut |app| app.save_project_as(desk.target.clone()));
        timed("Save after a change", &mut |app| {
            add_clap(app);
            app.save();
        });
        timed("the check before a close", &mut Application::check_project_now);
    }
}

// Task 12: osu! features.

#[test]
fn live_sync_rests_while_a_project_is_open() {
    let desk = Desk::new("open-project-live-sync");
    let mut app = desk.project();
    app.shell.preferences.live_sync_enabled = true;
    let view = app.live_sync_view();
    assert!(view.paused && !view.enabled);
    app.poll();
    assert_eq!(app.live_sync_view().status, dawsu_live_sync::LiveSyncStatus::Off);
    app.set_live_sync_enabled(false);
    assert!(app.preferences().live_sync_enabled, "the choice for normal maps stays");
    app.shell.preferences.live_sync_enabled = false;
    app.request_open(desk.map.clone());
    settle(&mut app);
    assert!(!app.live_sync_view().paused);
}

#[test]
fn unsaved_keysounds_after_a_crash_come_back_inside_the_project() {
    let desk = Desk::new("open-project-crash-keysounds");
    let mut app = desk.project();
    app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    app.autosave_recovery_now();
    let mut app = crash_and_continue(&desk, app);
    assert_eq!(app.keysound.keysounds.document.tracks.len(), 1);
    assert!(app.has_dirty_keysounds() && !app.has_dirty_beatmap() && app.is_dirty());
    app.save();
    settle(&mut app);
    assert!(!app.is_dirty() && app.recovery_offers().unwrap().is_empty(), "{}", app.status());
    drop(app);
    assert_eq!(desk.open(&desk.target).keysound.keysounds.document.tracks.len(), 1);
}

/// Another difficulty is saved in between, so the project packs the tracks from their own place.
#[test]
fn keysounds_opened_from_a_file_stay_with_their_difficulty_in_the_project() {
    let desk = Desk::new("open-project-opened-keysounds");
    let mut app = desk.project();
    let mut keysounds = dawsu_keysounding::KeysoundProject::new("", "Mine");
    keysounds.document.add_track("Elsewhere", 0, false);
    let elsewhere = desk.scratch.path("mine.dawsuks");
    std::fs::write(&elsewhere, keysounds.to_json().unwrap()).unwrap();
    app.keysounds_action(&serde_json::json!({"kind": "load_dawsuks", "path": elsewhere.to_string_lossy()})).unwrap();
    app.save();
    settle(&mut app);
    let hard = app.document().unwrap().path.clone();
    app.request_open(hard.with_file_name("easy.osu"));
    settle(&mut app);
    assert_eq!(app.document().unwrap().version(), "Easy");
    app.check_project_now();
    assert!(!app.is_dirty(), "the switch alone changes nothing");
    draw(&mut app, 1000.0);
    app.save();
    settle(&mut app);
    app.request_open(hard);
    settle(&mut app);
    assert_eq!(app.document().unwrap().version(), "Hard");
    assert_eq!(app.keysound.keysounds.document.tracks.len(), 1, "{}", app.status());
    drop(app);

    // The file alone has them, on a computer that never saw mine.dawsuks.
    std::fs::remove_file(elsewhere).unwrap();
    let mut there = Application::headless_with_projects(desk.scratch.path("other-computer"));
    there.request_open(desk.target.clone());
    settle(&mut there);
    let hard = there.document().unwrap().path.with_file_name("hard.osu");
    there.request_open(hard);
    settle(&mut there);
    assert_eq!(there.keysound.keysounds.document.tracks.len(), 1);
}
