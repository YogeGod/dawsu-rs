//! What Export writes for the other difficulties adds no rows to the open one when it opens again,
//! and a row the mapper keeps stays where it is.

use super::*;
use crate::export_manifest::{load_manifest, manifest_path};
use dawsu_hitsounding::MomentId;
use std::collections::BTreeMap;

const TIMES: [i64; 6] = [1000, 1500, 2000, 2500, 3000, 3500];

struct Set {
    scratch: Scratch,
    source: PathBuf,
}

impl Set {
    fn folder(&self) -> &Path {
        self.source.parent().unwrap()
    }

    fn data(&self) -> PathBuf {
        self.scratch.path("data")
    }

    /// dawsu! started anew with the source open.
    fn start(&self) -> Application {
        let mut app = Application::headless_with_projects(self.data());
        open(&mut app, self.source.clone());
        app
    }

    fn sibling(&self) -> PathBuf {
        self.source.with_file_name("target 1.osu")
    }

    /// Every file of the mapset with its bytes.
    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        tree(self.folder())
    }

    fn save(&self, app: &mut Application) {
        save_through_summary(app, self.scratch.path("backups"));
    }
}

fn tree(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter(|e| e.path().is_file()).map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect()
}

/// The keys of the rows on the timeline, in the order it shows them.
fn rows(app: &Application) -> Vec<String> {
    let scene = crate::view::snapshot_scene(app, true).unwrap();
    let mut rows: Vec<_> = scene.lane_order.iter().map(|&row| scene.lanes[row].colour_key.clone()).collect();
    let saved = app.document().unwrap().lane_layout().map(|layout| layout.lane_order.clone()).unwrap_or_default();
    rows.sort_by_key(|key| saved.iter().position(|k| k == key).unwrap_or(saved.len()));
    rows
}

/// Every hit with its exact time, lane and volume.
fn hits(app: &Application) -> Vec<(u64, String, i32)> {
    let moments = app.document().unwrap().composer.hitsounds().moments();
    moments.iter().flat_map(|m| m.hits().map(|lane| (m.time().ms().to_bits(), project::lane_key(lane), m.hit_volume(lane)))).collect()
}

/// Exports the open difficulty, unsaved edits included, into every other one.
fn export_to_all(set: &Set, app: &mut Application) {
    let options = crate::ExportOptions { targets: app.export_targets(), ..crate::ExportOptions::default() };
    assert_eq!(options.targets.len(), 6);
    let mut id = 0;
    for _ in 0..20 {
        app.request_export_preview(options.clone()).unwrap();
        until(app, "the preview", |app| !app.export_status().running && !app.export_status().waiting);
        id = app.export_status().preview.expect("a preview").id;
        if !app.export_status().stale {
            break;
        }
    }
    app.run_export_in(id, set.scratch.path("export-backups")).unwrap();
    wait(app);
    assert_eq!(app.export_status().write_error, None);
    until(app, "the clean-up", |app| app.jobs.sweep.is_none());
}

/// Six difficulties beside the source. It has the 12 default lanes and two added samples, and a
/// beat of layers at several volumes, which osu! can only play through samples that Export makes.
fn drawn(name: &str) -> (Set, Application) {
    let scratch = Scratch::new(name);
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let circles: Vec<_> = TIMES.iter().map(|time| format!("256,192,{time},1,0,0:0:0:0:")).collect();
    let circles: Vec<_> = circles.iter().map(String::as_str).collect();
    let source = folder.join("source.osu");
    std::fs::write(&source, sample_osu("Aleph-1", &circles)).unwrap();
    for n in 1..=6 {
        std::fs::write(folder.join(format!("target {n}.osu")), sample_osu(&format!("Target {n}"), &circles)).unwrap();
    }
    for (name, value) in [("Kick.wav", 9000), ("snare_a.wav", 5000)] {
        std::fs::write(scratch.path(name), wave(value)).unwrap();
    }
    let set = Set { source: source.canonicalize().unwrap(), scratch };
    let mut app = set.start();
    let map = set.source.clone();
    app.show_default_skin_lanes(&map).unwrap();
    let [kick, snare] = ["Kick.wav", "snare_a.wav"].map(|name| app.add_lane_from_file(&map, &set.scratch.path(name)).unwrap());
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw the beat", |hits| {
        for (n, volume) in [(0, 40), (1, 70), (2, 40), (4, 25)] {
            hits.add_hit_with_volume(MomentId(n), kick.clone(), volume);
        }
        for (n, volume) in [(1, 55), (3, 80), (4, 60), (5, 35)] {
            hits.add_hit_with_volume(MomentId(n), snare.clone(), volume);
        }
    });
    (set, app)
}

