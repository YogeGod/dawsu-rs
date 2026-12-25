//! The Silent hitnormals switch beside Save (owner, 2026-12-22): on, a hit drawn without a hitnormal
//! gets a blank one; off, the skin's plays under it. Flipping it rewrites those hits and no others.

use super::*;
use dawsu_foundation::SongTime;
use dawsu_hitsounding::MomentId;
use std::fs;

const MAP: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Soft\n[Metadata]\nVersion:Hard\n[Difficulty]\nSliderMultiplier:1\n[TimingPoints]\n0,500,4,2,0,80,1,0\n[HitObjects]\n";
const OBJECTS: &str = "186,85,1000,1,0,0:0:0:0:\n256,192,2000,2,0,L|356:192,1,100,0|0,0:0|0:0,0:0:0:0:\n256,192,4000,1,8,0:0:0:0:\n256,192,5000,1,0,0:0:0:0:\n";

struct Map {
    scratch: Scratch,
    dir: PathBuf,
    path: PathBuf,
    clap: SampleIdentity,
}

fn map(name: &str) -> Map {
    map_with(name, &format!("{MAP}{OBJECTS}"))
}

fn map_with(name: &str, text: &str) -> Map {
    let scratch = Scratch::new(name);
    let dir = scratch.path("map");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("test [Hard].osu");
    fs::write(&path, text).unwrap();
    wav(&dir.join("drum-hitclap5.wav"), 4096);
    let clap = dawsu_hitsounding::rules::read_sample_file_name("drum-hitclap5.wav").unwrap();
    Map { scratch, dir, path, clap }
}

impl Map {
    fn open(&self, silent: bool) -> Application {
        let mut app = Application::headless_with_projects(self.scratch.path("data"));
        app.set_silent_hitnormals(silent);
        open(&mut app, self.path.clone());
        app
    }

    /// The clap alone on the first circle and on the slider's end.
    fn draw(&self, app: &mut Application) {
        self.draw_at(app, &[1000.0, 2500.0]);
    }

    fn draw_at(&self, app: &mut Application, times: &[f64]) {
        app.doc_session.document.as_mut().unwrap().composer.apply("Claps", |hits| {
            for time in times {
                let id = hits.moments().iter().position(|m| m.time().ms() == *time).unwrap();
                hits.set_moment_state(MomentId(id), 80, [(self.clap.clone(), 80)]);
            }
        });
    }

    fn save(&self, app: &mut Application) -> String {
        save_through_summary(app, self.scratch.path("backups"));
        assert!(app.output_problems().is_empty(), "{:?}", app.output_problems().first().map(|problem| &problem.message));
        assert!(!app.is_dirty());
        fs::read_to_string(&self.path).unwrap()
    }

    fn blanks(&self) -> usize {
        fs::read_dir(&self.dir).unwrap().flatten().filter(|e| fs::read(e.path()).unwrap() == crate::STANDARD_SILENT_WAV).count()
    }

    /// The hitnormals osu! plays that are heard, and the drawn claps. The slider itself has a
    /// hitnormal of its own in this list, next to those of its two ends.
    fn plays(&self) -> (usize, usize) {
        let plays = super::silent_normal::osu_plays(&self.path);
        (
            plays.iter().filter(|name| name.starts_with("skin") && name.contains("hitnormal")).count(),
            plays.iter().filter(|name| name.starts_with("drum-hitclap")).count(),
        )
    }

    /// How many hitnormals of `set` osu! plays from the skin.
    fn skin_hitnormals(&self, set: &str) -> usize {
        super::silent_normal::osu_plays(&self.path).iter().filter(|name| name.starts_with(&format!("skin {set}-hitnormal"))).count()
    }
}

/// The objects' lines, without the time and place.
fn changed_lines(before: &str, after: &str) -> Vec<String> {
    after.lines().filter(|line| !before.lines().any(|old| old == *line)).map(str::to_owned).collect()
}

#[test]
fn the_switch_decides_what_plays_under_a_hit_drawn_alone() {
    let map = map("silent-switch");
    let mut app = map.open(false);
    map.draw(&mut app);
    map.save(&mut app);
    // Off: every hit has the skin's hitnormal, as before silent hitnormals.
    assert_eq!((map.plays(), map.blanks()), ((6, 2), 0));
    assert_eq!(app.shell.status, "Saved with backup. Added 2 green lines so every hit plays as drawn.");

    app.set_silent_hitnormals(true);
    assert!(app.is_dirty(), "the next Save writes the two hits another way");
    map.save(&mut app);
    assert_eq!((map.plays(), map.blanks()), ((4, 2), 1));
    assert!(app.shell.status.starts_with("Saved with backup. 2 hits play alone, with a silent hitnormal."), "{}", app.shell.status);
}

