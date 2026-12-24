//! "Also export to my difficulties" in the Save menu (owner, 2026-12-22): Ctrl+S writes the open
//! difficulty and then runs the last Export, with one message for both.

use super::*;
use crate::BeatmapSaveOutcome;
use crate::export::ExportWriteMode;
use dawsu_foundation::SongTime;
use dawsu_hitsounding::MomentId;
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};
use std::fs;

const HEAD: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Soft\n[Metadata]\nVersion:NAME\n[TimingPoints]\n0,500,4,2,0,80,1,0\n[HitObjects]\n";
const CIRCLES: &str = "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n256,192,3000,1,0,0:0:0:0:\n";

struct Set {
    scratch: Scratch,
    dir: PathBuf,
    clap: SampleIdentity,
}

/// [HS], which is opened, with [Easy] and [Hard], and a clap of its own.
fn set(name: &str) -> Set {
    let scratch = Scratch::new(name);
    let dir = scratch.path("map");
    fs::create_dir(&dir).unwrap();
    for name in ["Easy", "HS", "Hard"] {
        fs::write(dir.join(format!("test [{name}].osu")), format!("{}{CIRCLES}", HEAD.replace("NAME", name))).unwrap();
    }
    wav(&dir.join("drum-hitclap5.wav"), 4096);
    let clap = dawsu_hitsounding::rules::read_sample_file_name("drum-hitclap5.wav").unwrap();
    Set { scratch, dir, clap }
}

impl Set {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("test [{name}].osu"))
    }

    fn open(&self) -> Application {
        let mut app = Application::headless_with_projects(self.scratch.path("data"));
        open(&mut app, self.path("HS"));
        app
    }

    /// With the switch on.
    fn opened(&self) -> Application {
        let mut app = self.open();
        app.set_export_on_save(true);
        assert!(app.export_on_save() && app.error().is_none(), "{:?}", app.error());
        app
    }

    fn draw(&self, app: &mut Application, index: usize) {
        app.doc_session.document.as_mut().unwrap().composer.apply("Clap", |hits| hits.set_moment_state(MomentId(index), 80, [(self.clap.clone(), 80)]));
    }

    /// The times at which a difficulty on disk plays the clap.
    fn claps(&self, name: &str) -> Vec<i64> {
        let mut app = Application::headless_with_projects(self.scratch.path("reader"));
        open(&mut app, self.path(name));
        let hits = app.document().unwrap().composer.hitsounds();
        hits.moments().iter().filter(|m| m.has_hit(&self.clap)).map(|m| m.time().ms() as i64).collect()
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        fs::read(self.path(name)).unwrap()
    }

    /// The backups of one difficulty.
    fn backups(&self, name: &str) -> usize {
        fn count(dir: &Path, part: &str) -> usize {
            let Ok(entries) = fs::read_dir(dir) else { return 0 };
            entries
                .flatten()
                .map(|e| if e.path().is_dir() { count(&e.path(), part) } else { usize::from(e.file_name().to_string_lossy().contains(part)) })
                .sum()
        }
        count(&self.scratch.path("data").join("backups"), &format!("[{name}]"))
    }
}

/// Runs the Save itself; its Export may still be checking.
fn save_only(app: &mut Application) {
    app.save();
    wait(app);
}

