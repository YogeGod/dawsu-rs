//! Another difficulty of the same song opens at the passage the mapper was looking at. Everything
//! else, and every other open, starts as before.

use super::{open, until, wait};
use crate::*;
use dawsu_test_support::{Scratch, wav16};

const VIEW: (f64, f64) = (28_500.0, 0.35);

struct Set {
    scratch: Scratch,
    app: Application,
    hold: Arc<AtomicBool>,
}

fn song(seconds: usize) -> Vec<u8> {
    wav16(8_000, 1, &vec![900; 8_000 * seconds])
}

/// [Hitsounds] is open with its 70 second song. [Normal] and [Aleph-1] have the same song, [Other]
/// another one. Each ends at two seconds, so only the song itself tells how long it is.
fn set(name: &str) -> Set {
    let scratch = Scratch::new(name);
    std::fs::create_dir(scratch.path("mapset")).unwrap();
    std::fs::write(scratch.path("mapset/song.wav"), song(70)).unwrap();
    std::fs::write(scratch.path("mapset/other.wav"), song(70)).unwrap();
    for (version, audio) in [("Hitsounds", "song.wav"), ("Normal", "song.wav"), ("Aleph-1", "song.wav"), ("Other", "other.wav")] {
        let text = format!(
            "osu file format v14\n[General]\nMode:0\nAudioFilename: {audio}\n[Metadata]\nVersion:{version}\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
        );
        std::fs::write(scratch.path(&format!("mapset/Song [{version}].osu")), text).unwrap();
    }
    let hold = Arc::new(AtomicBool::new(false));
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.jobs.song_decode_hold = Some(hold.clone());
    app.set_simulated_playing_for_tests(Some(false));
    let mut set = Set { scratch, app, hold };
    let first = set.path("Hitsounds");
    open(&mut set.app, first);
    set.song_arrives();
    set
}

impl Set {
    fn path(&self, version: &str) -> PathBuf {
        self.scratch.path(&format!("mapset/Song [{version}].osu"))
    }

    fn ask(&mut self, version: &str) {
        let path = self.path(version);
        self.app.switch_difficulty(path, VIEW.0, VIEW.1);
    }

    /// Switches, and leaves the song loading while `hold` is set.
    fn switch(&mut self, version: &str) {
        self.ask(version);
        self.opened(version);
    }

    #[track_caller]
    fn opened(&mut self, version: &str) {
        wait(&mut self.app);
        assert_eq!(self.app.error(), None);
        assert!(self.is_open(version), "{:?}", self.app.document().map(|d| &d.path));
    }

    fn is_open(&self, version: &str) -> bool {
        self.app.document().is_some_and(|d| d.path.ends_with(format!("Song [{version}].osu")))
    }

    fn hold_song(&self, on: bool) {
        self.hold.store(on, Ordering::Relaxed);
    }

    fn song_arrives(&mut self) {
        self.hold_song(false);
        until(&mut self.app, "the song", |app| !app.is_song_loading());
    }

    fn view(&self) -> (f64, f64) {
        (self.app.document().unwrap().composer.view_start, self.app.zoom())
    }

    fn draw(&mut self) {
        self.app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 55));
        assert!(self.app.is_dirty());
    }

    #[track_caller]
    fn stays_at(&self, ms: f64) {
        assert_eq!((self.app.position_ms(), self.view()), (ms, VIEW));
        assert!(!self.app.is_playing() && !self.app.jobs.pending_play_on_song);
        assert_eq!(self.app.playback.started_play_count, 0, "a switch never starts the song");
    }
}

#[test]
fn switches_keep_the_passage_before_while_and_after_the_song_loads() {
    let mut there = set("switch-there-and-back");
    for (ms, other) in [(30_000.0, "Normal"), (60_000.0, "Aleph-1")] {
        there.app.seek(ms);
        let seeks = there.app.playhead_seek_revision();
        for version in [other, "Hitsounds"] {
            there.hold_song(true);
            there.switch(version);
            assert!(there.app.is_song_loading());
            there.stays_at(ms);
            there.song_arrives();
            there.stays_at(ms);
        }
        assert_eq!(there.app.playhead_seek_revision(), seeks, "a switch is no jump of the mapper");
    }

    let mut fast = set("switch-fast");
    fast.app.seek(30_000.0);
    fast.hold_song(true);
    for version in ["Normal", "Aleph-1", "Hitsounds"] {
        fast.switch(version);
        fast.stays_at(30_000.0);
    }
    let late = JobResult::SongReady { generation: fast.app.jobs.song_generation - 1, song: None, waveform: Vec::new(), levels: None, warning: None };
    fast.app.apply_song_job_result(late);
    assert!(fast.app.is_song_loading(), "the song of an earlier difficulty changes nothing");
    fast.stays_at(30_000.0);
    fast.song_arrives();
    fast.stays_at(30_000.0);
}

