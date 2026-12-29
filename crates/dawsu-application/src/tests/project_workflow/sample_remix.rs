//! A snare is made louder, or replaced, after mixes with it were saved on different days (owner,
//! 2026-12-29): every mix with it is made again from the new sound, the old mix files leave the
//! mapset, and nothing else changes. The hits themselves are never touched after the reopen.

use super::drum_round_trip::voices;
use super::osu_saved::files_in;
use super::silent_normal::{export, to};
use super::*;
use dawsu_hitsounding::{LaneSource, MomentId};
use dawsu_sample_editor::SampleEditRecipe;
use std::collections::BTreeMap;
use std::fs;

pub(super) const HEAD: &str =
    "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:NAME\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n";
/// Every tone peaks at 0.2 and has whole cycles in its 100 ms, so each is measured apart in a mix.
pub(super) const PEAK: f32 = 0.2;
pub(super) const SNARE: f32 = 1000.0;
pub(super) const KICK: f32 = 440.0;
pub(super) const CLACK: f32 = 2500.0;
pub(super) const NEW_SNARE: f32 = 600.0;
const TONES: [f32; 4] = [SNARE, KICK, CLACK, NEW_SNARE];
/// Snare with Kick, Snare with Clack (saved a session later), Kick with Clack, and Snare alone.
pub(super) const FIRST: i64 = 1000;
pub(super) const LATER: i64 = 1500;
pub(super) const CONTROL: i64 = 2000;
pub(super) const ALONE: i64 = 2500;
pub(super) const TIMES: [i64; 4] = [FIRST, LATER, CONTROL, ALONE];
pub(super) const SIX_DB: f32 = 1.995_262_3;

pub(super) fn tone(hz: f32) -> Vec<u8> {
    let samples: Vec<f32> = (0..4410).map(|i| (std::f32::consts::TAU * hz * i as f32 / 44_100.0).sin() * PEAK).collect();
    crate::sample_checks::encode_pcm16_wav(&samples, 44_100, 1).unwrap()
}

fn file(name: &str) -> SampleIdentity {
    SampleIdentity::File(name.into())
}

struct Set {
    scratch: Scratch,
    dir: PathBuf,
    map: PathBuf,
}

/// `[Hard]` with a snare on three circles and a kick on one, saved in two sessions that each added
/// a mix. `Spare.wav` is the mapper's and nothing plays it.
fn set(name: &str, hs: bool) -> Set {
    let scratch = Scratch::new(name);
    let dir = scratch.path("map");
    fs::create_dir(&dir).unwrap();
    let map = dir.join("test [Hard].osu");
    let circles =
        "256,192,1000,1,0,1:0:0:80:Snare.wav\n256,192,1500,1,0,1:0:0:60:Snare.wav\n256,192,2000,1,0,1:0:0:70:Kick.wav\n256,192,2500,1,0,1:0:0:50:Snare.wav\n";
    fs::write(&map, format!("{}{circles}", HEAD.replace("NAME", "Hard"))).unwrap();
    for (name, hz) in [("Snare.wav", SNARE), ("Kick.wav", KICK), ("Clack.wav", CLACK), ("Spare.wav", 3000.0)] {
        fs::write(dir.join(name), tone(hz)).unwrap();
    }
    let set = Set { scratch, dir, map };
    let mut app = set.open();
    app.set_hs_mode(hs);
    draw(&mut app, 0, &[("Snare.wav", 80), ("Kick.wav", 40)]);
    draw(&mut app, 2, &[("Kick.wav", 70), ("Clack.wav", 30)]);
    set.save(&mut app);
    close(app);
    let mut app = set.open();
    draw(&mut app, 1, &[("Snare.wav", 60), ("Clack.wav", 45)]);
    set.save(&mut app);
    close(app);
    set
}

fn draw(app: &mut Application, moment: usize, layers: &[(&str, i32)]) {
    let volume = layers.iter().map(|(_, volume)| *volume).max().unwrap();
    let layers: Vec<_> = layers.iter().map(|(name, volume)| (file(name), *volume)).collect();
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| hits.set_moment_state(MomentId(moment), volume, layers));
}