fn settle(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.is_busy() || app.exports_after_save() {
        app.poll();
        assert!(Instant::now() < deadline, "the export after the Save never ended: {}", app.status());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Until the check has its answer, without a poll that takes it.
fn checked(app: &Application) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !app.export_on_save_checked() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn ctrl_s_also_writes_the_other_difficulties_with_one_message() {
    let set = set("on-save-writes");
    let mut app = set.opened();
    let messages = app.beatmap_save_revision();
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    assert_eq!(app.error(), None);
    assert_eq!([set.claps("Easy"), set.claps("HS"), set.claps("Hard")], [[1000], [1000], [1000]]);
    let text = "Saved [HS] and exported to 2 difficulties. 1 hit plays alone, with a silent hitnormal.";
    assert_eq!(app.status(), text);
    assert_eq!(app.beatmap_save_outcome(), Some(&BeatmapSaveOutcome::Clean(text.into())));
    assert_eq!(app.beatmap_save_revision(), messages + 1);
    assert!(!app.is_dirty());
}

#[test]
fn without_the_switch_a_save_leaves_the_other_difficulties_alone() {
    let set = set("on-save-off");
    let mut app = set.open();
    assert!(!app.export_on_save(), "off for every map until it is switched on");
    let before = [set.bytes("Easy"), set.bytes("Hard")];
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    assert_eq!([set.bytes("Easy"), set.bytes("Hard")], before);
    assert!(app.status().starts_with("Saved with backup."), "{}", app.status());
}

#[test]
fn the_switch_is_kept_with_the_map_without_a_save() {
    let set = set("on-save-kept");
    let app = set.opened();
    drop(app);
    assert!(set.open().export_on_save());
    let mut old = serde_json::to_value(crate::ExportChoices { on_save: true, ..Default::default() }).unwrap();
    old.as_object_mut().unwrap().remove("on_save").unwrap();
    assert!(!serde_json::from_value::<crate::ExportChoices>(old).unwrap().on_save, "off in choices kept by an older dawsu!");
}

/// Export's own choices apply: a difficulty switched off there is not written, and an Export in
/// the window keeps the switch.
#[test]
fn the_choices_of_the_last_export_apply() {
    let set = set("on-save-choices");
    let mut app = set.opened();
    let targets: Vec<_> = app.export_targets().into_iter().filter(|path| !path.ends_with("test [Easy].osu")).collect();
    app.request_export_preview(crate::ExportOptions { targets, ..Default::default() }).unwrap();
    app.cancel_export_preview();
    assert!(app.export_on_save(), "an Export keeps the switch");
    let easy = set.bytes("Easy");
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    assert_eq!((set.bytes("Easy"), set.claps("Hard")), (easy, vec![1000]));
    assert!(app.status().starts_with("Saved [HS] and exported to 1 difficulty."), "{}", app.status());
}

#[test]
fn a_save_says_why_it_cannot_export() {
    let set = set("on-save-cannot");
    let mut app = set.opened();
    let before = [set.bytes("Easy"), set.bytes("Hard")];
    let choose = |app: &mut Application, change: &dyn Fn(&mut crate::ExportChoices)| {
        let choices = app.doc_session.document.as_mut().unwrap().export_choices.as_mut().unwrap();
        *choices = crate::ExportChoices { on_save: true, ..Default::default() };
        change(choices);
    };
    choose(&mut app, &|choices| choices.write_mode = ExportWriteMode::HitsoundOnly);
    assert_eq!(app.export_on_save_targets(), Err("Export writes to a folder of its own. Change that in Export first."));
    choose(&mut app, &|choices| choices.left_out = vec!["test [Easy].osu".into(), "test [Hard].osu".into()]);
    assert_eq!(app.export_on_save_targets(), Err("All other difficulties are switched off in Export."));
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    assert!(app.status().ends_with("Not exported: All other difficulties are switched off in Export."), "{}", app.status());
    assert_eq!([set.bytes("Easy"), set.bytes("Hard")], before);
    drop(app);

    for name in ["Easy", "Hard"] {
        fs::remove_file(set.path(name)).unwrap();
    }
    assert_eq!(set.open().export_on_save_targets(), Err("This mapset has no other difficulty."));

    let mount = std::env::temp_dir().join(format!("{:064x}", std::process::id()));
    fs::create_dir_all(&mount).unwrap();
    let map = mount.join("test [HS].osu");
    fs::write(&map, format!("{HEAD}{CIRCLES}")).unwrap();
    let mut app = Application::headless_with_projects(set.scratch.path("lazer"));
    open(&mut app, map);
    let answer = app.export_on_save_targets();
    drop(app);
    fs::remove_dir_all(&mount).unwrap();
    assert_eq!(answer, Err("Not for a map opened from osu!lazer."));
}

/// The check runs beside the editor: a hit drawn meanwhile stays open and goes nowhere yet.
#[test]
fn a_hit_drawn_during_the_check_is_not_exported() {
    let set = set("on-save-edit");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    save_only(&mut app);
    assert!(app.exports_after_save() && !app.is_busy(), "drawing goes on during the check");
    set.draw(&mut app, 1);
    settle(&mut app);
    assert_eq!([set.claps("Easy"), set.claps("HS"), set.claps("Hard")], [[1000], [1000], [1000]]);
    assert!(
        app.status().starts_with("Saved [HS] and exported to 2 difficulties.") && app.status().ends_with("Newer edits are still open."),
        "{}",
        app.status()
    );
    assert!(app.is_dirty());
}

#[test]
fn a_second_ctrl_s_starts_the_export_again() {
    let set = set("on-save-twice");
    let mut app = set.opened();
    let messages = app.beatmap_save_revision();
    set.draw(&mut app, 0);
    save_only(&mut app);
    assert!(app.exports_after_save());
    set.draw(&mut app, 1);
    app.save();
    settle(&mut app);
    assert_eq!([set.claps("Easy"), set.claps("HS"), set.claps("Hard")], [[1000, 2000], [1000, 2000], [1000, 2000]]);
    assert_eq!(app.beatmap_save_revision(), messages + 1, "one message for both");

    // Twice in a row without an edit: the message still says that the first one saved.
    set.draw(&mut app, 2);
    save_only(&mut app);
    app.save();
    settle(&mut app);
    assert!(app.status().starts_with("Saved [HS] and exported to 2 difficulties."), "{}", app.status());
}

#[test]
fn a_difficulty_that_is_up_to_date_is_not_written_and_gets_no_backup() {
    let set = set("on-save-same");
    // [HS] has one object more than the others.
    fs::write(set.path("HS"), format!("{}{CIRCLES}256,192,4000,1,0,0:0:0:0:\n", HEAD.replace("NAME", "HS"))).unwrap();
    let mut app = set.opened();
    set.draw(&mut app, 0);
    set.draw(&mut app, 3);
    app.save();
    settle(&mut app);
    let (files, backups, messages) = ([set.bytes("Easy"), set.bytes("Hard")], [set.backups("Easy"), set.backups("Hard")], app.beatmap_save_revision());
    assert_eq!(backups, [1, 1], "the first Export made one of each");
    app.save();
    settle(&mut app);
    assert_eq!(([set.bytes("Easy"), set.bytes("Hard")], [set.backups("Easy"), set.backups("Hard")]), (files, backups));
    assert!(app.status().starts_with("[HS] has nothing new to save. 2 difficulties already up to date."), "{}", app.status());
    assert_eq!(app.beatmap_save_revision(), messages, "nothing was written, so no message pops up");

    // One of them has a new object since: only that one is written.
    let easy = String::from_utf8(set.bytes("Easy")).unwrap();
    fs::write(set.path("Easy"), easy + "256,192,4000,1,0,0:0:0:0:\n").unwrap();
    app.save();
    settle(&mut app);
    assert!(app.status().starts_with("[HS] had nothing new to save. It was exported to 1 difficulty. 1 difficulty already up to date."), "{}", app.status());
    assert_eq!((app.beatmap_save_revision(), set.backups("Hard"), set.claps("Easy")), (messages + 1, 1, vec![1000, 4000]));
}

/// The Save stands when a difficulty cannot be written, and the message names the file.
#[test]
fn a_difficulty_that_cannot_be_written_leaves_the_save_in_place() {
    let set = set("on-save-locked");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    let before = [set.bytes("Easy"), set.bytes("Hard")];
    save_only(&mut app);
    checked(&app);
    // Only Windows refuses to replace a read-only file. Elsewhere the folder has to refuse.
    let (locked, named) = if cfg!(windows) { (set.path("Hard"), "test [Hard].osu") } else { (set.dir.clone(), "/map/") };
    let mut read_only = fs::metadata(&locked).unwrap().permissions();
    read_only.set_readonly(true);
    fs::set_permissions(&locked, read_only.clone()).unwrap();
    settle(&mut app);
    #[allow(clippy::permissions_set_readonly_false)]
    read_only.set_readonly(false);
    fs::set_permissions(&locked, read_only).unwrap();
    let error = app.error().unwrap();
    assert!(error.starts_with("Saved [HS]. Export did not finish: ") && error.contains(named), "{error}");
    assert!(matches!(app.beatmap_save_outcome(), Some(BeatmapSaveOutcome::Warning(text)) if text == error));
    assert_eq!((set.claps("HS"), [set.bytes("Easy"), set.bytes("Hard")]), (vec![1000], before), "all or nothing for the other difficulties");
}

#[test]
fn a_difficulty_changed_outside_meanwhile_is_not_overwritten() {
    let set = set("on-save-outside");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    save_only(&mut app);
    checked(&app);
    let outside = format!("{}{CIRCLES}256,192,4000,1,0,0:0:0:0:\n", HEAD.replace("NAME", "Hard"));
    fs::write(set.path("Hard"), &outside).unwrap();
    settle(&mut app);
    assert!(app.error().is_some_and(|error| error.starts_with("Saved [HS]. Export did not finish: ")), "{:?}", app.error());
    assert_eq!(set.bytes("Hard"), outside.as_bytes());
    app.clear_error();
    app.save();
    settle(&mut app);
    assert_eq!((app.error(), set.claps("Hard")), (None, vec![1000]), "the next Save exports onto the changed difficulty");
    assert!(fs::read_to_string(set.path("Hard")).unwrap().contains("256,192,4000,"));
}

#[test]
fn live_sync_saves_never_export() {
    let set = set("on-save-live-sync");
    let mut app = set.opened();
    let before = [set.bytes("Easy"), set.bytes("Hard")];
    set.draw(&mut app, 0);
    app.save_for_live_sync();
    settle(&mut app);
    assert_eq!((set.claps("HS"), [set.bytes("Easy"), set.bytes("Hard")]), (vec![1000], before));
}

/// The clean-up of unused files reads and changes the folder too, so it starts after the export.
#[test]
fn the_clean_up_waits_for_the_export() {
    let set = set("on-save-sweep");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    save_only(&mut app);
    assert!(app.exports_after_save() && app.jobs.sweep.is_none());
    checked(&app);
    app.poll();
    assert!(app.exports_after_save() && app.jobs.sweep.is_none() && app.is_busy(), "the write holds the map");
    let mut swept = false;
    while app.is_busy() || app.exports_after_save() {
        app.poll();
        swept |= app.jobs.sweep.is_some();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(swept);
}

#[test]
fn another_map_opens_after_the_export() {
    for step in ["checking", "checked", "writing"] {
        let set = set("on-save-open");
        let mut app = set.opened();
        set.draw(&mut app, 0);
        save_only(&mut app);
        if step != "checking" {
            checked(&app);
        }
        if step == "writing" {
            app.poll();
        }
        app.request_open(set.path("Easy"));
        assert!(app.is_busy(), "{step}: the open has started and waits");
        settle(&mut app);
        assert!(app.document().unwrap().path.ends_with("test [Easy].osu"), "{step}: {}", app.status());
        assert_eq!([set.claps("Easy"), set.claps("Hard")], [[1000], [1000]], "{step}");
    }
}

/// Without a clean-up after the export the window is free for one frame before the map opens.
#[test]
fn a_second_map_asked_for_before_the_first_one_opens_is_the_one_that_opens() {
    let set = set("on-save-open-twice");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    let document = app.doc_session.document.as_mut().unwrap();
    document.presence = None;
    document.export_choices.as_mut().unwrap().auto_cleanup_stale = false;
    save_only(&mut app);
    app.request_open(set.path("Easy"));
    wait(&mut app);
    assert!(app.exports_after_save(), "[Easy] has not started to open: {}", app.status());
    app.request_open(set.path("Hard"));
    settle(&mut app);
    assert!(app.document().unwrap().path.ends_with("test [Hard].osu"), "{}", app.status());
}

/// Save in "Save changes before opening?" exports first too.
#[test]
fn save_and_open_exports_before_it_opens() {
    let set = set("on-save-prompt");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    app.request_open(set.path("Easy"));
    assert!(app.has_pending_open());
    app.save();
    settle(&mut app);
    assert!(!app.has_pending_open() && app.document().unwrap().path.ends_with("test [Easy].osu"));
    assert_eq!([set.claps("Easy"), set.claps("HS"), set.claps("Hard")], [[1000], [1000], [1000]]);
}

/// Hits mode: a loose hit becomes a circle in [HS] and lands on the other difficulties' objects.
#[test]
fn hitsounds_mode_exports_what_it_saved() {
    let set = set("on-save-hs");
    let mut app = set.opened();
    let document = app.doc_session.document.as_mut().unwrap();
    document.hs_mode = true;
    document.composer.apply("Clap", |hits| {
        let moment = hits.add_moment(SongTime::from_ms(5000.0), 80);
        hits.add_hit(moment, set.clap.clone());
    });
    set.draw(&mut app, 2);
    app.save();
    settle(&mut app);
    assert_eq!([set.claps("Easy"), set.claps("HS"), set.claps("Hard")], [vec![3000], vec![3000, 5000], vec![3000]]);
}

/// The write would swallow the end of a drag, so it waits for the mapper to let go.
#[test]
fn an_open_drag_holds_the_write_back() {
    let set = set("on-save-drag");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    save_only(&mut app);
    let rows: Vec<usize> = (0..app.document().unwrap().composer.lanes.len()).collect();
    app.select_box(-1.0, 2500.0, &rows, false, None);
    assert!(app.begin_volume_transform(dawsu_editor::volume_transform::TransformMode::MoveVertically, None) && app.is_stroke_open());
    checked(&app);
    for _ in 0..5 {
        app.poll();
    }
    assert!(app.exports_after_save() && !app.is_busy() && set.claps("Hard").is_empty());
    app.cancel_controller_stroke();
    settle(&mut app);
    assert_eq!((app.error(), set.claps("Hard")), (None, vec![1000]));
}

#[test]
fn a_write_that_stops_leaves_nothing_waiting() {
    let set = set("on-save-stops");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    save_only(&mut app);
    checked(&app);
    app.poll();
    assert!(app.is_busy(), "the write runs");
    let (send, receive) = std::sync::mpsc::channel();
    drop(send);
    let writes = app.jobs.jobs.replace(receive).unwrap();
    app.poll();
    assert!(!app.exports_after_save());
    assert_eq!(app.error(), Some("Saved [HS]. Export did not finish: The write stopped unexpectedly."));
    // The folder is free again before the scratch goes.
    let _ = writes.recv_timeout(Duration::from_secs(60));
    settle(&mut app);
}

/// The watch tells about a change once, so it must not ask while the map cannot load it.
#[test]
fn a_change_from_osu_during_the_check_is_loaded_after_it() {
    let set = set("on-save-osu-edit");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    save_only(&mut app);
    checked(&app);
    let changed = format!("{}256,192,4000,1,0,0:0:0:0:\n", fs::read_to_string(set.path("HS")).unwrap());
    fs::write(set.path("HS"), changed).unwrap();
    settle(&mut app);
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.document().unwrap().composer.hitsounds().moments().len() != 4 {
        app.poll();
        assert!(Instant::now() < deadline, "never loaded: {}", app.status());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The export of the first Save made way for the second one, which then was not written.
#[test]
fn a_second_save_that_is_not_written_says_that_the_first_was_not_exported() {
    let set = set("on-save-second-fails");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    save_only(&mut app);
    let outside = format!("{}256,192,4000,1,0,0:0:0:0:\n", fs::read_to_string(set.path("HS")).unwrap());
    fs::write(set.path("HS"), outside).unwrap();
    set.draw(&mut app, 1);
    app.save();
    assert!(!app.exports_after_save());
    wait(&mut app);
    let told = "The Save before it was not exported to your other difficulties.";
    assert!(app.error().is_some_and(|error| error.ends_with(told)), "{:?}", app.error());
    assert!(set.claps("Hard").is_empty());
}

/// [HS] after a Save whose export made way for a second one, which waits with a question: a skin
/// clap at 3000 that does not fit.
fn questioned(name: &str) -> (Set, Application) {
    let set = set(name);
    // The mapper's line at 3005 ms sits where the skin sounds at 3000 need one of their own.
    let crowded = HEAD.replace("NAME", "HS").replace("0,500,4,2,0,80,1,0\n", "0,500,4,2,2,80,1,0\n3005,-100,4,2,2,80,0,0\n");
    fs::write(set.path("HS"), format!("{crowded}{CIRCLES}")).unwrap();
    let mut app = set.opened();
    set.draw(&mut app, 0);
    save_only(&mut app);
    assert!(app.exports_after_save(), "{} {:?}", app.status(), app.error());
    app.doc_session.document.as_mut().unwrap().composer.apply("Skin", |hits| {
        let skin = |sound| skin(SampleSet::Soft, sound);
        hits.set_moment_state(MomentId(2), 80, [(skin(Hitsound::Normal), 80), (skin(Hitsound::Clap), 80)]);
    });
    save_only(&mut app);
    assert!(app.save_problem_review() && app.save_review_pending() && !app.exports_after_save());
    (set, app)
}

/// Also when the question about hits that do not fit is answered with Cancel.
#[test]
fn a_cancelled_question_says_that_the_first_save_was_not_exported() {
    let (set, mut app) = questioned("on-save-question");
    app.dismiss_save_problem_review();
    assert_eq!(app.status(), "Save cancelled. The Save before it was not exported to your other difficulties.");
    assert!(set.claps("Hard").is_empty());
}

/// And when the answer comes too late.
#[test]
fn an_outdated_question_says_that_the_first_save_was_not_exported() {
    let (set, mut app) = questioned("on-save-question-late");
    set.draw(&mut app, 1);
    app.answer_save_review(true);
    let text = "The difficulty changed. Review Save again. The Save before it was not exported to your other difficulties.";
    assert_eq!(app.error(), Some(text));
    assert!(set.claps("Hard").is_empty());
}

/// A new Save instead of an answer: its message tells about the first one too.
#[test]
fn a_save_that_replaces_a_question_still_knows_the_first_one() {
    let (set, mut app) = questioned("on-save-question-again");
    assert!(app.doc_session.document.as_mut().unwrap().composer.history.undo());
    app.save();
    settle(&mut app);
    assert_eq!((app.error(), set.claps("Hard")), (None, vec![1000]));
    assert!(app.status().starts_with("Saved [HS] and exported to 2 difficulties."), "{}", app.status());
}

/// Live Sync's own Save can ask the question again. The answer is still given by hand.
#[test]
fn a_question_that_live_sync_asked_again_exports_when_it_is_answered_with_save() {
    let (set, mut app) = questioned("on-save-question-live-sync");
    app.save_for_live_sync();
    wait(&mut app);
    assert!(app.save_review_pending());
    app.answer_save_review(true);
    settle(&mut app);
    assert_eq!((app.error(), set.claps("Hard")), (None, vec![1000]));
    assert!(app.status().starts_with("Saved [HS] and exported to 2 difficulties."), "{}", app.status());
}

/// The curve lowers the volumes a difficulty has on disk, so each Export with it lowers them again.
#[test]
fn a_shared_base_volume_curve_keeps_a_save_from_exporting() {
    let set = set("on-save-volume-curve");
    let mut app = set.opened();
    let curve = |volume| VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume, curve: CurveKind::Step }]);
    app.shared_base_set_volume_envelope(None, curve(50)).unwrap();
    let before = [set.bytes("Easy"), set.bytes("Hard")];
    let reason = "The Shared Base volume curve would make hits quieter at every Save. Clear the curve in Shared Base first.";
    for index in 0..2 {
        set.draw(&mut app, index);
        app.save();
        settle(&mut app);
        assert!(app.status().ends_with(&format!("Not exported: {reason}")), "{}", app.status());
    }
    assert_eq!([set.bytes("Easy"), set.bytes("Hard")], before);

    let choices = app.doc_session.document.as_mut().unwrap().export_choices.as_mut().unwrap();
    (choices.base, choices.left_out) = (true, vec!["test [Easy].osu".into(), "test [Hard].osu".into()]);
    assert!(app.export_on_save_targets().is_ok(), "the new hitsound difficulty is made anew each time");
    app.doc_session.document.as_mut().unwrap().export_choices.as_mut().unwrap().left_out.clear();
    assert_eq!(app.export_on_save_targets(), Err(reason));

    app.shared_base_set_volume_envelope(None, VolumeEnvelope::default()).unwrap();
    assert!(app.export_on_save_targets().is_ok());
    app.shared_base_set_volume_envelope(Some("test [Hard].osu"), curve(50)).unwrap();
    assert_eq!(app.export_on_save_targets(), Err(reason), "the curve of one difficulty counts too");
    app.doc_session.document.as_mut().unwrap().export_choices.as_mut().unwrap().apply_volume_envelope = false;
    assert!(app.export_on_save_targets().is_ok(), "switched off in Export");
}

/// The numbers are those of all difficulties together.
#[test]
fn the_message_tells_which_hits_did_not_fit() {
    let set = set("on-save-left-out");
    let crowded = HEAD.replace("NAME", "Hard").replace("0,500,4,2,0,80,1,0\n", "0,500,4,2,2,80,1,0\n3005,-100,4,2,2,80,0,0\n");
    fs::write(set.path("Hard"), format!("{crowded}{CIRCLES}")).unwrap();
    let mut app = set.opened();
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    let text = "Saved [HS] and exported to 2 difficulties. 5 of 6 hits. 1 keeps the sound the map had. 1 hit plays alone, with a silent hitnormal.";
    assert_eq!((app.error(), app.status()), (None, text));
}

/// Only the new hitsound difficulty is on in Export.
#[test]
fn a_save_can_export_to_the_new_hitsound_difficulty_alone() {
    let set = set("on-save-base");
    let mut app = set.opened();
    let choices = app.doc_session.document.as_mut().unwrap().export_choices.as_mut().unwrap();
    choices.left_out = vec!["test [Easy].osu".into(), "test [Hard].osu".into()];
    choices.base = true;
    assert_eq!((app.export_on_save_targets(), app.export_on_save_makes_base()), (Ok(Vec::new()), true));
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    assert_eq!(app.error(), None);
    assert!(app.status().starts_with("Saved [HS] and exported to 1 difficulty."), "{}", app.status());
    assert_eq!((set.claps("Hitsounds"), set.claps("Hard")), (vec![1000], vec![]));
}

/// The mapper removes a clap in another difficulty, in osu!. It stays away at every Ctrl+S, and the
/// other hits go on following.
#[test]
fn a_clap_removed_in_another_difficulty_stays_away_at_every_save() {
    let set = set("on-save-own-change");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    set.draw(&mut app, 1);
    app.save();
    settle(&mut app);
    assert_eq!(set.claps("Easy"), [1000, 2000]);
    let text = String::from_utf8(set.bytes("Easy")).unwrap();
    let hit = text.lines().find(|line| line.starts_with("256,192,1000,")).unwrap();
    fs::write(set.path("Easy"), text.replace(hit, "256,192,1000,1,0,0:0:0:0:")).unwrap();
    for (index, claps) in [(2, vec![2000, 3000]), (2, vec![2000, 3000])] {
        set.draw(&mut app, index);
        app.save();
        settle(&mut app);
        assert_eq!((app.error(), set.claps("Easy"), set.claps("Hard")), (None, claps, vec![1000, 2000, 3000]));
        assert!(app.status().contains("1 change of yours kept."), "{}", app.status());
    }
}

/// A Save cannot ask, so it never replaces hitsounds dawsu! does not know.
#[test]
fn a_difficulty_with_hitsounds_of_its_own_waits_for_the_first_export() {
    let set = set("on-save-unknown");
    let own = format!("{}{}", HEAD.replace("NAME", "Easy"), CIRCLES.replace("2000,1,0", "2000,1,4"));
    fs::write(set.path("Easy"), &own).unwrap();
    let mut app = set.opened();
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    assert_eq!((app.error(), set.bytes("Easy"), set.claps("Hard")), (None, own.clone().into_bytes(), vec![1000]));
    assert!(app.status().contains("exported to 1 difficulty."), "{}", app.status());
    assert!(app.status().contains("Easy has hitsounds of its own. Open Export once to choose what stays."), "{}", app.status());

    // Alone, there is nothing to export, and the message still says why.
    app.doc_session.document.as_mut().unwrap().export_choices.as_mut().unwrap().left_out = vec!["test [Hard].osu".into()];
    set.draw(&mut app, 1);
    app.save();
    settle(&mut app);
    assert_eq!((app.error(), set.bytes("Easy")), (None, own.into_bytes()));
    assert!(app.status().starts_with("Saved [HS]. Easy has hitsounds of its own."), "{}", app.status());
}

/// A guest mapper sends a new version under the same name after an Export. Its hitsounds are safe too.
#[test]
fn a_replaced_difficulty_waits_for_the_first_export_again() {
    let set = set("on-save-replaced");
    let mut app = set.opened();
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    assert_eq!(set.claps("Easy"), [1000]);
    let new = format!("{}10,10,1250,1,4,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n10,10,3250,1,2,0:0:0:0:\n", HEAD.replace("NAME", "Easy"));
    fs::write(set.path("Easy"), &new).unwrap();
    set.draw(&mut app, 1);
    app.save();
    settle(&mut app);
    assert_eq!((app.error(), set.bytes("Easy"), set.claps("Hard")), (None, new.into_bytes(), vec![1000, 2000]));
    assert!(app.status().contains("Easy has hitsounds of its own."), "{}", app.status());
}

/// Nothing can be exported then, and the reason for [Easy] is the one that needs the mapper.
#[test]
fn beside_a_difficulty_of_another_mode_the_save_still_says_what_waits() {
    let set = set("on-save-unknown-and-mania");
    let own = format!("{}{}", HEAD.replace("NAME", "Easy"), CIRCLES.replace("2000,1,0", "2000,1,4"));
    fs::write(set.path("Easy"), &own).unwrap();
    fs::write(set.path("Hard"), format!("{}{CIRCLES}", HEAD.replace("NAME", "Hard").replace("Mode:0", "Mode:3"))).unwrap();
    let mut app = set.opened();
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    assert_eq!((app.error(), set.bytes("Easy")), (None, own.into_bytes()));
    assert!(app.status().contains("1 difficulty skipped, see Export."), "{}", app.status());
    assert!(app.status().contains("Easy has hitsounds of its own. Open Export once to choose what stays."), "{}", app.status());
}

/// A new object follows the open difficulty. Its finish goes away, so the message says so.
#[test]
fn a_new_object_that_loses_its_sound_is_in_the_message() {
    let set = set("on-save-new-object");
    let third = "256,192,3000,1,0,0:0:0:0:\n";
    let before = String::from_utf8(set.bytes("Easy")).unwrap().replace(third, "");
    fs::write(set.path("Easy"), before).unwrap();
    let mut app = set.opened();
    set.draw(&mut app, 0);
    app.save();
    settle(&mut app);
    let written = String::from_utf8(set.bytes("Easy")).unwrap();
    fs::write(set.path("Easy"), format!("{}\n256,192,3000,1,4,0:0:0:0:\n", written.trim_end())).unwrap();
    for told in [true, false] {
        set.draw(&mut app, if told { 1 } else { 0 });
        app.doc_session.document.as_mut().unwrap().composer.apply("Louder", |hits| hits.set_volume(MomentId(0), if told { 70 } else { 60 }));
        app.save();
        settle(&mut app);
        assert_eq!(app.error(), None);
        assert_eq!(app.status().contains("1 new object took the sound of the open difficulty."), told, "{}", app.status());
    }
    assert!(String::from_utf8(set.bytes("Easy")).unwrap().lines().any(|line| line.contains(",3000,1,0,")));
}

/// The file already is as planned, but the next Save has to know that.
#[test]
fn an_export_that_changes_no_file_is_remembered_too() {
    let set = set("on-save-record-only");
    let mut app = set.opened();
    app.save();
    settle(&mut app);
    let before = set.bytes("Easy");
    fs::write(set.path("Easy"), String::from_utf8(before).unwrap().replace("2000,1,0", "2000,1,4")).unwrap();
    let changed = set.bytes("Easy");
    app.save();
    settle(&mut app);
    assert_eq!((app.error(), set.bytes("Easy")), (None, changed));
    assert!(app.status().contains("1 change of yours kept."), "{}", app.status());
}