#[test]
fn a_switch_while_playing_stays_where_the_song_was_also_with_return_on_stop() {
    for back in [false, true] {
        let mut set = set("switch-playing");
        set.app.update_preferences(|p| p.return_on_stop = back);
        set.app.seek(10_000.0);
        set.app.set_simulated_playing_for_tests(Some(true));
        set.app.advance_simulated_playback_for_tests(20_000.0);
        let seeks = set.app.playhead_seek_revision();
        set.switch("Normal");
        set.song_arrives();
        set.stays_at(30_000.0);
        assert_eq!(set.app.playhead_seek_revision(), seeks);
        set.app.stop();
        assert_eq!(set.app.position_ms(), 30_000.0, "and no earlier start comes back");
    }
}

#[test]
fn a_failed_switch_leaves_the_place_and_the_song_that_still_loads() {
    let mut set = set("switch-failed");
    set.app.update_preferences(|p| p.return_on_stop = true);
    set.app.seek(30_000.0);
    set.hold_song(true);
    set.switch("Normal");
    set.app.playback.return_position = 5_000.0;
    let seeks = set.app.playhead_seek_revision();
    std::fs::remove_file(set.path("Aleph-1")).unwrap();
    set.ask("Aleph-1");
    wait(&mut set.app);
    assert!(set.app.take_error().is_some() && set.is_open("Normal"));
    assert!(set.app.is_song_loading(), "the song of the difficulty that stays is not given up");
    set.stays_at(30_000.0);
    set.song_arrives();
    assert!(set.app.playback.song.is_some());
    set.stays_at(30_000.0);
    assert_eq!(set.app.playhead_seek_revision(), seeks);
    // What failed is over: an ordinary open of another difficulty starts at its beginning.
    let next = set.path("Hitsounds");
    open(&mut set.app, next);
    assert_eq!(set.app.position_ms(), 0.0);
}

#[test]
fn save_and_discard_go_on_with_the_switch_and_cancel_ends_it() {
    let mut set = set("switch-prompt");
    set.app.seek(30_000.0);
    set.draw();
    set.ask("Normal");
    assert!(set.app.has_pending_open() && !set.app.is_busy());
    set.app.clear_pending_open();
    assert!(set.is_open("Hitsounds"));
    assert_eq!(set.app.position_ms(), 30_000.0);

    set.ask("Normal");
    // The timeline can still move behind the question.
    set.app.note_switch_view(27_000.0, 0.5);
    set.app.discard_and_open();
    set.opened("Normal");
    assert_eq!((set.app.position_ms(), set.view()), (30_000.0, (27_000.0, 0.5)));

    set.song_arrives();
    set.draw();
    set.ask("Aleph-1");
    set.app.save();
    until(&mut set.app, "the Save and the switch", |app| !app.is_busy() && !app.has_pending_open());
    set.opened("Aleph-1");
    set.song_arrives();
    set.stays_at(30_000.0);

    set.draw();
    set.ask("Hitsounds");
    set.app.clear_pending_open();
    let next = set.path("Hitsounds");
    set.app.request_open(next);
    set.app.discard_and_open();
    set.opened("Hitsounds");
    assert_eq!(set.app.position_ms(), 0.0, "a cancelled switch says nothing about a later open");
}

#[test]
fn a_switch_that_waits_for_the_export_after_a_save_keeps_the_passage() {
    let mut set = set("switch-export-on-save");
    set.app.set_export_on_save(true);
    set.app.seek(30_000.0);
    set.draw();
    set.ask("Normal");
    set.app.save();
    until(&mut set.app, "the Save, its export and the switch", |app| !app.is_busy() && !app.exports_after_save() && !app.has_pending_open());
    set.opened("Normal");
    set.song_arrives();
    set.stays_at(30_000.0);

    // Asked for while the export of an earlier Save still runs. The switch in the Save menu is kept per map.
    set.app.set_export_on_save(true);
    set.draw();
    set.app.save();
    until(&mut set.app, "the export", |app| app.exports_after_save());
    set.ask("Aleph-1");
    until(&mut set.app, "the export and the switch", |app| !app.is_busy() && !app.exports_after_save());
    set.opened("Aleph-1");
    set.song_arrives();
    set.stays_at(30_000.0);
}

#[test]
fn what_the_mapper_does_meanwhile_wins() {
    let mut set = set("switch-override");
    set.app.seek(30_000.0);
    set.ask("Normal");
    assert!(set.app.is_busy());
    set.app.seek(40_000.0);
    set.app.note_switch_view(39_000.0, 0.5);
    set.hold_song(true);
    set.opened("Normal");
    assert_eq!((set.app.position_ms(), set.view()), (40_000.0, (39_000.0, 0.5)));

    set.app.seek(50_000.0);
    set.app.set_viewport(48_000.0, 0.7, 30.0);
    set.song_arrives();
    assert_eq!((set.app.position_ms(), set.view()), (50_000.0, (48_000.0, 0.7)));
}