pub(super) fn close(mut app: Application) {
    app.save_session().unwrap();
    app.close_document();
    assert!(app.document().is_none() && app.shell.error.is_none(), "{:?}", app.shell.error);
}

impl Set {
    fn open(&self) -> Application {
        let mut app = Application::headless_with_projects(self.scratch.path("data"));
        open(&mut app, self.map.clone());
        until(&mut app, "the map", |app| !app.is_busy());
        app
    }

    fn save(&self, app: &mut Application) {
        save_through_summary(app, self.scratch.path("backups"));
        until(app, "the cleanup", |app| !app.is_busy());
        assert!(!app.is_dirty() && app.shell.error.is_none(), "{:?}", app.shell.error);
    }

    /// `map` as somebody without dawsu!'s records has it: only the `.osu` and the sound files.
    fn as_osu_reads(&self, map: &Path) -> Application {
        let mut app = Application::headless_with_projects(self.scratch.path("reader"));
        open(&mut app, map.to_path_buf());
        app
    }

    /// The one sound file that osu! plays at each time, with its bytes.
    fn played(&self, map: &Path) -> BTreeMap<i64, (String, Vec<u8>)> {
        let app = self.as_osu_reads(map);
        TIMES
            .into_iter()
            .map(|ms| {
                let names = files_at(&app, ms);
                let [name] = names.as_slice() else { panic!("{ms} ms plays {names:?}") };
                (ms, (name.clone(), fs::read(self.dir.join(name)).unwrap()))
            })
            .collect()
    }

    fn in_mapset(&self, bytes: &[u8]) -> bool {
        files_in(&self.dir).iter().any(|(_, on_disk)| on_disk == bytes)
    }

    #[track_caller]
    fn assert_archived(&self, what: &str, bytes: &[u8]) {
        assert!(!self.in_mapset(bytes), "{what} is still in the mapset");
        let removed = self.scratch.path("data").join("removed-samples");
        assert!(removed.is_dir() && files_in(&removed).iter().any(|(_, kept)| kept == bytes), "{what} is not kept in removed-samples");
    }

    #[track_caller]
    fn assert_mappers_files_stay(&self) {
        for (name, hz) in [("Snare.wav", SNARE), ("Kick.wav", KICK), ("Clack.wav", CLACK), ("Spare.wav", 3000.0)] {
            assert_eq!(fs::read(self.dir.join(name)).unwrap(), tone(hz), "{name}");
        }
    }
}

/// The sound files on the hits at `ms`.
pub(super) fn files_at(app: &Application, ms: i64) -> Vec<String> {
    let hits = app.document().unwrap().composer.hitsounds();
    let lanes = hits.moments().iter().filter(|m| m.time().ms() as i64 == ms).flat_map(|m| m.hits());
    lanes
        .filter_map(|lane| match &hits.lane(lane)?.source {
            LaneSource::File(name) => Some(name.clone()),
            LaneSource::Skin => None,
        })
        .collect()
}

/// How loud each of [`TONES`] is at `ms`: in the sound of every hit, times its volume. It leaves out
/// that osu!stable turns every hitnormal down to 80 %, a named file not.
pub(super) fn heard_at(app: &Application, ms: i64) -> [f32; 4] {
    let hits = app.document().unwrap().composer.hitsounds();
    TONES.map(|hz| {
        let moments = hits.moments().iter().filter(|m| m.time().ms() as i64 == ms);
        moments
            .flat_map(|m| m.hits().map(move |lane| (lane, m.hit_volume(lane))))
            .map(|(lane, volume)| {
                let clip = app.clip_for_lane(lane).unwrap_or_else(|| panic!("{lane:?} at {ms} ms has no sound"));
                let rate = f64::from(clip.sample_rate);
                let (mut re, mut im) = (0.0_f64, 0.0_f64);
                for (i, sample) in clip.samples.iter().step_by(clip.channels).enumerate() {
                    let (sin, cos) = (std::f64::consts::TAU * f64::from(hz) * i as f64 / rate).sin_cos();
                    re += f64::from(*sample) * cos;
                    im += f64::from(*sample) * sin;
                }
                (re.hypot(im) * 2.0 / (rate * 0.1)) as f32 * volume as f32 / 100.0
            })
            .sum::<f32>()
    })
}

