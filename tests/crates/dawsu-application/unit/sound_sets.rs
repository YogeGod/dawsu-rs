use super::*;
use crate::tests::{until, wait};
use dawsu_editor_composer::MOMENT_HITNORMAL;
use dawsu_hitsounding::sound_sets::{Kept, SetLane, SetMember, SetSource, read_dawsuset, write_dawsuset};
use dawsu_osu_format::list_folder;
use dawsu_sound_sets::SnapshotRecord;
use dawsu_sound_sets::library::{LIBRARY_FOLDER, MAX_SET_BYTES, index_holds};
use dawsu_test_support::Scratch;
use std::time::{Duration, Instant};

pub(crate) const SET_ID: &str = "9e7b1d18-3186-4778-9a6a-b6baef95cbe7";
pub(crate) const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

pub(crate) fn wav(frame: i16) -> Vec<u8> {
    dawsu_test_support::wav16(48_000, 1, &[frame])
}

pub(crate) fn set_text(name: &str, frames: &[(&str, i16)]) -> String {
    set_text_at(name, frames, 60)
}

pub(crate) fn set_text_at(name: &str, frames: &[(&str, i16)], volume: i32) -> String {
    let members: Vec<_> = frames.iter().map(|&(lane, frame)| (lane, frame, volume)).collect();
    set_with_volumes(name, &members)
}

pub(crate) struct Fixture {
    pub scratch: Scratch,
    pub map: PathBuf,
    pub set: PathBuf,
}