/// `drawn`, exported into the six others and then saved. Also gives the lanes Export made that the
/// source does not play.
fn exported(name: &str) -> (Set, Application, Vec<SampleIdentity>) {
    let (set, mut app) = drawn(name);
    let (before_rows, before_hits) = (rows(&app), hits(&app));
    assert_eq!(before_rows.len(), 14);
    export_to_all(&set, &mut app);
    set.save(&mut app);
    assert_eq!((rows(&app), hits(&app)), (before_rows, before_hits), "Export and Save change no row and no hit");
    let used: BTreeSet<_> = app.document().unwrap().composer.hitsounds().moments().iter().flat_map(|m| m.hits()).cloned().collect();
    let made: Vec<_> = load_manifest(&set.data(), set.folder())
        .owned_samples
        .keys()
        .map(|name| dawsu_hitsounding::rules::read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.clone())))
        .filter(|lane| !used.contains(lane))
        .collect();
    assert!(!made.is_empty(), "Export made samples of its own: {:?}", set.files().keys());
    (set, app, made)
}

fn is_shown(app: &Application, lane: &SampleIdentity) -> bool {
    let hits = app.document().unwrap().composer.hitsounds();
    assert!(hits.lane(lane).is_some(), "{lane:?} is a lane");
    !hits.is_lane_hidden(lane)
}

#[test]
fn samples_exported_for_other_difficulties_add_no_rows_on_return() {
    let (set, mut app, made) = exported("export-lanes-return");
    let (expected_rows, expected_hits) = (rows(&app), hits(&app));
    let check = |app: &Application, when: &str| {
        assert_eq!(rows(app), expected_rows, "{when}");
        assert_eq!(hits(app), expected_hits, "{when}");
        assert!(!app.is_dirty(), "{when}");
        let offered = app.lane_add_candidates();
        assert!(made.iter().all(|lane| offered.contains(lane)), "{when}: Add lane offers every generated sample");
    };
    let hidden_for_good = |app: &Application| {
        let hidden = stored(app).hidden_lanes.unwrap_or_default();
        made.iter().map(project::lane_key).filter(|key| hidden.contains(key)).collect::<Vec<_>>()
    };

    open(&mut app, set.sibling());
    open(&mut app, set.source.clone());
    check(&app, "after a look at another difficulty");
    drop(app);
    let mut app = set.start();
    check(&app, "after a restart");
    app.save_session().unwrap();
    let (files, backups) = (set.files(), tree(&set.scratch.path("backups")));
    let session = std::fs::read(app.doc_session.project.as_ref().unwrap().path()).unwrap();
    set.save(&mut app);
    app.save_session().unwrap();
    check(&app, "after an unchanged Save");
    assert_eq!(set.files(), files, "an unchanged Save writes no file");
    assert_eq!(tree(&set.scratch.path("backups")), backups, "and makes no backup");
    assert!(std::fs::read(app.doc_session.project.as_ref().unwrap().path()).unwrap() == session, "nor another session");
    assert_eq!(hidden_for_good(&app), Vec::<String>::new());
    app.start_reload_from_disk("Reloaded", false);
    wait(&mut app);
    check(&app, "after a reload");
    drop(app);
    let mut app = set.start();
    check(&app, "after another restart");
    assert_eq!(hidden_for_good(&app), Vec::<String>::new());

    // Every target still finds what it plays.
    for n in 1..=6 {
        open(&mut app, set.source.with_file_name(format!("target {n}.osu")));
        let played: BTreeSet<_> = app.document().unwrap().composer.hitsounds().moments().iter().flat_map(|m| m.hits()).cloned().collect();
        assert!(played.iter().any(|lane| made.contains(lane)), "target {n} plays a generated sample");
        for lane in &played {
            assert!(is_shown(&app, lane) && app.lane_clip(lane).is_some(), "target {n} plays {lane:?}");
        }
    }
}

#[test]
fn reloading_right_after_an_export_adds_no_rows() {
    let (_set, mut app, _) = exported("export-lanes-reload");
    let expected = rows(&app);
    app.start_reload_from_disk("Reloaded", false);
    wait(&mut app);
    assert_eq!(rows(&app), expected);
}