pub(super) fn heard(app: &Application) -> Vec<(i64, [f32; 4])> {
    TIMES.into_iter().map(|ms| (ms, heard_at(app, ms))).collect()
}

/// The hits as `set` drew them, with the snare at `old` times its first level and `new` of the
/// replacement.
pub(super) fn expected(old: f32, new: f32) -> Vec<(i64, [f32; 4])> {
    let at = |ms, snare: f32, kick: f32, clack: f32| (ms, [snare * old, kick, clack, snare * new].map(|volume| volume * PEAK));
    vec![at(FIRST, 0.8, 0.4, 0.0), at(LATER, 0.6, 0.0, 0.45), at(CONTROL, 0.0, 0.7, 0.3), at(ALONE, 0.5, 0.0, 0.0)]
}

#[track_caller]
pub(super) fn assert_heard(what: &str, app: &Application, expected: &[(i64, [f32; 4])]) {
    let heard = heard(app);
    let close = heard.iter().zip(expected).all(|(a, b)| a.0 == b.0 && a.1.iter().zip(b.1).all(|(a, b)| (a - b).abs() < 0.004));
    assert!(close, "{what} plays (Snare, Kick, Clack, new Snare)\n{heard:?}\ninstead of\n{expected:?}");
}

/// The row of the snare, by the hit that plays it alone.
fn snare_row(app: &Application) -> usize {
    let composer = &app.document().unwrap().composer;
    let moment = composer.hitsounds().moments().iter().find(|m| m.time().ms() as i64 == ALONE).unwrap();
    let lane = moment.hits().next().unwrap();
    composer.lanes.iter().position(|row| row == lane).unwrap()
}

/// Sample Editor: open the snare's lane, 6 dB louder, Bounce & Replace.
pub(super) fn louder(app: &mut Application) {
    app.open_sample_editor_for_lane(snare_row(app)).unwrap();
    let rendered = |app: &mut Application| app.sample_editor_snapshot().is_some_and(|editor| !editor.rendering && editor.metrics.is_some());
    poll_until(app, "the sample", rendered);
    app.sample_editor_set_recipe(SampleEditRecipe { gain_db: 6.0, ..Default::default() }, true);
    poll_until(app, "the louder sample", rendered);
    app.sample_editor_bounce_replace_lane(false).unwrap();
    app.close_sample_editor();
}

/// Replace sample on the snare's lane, with a file from outside the mapset.
fn replaced(set: &Set, app: &mut Application) {
    let source = set.scratch.path("Other snare.wav");
    fs::write(&source, tone(NEW_SNARE)).unwrap();
    app.editor_view.active_lane = snare_row(app);
    let document = app.document().unwrap();
    let (map, lane) = (document.path.clone(), document.composer.lanes[app.editor_view.active_lane].clone());
    app.replace_lane_sample(&map, &lane, &source).unwrap();
}

