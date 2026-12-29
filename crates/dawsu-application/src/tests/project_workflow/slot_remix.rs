//! A drum row gets a new sound in its own numbered osu! file (Drums view). The hits keep their lane,
//! so nothing in the difficulty looks edited, and every saved mix with that sound is still made again.
//! A file that something else needs keeps its sound, and so does one that changed on disk meanwhile.

use super::drum_round_trip::voices;
use super::osu_saved::files_in;
use super::sample_remix::{ALONE, CLACK, CONTROL, FIRST, HEAD, KICK, LATER, NEW_SNARE, SNARE, TIMES, assert_heard, close, expected, files_at, heard_at, tone};
use super::silent_normal::{export, to};
use super::*;
use crate::drum_view::{DrumMapAction, DrumView};
use dawsu_hitsounding::{LaneSource, MomentId, rules::read_sample_file_name};
use std::fs;

const SLOT: &str = "soft-hitclap6.wav";
const DRUM: &str = "drum-hitnormal5.wav";
const HAT: &str = "normal-hitfinish4.wav";
/// Two hits a quarter of a millisecond apart, which osu! plays as one.
const TOGETHER: i64 = 3000;

struct Kit {
    scratch: Scratch,
    dir: PathBuf,
    map: PathBuf,
}

fn lane(name: &str) -> SampleIdentity {
    read_sample_file_name(name).unwrap()
}

/// A saved and closed `[Hard]`: the snare with the drum, the snare with the hat, the drum with the
/// hat, and the snare alone. A hitsound difficulty also has two hits within one millisecond.
fn kit(name: &str, hs: bool) -> Kit {
    let scratch = Scratch::new(name);
    let dir = scratch.path("map");
    fs::create_dir(&dir).unwrap();
    let map = dir.join("test [Hard].osu");
    let circles: String = TIMES.iter().map(|ms| format!("256,192,{ms},1,0,0:0:0:0:\n")).collect();
    fs::write(&map, format!("{}{circles}", HEAD.replace("NAME", "Hard"))).unwrap();
    for (name, hz) in [(SLOT, SNARE), (DRUM, KICK), (HAT, CLACK)] {
        fs::write(dir.join(name), tone(hz)).unwrap();
    }
    let kit = Kit { scratch, dir, map };
    let mut app = kit.open();
    app.set_hs_mode(hs);
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| {
        let layers: [&[(&str, i32)]; 4] = [&[(SLOT, 80), (DRUM, 40)], &[(SLOT, 60), (HAT, 45)], &[(DRUM, 70), (HAT, 30)], &[(SLOT, 50)]];
        for (index, layers) in layers.into_iter().enumerate() {
            let loudest = layers.iter().map(|(_, volume)| *volume).max().unwrap();
            hits.set_moment_state(MomentId(index), loudest, layers.iter().map(|(name, volume)| (lane(name), *volume)));
        }
        if hs {
            for (part, name, volume) in [(0.0, SLOT, 70), (0.25, HAT, 40)] {
                let id = hits.add_moment(SongTime::from_ms(TOGETHER as f64 + part), volume);
                hits.add_hit_with_volume(id, lane(name), volume);
            }
        }
    });
    kit.save(&mut app);
    close(app);
    kit
}

impl Kit {
    fn open(&self) -> Application {
        self.open_map(&self.map)
    }

    fn open_map(&self, map: &Path) -> Application {
        let mut app = Application::headless_with_projects(self.scratch.path("data"));
        open(&mut app, map.to_path_buf());
        until(&mut app, "the map", |app| !app.is_busy());
        app
    }

    fn save(&self, app: &mut Application) {
        save_through_summary(app, self.scratch.path("backups"));
        until(app, "the cleanup", |app| !app.is_busy());
        assert!(!app.is_dirty() && app.shell.error.is_none(), "{:?}", app.shell.error);
    }