#[test]
fn an_empty_generated_row_shown_on_purpose_stays_in_its_place() {
    let (set, app, made) = exported("export-lanes-shown");
    drop(app);
    let mut app = set.start();
    let plain = rows(&app);
    let lane = made[0].clone();
    let key = project::lane_key(&lane);

    app.show_lane(&set.source, &lane).unwrap();
    let with_lane = rows(&app);
    assert_eq!(with_lane.len(), 15);
    assert_eq!(with_lane.iter().filter(|row| **row != key).cloned().collect::<Vec<_>>(), plain);
    app.command("undo");
    assert_eq!(rows(&app), plain);
    // Taken back, so it is no choice.
    open(&mut app, set.sibling());
    open(&mut app, set.source.clone());
    assert_eq!(rows(&app), plain);
    assert!(app.document().unwrap().lane_layout().is_none_or(|layout| layout.lane_order.is_empty()));

    app.show_lane(&set.source, &lane).unwrap();
    app.command("undo");
    app.command("redo");
    assert_eq!(rows(&app), with_lane);
    assert!(!app.is_dirty());
    open(&mut app, set.sibling());
    open(&mut app, set.source.clone());
    assert_eq!(rows(&app), with_lane, "after a look at another difficulty");
    set.save(&mut app);
    assert_eq!(rows(&app), with_lane, "after Save");
    drop(app);
    let mut app = set.start();
    assert_eq!(rows(&app), with_lane, "after a restart");

    // Hidden again by hand, it stays hidden, also when nothing tells any more who made it.
    let version = app.document().unwrap().composer.history.version();
    app.delete_lane(&set.source, &lane, version).unwrap();
    set.save(&mut app);
    app.save_session().unwrap();
    drop(app);
    let app = set.start();
    assert_eq!(rows(&app), plain);
    drop(app);
    std::fs::remove_file(manifest_path(&set.data(), set.folder())).unwrap();
    assert!(!is_shown(&set.start(), &lane));
}

#[test]
fn shown_and_hidden_again_in_one_session_is_the_mappers_own_choice() {
    let (set, app, made) = exported("export-lanes-hidden");
    drop(app);
    let mut app = set.start();
    app.show_lane(&set.source, &made[0]).unwrap();
    let version = app.document().unwrap().composer.history.version();
    app.delete_lane(&set.source, &made[0], version).unwrap();
    app.save_session().unwrap();
    let hidden = stored(&app).hidden_lanes.unwrap();
    assert!(hidden.contains(&project::lane_key(&made[0])));
    assert!(made[1..].iter().all(|lane| !hidden.contains(&project::lane_key(lane))));
}

#[test]
fn rows_hidden_again_by_hand_stay_hidden_when_undo_has_forgotten_it() {
    let (set, app, made) = exported("export-lanes-forgotten");
    drop(app);
    let mut app = set.start();
    let plain = rows(&app);
    let (by_hand, inferred) = (&made[..3], &made[3]);
    app.show_lanes(&set.source, by_hand).unwrap();
    assert_eq!(rows(&app).len(), 17);
    // One by itself, the others together.
    app.doc_session.document.as_mut().unwrap().composer.delete_lane(&by_hand[0]).unwrap();
    assert_eq!(app.doc_session.document.as_mut().unwrap().composer.delete_lanes(&by_hand[1..]), []);
    for step in ["undo", "undo", "redo", "redo"] {
        app.command(step);
    }
    assert_eq!(rows(&app), plain);
    // More edits than Undo keeps, and no session saved before them.
    for _ in 0..300 {
        let _ = app.doc_session.document.as_mut().unwrap().composer.history.apply::<(), ()>("Edit", false, |_| Ok(()));
    }
    app.save_session().unwrap();
    let hidden = stored(&app).hidden_lanes.unwrap();
    assert!(by_hand.iter().all(|lane| hidden.contains(&project::lane_key(lane))), "{hidden:?}");
    assert!(!hidden.contains(&project::lane_key(inferred)), "only the open hid this one");
    app.start_reload_from_disk("Reloaded", false);
    wait(&mut app);
    app.save_session().unwrap();
    assert_eq!(rows(&app), plain, "after a reload");
    drop(app);

    // Nothing tells any more who made the files, so only the mapper's own choice hides a row.
    std::fs::remove_file(manifest_path(&set.data(), set.folder())).unwrap();
    let app = set.start();
    assert!(by_hand.iter().all(|lane| !is_shown(&app, lane)));
    assert!(is_shown(&app, inferred));
}