/// Changes the snare in a new session and saves once. Everything the owner asked for is checked on
/// the files, then again after an unchanged Save and a reopen.
fn every_mix_follows(name: &str, hs: bool, change: impl Fn(&Set, &mut Application), after: &[(i64, [f32; 4])]) {
    let set = set(name, hs);
    let old = set.played(&set.map);
    for ms in [FIRST, LATER, CONTROL] {
        assert!(!["Snare.wav", "Kick.wav", "Clack.wav"].contains(&old[&ms].0.as_str()), "{ms} ms plays a mix, not {}", old[&ms].0);
    }
    assert_heard("osu! before", &set.as_osu_reads(&set.map), &expected(1.0, 0.0));

    let mut app = set.open();
    assert_eq!(app.document().unwrap().hs_mode, hs);
    assert_heard("dawsu! after the reopen", &app, &expected(1.0, 0.0));
    let layers: Vec<_> = voices(&app).into_iter().map(|(ms, _, volume)| (ms, volume)).collect();
    change(&set, &mut app);
    assert_heard("dawsu! after the change", &app, after);
    let drawn = voices(&app);
    let mut same: Vec<_> = drawn.iter().map(|(ms, _, volume)| (*ms, *volume)).collect();
    let mut before = layers;
    before.sort_unstable();
    same.sort_unstable();
    assert_eq!(same, before, "the change moves no hit and no volume");
    assert!(app.is_dirty(), "there is something to save");
    set.save(&mut app);

    assert_heard("osu! after the Save", &set.as_osu_reads(&set.map), after);
    let new = set.played(&set.map);
    set.assert_archived("the mix of the first session", &old[&FIRST].1);
    set.assert_archived("the mix of the second session", &old[&LATER].1);
    assert_eq!(new[&CONTROL], old[&CONTROL], "the mix without the snare keeps its file");
    set.assert_mappers_files_stay();
    // The mapper's four, the new snare and three mixes: no leftover of any kind.
    let sounds: Vec<_> = files_in(&set.dir).into_iter().map(|(path, _)| path).filter(|path| path != &set.map).collect();
    assert_eq!(sounds.len(), 8, "{sounds:?}");

    let files = files_in(&set.dir);
    set.save(&mut app);
    assert!(files == files_in(&set.dir), "an unchanged Save changes no file");
    close(app);
    let mut app = set.open();
    assert_eq!(voices(&app), drawn, "every layer is still its own hit on its own lane");
    assert_heard("dawsu! after the next reopen", &app, after);
    set.save(&mut app);
    close(app);
    assert!(files == files_in(&set.dir), "a reopen with an unchanged Save changes no file");
}

#[test]
fn a_louder_snare_is_in_every_saved_mix_of_a_gameplay_difficulty() {
    every_mix_follows("remix-louder", false, |_, app| louder(app), &expected(SIX_DB, 0.0));
}

#[test]
fn a_louder_snare_is_in_every_saved_mix_of_a_hitsound_difficulty() {
    every_mix_follows("remix-louder-hs", true, |_, app| louder(app), &expected(SIX_DB, 0.0));
}

#[test]
fn a_replaced_snare_is_in_every_saved_mix_of_a_gameplay_difficulty() {
    every_mix_follows("remix-replaced", false, replaced, &expected(0.0, 1.0));
}

#[test]
fn a_replaced_snare_is_in_every_saved_mix_of_a_hitsound_difficulty() {
    every_mix_follows("remix-replaced-hs", true, replaced, &expected(0.0, 1.0));
}

/// Louder twice in one session: the first version stays for Undo until the map closes, then goes.
/// The mixes made from it go at the second Save.
#[test]
fn a_version_in_between_leaves_when_the_map_closes() {
    let set = set("remix-twice", false);
    let mut app = set.open();
    louder(&mut app);
    set.save(&mut app);
    let between = set.played(&set.map);
    louder(&mut app);
    set.save(&mut app);
    let twice = expected(SIX_DB * SIX_DB, 0.0);
    assert_heard("osu! after the second Save", &set.as_osu_reads(&set.map), &twice);
    set.assert_archived("the mix in between at 1000 ms", &between[&FIRST].1);
    set.assert_archived("the mix in between at 1500 ms", &between[&LATER].1);
    assert!(set.in_mapset(&between[&ALONE].1), "Undo can still play the first version");
    close(app);
    set.assert_archived("the first louder snare", &between[&ALONE].1);
    set.assert_mappers_files_stay();
    assert_heard("dawsu! after the reopen", &set.open(), &twice);
}