#[test]
fn another_song_starts_at_its_beginning_and_a_shorter_or_broken_one_ends_the_passage() {
    let mut other = set("switch-other-song");
    other.app.seek(30_000.0);
    other.switch("Other");
    assert_eq!(other.app.position_ms(), 0.0);
    assert_ne!(other.view(), VIEW);
    other.song_arrives();
    other.app.seek(30_000.0);
    let next = other.path("Hitsounds");
    open(&mut other.app, next);
    assert_eq!(other.app.position_ms(), 0.0, "an ordinary open starts at the beginning");
    other.song_arrives();
    assert_eq!(other.app.position_ms(), 0.0);

    let mut shorter = set("switch-shorter");
    shorter.app.seek(60_000.0);
    std::fs::write(shorter.scratch.path("mapset/song.wav"), song(20)).unwrap();
    shorter.hold_song(true);
    shorter.switch("Normal");
    shorter.stays_at(60_000.0);
    shorter.song_arrives();
    assert_eq!(shorter.app.position_ms(), 20_000.0);

    std::fs::write(shorter.scratch.path("mapset/song.wav"), b"no song").unwrap();
    shorter.hold_song(true);
    shorter.switch("Aleph-1");
    shorter.song_arrives();
    assert!(shorter.app.playback.song.is_none());
    assert_eq!(shorter.app.position_ms(), shorter.app.duration_ms());
}

#[test]
fn only_the_passage_comes_along() {
    let mut set = set("switch-only-passage");
    set.app.seek(30_000.0);
    set.app.set_row_height(55.0);
    set.app.set_speed(0.5);
    let lane = set.app.document().unwrap().composer.lanes[0].clone();
    set.app.mute(lane.clone());
    set.app.set_lane_gain(lane, 0.4);
    set.app.set_locators(5_000.0, 9_000.0, true);
    set.draw();
    set.app.save();
    wait(&mut set.app);
    set.switch("Normal");
    set.song_arrives();
    set.stays_at(30_000.0);
    let app = &set.app;
    assert_eq!((app.row_height(), app.playback.playback_speed, app.cycle_enabled()), (30.0, 1.0, false));
    assert!(app.playback.muted.is_empty() && app.playback.lane_gains.is_empty());
    assert_eq!((app.locator_left(), app.locator_right()), (0.0, 70_000.0));
    assert!(!app.is_dirty() && !app.document().unwrap().composer.history.can_undo());
    assert_eq!(app.document().unwrap().composer.hitsounds().moments()[0].volume(), 100);
}

#[test]
fn a_switch_to_a_difficulty_with_unsaved_work_handles_cancel_continue_and_drop() {
    let mut set = set("switch-unsaved-copy");
    let make_copy = |set: &Set, version: &str, vol: i32| {
        let mut other = Application::headless_with_projects(set.scratch.path("data"));
        open(&mut other, set.path(version));
        other.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), vol));
        other.autosave_recovery_now();
        drop(other);
    };
    make_copy(&set, "Normal", 42);
    make_copy(&set, "Aleph-1", 43);

    // Cancel clears the pending switch so a later ordinary open starts at the beginning.
    set.app.seek(30_000.0);
    set.ask("Normal");
    wait(&mut set.app);
    assert!(set.app.project_question().is_some() && set.is_open("Hitsounds"));
    set.app.answer_project_question(None);
    assert!(set.app.project_question().is_none() && set.is_open("Hitsounds"));
    assert!(set.app.doc_session.switch.is_none(), "cancel must clear the pending switch");
    let normal = set.path("Normal");
    set.app.request_open(normal);
    wait(&mut set.app);
    assert!(set.app.project_question().is_some());
    set.app.answer_project_question(Some(false));
    set.opened("Normal");
    assert_eq!(set.app.position_ms(), 0.0, "a cancelled switch must not leak into a later ordinary open");

    // Continue keeps the passage and the song that is loading.
    let hitsounds = set.path("Hitsounds");
    open(&mut set.app, hitsounds);
    set.song_arrives();
    set.app.seek(30_000.0);
    set.hold_song(true);
    set.ask("Aleph-1");
    wait(&mut set.app);
    assert!(set.app.project_question().is_some());
    set.app.answer_project_question(Some(true));
    set.opened("Aleph-1");
    assert!(set.app.has_dirty_beatmap());
    assert_eq!(set.app.document().unwrap().composer.hitsounds().moments()[0].volume(), 43);
    assert!(set.app.is_song_loading(), "continuing a switch keeps the loading song");
    set.stays_at(30_000.0);
    set.song_arrives();
    set.stays_at(30_000.0);

    // Drop it archives the copy and keeps the passage (also after discarding dirty edits on Aleph-1).
    make_copy(&set, "Normal", 44);
    set.app.seek(30_000.0);
    set.hold_song(true);
    set.ask("Normal");
    assert!(set.app.has_pending_open());
    set.app.discard_and_open();
    wait(&mut set.app);
    assert!(set.app.project_question().is_some());
    set.app.answer_project_question(Some(false));
    set.opened("Normal");
    assert!(!set.app.has_dirty_beatmap());
    set.stays_at(30_000.0);
    set.song_arrives();
    set.stays_at(30_000.0);
}