#[test]
fn undoing_show_restores_an_earlier_sessions_hide_even_after_saving_the_shown_layout() {
    let (set, app, made) = exported("export-lanes-undo-show");
    drop(app);
    let mut app = set.start();
    let lane = &made[0];
    let key = project::lane_key(lane);
    app.show_lane(&set.source, lane).unwrap();
    let version = app.document().unwrap().composer.history.version();
    app.delete_lane(&set.source, lane, version).unwrap();
    app.save_session().unwrap();
    assert!(stored(&app).hidden_lanes.unwrap().contains(&key));
    drop(app);

    let mut app = set.start();
    app.show_lane(&set.source, lane).unwrap();
    app.save_session().unwrap();
    assert!(stored(&app).hidden_lanes.is_none_or(|hidden| !hidden.contains(&key)));
    app.command("undo");
    assert!(!is_shown(&app, lane));
    app.save_session().unwrap();
    assert!(stored(&app).hidden_lanes.unwrap().contains(&key), "Undo restores the deliberate hide from the earlier session");
    drop(app);
    std::fs::remove_file(manifest_path(&set.data(), set.folder())).unwrap();
    assert!(!is_shown(&set.start(), lane));
}

#[test]
fn merging_generated_lanes_keeps_the_secondary_hidden_after_ownership_expires() {
    let (set, app, made) = exported("export-lanes-merge");
    drop(app);
    let mut app = set.start();
    app.show_lanes(&set.source, &made[..2]).unwrap();
    let row = |lane: &SampleIdentity| app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap();
    let (primary, secondary) = (row(&made[0]), row(&made[1]));
    let mut groups = crate::drum_view::DrumRowGroups::default();
    groups.sounds.insert(primary, vec![primary, secondary]);
    let sound = crate::lane_edit::stage_sample_bytes("wav", wave(1800)).unwrap();
    app.replace_lane_with_staged(primary, sound, Some(&groups)).unwrap();
    assert!(!is_shown(&app, &made[1]));
    app.command("undo");
    assert!(is_shown(&app, &made[1]));
    app.command("redo");
    app.save_session().unwrap();
    let key = project::lane_key(&made[1]);
    assert!(stored(&app).hidden_lanes.unwrap().contains(&key), "merging rows was a deliberate choice");
    drop(app);
    std::fs::remove_file(manifest_path(&set.data(), set.folder())).unwrap();
    assert!(!is_shown(&set.start(), &made[1]));
}

#[test]
fn a_sample_added_right_after_its_export_stays_a_row() {
    let (set, mut app, made) = exported("export-lanes-just-made");
    let plain = rows(&app);
    let (lane, file) = (made[0].clone(), set.folder().join(file_of(&made[0])));
    assert!(app.document().unwrap().composer.hitsounds().lane(&lane).is_none(), "the export made no lane");
    assert_eq!(app.add_lane_from_file(&set.source, &file).unwrap(), lane);
    let with_lane = rows(&app);
    assert_eq!(with_lane.len(), 15);
    app.command("undo");
    assert_eq!(rows(&app), plain);
    app.save_session().unwrap();
    let after_undo = stored(&app);
    assert!(after_undo.hidden_lanes.is_none_or(|hidden| !hidden.contains(&project::lane_key(&lane))));
    assert!(after_undo.lane_layout.is_none_or(|layout| layout.lane_order.is_empty()));
    app.command("redo");
    // More edits than Undo keeps.
    for _ in 0..300 {
        let _ = app.doc_session.document.as_mut().unwrap().composer.history.apply::<(), ()>("Edit", false, |_| Ok(()));
    }
    set.save(&mut app);
    drop(app);
    let mut app = set.start();
    assert_eq!(rows(&app), with_lane);
    let version = app.document().unwrap().composer.history.version();
    app.delete_lane(&set.source, &lane, version).unwrap();
    app.command("undo");
    app.save_session().unwrap();
    assert_eq!(rows(&set.start()), with_lane, "Undo of the delete");
    app.command("redo");
    app.save_session().unwrap();
    assert!(stored(&app).hidden_lanes.unwrap().contains(&project::lane_key(&lane)));
    drop(app);
    assert_eq!(rows(&set.start()), plain);
}