    /// A Save that must not write anything. Returns why.
    #[track_caller]
    fn refused(&self, app: &mut Application) -> String {
        let files = files_in(&self.dir);
        app.save_with_backups(self.scratch.path("backups"));
        until(app, "the refusal", |app| !app.is_busy());
        assert!(files == files_in(&self.dir), "a refused Save changes no file");
        assert!(app.is_dirty(), "the new sound still waits");
        let why = app.shell.error.clone().expect("Save has to say why");
        app.clear_error();
        why
    }

    /// `map` as somebody without dawsu!'s records has it.
    fn as_osu_reads(&self, map: &Path) -> Application {
        let mut app = Application::headless_with_projects(self.scratch.path("reader"));
        open(&mut app, map.to_path_buf());
        // The blank hitnormal beside a hit without one has no frames, so the open gives it no clip.
        // It counts as silence here. Any other sound without a clip still fails in `heard_at`.
        for lane in app.document().unwrap().composer.hitsounds().lanes().to_vec() {
            let LaneSource::File(name) = &lane.source else { continue };
            if app.clip_for_lane(&lane.identity).is_none() && crate::sample_checks::is_blank_wav(&fs::read(self.dir.join(name)).unwrap()) {
                let silence = dawsu_audio::AudioClip { samples: Vec::new(), channels: 1, sample_rate: 44_100 };
                app.playback.samples.insert(lane.plays_as(), std::sync::Arc::new(silence));
            }
        }
        app
    }

    /// The files osu! plays at `ms`, with their bytes.
    fn played(&self, map: &Path, ms: i64) -> Vec<(String, Vec<u8>)> {
        let mut names = files_at(&self.as_osu_reads(map), ms);
        names.sort();
        names.into_iter().map(|name| (name.clone(), fs::read(self.dir.join(name)).unwrap())).collect()
    }

    fn slot(&self) -> Vec<u8> {
        fs::read(self.dir.join(SLOT)).unwrap()
    }

    /// Another difficulty with `circles`.
    fn sibling(&self, name: &str, circles: &str) -> PathBuf {
        let path = self.dir.join(format!("test [{name}].osu"));
        fs::write(&path, format!("{}{circles}", HEAD.replace("NAME", name))).unwrap();
        path
    }

    /// Drums view: the row of the snare gets `sound`.
    fn new_snare(&self, app: &mut Application, sound: f32) {
        let source = self.scratch.path(&format!("snare {sound}.wav"));
        fs::write(&source, tone(sound)).unwrap();
        let map = app.document().unwrap().path.clone();
        let mut drums = self.drums_on(app);
        let (row, lane) = snare(app);
        app.set_active_lane(row);
        app.replace_lane_sample(&map, &lane, &source).unwrap();
        drums.sync_on_document_open(app);
    }

    fn drums_on(&self, app: &mut Application) -> DrumView {
        let map = app.document().unwrap().path.clone();
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(app);
        if app.editor_view.drum_row_groups.is_none() {
            drums.apply_action_and_sync(app, &map, DrumMapAction::NewMap).unwrap();
            drums.apply_action_and_sync(app, &map, DrumMapAction::AssignRow { row_index: 1, lane_key: Some(format!("BeatmapFile|{SLOT}")) }).unwrap();
        }
        assert!(app.editor_view.drum_row_groups.is_some(), "Drums view is on");
        drums
    }
}

/// The row and the lane of the snare, by the hit that plays it alone.
fn snare(app: &Application) -> (usize, SampleIdentity) {
    let composer = &app.document().unwrap().composer;
    let moment = composer.hitsounds().moments().iter().find(|m| m.time().ms() as i64 == ALONE).unwrap();
    let lane = moment.hits().next().unwrap().clone();
    (composer.lanes.iter().position(|row| *row == lane).unwrap(), lane)
}

fn waits_in_place(app: &Application) -> bool {
    app.document().unwrap().pending.get(SLOT).is_some_and(|file| file.overwrite)
}