/// Also for objects with a sample set of their own: off, they get the hitnormal of that set back.
#[test]
fn on_off_and_on_again_gives_the_same_file() {
    let own_set = OBJECTS.replacen("0:0:0:0:", "3:0:0:0:", 1).replace("|0,0:0|0:0,", "|0,0:0|3:0,");
    for (reopen, objects, drums) in [(false, OBJECTS, 0), (true, OBJECTS, 0), (false, own_set.as_str(), 2), (true, own_set.as_str(), 2)] {
        let map = map_with("silent-switch-same", &format!("{MAP}{objects}"));
        let mut app = map.open(true);
        map.draw(&mut app);
        let on = map.save(&mut app);
        let next = |app: Application, silent: bool| {
            if reopen {
                drop(app);
                let mut app = map.open(!silent);
                app.set_silent_hitnormals(silent);
                app
            } else {
                let mut app = app;
                app.set_silent_hitnormals(silent);
                app
            }
        };
        let mut app = next(app, false);
        assert!(app.is_dirty());
        let off = map.save(&mut app);
        assert_eq!((map.plays(), map.blanks()), ((6, 2), 0), "reopen {reopen}: {off}");
        assert_eq!(map.skin_hitnormals("drum"), drums, "reopen {reopen}: {off}");
        let mut app = next(app, true);
        assert_eq!(map.save(&mut app), on, "reopen {reopen}");
        assert_eq!((map.plays(), map.blanks()), ((4, 2), 1));
        // The drawn hits are the same all the time.
        let app = map.open(true);
        let hits = app.document().unwrap().composer.hitsounds();
        assert_eq!(hits.moments().iter().filter(|m| m.hits().eq([&map.clap])).count(), 2);
    }
}

/// Opened with the switch the other way than it was saved with: nothing is unsaved, and Ctrl+S
/// writes the hits as the switch says.
#[test]
fn a_difficulty_saved_the_other_way_follows_the_switch_at_the_next_save() {
    let map = map("silent-switch-other");
    let mut app = map.open(true);
    map.draw(&mut app);
    let on = map.save(&mut app);
    drop(app);
    let mut app = map.open(false);
    assert!(!app.is_dirty());
    let off = map.save(&mut app);
    assert_eq!(map.plays(), (6, 2));
    let lines = changed_lines(&on, &off);
    assert!(!lines.is_empty() && lines.iter().all(|line| !line.starts_with("256,192,4000,") && !line.starts_with("256,192,5000,")), "{lines:?}");
}

#[test]
fn flipping_the_switch_back_leaves_nothing_unsaved() {
    let map = map("silent-switch-back");
    let mut app = map.open(true);
    map.draw(&mut app);
    map.save(&mut app);
    app.set_silent_hitnormals(false);
    assert!(app.is_dirty());
    app.set_silent_hitnormals(true);
    assert!(!app.is_dirty());
}

/// The switch is kept with the preferences, so a recovery copy would hold nothing new, and one taken
/// after a flipped Save brings back the drawn hits and saves the same way.
#[test]
fn recovery_copies_follow_edits_and_not_the_switch() {
    let map = map("silent-switch-recovery");
    let mut app = map.open(true);
    map.draw(&mut app);
    map.save(&mut app);
    app.set_silent_hitnormals(false);
    app.autosave_recovery_now();
    assert_eq!(app.recovery.autosave_id, None, "nothing was drawn since the Save");
    let off = map.save(&mut app);

    app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |hits| hits.set_volume(MomentId(3), 33));
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let mut restored = Application::create(app.shell.preferences.clone(), false, None, None, false, app.shell.data_root.clone());
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    drop(app);
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    let hits = restored.document().unwrap().composer.hitsounds();
    assert_eq!(hits.moments().iter().filter(|m| m.hits().eq([&map.clap])).count(), 2);
    let edited = map.save(&mut restored);
    assert_eq!((map.plays(), changed_lines(&off, &edited).len()), ((6, 2), 1), "{edited}");
}