pub(crate) fn fixture(name: &str) -> Fixture {
    let scratch = Scratch::new(name);
    let mapset = scratch.path("mapset");
    std::fs::create_dir(&mapset).unwrap();
    let map = mapset.join("a.osu");
    std::fs::write(&map, MAP).unwrap();
    let set = scratch.path("Kick and clap.dawsuset");
    std::fs::write(&set, set_text("Kick and clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)])).unwrap();
    Fixture { scratch, map, set }
}

pub(crate) fn app(f: &Fixture) -> Application {
    let mut app = Application::with_data_root(f.scratch.path("data"));
    app.shell.error = None;
    // No audio device: the playhead is then exactly where a test puts it.
    app.playback.audio = None;
    app.doc_session.project_root = Some(f.scratch.path("projects"));
    app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
    // The skin's own sounds, for a hit whose sound isn't in the mapset folder.
    let skin = f.scratch.path("skin-sounds");
    if !skin.is_dir() {
        std::fs::create_dir(&skin).unwrap();
        for bank in ["normal", "soft", "drum"] {
            for sound in ["hitnormal", "hitwhistle", "hitfinish", "hitclap"] {
                std::fs::write(skin.join(format!("{bank}-{sound}.wav")), wav(2000)).unwrap();
            }
        }
    }
    app.shell.preferences.default_samples = skin;
    app
}

/// Opens the map and returns the path the document uses, which commands name.
pub(crate) fn open(app: &mut Application, map: &Path) -> PathBuf {
    app.request_open(map.to_path_buf());
    wait(app);
    assert!(app.document().is_some(), "{:?}", app.shell.error);
    // Sound-set placement tests seek to arbitrary beat-grid times (e.g. 1500 ms, 2000 ms)
    // on a 1-circle fixture; use Grid snap explicitly rather than Path 3's Objects default.
    if let Some(doc) = app.doc_session.document.as_mut() {
        doc.composer.snap_mode = dawsu_editor::tempo::SnapMode::Grid;
    }
    app.document().unwrap().path.clone()
}

/// The files the editor sees: the mapset's and the pending ones.
fn editor_files(app: &Application, f: &Fixture) -> Vec<String> {
    crate::pending::listing(&f.map.with_file_name(""), &app.document().unwrap().pending).unwrap()
}

fn bytes_of(app: &Application, f: &Fixture, name: &str) -> Vec<u8> {
    existing_bytes(&f.map.with_file_name(""), &app.document().unwrap().pending, name).unwrap()
}

#[allow(clippy::disallowed_methods)]
fn mapset_files(f: &Fixture) -> Vec<String> {
    let mut files = list_folder(&f.map.with_file_name("")).unwrap();
    files.sort();
    files
}

fn record_entries(f: &Fixture) -> Vec<SnapshotEntry> {
    let folder = f.scratch.path("data").join("sound-set-snapshots");
    std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                .flat_map(|e| serde_json::from_slice::<SnapshotRecord>(&std::fs::read(e.path()).unwrap()).unwrap().entries)
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn placing_keeps_the_sets_samples_pending_and_save_writes_them_at_one_index() {
    let f = fixture("place-set");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    // Nothing reaches the mapset or the snapshot record until a Save plays the set.
    assert_eq!(mapset_files(&f), ["a.osu"]);
    assert!(record_entries(&f).is_empty());
    let pending = &app.document().unwrap().pending;
    assert_eq!(pending.get("drum-hitnormal2.wav").map(|file| std::fs::read(&file.path).unwrap()), Some(wav(8000)));
    assert!(pending.get("drum-hitclap2.wav").is_some());
    let library = f.scratch.path("library").join(LIBRARY_FOLDER).join("Kick and clap.dawsuset");
    assert_eq!(std::fs::read(&library).unwrap(), std::fs::read(&f.set).unwrap());
    let hits = app.document().unwrap().composer.hitsounds();
    let p = &hits.placements()[0];
    assert_eq!((p.moment.0, p.set_id.as_str()), (0, SET_ID), "on the circle at the playhead");
    assert_eq!(p.set_digest, sha256_hex(&std::fs::read(&f.set).unwrap()));
    assert!(p.applied.iter().all(|a| a.added && a.volume == 60));
    assert_eq!(
        hits.moment(p.moment).hits().map(crate::lane_name).collect::<Vec<_>>(),
        ["drum-hitnormal2", "drum-hitclap2"],
        "the set's hitnormal replaces the circle's (D6)"
    );
    assert!(app.is_dirty());
    // Playback plays both sounds from their kept copies.
    let sounds = app.scheduled_sounds(app.document().unwrap());
    assert_eq!(sounds.iter().filter(|s| s.at_ms == 1000.0).count(), 2);
    // Placing again after Undo reuses the pending files.
    app.command("undo");
    assert!(app.document().unwrap().composer.hitsounds().placements().is_empty());
    app.place_sound_set_file(&map, &f.set).unwrap();
    assert_eq!(app.document().unwrap().pending.files().count(), 2, "no new file");
    assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1);
    save(&mut app, &f);
    assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"]);
    assert_eq!(std::fs::read(f.map.with_file_name("drum-hitnormal2.wav")).unwrap(), wav(8000));
    let entries = record_entries(&f);
    assert_eq!(entries.len(), 1);
    assert!(entries[0].done);
    assert_eq!(entries[0].files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["drum-hitnormal2.wav", "drum-hitclap2.wav"]);
    assert!(app.document().unwrap().pending.files().next().is_none());

    // Another program changed a written file: it is never overwritten, the set is copied again.
    std::fs::write(f.map.with_file_name("drum-hitclap2.wav"), wav(1)).unwrap();
    app.seek(1500.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    assert_eq!(std::fs::read(f.map.with_file_name("drum-hitclap2.wav")).unwrap(), wav(1));
    let pending: Vec<_> = app.document().unwrap().pending.files().map(|file| file.name.clone()).collect();
    assert_eq!(pending, ["drum-hitclap3.wav", "drum-hitnormal3.wav"]);
}

#[test]
fn a_save_writes_the_placed_set_and_leaves_the_unused_layer_out() {
    let f = fixture("place-set-and-layer");
    let defaults = f.scratch.path("skin");
    std::fs::create_dir(&defaults).unwrap();
    std::fs::write(defaults.join("soft-hitclap.wav"), wav(300)).unwrap();
    let mut app = app(&f);
    app.shell.preferences.default_samples = defaults;
    let map = open(&mut app, &f.map);
    let before = mapset_files(&f);
    let family = skin_lane("soft-hitclap");
    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &family).unwrap();
    app.command("addNumberedLayer");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    let pending: Vec<_> = app.document().unwrap().pending.files().map(|file| file.name.clone()).collect();
    assert_eq!(mapset_files(&f), before, "nothing written before Save");
    save(&mut app, &f);
    let after = mapset_files(&f);
    println!("before: {before:?}\npending before Save: {pending:?}\nafter: {after:?}");
    assert_eq!(after, ["a.osu", "drum-hitclap3.wav", "drum-hitnormal3.wav"]);
    let left: Vec<_> = app.document().unwrap().pending.files().map(|file| file.name.clone()).collect();
    assert_eq!(left, ["soft-hitclap2.wav"], "the unused layer stays pending");
}

/// No file dawsu! made sits unplayed in the mapset, and every hit on a file still plays. While
/// the map is open, a file an undo or redo state plays counts as played; at close none does.
fn no_unplayed_dawsu_file(f: &Fixture, app: &Application, step: &str) {
    let root = f.map.with_file_name("").canonicalize().unwrap();
    let ledger = crate::pending::Pending::for_mapset(&app.shell.data_root, &root).ledger().unwrap();
    let disk = mapset_files(f);
    let map = OsuFileForTest::read(std::fs::read(&f.map).unwrap()).file;
    let mut played: Vec<String> = crate::pending::played_names(&map, &disk).into_iter().map(|n| n.to_ascii_lowercase()).collect();
    if let Some(document) = app.document() {
        // Only the files no current hit plays: a file a current hit plays belongs in pending.
        let current = crate::pending::hit_files(document.composer.hitsounds());
        played.extend(document.composer.history.states().flat_map(crate::pending::hit_files).filter(|name| !current.contains(name)));
    }
    for entry in ledger.entries().unwrap() {
        if disk.iter().any(|name| name.eq_ignore_ascii_case(&entry.name)) {
            assert!(played.contains(&entry.name.to_ascii_lowercase()), "{step}: {} is in the mapset but nothing plays it ({disk:?})", entry.name);
        }
    }
    if let Some(document) = app.document() {
        let hits = document.composer.hitsounds();
        for lane in hits.moments().iter().flat_map(|moment| moment.hits()) {
            if matches!(hits.lane(lane).map(|l| &l.source), Some(dawsu_hitsounding::LaneSource::File(_))) {
                assert!(app.clip_for_lane(lane).is_some(), "{step}: {} has no sound", crate::lane_name(lane));
            }
        }
    }
}

use dawsu_osu_format::OsuFile as OsuFileForTest;

#[test]
fn after_every_save_and_close_no_file_dawsu_made_sits_unplayed_in_the_mapset() {
    let f = fixture("end-state");
    let defaults = f.scratch.path("skin");
    std::fs::create_dir(&defaults).unwrap();
    std::fs::write(defaults.join("soft-hitclap.wav"), wav(300)).unwrap();
    let external = f.scratch.path("replacement.wav");
    std::fs::write(&external, wav(1234)).unwrap();
    let mut app = app(&f);
    app.shell.preferences.default_samples = defaults;
    let map = open(&mut app, &f.map);
    let soft_clap = skin_lane("soft-hitclap");
    // Add a layer and place a set.
    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &soft_clap).unwrap();
    app.command("addNumberedLayer");
    let layer = lane_of("soft-hitclap2.wav");
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    no_unplayed_dawsu_file(&f, &app, "place");
    // Update the set to new audio.
    std::fs::write(library_set(&f), set_text("Kick and clap", &[("drum-hitnormal.wav", 9000), ("drum-hitclap.wav", 4000)])).unwrap();
    listed(&app);
    app.update_sound_set(SET_ID).unwrap();
    save(&mut app, &f);
    no_unplayed_dawsu_file(&f, &app, "update");
    // Replace the set's clap with another sample.
    let clap = app
        .document()
        .unwrap()
        .composer
        .hitsounds()
        .moment(dawsu_hitsounding::MomentId(0))
        .hits()
        .find(|lane| crate::lane_name(lane).starts_with("drum-hitclap"))
        .unwrap()
        .clone();
    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &clap).unwrap();
    app.replace_lane_sample(&map, &clap, &external).unwrap();
    save(&mut app, &f);
    no_unplayed_dawsu_file(&f, &app, "replace");
    // The layer joins at another volume: a mixed Save.
    app.doc_session.document.as_mut().unwrap().composer.apply("Layer", |h| {
        h.add_hit(dawsu_hitsounding::MomentId(0), layer.clone());
        h.set_hit_volume(dawsu_hitsounding::MomentId(0), &layer, 30);
    });
    save(&mut app, &f);
    no_unplayed_dawsu_file(&f, &app, "mixed");
    // Change the mix.
    app.doc_session.document.as_mut().unwrap().composer.apply("Louder", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &layer, 45));
    save(&mut app, &f);
    no_unplayed_dawsu_file(&f, &app, "change the mix");
    // Delete the hits.
    app.doc_session.document.as_mut().unwrap().composer.apply("Delete", |h| {
        for lane in h.moment(dawsu_hitsounding::MomentId(0)).hits().cloned().collect::<Vec<_>>() {
            h.remove_hit(dawsu_hitsounding::MomentId(0), &lane);
        }
    });
    save(&mut app, &f);
    no_unplayed_dawsu_file(&f, &app, "delete");
    app.save_session().unwrap();
    app.close_document();
    no_unplayed_dawsu_file(&f, &app, "close");
    println!("end state: {:?}", mapset_files(&f));
}