fn every_mix_follows_the_slot(name: &str, hs: bool) {
    let kit = kit(name, hs);
    let before = |app: &Application| assert_heard("before", app, &expected(1.0, 0.0));
    before(&kit.as_osu_reads(&kit.map));
    let old: Vec<_> = TIMES.map(|ms| kit.played(&kit.map, ms)).into();
    let mut app = kit.open();
    before(&app);
    let drawn = voices(&app);
    kit.new_snare(&mut app, NEW_SNARE);
    assert!(waits_in_place(&app) && app.is_dirty());
    assert_eq!(voices(&app), drawn, "the same hits on the same lanes");
    assert_heard("dawsu! after the change", &app, &expected(0.0, 1.0));
    kit.save(&mut app);

    let after = |what: &str, app: &Application| {
        assert_heard(what, app, &expected(0.0, 1.0));
        if hs {
            let [snare, kick, hat, new] = heard_at(app, TOGETHER);
            assert!(snare < 0.004 && kick < 0.004 && (hat - 0.08).abs() < 0.004 && (new - 0.14).abs() < 0.004, "{what}: {snare} {kick} {hat} {new}");
        }
    };
    after("osu! after the Save", &kit.as_osu_reads(&kit.map));
    assert_eq!(kit.slot(), tone(NEW_SNARE), "the row keeps its own osu! file");
    for (index, changes) in [(0, true), (1, true), (2, false)] {
        assert_eq!(kit.played(&kit.map, TIMES[index]) != old[index], changes, "the files at {} ms", TIMES[index]);
    }
    assert_eq!((fs::read(kit.dir.join(DRUM)).unwrap(), fs::read(kit.dir.join(HAT)).unwrap()), (tone(KICK), tone(CLACK)));

    // The same session goes on from the difficulty as it was opened, with the old mixes.
    let files = files_in(&kit.dir);
    kit.save(&mut app);
    assert!(files == files_in(&kit.dir), "an unchanged Save changes no file");
    close(app);
    let mut app = kit.open();
    assert_eq!(voices(&app), drawn, "every hit is on its own lane again");
    after("dawsu! after the reopen", &app);
    kit.save(&mut app);
    close(app);
    assert!(files == files_in(&kit.dir), "a reopen with an unchanged Save changes no file");
}

#[test]
fn a_new_sound_in_the_slot_is_in_every_saved_mix_of_a_gameplay_difficulty() {
    every_mix_follows_the_slot("slot-remix", false);
}

#[test]
fn a_new_sound_in_the_slot_is_in_every_saved_mix_of_a_hitsound_difficulty() {
    every_mix_follows_the_slot("slot-remix-hs", true);
}

/// The sample editor's Bounce & Replace on a numbered drum slot, with no change to the notes.
#[test]
fn raising_the_snare_in_drums_updates_its_mixes_and_leaves_the_other_drums_alone() {
    use super::sample_remix::{SIX_DB, louder};
    let kit = kit("slot-remix-gain", false);
    let control = kit.played(&kit.map, CONTROL);
    let before = [FIRST, LATER].map(|ms| kit.played(&kit.map, ms));
    let mut app = kit.open();
    let mut drums = kit.drums_on(&mut app);
    let row = snare(&app).0;
    app.set_active_lane(row);
    louder(&mut app);
    drums.sync_on_document_open(&mut app);
    let levels = expected(SIX_DB, 0.0);
    let drawn = voices(&app);
    assert_heard("in Drums", &app, &levels);
    kit.save(&mut app);
    assert_heard("saved drum mixes", &kit.as_osu_reads(&kit.map), &levels);
    assert_eq!(kit.played(&kit.map, CONTROL), control);
    for (old, ms) in before.iter().zip([FIRST, LATER]) {
        assert!(kit.played(&kit.map, ms) != *old, "the snare mix at {ms} ms must be rebuilt");
    }
    let files = files_in(&kit.dir);
    close(app);
    let mut reopened = kit.open();
    assert_eq!(voices(&reopened), drawn, "the individual hits stay editable");
    assert_heard("the reopened snare", &reopened, &levels);
    kit.save(&mut reopened);
    assert!(files_in(&kit.dir) == files, "no extra mixes or renumbering on an unchanged Save");
}