/// The first Save after a reopen adds green lines, so an object is on another line of the file now
/// than when it was opened. Its hitnormal is still that of its own timing line.
#[test]
fn green_lines_added_since_the_difficulty_was_opened_change_no_hitnormal() {
    // A skin hitnormal at the clap's number takes the soft name, so the blanks are normal ones.
    let map = map_with("silent-switch-lines", &format!("{MAP}{OBJECTS}186,85,7000,1,0,2:0:5:0:\n"));
    let mut app = map.open(true);
    map.draw_at(&mut app, &[1000.0]);
    map.save(&mut app);
    drop(app);
    let mut app = map.open(true);
    map.draw_at(&mut app, &[2500.0]);
    map.save(&mut app);
    assert!(app.shell.status.contains("Added 2 green lines"), "{}", app.shell.status);
    assert_eq!((map.skin_hitnormals("soft"), map.blanks()), (5, 1));
    app.set_silent_hitnormals(false);
    let off = map.save(&mut app);
    assert_eq!((map.skin_hitnormals("soft"), map.skin_hitnormals("normal"), map.blanks()), (7, 0, 0), "{off}");
}

/// Hits with a hitnormal, and hits with only the skin's additions, are not the switch's.
#[test]
fn the_switch_leaves_every_other_hit_alone() {
    let map = map("silent-switch-others");
    let mut app = map.open(true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Both", |hits| {
        hits.add_hit(MomentId(0), map.clap.clone());
        hits.set_moment_state(MomentId(3), 80, [(skin(SampleSet::Drum, Hitsound::Whistle), 80)]);
    });
    let on = map.save(&mut app);
    app.set_silent_hitnormals(false);
    assert!(!app.is_dirty());
    assert_eq!(map.save(&mut app), on);
    assert_eq!(map.blanks(), 0);
}

/// Drums mode: loose hits become circles, one of them drawn after the switch was flipped.
#[test]
fn a_new_hit_in_hitsounds_mode_follows_the_switch_with_the_earlier_ones() {
    let map = map("silent-switch-hs");
    let mut app = map.open(true);
    let place = |app: &mut Application, ms: f64| {
        let document = app.doc_session.document.as_mut().unwrap();
        document.hs_mode = true;
        document.composer.apply("Clap", |hits| {
            let moment = hits.add_moment(SongTime::from_ms(ms), 80);
            hits.add_hit(moment, map.clap.clone());
        });
    };
    place(&mut app, 6000.0);
    map.save(&mut app);
    assert_eq!((map.plays(), map.blanks()), ((6, 1), 1));
    drop(app);
    let mut app = map.open(true);
    app.set_silent_hitnormals(false);
    place(&mut app, 7000.0);
    map.save(&mut app);
    assert_eq!((map.plays(), map.blanks()), ((8, 2), 0));
    app.set_silent_hitnormals(true);
    let on = map.save(&mut app);
    assert_eq!((map.plays(), map.blanks()), ((6, 2), 1));
    drop(app);
    let mut app = map.open(true);
    assert_eq!(map.save(&mut app), on);
}

#[test]
fn an_old_preference_file_has_the_switch_on() {
    let mut json = serde_json::to_value(Preferences::default()).unwrap();
    json.as_object_mut().unwrap().remove("silent_hitnormals").unwrap();
    assert!(serde_json::from_value::<Preferences>(json).unwrap().silent_hitnormals);
}

/// Export follows the switch on every map. The choice kept with the map is used only when it is off.
#[test]
fn export_follows_the_switch_and_keeps_the_choice_of_the_map() {
    use crate::AdditionOnlyNormal::{Difficulty, Silent, SkinDrum};
    let map = map("silent-switch-export");
    let other = map.dir.join("test [Other].osu");
    fs::write(&other, format!("{}186,85,1000,1,0,0:0:0:0:\n", MAP.replace("Version:Hard", "Version:Other"))).unwrap();
    let mut app = map.open(false);
    map.draw(&mut app);
    map.save(&mut app);
    let preview = |app: &mut Application, choice| {
        let targets = app.export_targets();
        app.request_export_preview(crate::ExportOptions { targets, addition_only_normal: choice, ..Default::default() }).unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.export_status().running || app.export_status().waiting {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.export_status().error, None);
        app.export_status().preview.unwrap().options.addition_only_normal
    };
    let kept = |app: &Application| app.document().unwrap().export_choices().unwrap().addition_only_normal;
    assert_eq!((preview(&mut app, SkinDrum), kept(&app)), (SkinDrum, SkinDrum));
    assert!(!app.export_status().stale);

    app.set_silent_hitnormals(true);
    assert_eq!(app.export_status().stale_reason, Some(crate::Stale::SilentHitnormals));
    assert_eq!((preview(&mut app, Silent), kept(&app)), (Silent, SkinDrum), "the map keeps its own choice");
    app.set_silent_hitnormals(false);
    assert!(app.export_status().stale);
    assert_eq!(preview(&mut app, Silent), Difficulty, "a map without another choice plays its own hitnormal");
}