#[test]
fn a_failed_copy_leaves_no_file_and_no_record_entry() {
    let f = fixture("place-set-fails");
    // The second member's audio does not decode, so the first file is taken back.
    std::fs::write(
        &f.set,
        set_text("Broken", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)])
            .replace(&dawsu_hitsounding::drums::base64_encode(&wav(4000)), &dawsu_hitsounding::drums::base64_encode(b"not audio")),
    )
    .unwrap();
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    let version = app.document().unwrap().composer.history.version();
    assert!(app.place_sound_set_file(&map, &f.set).is_err());
    assert_eq!(mapset_files(&f), ["a.osu"]);
    assert_eq!(app.document().unwrap().composer.history.version(), version, "nothing placed");
    assert!(app.document().unwrap().pending.files().next().is_none(), "the first file is taken back");
    assert!(record_entries(&f).is_empty());
    let library = f.scratch.path("library").join(LIBRARY_FOLDER);
    assert!(std::fs::read_dir(&library).map_or(true, |mut entries| entries.next().is_none()), "no set left in the library");
}

#[test]
fn without_a_library_placing_asks_for_one_and_a_different_version_in_the_library_is_not_overwritten() {
    let f = fixture("place-set-library");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.shell.preferences.hitsound_library = None;
    assert!(app.place_sound_set_file(&map, &f.set).unwrap_err().contains("hitsound library"));
    app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
    let folder = f.scratch.path("library").join(LIBRARY_FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    let other = set_text("Kick and clap", &[("drum-hitnormal.wav", 1)]);
    std::fs::write(folder.join("older.dawsuset"), &other).unwrap();
    listed(&app);
    assert!(app.place_sound_set_file(&map, &f.set).unwrap_err().contains("another version"));
    assert_eq!(std::fs::read_to_string(folder.join("older.dawsuset")).unwrap(), other);
    assert_eq!(mapset_files(&f), ["a.osu"]);
}

// ------------------------------------------------------------ links through Save and reopen

pub(crate) fn save(app: &mut Application, f: &Fixture) {
    app.save_with_backups(f.scratch.path("backups"));
    wait(app);
    if app.save_problem_review() {
        app.answer_save_review(true);
        wait(app);
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

fn reopen(f: &Fixture) -> Application {
    let mut app = app(f);
    open(&mut app, &f.map);
    app
}

fn links(app: &Application) -> Vec<(usize, String)> {
    app.document().unwrap().composer.hitsounds().placements().iter().map(|p| (p.moment.0, p.set_id.clone())).collect()
}

fn project_bytes(f: &Fixture) -> Vec<Vec<u8>> {
    let mut files: Vec<_> = walk(&f.scratch.path("projects"));
    files.sort();
    files.into_iter().filter(|p| !p.to_string_lossy().contains("backups")).map(|p| std::fs::read(p).unwrap()).collect()
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect())
        .unwrap_or_default()
}

#[test]
fn a_placement_survives_save_a_view_change_another_save_and_reopen() {
    let f = fixture("links-reopen");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    // M1: a session write and a second Save keep the link written by the first.
    app.editor_view.zoom = 0.5;
    app.save_session().unwrap();
    save(&mut app, &f);
    let (osu, project) = (std::fs::read(&f.map).unwrap(), project_bytes(&f));
    save(&mut app, &f);
    assert_eq!((std::fs::read(&f.map).unwrap(), project_bytes(&f)), (osu, project), "saving again changes neither file");
    let reopened = reopen(&f);
    assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
    assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
    assert!(!reopened.is_dirty(), "restoring the link is no edit");
    let p = &reopened.document().unwrap().composer.hitsounds().placements()[0];
    assert_eq!(
        p.applied.iter().map(|a| (crate::lane_name(&a.lane), a.volume, a.added)).collect::<Vec<_>>(),
        [("drum-hitnormal2".to_string(), 60, true), ("drum-hitclap2".to_string(), 60, true)]
    );
}

#[test]
fn a_placement_with_no_object_comes_back_from_the_project_and_in_hs_mode_from_its_circle() {
    for hs in [false, true] {
        let f = fixture(if hs { "links-loose-hs" } else { "links-loose" });
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.set_hs_mode(hs);
        app.seek(1500.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        if hs {
            // The set saves natively: one circle at the set's index, no rendered mix.
            let text = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
            let circle = text.lines().find(|l| l.starts_with("256,192,1500,")).expect("the circle the set became");
            assert_eq!(circle, "256,192,1500,1,8,3:0:2:60:", "drum hitnormal and clap at index 2, volume 60");
            assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"]);
        }
        let reopened = reopen(&f);
        let hits = reopened.document().unwrap().composer.hitsounds();
        assert_eq!(hits.placements().len(), 1, "hs {hs}: {:?}", reopened.shell.warnings);
        assert_eq!(hits.moment(hits.placements()[0].moment).time().ms(), 1500.0);
        assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
    }
}

#[test]
fn a_link_goes_with_its_last_hit_or_by_hand_and_stays_with_a_part_of_its_hits() {
    // Taken off by hand, with the map unchanged.
    let f = fixture("links-unlink");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    let osu = std::fs::read(&f.map).unwrap();
    let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
    app.doc_session.document.as_mut().unwrap().composer.unlink_placement(id);
    save(&mut app, &f);
    assert_eq!(std::fs::read(&f.map).unwrap(), osu);
    assert!(links(&reopen(&f)).is_empty());

    // All its hits were deleted.
    let f = fixture("links-deleted");
    let mut app = super::tests::app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    app.doc_session.document.as_mut().unwrap().composer.remove_selected();
    assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1, "the link outlives its hits until Save");
    save(&mut app, &f);
    let reopened = reopen(&f);
    assert!(links(&reopened).is_empty());
    assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);

    // One of its hits was deleted.
    let f = fixture("links-partly-deleted");
    let mut app = super::tests::app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let clap = composer.hitsounds().placements()[0].applied[1].lane.clone();
    composer.selected.replace([dawsu_editor_composer::HitKey { moment: 0, lane: clap }]);
    composer.remove_selected();
    save(&mut app, &f);
    let reopened = reopen(&f);
    assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
    assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
}

#[test]
fn a_link_follows_a_save_in_osu_that_left_its_hits_alone() {
    let f = placed_then_changed("links-followed", None);
    let mut edited = std::fs::read(&f.map).unwrap();
    edited.extend(b"300,200,3000,1,0,0:0:0:0:\n");
    std::fs::write(&f.map, &edited).unwrap();
    let stored = project_bytes(&f);
    let mut reopened = reopen(&f);
    assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
    assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
    assert_eq!((std::fs::read(&f.map).unwrap(), project_bytes(&f)), (edited, stored), "opening writes nothing");
    save(&mut reopened, &f);
    assert_eq!(links(&reopen(&f)), [(0, SET_ID.to_string())]);

    // It also survives a Save in dawsu! that is cut off.
    let f = placed_then_changed("links-followed-then-cut-off", None);
    // A new circle before it gives the hit's object another number.
    let saved = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
    let edited = saved.replace("256,192,1000,", "300,200,500,1,0,0:0:0:0:\n256,192,1000,");
    std::fs::write(&f.map, &edited).unwrap();
    let mut reopened = reopen(&f);
    assert_eq!(links(&reopened), [(1, SET_ID.to_string())]);
    // What a Save stores before it writes the map. Then the power goes out.
    let project = reopened.doc_session.project.as_mut().unwrap();
    let mut settings = project.settings.clone();
    settings.sound_sets.as_mut().unwrap().stage(edited.as_bytes(), Default::default());
    project.save(settings).unwrap();
    drop(reopened);
    let again = reopen(&f);
    assert_eq!(links(&again), [(1, SET_ID.to_string())], "{:?}", again.shell.warnings);
    assert!(again.shell.warnings.is_empty(), "{:?}", again.shell.warnings);
}

#[test]
fn a_new_offset_moves_the_link_of_an_object_and_not_that_of_a_loose_hit() {
    let f = fixture("links-offset");
    let mut text = String::from_utf8(MAP.to_vec()).unwrap();
    (2..6).for_each(|n| text.push_str(&format!("256,192,{n}000,1,0,0:0:0:0:\n")));
    std::fs::write(&f.map, &text).unwrap();
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    // Layered hits on the circles say by how much the map moved.
    app.doc_session.document.as_mut().unwrap().composer.apply("Layers", |hits| {
        for id in 1..5 {
            let clap = dawsu_hitsounding::rules::lane_identity("Skin|soft-hitclap").unwrap();
            hits.add_hit_with_volume(MomentId(id), clap, 30);
        }
    });
    for time in [1000.0, 1500.0] {
        app.seek(time);
        app.place_sound_set_file(&map, &f.set).unwrap();
    }
    save(&mut app, &f);
    let saved = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
    std::fs::write(&f.map, crate::tests::moved_in_osu(&saved, 6)).unwrap();
    let reopened = reopen(&f);
    let hits = reopened.document().unwrap().composer.hitsounds();
    let times: Vec<_> = hits.placements().iter().map(|p| hits.moment(p.moment).time().ms()).collect();
    assert_eq!(times, [1006.0, 1500.0], "{:?}", reopened.shell.warnings);
}

#[test]
fn a_hit_changed_in_osu_keeps_its_sound_drops_the_link_warns_and_keeps_the_record() {
    let f = placed_then_changed("links-changed", None);
    let saved = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
    assert!(saved.contains("256,192,1000,1,8,3:0:2:60:"), "the set's hitnormal replaced the circle's (D6), so it saved natively: {saved}");
    std::fs::write(&f.map, saved.replace("256,192,1000,1,8,3:0:2:60:", "256,192,1000,1,2,2:0:0:60:")).unwrap();
    let reopened = reopen(&f);
    assert!(links(&reopened).is_empty());
    assert!(reopened.shell.warnings.iter().any(|w| w.contains("Link not restored") && w.contains("00:01.000")), "{:?}", reopened.shell.warnings);
    let hits = reopened.document().unwrap().composer.hitsounds();
    assert_eq!(
        hits.moment(dawsu_hitsounding::MomentId(0)).hits().map(crate::lane_name).collect::<Vec<_>>(),
        ["soft-hitnormal", "soft-hitwhistle"],
        "what osu! saved stays"
    );
    assert!(!reopened.doc_session.project.as_ref().unwrap().settings.sound_sets.as_ref().unwrap().is_empty(), "the record is kept");
}

#[test]
fn gain_recovery_keeps_a_placed_moment_at_one_volume_only_when_the_save_mixes_it() {
    let f = fixture("links-gain-recovery");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    let pending = app.document().unwrap().pending.clone();
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let moment = composer.hitsounds().placements()[0].moment;
    composer.apply("One volume", |h| h.set_volume(moment, 60));
    let hits = composer.hitsounds();
    assert!(!hits.moment(moment).has_hit_volume_overrides());
    let defaults = f.scratch.path("defaults");
    std::fs::create_dir(&defaults).unwrap();
    std::fs::write(defaults.join("normal-hitnormal.wav"), wav(100)).unwrap();
    let circle = match hits.moment(moment).place() {
        dawsu_hitsounding::Place::Circle(id) => (id.line(), None),
        other => panic!("{other:?}"),
    };
    let read = |mixed: &crate::gain_recovery::Locations| {
        crate::gain_recovery::Captured::read(hits, map.parent().unwrap(), &pending, &defaults, mixed).unwrap().needs_recovery()
    };
    assert!(read(&[circle].into()), "a placed moment the Save mixes");
    assert!(!read(&Default::default()), "a placed moment written natively needs no record");

    // The same after a real Save without a mix.
    let f = fixture("links-native-no-recovery");
    // At the map's own volume, so no hit has a volume of its own either.
    std::fs::write(&f.set, set_text_at("Kick and clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)], 70)).unwrap();
    let mut app = super::tests::app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    let bytes = std::fs::read(&f.map).unwrap();
    let settings = &app.doc_session.project.as_ref().unwrap().settings;
    assert!(!settings.gain_recovery.as_ref().is_some_and(|r| r.has_authored_for(&bytes)), "nothing to recover");
    assert!(settings.sound_sets.as_ref().is_some_and(|l| !l.is_empty()));
}

/// A second dawsu! on the same data folder, with the work of `app` back from its recovery copy.
fn restored_from_recovery(app: &mut Application, f: &Fixture) -> Application {
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let mut restored = Application::create(crate::Preferences::default(), false, None, None, false, f.scratch.path("data"));
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    restored
}

#[test]
fn a_recovery_copy_carries_the_links_of_the_working_hits_and_of_the_last_save() {
    for reopened in [false, true] {
        let f = fixture("links-recovery");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1500.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        if reopened {
            app = reopen(&f);
        }
        app.seek(2000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        let mut restored = restored_from_recovery(&mut app, &f);
        let times = |app: &Application| {
            let hits = app.document().unwrap().composer.hitsounds();
            hits.placements().iter().map(|p| hits.moment(p.moment).time().ms()).collect::<Vec<_>>()
        };
        assert_eq!(times(&restored), [1500.0, 2000.0]);
        restored.command("undo");
        assert_eq!(times(&restored), [1500.0], "undo returns to the last Save, with its link");
    }
}

#[test]
fn a_link_of_an_earlier_version_of_the_file_does_not_count_twice_after_a_crash() {
    for followed in [true, false] {
        let f = fixture("links-recovery-changed");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        let saved = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
        let osu = if followed { format!("{saved}300,200,3000,1,0,0:0:0:0:\n") } else { saved.replace(",1,8,3:0:2:60:", ",1,2,2:0:0:60:") };
        std::fs::write(&f.map, osu).unwrap();
        // The link is live on the changed file, and the project has it for the earlier one.
        let mut app = reopen(&f);
        assert_eq!(links(&app).len(), usize::from(followed));
        if !followed {
            app.seek(1000.0);
            app.place_sound_set_file(&map, &f.set).unwrap();
        }
        app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |hits| {
            let loose = hits.add_moment(dawsu_foundation::SongTime::from_ms(2000.0), 50);
            hits.add_hit(loose, dawsu_hitsounding::rules::lane_identity("Skin|soft-hitclap").unwrap());
        });
        let mut restored = restored_from_recovery(&mut app, &f);
        save(&mut restored, &f);
        assert_eq!(links(&reopen(&f)), [(0, SET_ID.to_string())], "followed {followed}");
    }
}

#[test]
fn removing_every_lane_a_placement_added_says_its_link_no_longer_applies_and_undo_restores_it() {
    let f = fixture("links-removed-lanes");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    let added: Vec<_> = app.document().unwrap().composer.hitsounds().placements()[0].applied.iter().filter(|a| a.added).map(|a| a.lane.clone()).collect();
    assert_eq!(added.len(), 2);
    let remove = |app: &mut Application, lane: &SampleIdentity| {
        let revision = app.document().unwrap().composer.history.version();
        app.delete_lane(&map, lane, revision).unwrap();
    };
    let live = |app: &Application| live_placements(app.document().unwrap().composer.hitsounds());
    // One of its lanes left: the link still applies.
    remove(&mut app, &added[0]);
    assert_eq!(app.shell.status, "Removed Normal 2 and 1 hit. Undo restores them.");
    assert_eq!(live(&app), 1);
    remove(&mut app, &added[1]);
    assert_eq!(app.shell.status, "Removed Clap 2 and 1 hit. 1 saved hit link no longer applies. Undo restores them.");
    assert_eq!(live(&app), 0);
    app.command("undo");
    assert_eq!(live(&app), 1);
    assert_eq!(links(&app), [(0, SET_ID.to_string())]);
}

// ------------------------------------------------------------ D6b: additions only

/// A soft map with a soft hitnormal file in the mapset, circles at 1000 and 1500, and a set
/// holding only a drum clap at the map's volume.
fn additions_fixture(name: &str) -> Fixture {
    let scratch = Scratch::new(name);
    let mapset = scratch.path("mapset");
    std::fs::create_dir(&mapset).unwrap();
    let map = mapset.join("a.osu");
    std::fs::write(
        &map,
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,2,1,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n",
    )
    .unwrap();
    std::fs::write(mapset.join("soft-hitnormal.wav"), wav(500)).unwrap();
    let set = scratch.path("Clap.dawsuset");
    std::fs::write(&set, set_text_at("Clap", &[("drum-hitclap.wav", 4000)], 70)).unwrap();
    Fixture { scratch, map, set }
}

#[test]
fn d6b_an_additions_only_set_copies_the_moments_hitnormal_to_its_index_and_saves_natively() {
    for hs in [false, true] {
        let f = additions_fixture(if hs { "d6b-hs" } else { "d6b" });
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.set_hs_mode(hs);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav"]);
        assert_eq!(bytes_of(&app, &f, "soft-hitnormal2.wav"), wav(500), "the moment's own hitnormal sound");
        let hits = app.document().unwrap().composer.hitsounds();
        let moment = hits.moment(dawsu_hitsounding::MomentId(0));
        assert_eq!(moment.hits().map(crate::lane_name).collect::<Vec<_>>(), ["soft-hitnormal2", "drum-hitclap2"]);
        assert_eq!(moment.hit_volume(&dawsu_hitsounding::rules::read_sample_file_name("soft-hitnormal2.wav").unwrap()), 70);
        app.command("undo");
        assert!(
            app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).hits().map(crate::lane_name).eq(["soft-hitnormal"]),
            "one undo step"
        );
        app.command("redo");
        save(&mut app, &f);
        assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav"], "hs {hs}: no rendered mix");
        let written = crate::Document::read(&f.map).unwrap();
        let decoded = written.composer.hitsounds().moment(dawsu_hitsounding::MomentId(0));
        assert_eq!(decoded.hits().map(crate::lane_name).collect::<Vec<_>>(), ["soft-hitnormal2", "drum-hitclap2"], "hs {hs}: plain osu! hitsounds");
        assert_eq!(links(&reopen(&f)), [(0, SET_ID.to_string())]);
    }
}

#[test]
fn an_additions_only_set_brings_the_hitnormal_that_plays_there_only_once() {
    let f = additions_fixture("d6b-reuse");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    app.seek(1500.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav"], "no new file");
    assert!(
        app.document()
            .unwrap()
            .composer
            .hitsounds()
            .moment(dawsu_hitsounding::MomentId(1))
            .hits()
            .map(crate::lane_name)
            .eq(["soft-hitnormal2", "drum-hitclap2"])
    );
    // A changed copy in the mapset is never overwritten: the whole set goes to a new index.
    save(&mut app, &f);
    std::fs::write(f.map.with_file_name("soft-hitnormal2.wav"), wav(1)).unwrap();
    app.command("undo");
    app.place_sound_set_file(&map, &f.set).unwrap();
    assert_eq!(std::fs::read(f.map.with_file_name("soft-hitnormal2.wav")).unwrap(), wav(1));
    assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "drum-hitclap3.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav", "soft-hitnormal3.wav"]);

    // No hitnormal there: nothing extra is copied.
    let f = additions_fixture("d6b-none");
    let mut app = super::tests::app(&f);
    let map = open(&mut app, &f.map);
    app.seek(2000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "soft-hitnormal.wav"]);

    // The skin has no file for it: the sound that dawsu! ships.
    let f = fixture("d6b-skin-missing");
    std::fs::write(&f.set, set_text("Clap", &[("drum-hitclap.wav", 4000)])).unwrap();
    let mut app = super::tests::app(&f);
    app.shell.preferences.default_samples = f.scratch.path("no-defaults");
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    // As with a chosen default sounds folder, the moment's hitnormal is kept as its own file.
    assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "normal-hitnormal2.wav"]);
    assert_eq!(bytes_of(&app, &f, "normal-hitnormal2.wav"), shipped("normal-hitnormal.wav"));
    assert!(!app.shell.status.contains("saves as a mix"), "{}", app.shell.status);
    assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1);
}