/// An edit elsewhere and a Save after it start from the difficulty as it was opened, too.
#[test]
fn a_later_edit_in_the_same_session_keeps_the_new_mixes() {
    let kit = kit("slot-remix-later-edit", false);
    let mut app = kit.open();
    kit.new_snare(&mut app, NEW_SNARE);
    kit.save(&mut app);
    let new = kit.played(&kit.map, FIRST);
    app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_moment_state(MomentId(3), 40, [(lane(SLOT), 40)]));
    kit.save(&mut app);
    assert_eq!(kit.played(&kit.map, FIRST), new);
    let mut levels = expected(0.0, 1.0);
    levels[3].1[3] *= 0.8;
    assert_heard("osu! after the edit", &kit.as_osu_reads(&kit.map), &levels);
}

#[test]
fn undo_after_a_save_brings_the_old_sound_and_its_mixes_back() {
    let kit = kit("slot-remix-undo", false);
    let mut app = kit.open();
    kit.new_snare(&mut app, NEW_SNARE);
    kit.save(&mut app);
    app.command("undo");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_heard("dawsu! after Undo", &app, &expected(1.0, 0.0));
    kit.save(&mut app);
    assert_eq!(kit.slot(), tone(SNARE));
    assert_heard("osu! after Undo", &kit.as_osu_reads(&kit.map), &expected(1.0, 0.0));
    app.command("redo");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    kit.save(&mut app);
    assert_eq!(kit.slot(), tone(NEW_SNARE));
    assert_heard("osu! after Redo", &kit.as_osu_reads(&kit.map), &expected(0.0, 1.0));
}

#[test]
fn a_file_that_changed_or_left_since_the_replacement_is_not_written_over() {
    for gone in [false, true] {
        let kit = kit("slot-remix-changed", false);
        let mut app = kit.open();
        kit.new_snare(&mut app, NEW_SNARE);
        if gone {
            fs::remove_file(kit.dir.join(SLOT)).unwrap();
        } else {
            fs::write(kit.dir.join(SLOT), tone(3000.0)).unwrap();
        }
        let why = kit.refused(&mut app);
        assert!(why.contains(SLOT), "gone {gone}: {why}");
        // A second look at the changed file does not make it the mapper's choice.
        kit.new_snare(&mut app, 700.0);
        kit.refused(&mut app);
        fs::write(kit.dir.join(SLOT), tone(SNARE)).unwrap();
        kit.save(&mut app);
        assert_eq!(kit.slot(), tone(700.0));
    }
}

/// Everything else that needs the old sound: the row's new sound then gets a file of its own.
#[test]
fn a_slot_that_something_else_needs_keeps_its_sound() {
    for user in ["difficulty", "own storyboard", "storyboard file", "saved mix"] {
        let kit = kit("slot-remix-shared", false);
        let event = format!("Sample,500,0,\"{SLOT}\",80\n");
        match user {
            "difficulty" => drop(kit.sibling("Easy", "256,192,500,1,8,1:2:6:60:\n")),
            "own storyboard" => {
                let text = fs::read_to_string(&kit.map).unwrap().replacen("[TimingPoints]", &format!("[Events]\n{event}[TimingPoints]"), 1);
                fs::write(&kit.map, text).unwrap();
            }
            "storyboard file" => fs::write(kit.dir.join("test.osb"), format!("[Events]\n{event}")).unwrap(),
            _ => {
                // [Easy] plays the snare in a mix only: its editable hits still need the file.
                let easy = kit.sibling("Easy", "256,192,500,1,0,0:0:0:0:\n");
                let mut app = kit.open_map(&easy);
                app.doc_session
                    .document
                    .as_mut()
                    .unwrap()
                    .composer
                    .apply("Draw", |hits| hits.set_moment_state(MomentId(0), 80, [(lane(SLOT), 80), (lane(DRUM), 30)]));
                kit.save(&mut app);
                close(app);
            }
        }
        let others = || files_in(&kit.dir).into_iter().filter(|(path, _)| path.extension().is_some_and(|e| e != "wav") && *path != kit.map).collect::<Vec<_>>();
        let untouched = others();
        let mut app = kit.open();
        kit.new_snare(&mut app, NEW_SNARE);
        assert!(!waits_in_place(&app), "{user}");
        let (row, new) = snare(&app);
        assert_ne!(new, lane(SLOT), "{user}");
        assert_eq!(app.document().unwrap().composer.hitsounds().lane_slot(&new), Some(&lane(SLOT)), "{user}: it is still the row of that osu! sound");
        assert_eq!(app.active_lane(), row, "{user}");
        kit.save(&mut app);
        assert_eq!(kit.slot(), tone(SNARE), "{user}");
        assert!(untouched == others(), "{user}");
        assert_heard(user, &kit.as_osu_reads(&kit.map), &expected(0.0, 1.0));
        if user == "saved mix" {
            close(app);
            let easy = kit.open_map(&kit.dir.join("test [Easy].osu"));
            assert_eq!(easy.document().unwrap().project_save_block, None);
            assert_eq!(voices(&easy).len(), 2, "its two layers are still two hits");
        }
    }
}