#[test]
fn an_empty_row_of_the_mappers_own_sample_is_left_alone() {
    let (set, app, _) = exported("export-lanes-own");
    drop(app);
    wav(&set.folder().join("own hat.wav"), 3000);
    let mut app = set.start();
    let expected = rows(&app);
    assert!(expected.len() == 15 && expected.contains(&"File|own hat.wav".to_owned()));
    let (files, backups) = (set.files(), tree(&set.scratch.path("backups")));
    set.save(&mut app);
    app.save_session().unwrap();
    assert!(stored(&app).lane_layout.is_none_or(|layout| layout.lane_order.is_empty()), "no order the mapper did not make");
    drop(app);
    assert_eq!(rows(&set.start()), expected);
    assert_eq!((set.files(), tree(&set.scratch.path("backups"))), (files, backups));
}

#[test]
fn rows_with_work_of_their_own_stay() {
    let (set, app, made) = exported("export-lanes-work");
    let lane = &made[0];
    let key = project::lane_key(lane);
    drop(app);
    type Work = fn(&mut project::SessionSettings, &str);
    let kinds: [(&str, Work); 7] = [
        ("a name", |s, key| drop(s.lane_layout.get_or_insert_default().lane_names.insert(key.into(), "My hat".into()))),
        ("a colour", |s, key| drop(s.lane_layout.get_or_insert_default().lane_colours.insert(key.into(), "#e04545".into()))),
        ("a place in the order", |s, key| s.lane_layout.get_or_insert_default().lane_order.push(key.into())),
        ("a fader", |s, key| s.lane_gains.extend([(key.to_owned(), 0.5)])),
        ("effects", |s, key| {
            let fx = serde_json::json!({"strips": {format!("lane:{key}"): [{"slot_id": "a", "plugin_path": "gone.vst3", "name": "Gone", "bypassed": true, "wet_dry": 0.5}]}});
            s.mixer_fx = Some(serde_json::from_value(fx).unwrap());
        }),
        ("a drum row", |s, key| {
            let key = format!("BeatmapFile|{}", key.split_once('|').unwrap().1);
            let row = serde_json::json!({"Id": "11111111-1111-1111-1111-111111111111", "Name": "My kick", "LaneKey": key, "MidiNote": 36});
            let map = serde_json::json!({"Id": "22222222-2222-2222-2222-222222222222", "Name": "Mine", "Rows": [row]}).to_string();
            assert!(dawsu_hitsounding::drums::read_dawsudrum(&map).is_ok(), "{map}");
            s.drum_map_json = Some(map);
        }),
        ("an unreadable drum map", |s, _| s.drum_map_json = Some("{".into())),
    ];
    let mut saved = project::Project::load(&set.data().join("projects"), None, &set.source).unwrap();
    let before = saved.settings.clone();
    for (what, work) in kinds {
        let mut settings = before.clone();
        work(&mut settings, &key);
        saved.save(settings).unwrap();
        assert!(is_shown(&set.start(), lane), "{what}");
    }
    saved.save(before).unwrap();
    assert!(!is_shown(&set.start(), lane));
}

#[test]
fn a_generated_row_the_mapper_draws_on_stays() {
    let (set, mut app, made) = exported("export-lanes-drawn");
    open(&mut app, set.source.clone());
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| hits.add_hit(MomentId(0), made[0].clone()));
    let (rows_then, hits_then) = (rows(&app), hits(&app));
    assert_eq!(rows_then.len(), 15);
    set.save(&mut app);
    drop(app);
    let app = set.start();
    assert_eq!((rows(&app), hits(&app)), (rows_then, hits_then));
    assert!(app.document().unwrap().lane_layout().is_none_or(|layout| layout.lane_order.is_empty()), "hits alone keep it");
}

#[test]
fn a_moved_mapset_keeps_the_same_rows() {
    let (mut set, app, _) = exported("export-lanes-moved");
    let expected = (rows(&app), hits(&app));
    let old = set.folder().to_path_buf();
    drop(app);
    let new = set.scratch.path("mapset moved");
    std::fs::rename(old, &new).unwrap();
    set.source = new.join("source.osu").canonicalize().unwrap();
    let mut app = Application::headless_with_projects(set.data());
    app.request_open(set.source.clone());
    wait(&mut app);
    if app.moved_question().is_some() {
        app.answer_moved_question(crate::MovedAnswer::Yes(0));
        wait(&mut app);
    }
    assert_eq!((rows(&app), hits(&app)), expected);
}