// ------------------------------------------------------------ checks before writes

#[test]
fn a_refused_or_undone_placement_leaves_no_file_behind() {
    let f = fixture("place-refused");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    // A changed copy would make a new snapshot; placing on the same moment is refused first.
    std::fs::write(f.map.with_file_name("drum-hitnormal2.wav"), wav(1)).unwrap();
    let refused = app.place_sound_set_file(&map, &f.set).unwrap_err();
    assert!(refused.contains("already placed"), "{refused}");
    assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"]);
    // A refusal before any write also leaves the library alone.
    let g = fixture("place-refused-library");
    let mut other = super::tests::app(&g);
    let map = open(&mut other, &g.map);
    std::fs::write(&g.set, b"{}").unwrap();
    assert!(other.place_sound_set_file(&map, &g.set).is_err());
    assert!(!g.scratch.path("library").join(LIBRARY_FOLDER).exists());
    assert_eq!(mapset_files(&g), ["a.osu"]);

    // Placed and undone before the Save.
    let f = fixture("place-set-undone");
    let mut app = super::tests::app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    app.command("undo");
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, skin_lane("soft-hitclap"), 100, 5.0);
    save(&mut app, &f);
    assert_eq!(mapset_files(&f), ["a.osu"]);
    assert!(record_entries(&f).is_empty());

    // Too large: refused before it is read.
    let big = f.scratch.path("big.dawsuset");
    std::fs::File::create(&big).unwrap().set_len(MAX_SET_BYTES + 1).unwrap();
    assert!(app.place_sound_set_file(&map, &big).unwrap_err().contains("over 96 MB"));
}