/// The other difficulty began to play the file after the row got its new sound.
#[test]
fn a_save_refuses_a_slot_that_another_difficulty_plays_since() {
    let kit = kit("slot-remix-shared-later", false);
    let mut app = kit.open();
    kit.new_snare(&mut app, NEW_SNARE);
    assert!(waits_in_place(&app));
    let easy = kit.sibling("Easy", "256,192,500,1,8,1:2:6:60:\n");
    let why = kit.refused(&mut app);
    assert!(why.contains(SLOT) && why.contains("test [Easy].osu"), "{why}");
    // As the message says: replaced again, the row gets a file of its own.
    kit.new_snare(&mut app, 700.0);
    assert!(!waits_in_place(&app));
    kit.save(&mut app);
    assert_eq!(kit.slot(), tone(SNARE));
    assert!(kit.played(&easy, 500).contains(&(SLOT.to_owned(), tone(SNARE))));
    app.command("undo");
    assert!(app.shell.error.is_none() && waits_in_place(&app), "{:?}", app.shell.error);
}

/// Export: only the chosen difficulty follows, and an exported one keeps its sound until then.
fn an_export_follows_the_slot(name: &str, hs: bool) {
    let kit = kit(name, hs);
    let circles: String = TIMES.iter().map(|ms| format!("256,192,{ms},1,0,0:0:0:0:\n")).collect();
    let (chosen, other) = (kit.sibling("Insane", &circles), kit.sibling("Extra", &circles));
    let send = |app: &mut Application, target: &PathBuf| {
        export(app, &kit.scratch, to(&[target])).unwrap();
        until(app, "the cleanup", |app| !app.is_busy());
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    };
    let mut app = kit.open();
    send(&mut app, &chosen);
    send(&mut app, &other);
    close(app);
    let left = fs::read(&other).unwrap();

    let mut app = kit.open();
    kit.new_snare(&mut app, NEW_SNARE);
    kit.save(&mut app);
    for target in [&chosen, &other] {
        assert_heard("a difficulty before the next Export", &kit.as_osu_reads(target), &expected(1.0, 0.0));
    }
    send(&mut app, &chosen);
    assert_heard("the chosen difficulty", &kit.as_osu_reads(&chosen), &expected(0.0, 1.0));
    assert_heard("the difficulty left out", &kit.as_osu_reads(&other), &expected(1.0, 0.0));
    assert_heard("the open difficulty", &kit.as_osu_reads(&kit.map), &expected(0.0, 1.0));
    assert_eq!((fs::read(&other).unwrap(), kit.slot()), (left, tone(SNARE)));
    let files = files_in(&kit.dir);
    send(&mut app, &chosen);
    assert!(files == files_in(&kit.dir), "an unchanged Export changes no file");
    close(app);
    assert_heard("dawsu! after the reopen", &kit.open(), &expected(0.0, 1.0));
}

#[test]
fn an_export_follows_the_slot_of_a_gameplay_difficulty() {
    an_export_follows_the_slot("slot-remix-export", false);
}

#[test]
fn an_export_follows_the_slot_of_a_hitsound_difficulty() {
    an_export_follows_the_slot("slot-remix-export-hs", true);
}