#[test]
fn without_certain_proof_a_row_stays_visible() {
    let (set, app, made) = exported("export-lanes-proof");
    drop(app);
    let record = manifest_path(&set.data(), set.folder());
    let good = std::fs::read(&record).unwrap();
    // The one whose file is changed below, and another that stays certain.
    let name = load_manifest(&set.data(), set.folder()).owned_samples.keys().find(|name| **name == file_of(&made[0])).unwrap().clone();
    let file = set.folder().join(&name);
    let sample = std::fs::read(&file).unwrap();
    let edited = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut json: serde_json::Value = serde_json::from_slice(&good).unwrap();
        edit(&mut json);
        serde_json::to_vec(&json).unwrap()
    };
    let shown = |what: &str| assert!(is_shown(&set.start(), &made[0]), "{what}");

    assert!(!is_shown(&set.start(), &made[0]));
    std::fs::remove_file(&record).unwrap();
    shown("no record");
    for (what, bytes) in [
        ("a damaged record", b"{".to_vec()),
        ("a newer record", edited(&|json| json["version"] = 99.into())),
        ("a record without the name", edited(&|json| drop(json["ownedSamples"].as_object_mut().unwrap().remove(&name)))),
        (
            "a name recorded twice",
            edited(&|json| {
                let hash = json["ownedSamples"][&name].clone();
                json["ownedSamples"][name.to_uppercase()] = hash;
            }),
        ),
    ] {
        std::fs::write(&record, bytes).unwrap();
        shown(what);
    }
    std::fs::write(&record, &good).unwrap();

    std::fs::write(&file, wave(123)).unwrap();
    shown("a file the mapper replaced");
    std::fs::write(&file, &sample).unwrap();
    let twin = file.with_extension("ogg");
    std::fs::write(&twin, &sample).unwrap();
    shown("the same name with another ending");
    std::fs::remove_file(&twin).unwrap();

    let journal = set.data().join("mapset-locks").join(pending::mapset_key(set.folder())).with_extension("journal");
    std::fs::write(&journal, b"cut off").unwrap();
    shown("a write that was cut off");
    std::fs::remove_file(&journal).unwrap();

    assert!(!is_shown(&set.start(), &made[0]), "certain again");
    assert_eq!(std::fs::read(&file).unwrap(), sample);
}

#[test]
fn a_name_written_twice_in_the_record_proves_nothing() {
    let (set, app, made) = exported("export-lanes-duplicate-key");
    drop(app);
    let record = manifest_path(&set.data(), set.folder());
    let good = std::fs::read_to_string(&record).unwrap();
    let owned = load_manifest(&set.data(), set.folder()).owned_samples;
    let name = file_of(&made[0]);
    // The wrong hash first and the right one last, which is the one a plain map keeps.
    let start = good.find("\"ownedSamples\"").unwrap();
    let start = start + good[start..].find('{').unwrap() + 1;
    let twice = format!("{}\"{name}\":\"{}\",{}", &good[..start], "0".repeat(64), &good[start..]);
    std::fs::write(&record, &twice).unwrap();
    assert_eq!(load_manifest(&set.data(), set.folder()).owned_samples, owned, "Export itself reads it as before");

    let app = set.start();
    assert!(is_shown(&app, &made[0]));
    assert!(made[1..].iter().all(|lane| !is_shown(&app, lane)), "the other names are certain");
    drop(app);
    assert_eq!(std::fs::read_to_string(&record).unwrap(), twice, "a look changes no record");
}

#[test]
fn a_reload_keeps_the_mappers_choices_and_checks_the_other_rows_again() {
    for forced in [false, true] {
        let (set, app, made) = exported(if forced { "export-lanes-expired-forced" } else { "export-lanes-expired" });
        drop(app);
        let mut app = set.start();
        let [hidden, shown, replaced, certain] = [&made[0], &made[1], &made[2], &made[3]];
        app.show_lanes(&set.source, &made[..2]).unwrap();
        let version = app.document().unwrap().composer.history.version();
        app.delete_lane(&set.source, hidden, version).unwrap();
        let reload = |app: &mut Application| {
            app.start_reload_from_disk("Reloaded", forced);
            wait(app);
        };
        let check = |app: &Application, visible: [bool; 4], when: &str| {
            assert_eq!([hidden, shown, replaced, certain].map(|lane| is_shown(app, lane)), visible, "forced {forced}, {when}");
        };
        check(&app, [false, true, false, false], "before");

        // One file is no longer what Export wrote.
        std::fs::write(set.folder().join(file_of(replaced)), wave(123)).unwrap();
        reload(&mut app);
        check(&app, [false, true, true, false], "a replaced file");

        // Now nothing tells who made any of them.
        std::fs::remove_file(manifest_path(&set.data(), set.folder())).unwrap();
        reload(&mut app);
        check(&app, [false, true, true, true], "no record");
        reload(&mut app);
        app.save_session().unwrap();
        let stored = stored(&app).hidden_lanes.unwrap_or_default();
        let stored: Vec<_> = made.iter().filter(|lane| stored.contains(&project::lane_key(lane))).collect();
        assert_eq!(stored, [hidden], "forced {forced}: only the mapper's own hide is saved");
        drop(app);
        check(&set.start(), [false, true, true, true], "after a restart");
    }
}