/// Another difficulty that plays an old mix keeps it: a Save writes only the open difficulty, so
/// that one goes on playing the old snare, never silence.
#[test]
fn an_old_mix_that_another_difficulty_plays_stays() {
    let set = set("remix-sibling", false);
    let old = set.played(&set.map);
    let text = fs::read_to_string(&set.map).unwrap().replace("Version:Hard", "Version:Easy");
    let easy: String =
        text.lines().filter(|line| ![",1500,1,", ",2000,1,", ",2500,1,"].iter().any(|at| line.contains(*at))).flat_map(|line| [line, "\n"]).collect();
    let sibling = set.dir.join("test [Easy].osu");
    fs::write(&sibling, &easy).unwrap();

    let mut app = set.open();
    louder(&mut app);
    set.save(&mut app);
    assert_heard("osu! after the Save", &set.as_osu_reads(&set.map), &expected(SIX_DB, 0.0));
    assert_eq!(fs::read(set.dir.join(&old[&FIRST].0)).unwrap(), old[&FIRST].1, "[Easy] plays it");
    set.assert_archived("the mix that only [Hard] played", &old[&LATER].1);
    close(app);
    assert_eq!(fs::read_to_string(&sibling).unwrap(), easy);
    assert_eq!(fs::read(set.dir.join(&old[&FIRST].0)).unwrap(), old[&FIRST].1, "[Easy] plays it after the close too");
    let reader = set.as_osu_reads(&sibling);
    assert_eq!(files_at(&reader, FIRST), [old[&FIRST].0.clone()]);
    assert_eq!(heard(&reader)[0].0, FIRST);
    assert!((heard(&reader)[0].1[0] - 0.8 * PEAK).abs() < 0.004, "{:?}", heard(&reader)[0]);
}

/// Export writes the chosen difficulties. After the snare changed, the next Export re-makes their
/// mixes and archives the ones they played; until then they keep the old ones.
fn exported_mixes_follow(name: &str, hs: bool) {
    let set = set(name, hs);
    let target = set.dir.join("test [Insane].osu");
    let circles: String = TIMES.iter().map(|ms| format!("256,192,{ms},1,0,0:0:0:0:\n")).collect();
    fs::write(&target, format!("{}{circles}", HEAD.replace("NAME", "Insane"))).unwrap();
    let left_out = set.dir.join("test [Easy].osu");
    fs::write(&left_out, format!("{}{circles}", HEAD.replace("NAME", "Easy"))).unwrap();
    let easy = fs::read(&left_out).unwrap();
    let export = |app: &mut Application| {
        export(app, &set.scratch, to(&[&target])).unwrap();
        until(app, "the cleanup", |app| !app.is_busy());
        let status = app.export_status();
        assert!(status.cleanup.is_none_or(|report| report.error.is_none()), "{:?}", status.cleanup);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    };

    let mut app = set.open();
    export(&mut app);
    close(app);
    let (old, old_source) = (set.played(&target), set.played(&set.map));
    assert_heard("the target before", &set.as_osu_reads(&target), &expected(1.0, 0.0));

    let mut app = set.open();
    louder(&mut app);
    set.save(&mut app);
    assert_eq!(set.played(&target), old, "until the next Export the target keeps its files");
    export(&mut app);

    let after = expected(SIX_DB, 0.0);
    assert_heard("the target after", &set.as_osu_reads(&target), &after);
    assert_heard("the source after", &set.as_osu_reads(&set.map), &after);
    for ms in [FIRST, LATER] {
        set.assert_archived("a mix of the first Export", &old[&ms].1);
        set.assert_archived("a mix of the first Save", &old_source[&ms].1);
    }
    assert_eq!(set.played(&target)[&CONTROL], old[&CONTROL], "the target's mix without the snare keeps its file");
    assert_eq!(set.played(&set.map)[&CONTROL], old_source[&CONTROL], "and so does the source's");
    set.assert_mappers_files_stay();

    let files = files_in(&set.dir);
    export(&mut app);
    assert!(files == files_in(&set.dir), "an unchanged Export changes no file");
    close(app);
    assert!(files == files_in(&set.dir), "closing changes no file");
    assert_eq!(fs::read(&left_out).unwrap(), easy, "a difficulty that was not chosen is not written");
}

#[test]
fn an_export_re_makes_the_mixes_of_the_chosen_difficulty() {
    exported_mixes_follow("remix-export", false);
}

#[test]
fn an_export_from_a_hitsound_difficulty_re_makes_the_mixes_of_the_chosen_difficulty() {
    exported_mixes_follow("remix-export-hs", true);
}