// ------------------------------------------------------------ slice 2: save selection, library list

/// A map whose circle at 1000 plays drum hitnormal and clap at index 2, volume 50, with both
/// files in the mapset; a soft whistle from the skin is added at volume 80, and the three hits
/// are selected. The skin's sounds are in `defaults`.
fn selection_fixture(name: &str) -> (Fixture, Application, PathBuf) {
    let f = fixture(name);
    std::fs::write(
        &f.map,
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,8,3:0:2:50:\n256,192,1500,1,0,0:0:0:0:\n",
    )
    .unwrap();
    std::fs::write(f.map.with_file_name("drum-hitnormal2.wav"), wav(8000)).unwrap();
    std::fs::write(f.map.with_file_name("drum-hitclap2.wav"), wav(4000)).unwrap();
    let defaults = f.scratch.path("defaults");
    std::fs::create_dir(&defaults).unwrap();
    std::fs::write(defaults.join("soft-hitwhistle.wav"), wav(300)).unwrap();
    std::fs::create_dir(f.scratch.path("library")).unwrap();
    let mut app = app(&f);
    app.shell.preferences.default_samples = defaults;
    let map = open(&mut app, &f.map);
    let whistle = skin_lane("soft-hitwhistle");
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.apply("Whistle", |h| h.add_hit_with_volume(dawsu_hitsounding::MomentId(0), whistle.clone(), 80));
    let keys: Vec<_> = composer
        .hitsounds()
        .moment(dawsu_hitsounding::MomentId(0))
        .hits()
        .map(|lane| dawsu_editor_composer::HitKey { moment: 0, lane: lane.clone() })
        .collect();
    assert_eq!(keys.len(), 3);
    composer.selected.replace(keys);
    (f, app, map)
}