#[test]
fn a_forced_reload_carries_who_hid_a_row() {
    let (set, app, made) = exported("export-lanes-forced-hand");
    drop(app);
    let mut app = set.start();
    app.show_lane(&set.source, &made[0]).unwrap();
    let version = app.document().unwrap().composer.history.version();
    app.delete_lane(&set.source, &made[0], version).unwrap();
    // Without a session saved before it, only the reload itself can carry the choice.
    app.reload_from_disk();
    wait(&mut app);
    app.save_session().unwrap();
    let hidden = stored(&app).hidden_lanes.unwrap_or_default();
    assert_eq!(made.iter().filter(|lane| hidden.contains(&project::lane_key(lane))).collect::<Vec<_>>(), [&made[0]]);
}

#[test]
fn only_samples_export_made_are_marked_as_made_by_it() {
    let (set, mut app) = drawn("export-lanes-marked");
    let [kick, snare] = ["Kick.wav", "snare_a.wav"].map(|name| SampleIdentity::File(name.into()));
    // Alone on its circle, a sample plays as it is: Export copies the mapper's file.
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.apply("Kick alone", |hits| {
        let others: Vec<_> = hits.moments()[5].hits().cloned().collect();
        others.iter().for_each(|lane| hits.remove_hit(MomentId(5), lane));
        hits.add_hit_with_volume(MomentId(5), kick.clone(), 100);
    });
    export_to_all(&set, &mut app);
    let marked = |app: &Application| app.document().unwrap().export_outputs.clone();
    let raw = |app: &Application, when: &str| {
        for lane in [&kick, &snare] {
            assert!(!app.document().unwrap().is_rendered_lane(lane), "{lane:?} is the mapper's own, {when}");
        }
    };
    assert!(set.folder().join("Kick.wav").is_file(), "{:?}", set.files().keys());
    let document = app.document().unwrap();
    assert!(document.files.contains(&"Kick.wav".to_owned()), "the folder watch skips it");
    assert!(document.pending.get("Kick.wav").is_none(), "it no longer waits for a write");
    raw(&app, "right after the write");
    let made = marked(&app);
    assert!(!made.is_empty(), "the new mixes are marked");
    set.save(&mut app);

    // A second Export uses the same files again, and they are still its own.
    let files = set.files();
    app.doc_session.document.as_mut().unwrap().export_outputs.clear();
    export_to_all(&set, &mut app);
    assert_eq!(marked(&app), made);
    raw(&app, "after a second Export");
    drop(app);
    let app = set.start();
    raw(&app, "after a restart");
    assert!(made.is_subset(&marked(&app)), "the same check on the next open");
    drop(app);

    // Without the record they could be anyone's, although their sound fits.
    std::fs::remove_file(manifest_path(&set.data(), set.folder())).unwrap();
    let mut app = set.start();
    app.request_export_preview(crate::ExportOptions { targets: app.export_targets(), ..crate::ExportOptions::default() }).unwrap();
    until(&mut app, "the preview", |app| !app.export_status().running && !app.export_status().waiting);
    assert!(app.export_status().preview.expect("a preview").plan.reused_mix_paths().next().is_some(), "Export uses files that are there");
    export_to_all(&set, &mut app);
    assert_eq!(marked(&app), BTreeSet::new());
    raw(&app, "after using the files again");
    // Nothing new was made: every sample was there before, with the same bytes.
    let after = set.files();
    let changed: Vec<_> = after.iter().filter(|(name, bytes)| name.ends_with(".wav") && files.get(*name) != Some(*bytes)).map(|(name, _)| name).collect();
    let gone: Vec<_> = files.keys().filter(|name| !after.contains_key(*name)).collect();
    assert_eq!((changed, gone), (Vec::<&String>::new(), Vec::<&String>::new()));
}