/// A blank hitnormal has the set of its object, or another one when that name was in use. Both ways
/// the object gets back the hitnormal it had before the first Export.
#[test]
fn export_without_the_switch_gives_back_the_difficulty_s_own_hitnormal() {
    let cases = [
        (["0", "0"], false, ["soft", "soft"]),
        (["0", "0"], true, ["normal", "normal"]),
        (["3", "0"], false, ["drum", "soft"]),
        (["1", "0"], false, ["normal", "soft"]),
        (["3", "0"], true, ["drum", "normal"]),
    ];
    for ([first, second], soft_in_use, blanks) in cases {
        let map = map("silent-switch-export-off");
        let other = map.dir.join("test [Other].osu");
        let objects = format!("186,85,1000,1,0,{first}:0:0:0:\n186,85,2500,1,0,{second}:0:0:0:\n");
        fs::write(&other, format!("{}{objects}", MAP.replace("Version:Hard", "Version:Other"))).unwrap();
        if soft_in_use {
            // A third difficulty plays that number's soft hitnormal from the skin.
            fs::write(map.dir.join("third.osu"), format!("{}186,85,7000,1,0,2:0:5:0:\n", MAP.replace("Version:Hard", "Version:Third"))).unwrap();
        }
        let hitnormals = || {
            let mut plays = super::silent_normal::osu_plays(&other);
            plays.retain(|name| name.contains("hitnormal"));
            plays.iter().map(|name| name.replace('5', "")).collect::<Vec<_>>()
        };
        let before = hitnormals();
        let mut app = map.open(true);
        map.draw(&mut app);
        let export = |app: &mut Application, silent| {
            app.set_silent_hitnormals(silent);
            map.save(app);
            super::silent_normal::export(app, &map.scratch, super::silent_normal::to(&[&other])).unwrap();
            fs::read_to_string(&other).unwrap()
        };
        let on = export(&mut app, true);
        assert_eq!(hitnormals(), blanks.map(|set| format!("{set}-hitnormal.wav")), "{objects}{on}");
        let off = export(&mut app, false);
        assert_eq!(hitnormals(), before, "{objects}{off}");
        assert_eq!(export(&mut app, true), on, "{objects}");
    }
}

/// The new hitsound difficulty has the open one's timing line, and its hitnormal too, also when the
/// mapset has a blank file for that.
#[test]
fn a_new_hitsound_difficulty_without_the_switch_plays_the_line_s_own_hitnormal() {
    let map = map_with("silent-switch-export-base", &format!("{}{OBJECTS}", MAP.replace("4,2,0,80", "4,2,5,80")));
    fs::write(map.dir.join("soft-hitnormal5.wav"), crate::STANDARD_SILENT_WAV).unwrap();
    let mut app = map.open(false);
    map.draw(&mut app);
    super::silent_normal::export(&mut app, &map.scratch, crate::ExportOptions { base: true, ..super::silent_normal::to(&[]) }).unwrap();
    let made = fs::read_dir(&map.dir).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains("[Hitsounds]")).unwrap();
    let plays = super::silent_normal::osu_plays(&made);
    assert_eq!(plays.iter().filter(|name| name.starts_with("skin soft-hitnormal")).count(), 2, "{plays:?}");
}

/// Copy hitsounds and the new hitsound difficulty follow the switch as Save does.
#[test]
fn copy_and_generate_follow_the_switch() {
    for silent in [true, false] {
        let map = map("silent-switch-copy");
        let other = map.dir.join("test [Other].osu");
        fs::write(&other, format!("{}186,85,1000,1,0,0:0:0:0:\n", MAP.replace("Version:Hard", "Version:Other"))).unwrap();
        let mut app = map.open(silent);
        map.draw(&mut app);
        map.save(&mut app);
        let targets = app.export_targets();
        app.copy_hitsounds(targets, Default::default());
        wait(&mut app);
        app.apply_output();
        wait(&mut app);
        assert_eq!(app.error(), None);
        app.generate();
        wait(&mut app);
        app.apply_output();
        wait(&mut app);
        assert_eq!(app.error(), None);
        let blank =
            |path: &Path| super::silent_normal::osu_plays(path).iter().any(|name| fs::read(map.dir.join(name)).is_ok_and(|b| b == crate::STANDARD_SILENT_WAV));
        let made = fs::read_dir(&map.dir).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains("[Hitsounds]")).unwrap();
        assert_eq!((blank(&other), blank(&made)), (silent, silent), "switch {silent}");
    }
}