/// The bytes of a default sound dawsu! ships.
fn shipped(name: &str) -> Vec<u8> {
    std::fs::read(crate::default_sounds::path(name).unwrap()).unwrap()
}

fn skin_lane(name: &str) -> SampleIdentity {
    dawsu_hitsounding::rules::lane_identity(&format!("Skin|{name}")).unwrap()
}

/// The library set named `name`.
fn saved(f: &Fixture, name: &str) -> SoundSet {
    library_files(f)
        .into_iter()
        .map(|file| read_dawsuset(&std::fs::read_to_string(f.scratch.path("library").join(LIBRARY_FOLDER).join(file)).unwrap()).unwrap())
        .find(|set| set.name == name)
        .unwrap_or_else(|| panic!("no set named {name}"))
}

#[allow(clippy::disallowed_methods)]
fn library_files(f: &Fixture) -> Vec<String> {
    let mut files = list_folder(&f.scratch.path("library").join(LIBRARY_FOLDER)).unwrap_or_default();
    files.sort();
    files
}

#[test]
fn saving_the_selection_writes_a_set_with_each_hits_sample_role_and_volume_and_changes_no_hit() {
    let (f, mut app, map) = selection_fixture("save-set");
    let version = app.document().unwrap().composer.history.version();
    let dirty = app.is_dirty();
    app.save_sound_set_from_selection(&map, "  Kick: clap/whistle ").unwrap();
    let set = saved(&f, "Kick: clap/whistle");
    assert_eq!(library_files(&f), [format!("Kick_ clap_whistle-{}.dawsuset", set.id)], "characters a file name can't hold become _");
    assert_eq!(set.name, "Kick: clap/whistle");
    let mut members: Vec<_> = set.members.iter().map(|m| (m.slot.as_str(), m.volume, m.audio.clone(), m.original_key.as_str(), m.lane.key())).collect();
    members.sort();
    assert_eq!(
        members,
        [
            ("drum-hitclap", 50, wav(4000), "BeatmapFile|drum-hitclap2.wav", "BeatmapFile|drum-hitclap2.wav".to_string()),
            ("drum-hitnormal", 50, wav(8000), "BeatmapFile|drum-hitnormal2.wav", "BeatmapFile|drum-hitnormal2.wav".to_string()),
            ("soft-hitwhistle", 80, wav(300), "Skin|soft-hitwhistle", "Skin|soft-hitwhistle".to_string()),
        ]
    );
    // The hits stay ordinary hits: no undo step, no link, nothing to save.
    let document = app.document().unwrap();
    assert_eq!(document.composer.history.version(), version);
    assert!(document.composer.hitsounds().placements().is_empty());
    assert_eq!(app.is_dirty(), dirty);
    assert!(app.shell.status.contains("Kick: clap/whistle"), "{}", app.shell.status);
    // Two sets saved from the same hits get their own ids.
    app.save_sound_set_from_selection(&map, "Again").unwrap();
    let again = saved(&f, "Again");
    assert_ne!(again.id, set.id);
    assert!(again.members.iter().all(|m| set.members.iter().all(|n| n.id != m.id)));
}