#[test]
fn reusing_a_mix_after_ownership_expires_removes_the_rendered_label_while_open() {
    let (set, app, made) = exported("export-lanes-expired-reuse");
    drop(app);
    let mut app = set.start();
    let (hidden, shown) = (&made[0], &made[1]);
    app.show_lanes(&set.source, &made[..2]).unwrap();
    let version = app.document().unwrap().composer.history.version();
    app.delete_lane(&set.source, hidden, version).unwrap();
    let before = hits(&app);
    assert!(made.iter().all(|lane| app.document().unwrap().is_rendered_lane(lane)));
    std::fs::remove_file(manifest_path(&set.data(), set.folder())).unwrap();
    app.request_export_preview(crate::ExportOptions { targets: app.export_targets(), ..crate::ExportOptions::default() }).unwrap();
    until(&mut app, "the preview", |app| !app.export_status().running && !app.export_status().waiting);
    let reused: BTreeSet<_> =
        app.export_status().preview.unwrap().plan.reused_mix_paths().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert!(made.iter().all(|lane| reused.contains(&file_of(lane))), "the write rechecks these same files");
    export_to_all(&set, &mut app);
    assert!(made.iter().all(|lane| !app.document().unwrap().export_outputs.contains(lane)), "no stale proof");
    for lane in &made {
        if !app.document().unwrap().recovered_outputs.contains(lane) {
            assert!(!app.document().unwrap().is_rendered_lane(lane));
            assert_eq!(is_shown(&app, lane), lane != hidden, "only deliberate choices survive");
        }
    }
    assert!(!is_shown(&app, hidden) && is_shown(&app, shown));
    assert_eq!(hits(&app), before);
    app.save_session().unwrap();
    let saved = stored(&app).hidden_lanes.unwrap_or_default();
    assert_eq!(made.iter().filter(|lane| saved.contains(&project::lane_key(lane))).collect::<Vec<_>>(), [hidden]);
}

#[test]
fn copy_reusing_a_direct_export_mix_keeps_the_verified_row_hidden() {
    let (set, app, made) = exported("export-lanes-copy-reuse");
    drop(app);
    let mut app = set.start();
    let before = rows(&app);
    app.copy_hitsounds(app.export_targets(), Default::default());
    wait(&mut app);
    let plan = app.save_export.output_review.as_ref().expect("Copy review");
    let reused: BTreeSet<_> = plan.reused_mix_paths().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    let lanes: Vec<_> = made.iter().filter(|lane| reused.contains(&file_of(lane))).collect();
    assert!(!lanes.is_empty(), "expected Copy to reuse the existing mixes: {reused:?}");
    app.apply_output();
    wait(&mut app);
    assert_eq!(app.error(), None);
    let manifest = load_manifest(&set.data(), set.folder());
    for lane in lanes {
        assert!(manifest.owned_samples.contains_key(&file_of(lane)));
        assert!(app.document().unwrap().export_outputs.contains(lane), "Copy forgot the owner of {lane:?}");
        assert!(!is_shown(&app, lane));
    }
    assert_eq!(rows(&app), before);
}

#[test]
fn a_manual_hide_survives_a_case_only_rename_of_an_exported_mix() {
    let (set, app, made) = exported("export-lanes-case-hide");
    drop(app);
    let lane = made.iter().find(|id| matches!(id, SampleIdentity::File(_))).unwrap();
    let mut app = set.start();
    app.show_lane(&set.source, lane).unwrap();
    app.delete_lane(&set.source, lane, app.document().unwrap().composer.history.version()).unwrap();
    app.save_session().unwrap();
    drop(app);

    let name = file_of(lane);
    let upper = name.to_ascii_uppercase();
    std::fs::rename(set.folder().join(&name), set.folder().join(&upper)).unwrap();
    let current = SampleIdentity::File(upper);
    let mut app = set.start();
    assert!(app.document().unwrap().export_outputs.contains(&current));
    assert!(!is_shown(&app, &current));
    assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden_by_hand(&current));
    std::fs::remove_file(manifest_path(&set.data(), set.folder())).unwrap();
    app.start_reload_from_disk("Reloaded", false);
    wait(&mut app);
    assert!(!is_shown(&app, &current));
}

fn file_of(lane: &SampleIdentity) -> String {
    match lane {
        SampleIdentity::File(name) => name.clone(),
        lane => format!("{}.wav", crate::lane_name(lane)),
    }
}