/// The open difficulty is not saved, and its mixes on disk still have the old snare.
#[test]
fn an_export_writes_over_the_slot_only_after_the_open_difficulty_is_saved() {
    let kit = kit("slot-remix-export-unsaved", false);
    let alone = kit.sibling("Insane", &format!("256,192,{ALONE},1,0,0:0:0:0:\n"));
    let mixes = kit.sibling("Extra", &format!("256,192,{FIRST},1,0,0:0:0:0:\n256,192,{LATER},1,0,0:0:0:0:\n256,192,{CONTROL},1,0,0:0:0:0:\n"));
    let mut app = kit.open();
    kit.new_snare(&mut app, NEW_SNARE);
    let files = files_in(&kit.dir);
    let why = export(&mut app, &kit.scratch, to(&[&alone])).unwrap_err();
    assert!(why.contains("Save") && why.contains(SLOT), "{why}");
    assert!(files == files_in(&kit.dir));
    until(&mut app, "the refusal", |app| !app.is_busy());

    // This one plays the snare in mixes only, so the file itself can wait for the Save.
    export(&mut app, &kit.scratch, to(&[&mixes])).unwrap();
    until(&mut app, "the cleanup", |app| !app.is_busy());
    assert_eq!(kit.slot(), tone(SNARE));
    assert!(waits_in_place(&app));
    let reader = kit.as_osu_reads(&mixes);
    for (ms, levels) in expected(0.0, 1.0).into_iter().take(3) {
        let heard = heard_at(&reader, ms);
        assert!(heard.iter().zip(levels).all(|(a, b)| (a - b).abs() < 0.004), "{ms} ms: {heard:?} instead of {levels:?}");
    }
    kit.save(&mut app);
    export(&mut app, &kit.scratch, to(&[&alone])).unwrap();
    until(&mut app, "the cleanup", |app| !app.is_busy());
    assert!((heard_at(&kit.as_osu_reads(&alone), ALONE)[3] - 0.1).abs() < 0.004);
}

/// The other difficulty got a line nobody can read, right after the open. A look at the folder during
/// the edit would stop there: the edit goes by what the open found, and the write looks again.
#[test]
fn a_replacement_reads_no_difficulty_and_the_save_reads_them_all() {
    const DAMAGED: &str = "256,192,500,1,8,1:2:6:60:\nthis is not a hit object\n";
    for shared in [false, true] {
        let kit = kit("slot-remix-no-scan", false);
        let easy = kit.sibling("Easy", if shared { "256,192,500,1,8,1:2:6:60:\n" } else { "256,192,500,1,0,0:0:0:0:\n" });
        let mut app = kit.open();
        fs::write(&easy, format!("{}{DAMAGED}", HEAD.replace("NAME", "Easy"))).unwrap();
        kit.new_snare(&mut app, NEW_SNARE);
        assert_eq!(waits_in_place(&app), !shared);
        kit.refused(&mut app);
        assert_eq!(kit.slot(), tone(SNARE));
    }
}

/// With the Drums view on, a difficulty that osu! writes is looked at in the background.
#[test]
fn a_difficulty_that_changes_later_counts_for_the_next_replacement() {
    let kit = kit("slot-remix-follow", false);
    let mut app = kit.open();
    kit.drums_on(&mut app);
    let user = |app: &Application| app.document().unwrap().pending.others().seen().unwrap().needs.user_of(SLOT).unwrap().map(str::to_owned);
    assert_eq!(user(&app), None);
    kit.sibling("Easy", "256,192,500,1,8,1:2:6:60:\n");
    until(&mut app, "the look at the new difficulty", |app| user(app).is_some());
    kit.new_snare(&mut app, NEW_SNARE);
    assert!(!waits_in_place(&app));
}