#[test]
fn saving_a_selection_never_replaces_a_set_and_leaves_out_what_makes_no_sound() {
    let (f, mut app, map) = selection_fixture("save-set-clash");
    app.save_sound_set_from_selection(&map, "Kick").unwrap();
    let path = f.scratch.path("library").join(LIBRARY_FOLDER).join(&library_files(&f)[0]);
    let first = std::fs::read(&path).unwrap();
    for name in ["Kick", "kick", " KICK "] {
        assert!(matches!(app.save_sound_set_from_selection(&map, name), Err(SaveSetError::NameTaken(_))), "{name}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), first);
    // A set of that name in a file of another name counts too.
    std::fs::rename(&path, path.with_file_name("old.dawsuset")).unwrap();
    assert!(matches!(app.save_sound_set_from_selection(&map, "Kick"), Err(SaveSetError::NameTaken(_))));
    assert_eq!(library_files(&f), ["old.dawsuset"]);

    // A skin sound that is not a .wav file is refused.
    let (f, mut app, map) = selection_fixture("save-set-ogg-skin");
    let defaults = f.scratch.path("defaults");
    std::fs::remove_file(defaults.join("soft-hitwhistle.wav")).unwrap();
    std::fs::write(defaults.join("soft-hitwhistle.ogg"), b"OggS").unwrap();
    match app.save_sound_set_from_selection(&map, "Set") {
        Err(SaveSetError::Refused(why)) => assert!(why.contains("soft-hitwhistle") && why.contains(".wav"), "{why}"),
        other => panic!("{other:?}"),
    }

    // Silent sounds stay out.
    let (f, mut app, map) = selection_fixture("save-set-silent");
    let whistle = skin_lane("soft-hitwhistle");
    app.doc_session.document.as_mut().unwrap().composer.apply("Silence", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &whistle, 0));
    app.save_sound_set_from_selection(&map, "Quiet").unwrap();
    assert_eq!(saved(&f, "Quiet").members.len(), 2);
    assert!(app.shell.status.ends_with("Left out 1 silent sound."), "{}", app.shell.status);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.apply("Silence all", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 0));
    assert!(matches!(app.save_sound_set_from_selection(&map, "Nothing"), Err(SaveSetError::Refused(why)) if why.contains("silent")));
}

#[test]
fn saving_needs_a_library_and_sounds_at_one_time_that_can_be_read() {
    let (f, mut app, map) = selection_fixture("save-set-refused");
    let refused = |app: &mut Application| match app.save_sound_set_from_selection(&map, "Set") {
        Err(SaveSetError::Refused(why)) => why,
        other => panic!("{other:?}"),
    };
    app.shell.preferences.hitsound_library = None;
    assert!(refused(&mut app).contains("hitsound library"));
    app.shell.preferences.hitsound_library = Some(f.scratch.path("gone"));
    assert_eq!(refused(&mut app), format!("Hitsound library folder not found: {}", f.scratch.path("gone").display()));
    app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
    app.jobs.busy = true;
    assert!(refused(&mut app).contains("Finish"));
    app.jobs.busy = false;
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let mut keys: Vec<_> = composer.selected.items().iter().cloned().collect();
    composer.apply("Clap at 1500", |h| h.add_hit(dawsu_hitsounding::MomentId(1), skin_lane("soft-hitclap")));
    keys.push(dawsu_editor_composer::HitKey { moment: 1, lane: skin_lane("soft-hitclap") });
    composer.selected.replace(keys);
    assert!(refused(&mut app).contains("one time"));
    app.doc_session.document.as_mut().unwrap().composer.selected.replace([]);
    assert!(refused(&mut app).contains("Select"));
    // A skin sound the default samples don't have: osu!'s own sound, shipped with dawsu!.
    app.doc_session.document.as_mut().unwrap().composer.selected.replace([dawsu_editor_composer::HitKey { moment: 1, lane: skin_lane("soft-hitclap") }]);
    app.save_sound_set_from_selection(&map, "Shipped clap").unwrap();
    let set = saved(&f, "Shipped clap");
    assert_eq!(
        set.members.iter().map(|m| (m.lane.key(), m.audio.clone())).collect::<Vec<_>>(),
        [("Skin|soft-hitclap".to_string(), shipped("soft-hitclap.wav"))]
    );
    // A numbered sound whose file is missing plays the skin's sound: the default samples'
    // file when they have it, else the shipped one.
    std::fs::remove_file(f.map.with_file_name("drum-hitclap2.wav")).unwrap();
    let mut app = super::tests::app(&f);
    app.shell.preferences.default_samples = f.scratch.path("defaults");
    let map = open(&mut app, &f.map);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let clap = composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).hits().find(|l| crate::lane_name(l) == "drum-hitclap2").unwrap().clone();
    composer.selected.replace([dawsu_editor_composer::HitKey { moment: 0, lane: clap }]);
    app.save_sound_set_from_selection(&map, "Shipped").unwrap();
    let set = saved(&f, "Shipped");
    assert_eq!(
        set.members.iter().map(|m| (m.lane.key(), m.audio.clone())).collect::<Vec<_>>(),
        [("Skin|drum-hitclap".to_string(), shipped("drum-hitclap.wav"))]
    );
    std::fs::write(f.scratch.path("defaults").join("drum-hitclap.wav"), wav(11)).unwrap();
    app.save_sound_set_from_selection(&map, "Set").unwrap();
    let set = saved(&f, "Set");
    assert_eq!(set.members.iter().map(|m| (m.lane.key(), m.audio.clone())).collect::<Vec<_>>(), [("Skin|drum-hitclap".to_string(), wav(11))]);
}

#[test]
fn a_sound_at_index_1_with_no_file_is_the_skins_sound_and_can_be_saved() {
    let f = fixture("save-set-index-1");
    std::fs::write(
        &f.map,
        b"osu file format v14
[General]
Mode:0
[TimingPoints]
0,500,4,1,1,70,1,0
[HitObjects]
256,192,1000,1,0,0:0:0:0:
",
    )
    .unwrap();
    let defaults = f.scratch.path("defaults");
    std::fs::create_dir(&defaults).unwrap();
    std::fs::write(defaults.join("normal-hitnormal.wav"), wav(700)).unwrap();
    std::fs::create_dir(f.scratch.path("library")).unwrap();
    let mut app = app(&f);
    app.shell.preferences.default_samples = defaults;
    let map = open(&mut app, &f.map);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let lane = composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).hits().next().unwrap().clone();
    assert!(matches!(lane, SampleIdentity::Standard { index, .. } if index.get() == 1), "{lane:?}");
    composer.selected.replace([dawsu_editor_composer::HitKey { moment: 0, lane }]);
    app.save_sound_set_from_selection(&map, "Plain").unwrap();
    let set = saved(&f, "Plain");
    assert_eq!(
        set.members.iter().map(|m| (m.lane.key(), m.original_key.as_str(), m.audio.clone())).collect::<Vec<_>>(),
        [("Skin|normal-hitnormal".to_string(), "Skin|normal-hitnormal", wav(700))]
    );
}

fn write_library_set(f: &Fixture, file: &str, id: &str, name: &str, sounds: usize) {
    let folder = f.scratch.path("library").join(LIBRARY_FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    let frames: Vec<_> = [("drum-hitnormal.wav", 1), ("drum-hitclap.wav", 2), ("drum-hitfinish.wav", 3)].into_iter().take(sounds).collect();
    std::fs::write(folder.join(file), set_text(name, &frames).replace(SET_ID, id)).unwrap();
}

const OTHER_ID: &str = "1c0ffee0-0000-4000-8000-000000000001";
const THIRD_ID: &str = "1c0ffee0-0000-4000-8000-000000000002";

#[test]
fn the_library_lists_this_maps_sets_first_then_the_rest_by_name_and_flags_duplicate_ids() {
    let f = fixture("library-list");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.shell.preferences.hitsound_library = None;
    assert!(!app.sound_set_library().unwrap().configured);
    app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
    assert!(app.sound_set_library().unwrap_err().starts_with("Hitsound library folder not found: "), "the library folder is gone");
    std::fs::create_dir(f.scratch.path("library")).unwrap();
    assert_eq!(listed(&app).sets, [], "no Sound sets folder yet is an empty list");
    write_library_set(&f, "zz kick.dawsuset", SET_ID, "Kick and clap", 2);
    write_library_set(&f, "b.dawsuset", OTHER_ID, "Bell", 1);
    write_library_set(&f, "c.dawsuset", THIRD_ID, "Crash", 3);
    write_library_set(&f, "c copy.dawsuset", THIRD_ID, "Crash", 3);
    std::fs::write(f.scratch.path("library").join(LIBRARY_FOLDER).join("broken.dawsuset"), "{}").unwrap();
    app.seek(1000.0);
    listed(&app);
    app.place_library_sound_set(&map, SET_ID).unwrap();
    let library = listed(&app);
    assert_eq!(library.unreadable, ["broken.dawsuset"], "a file that can't be read is listed by name");
    let sets: Vec<_> = library.sets.into_iter().map(|s| (s.name, s.sounds, s.in_map, s.duplicate)).collect();
    assert_eq!(
        sets,
        [("Kick and clap".to_string(), 2, true, false), ("Bell".to_string(), 1, false, false), ("Crash".to_string(), 3, false, true),],
        "a duplicate id is listed once, with a warning"
    );
    assert_eq!(library_files(&f).len(), 5, "placing from the library copies nothing into it");
    // A duplicate id can't be placed.
    app.seek(2000.0);
    let refused = app.place_library_sound_set(&map, THIRD_ID).unwrap_err();
    assert!(refused.contains("Crash"), "{refused}");
    assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1);
    assert!(app.place_library_sound_set(&map, "1c0ffee0-0000-4000-8000-000000000009").is_err(), "an id no file holds");
    // Browsing to either file, or to an outside copy, is refused too.
    let folder = f.scratch.path("library").join(LIBRARY_FOLDER);
    let outside = f.scratch.path("outside.dawsuset");
    std::fs::copy(folder.join("c.dawsuset"), &outside).unwrap();
    for file in [folder.join("c.dawsuset"), outside] {
        assert!(app.place_sound_set_file(&map, &file).unwrap_err().contains("Two library files contain \"Crash\""), "{file:?}");
    }
    assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1);
}

/// The library list once the background reads are done.
fn listed(app: &Application) -> SoundSetLibrary {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let library = app.sound_set_library().unwrap();
        if !library.reading {
            return library;
        }
        assert!(Instant::now() < deadline, "the library is still being read");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_list_reads_no_file_itself_and_reads_a_failed_file_again() {
    let f = fixture("library-background");
    std::fs::create_dir_all(f.scratch.path("library").join(LIBRARY_FOLDER)).unwrap();
    write_library_set(&f, "a.dawsuset", SET_ID, "Kick and clap", 2);
    let broken = f.scratch.path("library").join(LIBRARY_FOLDER).join("later.dawsuset");
    // Broken and fixed contents of the same size, written with the same modified time.
    let fixed = set_text("Later", &[("drum-hitclap.wav", 9)]).replace(SET_ID, OTHER_ID);
    std::fs::write(&broken, format!("{{{}", " ".repeat(fixed.len() - 1))).unwrap();
    let modified = std::fs::metadata(&broken).unwrap().modified().unwrap();
    let mut app = app(&f);
    open(&mut app, &f.map);
    let first = app.sound_set_library().unwrap();
    assert!(first.reading && first.sets.is_empty(), "a cold list returns at once and reads in the background: {first:?}");
    let library = listed(&app);
    assert_eq!((library.sets.len(), library.unreadable.clone()), (1, vec!["later.dawsuset".to_string()]));
    // The broken file is fixed with the same time and size: it is read again, not remembered.
    std::fs::write(&broken, &fixed).unwrap();
    assert_eq!(std::fs::metadata(&broken).unwrap().len() as usize, fixed.len());
    std::fs::File::options().write(true).open(&broken).unwrap().set_modified(modified).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while listed(&app).sets.len() < 2 {
        assert!(Instant::now() < deadline, "the fixed file is read again");
        std::thread::sleep(Duration::from_millis(5));
    }
    // A deleted file leaves the index.
    std::fs::remove_file(&broken).unwrap();
    assert_eq!(listed(&app).sets.len(), 1);
    assert!(!index_holds(&broken));
}

#[test]
fn a_sound_selected_twice_at_one_time_goes_in_once_or_is_refused_at_two_volumes() {
    let (f, _, _) = selection_fixture("save-set-twice");
    std::fs::write(
        &f.map,
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,8,3:0:2:50:\n100,100,1000,1,8,3:0:2:50:\n",
    )
    .unwrap();
    let mut app = super::tests::app(&f);
    let map = open(&mut app, &f.map);
    assert_eq!(app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(1)).time().ms(), 1000.0);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let keys: Vec<_> = [0, 1]
        .into_iter()
        .flat_map(|m| {
            composer
                .hitsounds()
                .moment(dawsu_hitsounding::MomentId(m))
                .hits()
                .map(move |lane| dawsu_editor_composer::HitKey { moment: m, lane: lane.clone() })
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(keys.len(), 4);
    composer.selected.replace(keys);
    app.save_sound_set_from_selection(&map, "Twice").unwrap();
    let file = library_files(&f).into_iter().find(|n| n.starts_with("Twice-")).unwrap();
    let set = read_dawsuset(&std::fs::read_to_string(f.scratch.path("library").join(LIBRARY_FOLDER).join(file)).unwrap()).unwrap();
    assert_eq!(set.members.len(), 2, "each sound once");
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let clap = composer.hitsounds().moment(dawsu_hitsounding::MomentId(1)).hits().find(|l| crate::lane_name(l) == "drum-hitclap2").unwrap().clone();
    composer.apply("Quieter", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(1), &clap, 20));
    match app.save_sound_set_from_selection(&map, "Twice again") {
        Err(SaveSetError::Refused(why)) => assert_eq!(why, "drum-hitclap2 is selected twice at this time."),
        other => panic!("{other:?}"),
    }
}

include!("sound_sets_links.rs");