/// An unreadable record can be the only trace of a renamed difficulty's layers. A new
/// snare can still get a number of its own, but the original sound must stay available.
#[test]
fn a_broken_record_of_a_gone_difficulty_protects_the_old_slot() {
    let kit = kit("slot-remix-gone", false);
    let old_name = kit.dir.canonicalize().unwrap().join("test [Old].osu");
    let projects = kit.scratch.path("data/projects");
    let record = crate::project::Project::files(&projects, &old_name).remove(0);
    fs::write(&record, b"{").unwrap();
    let mut app = kit.open();
    kit.new_snare(&mut app, NEW_SNARE);
    assert!(!waits_in_place(&app));
    assert_eq!(kit.slot(), tone(SNARE));
}

/// Returning the shared file to its old sound must not decode that file on the UI thread.
#[test]
fn a_replacement_moved_to_its_own_file_returns_the_loaded_clip_to_the_old_slot() {
    let kit = kit("slot-remix-return-clip", false);
    let mut app = kit.open();
    let old = app.lane_clip(&lane(SLOT)).unwrap();
    kit.new_snare(&mut app, NEW_SNARE);
    let first = app.lane_clip(&lane(SLOT)).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&old, &first));
    kit.sibling("Easy", "256,192,500,1,8,1:2:6:60:\n");
    app.document().unwrap().pending.others().look();
    kit.new_snare(&mut app, 700.0);
    assert!(!waits_in_place(&app));
    assert!(std::sync::Arc::ptr_eq(&old, &app.lane_clip(&lane(SLOT)).unwrap()));
    app.command("undo");
    assert!(std::sync::Arc::ptr_eq(&first, &app.lane_clip(&lane(SLOT)).unwrap()));
    app.command("redo");
    assert!(std::sync::Arc::ptr_eq(&old, &app.lane_clip(&lane(SLOT)).unwrap()));
}

/// A replacement for `name` waits in place, as Drums view leaves it.
fn wait_in_place(app: &mut Application, name: &str) {
    let document = app.doc_session.document.as_mut().unwrap();
    document.pending.replace_in_place(name, &tone(NEW_SNARE)).unwrap();
    let _ = document.composer.history.apply::<(), ()>("Replace sample", true, |_| Ok(()));
}

const EMPTY: &str = "drum-hitnormal9.wav";

/// The row had no file yet: the hit that played the snare alone is on a slot that waits for its first.
fn fill_empty_slot(app: &mut Application) {
    wait_in_place(app, EMPTY);
    let clip = dawsu_audio::decode_bytes(tone(NEW_SNARE), Some("wav")).unwrap();
    app.register_samples(vec![(EMPTY.to_owned(), clip)], false);
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| hits.set_moment_state(MomentId(3), 50, [(lane(EMPTY), 50)]));
}

/// The number alone does not matter: only a difficulty that asks for this very sound would start to
/// play the new file.
#[test]
fn a_slot_without_a_file_is_checked_against_the_other_difficulties_too() {
    for (circle, plays) in [("256,192,500,1,2,1:3:9:60:\n", false), ("256,192,500,1,0,3:0:9:60:\n", true)] {
        let kit = kit("slot-remix-empty", false);
        let mut app = kit.open();
        fill_empty_slot(&mut app);
        kit.sibling("Easy", circle);
        if plays {
            let why = kit.refused(&mut app);
            assert!(why.contains(EMPTY) && why.contains("test [Easy].osu"), "{why}");
        } else {
            kit.save(&mut app);
        }
        assert_eq!(kit.dir.join(EMPTY).exists(), !plays);
    }
}

/// The other difficulty began to ask for the empty slot between the preparation and the write.
#[test]
fn the_last_look_before_the_write_includes_a_slot_without_a_file() {
    let kit = kit("slot-remix-empty-late", false);
    let mut app = kit.open();
    fill_empty_slot(&mut app);
    let document = app.document().unwrap();
    let hits = document.composer.hitsounds();
    let plan = prepare(&kit.scratch, document, hits, false, app.doc_session.project.as_ref(), &mut Vec::new()).unwrap();
    plan.check_current(None, &|| false).unwrap();
    kit.sibling("Easy", "256,192,500,1,0,3:0:9:60:\n");
    let why = plan.check_current(None, &|| false).unwrap_err();
    assert!(why.contains(EMPTY) && why.contains("test [Easy].osu"), "{why}");
}

/// osu! takes the first of no extension, .wav, .mp3 and .ogg. A second file for the sound would hide
/// the new one, or be hidden by it without a way back.
#[test]
fn a_slot_with_a_file_of_another_type_is_left_alone() {
    let kit = kit("slot-remix-types", false);
    let mut app = kit.open();
    wait_in_place(&mut app, "soft-hitclap6.ogg");
    kit.new_snare(&mut app, NEW_SNARE);
    let ogg = |app: &Application| app.document().unwrap().pending.get("soft-hitclap6.ogg").is_some();
    assert!(!waits_in_place(&app) && !ogg(&app), "one sound for the row, in a file of its own");
    app.command("undo");
    assert!(app.shell.error.is_none() && ogg(&app), "{:?}", app.shell.error);
    drop(app);

    let mut app = kit.open();
    fs::write(kit.dir.join("soft-hitclap6.mp3"), tone(3000.0)).unwrap();
    kit.new_snare(&mut app, NEW_SNARE);
    assert!(!waits_in_place(&app));
}

#[test]
fn a_file_that_would_hide_the_new_sound_stops_the_write() {
    let scratch = Scratch::new("slot-remix-hidden");
    let dir = scratch.path("map");
    fs::create_dir(&dir).unwrap();
    let ledger = pending::Pending::for_mapset(&scratch.path("data"), &dir).ledger();
    for (new, other, hidden) in
        [("soft-hitclap6.ogg", "soft-hitclap6.wav", true), ("soft-hitclap6.wav", "Soft-HitClap6", true), ("soft-hitclap6.wav", "soft-hitclap6.mp3", false)]
    {
        fs::write(dir.join(other), tone(SNARE)).unwrap();
        let staged = [crate::mixes::StagedMix::pending_with_overwrite(&dir, new, tone(NEW_SNARE), true)];
        let checked = pending::shared::check_replacements(&dir, ledger.as_ref(), &[], None, &staged, &BTreeSet::from([new.to_owned()]));
        assert_eq!(checked.is_err_and(|why| why.contains(other) && why.contains(new)), hidden, "{new} beside {other}");
        fs::remove_file(dir.join(other)).unwrap();
    }
}

/// Undo gave the slot up, and another program wrote it. Redo does not make that file the one to replace.
#[test]
fn redo_does_not_write_over_a_file_that_came_after_undo() {
    let kit = kit("slot-remix-redo-changed", false);
    let mut app = kit.open();
    kit.new_snare(&mut app, NEW_SNARE);
    app.command("undo");
    fs::write(kit.dir.join(SLOT), tone(3000.0)).unwrap();
    app.command("redo");
    assert!(app.shell.error.is_none() && waits_in_place(&app), "{:?}", app.shell.error);
    let why = kit.refused(&mut app);
    assert!(why.contains(SLOT), "{why}");
    assert_eq!(kit.slot(), tone(3000.0));
}

/// A damaged recovery copy could need any sound, unless it still says that it is of another mapset.
#[test]
fn a_damaged_recovery_copy_of_another_mapset_blocks_no_replacement() {
    let kit = kit("slot-remix-damaged-copy", false);
    let elsewhere = kit.scratch.path("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let map = elsewhere.join("other [Hard].osu");
    fs::write(&map, format!("{}256,192,500,1,0,0:0:0:0:\n", HEAD.replace("NAME", "Hard"))).unwrap();
    let mut other = kit.open_map(&map);
    other.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_volume(MomentId(0), 40));
    other.poll();
    let copy = kit.scratch.path("data").join("recovery").join(other.write_recovery_copy().unwrap().unwrap().id);
    for verified in [true, false] {
        let mut record: serde_json::Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
        record["checkpoint"]["working"] = "damaged".into();
        if !verified {
            record["checkpoint"]["source"] = "".into();
        }
        fs::write(&copy, serde_json::to_vec(&record).unwrap()).unwrap();
        let mut app = kit.open();
        kit.new_snare(&mut app, NEW_SNARE);
        assert_eq!(waits_in_place(&app), verified);
    }
}

mod listen_drum_save;
