//! Drum sound defaults on the open difficulty's own drum map: the preview, a default for one row,
//! and Apply with everything that belongs to the hits.

use super::drum_row_colors::reopen as open_drums;
use super::*;
use crate::drum_view::{AfterApply, DrumMapAction, DrumView, Kit};
use dawsu_hitsounding::MomentId;
use dawsu_hitsounding::drums::{AUTO_DETECTED_KIT_ID, DrumKind, DrumMap, DrumRow, DrumRowChoices, read_dawsudrum};
use dawsu_hitsounding::model::DrumStrike;

const KIT: &str = "aaaaaaaa-0000-4000-8000-000000000001";

fn row(n: u8, name: &str, lane: Option<&str>) -> DrumRow {
    DrumRow {
        id: format!("bbbbbbbb-0000-4000-8000-0000000000{n:02}"),
        name: name.into(),
        lane: lane.map(str::to_owned),
        slot: None,
        midi_note: Some(38),
        choke_group: None,
        input_note: None,
        midi_channel: None,
        strength: None,
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        piece: None,
        kind: DrumKind::from_name(name),
        color: None,
    }
}

struct Fx {
    scratch: Scratch,
    map: PathBuf,
    app: Application,
    drums: DrumView,
}

/// Everything about one hit.
type HitState = (i32, Option<String>, Option<DrumStrike>);

impl Fx {
    /// A map with circles at 1000, 1500 and 2000 ms, each with osu!'s own normal-hitnormal, and a
    /// drum map with `rows`. `files` are samples of the mapset.
    fn new(name: &str, rows: Vec<DrumRow>, files: &[(&str, i16)]) -> Self {
        let scratch = Scratch::new(name);
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        for (file, value) in files {
            std::fs::write(folder.join(file), wave(*value)).unwrap();
        }
        let map = folder.join("Artist - Test (Mapper) [Hard].osu");
        std::fs::write(&map, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:0:", "256,192,1500,1,0,0:0:0:0:", "256,192,2000,1,0,0:0:0:0:"])).unwrap();
        let (app, drums) = open_drums(&scratch, &map);
        let map = app.document().unwrap().path.clone();
        let mut fx = Self { scratch, map, app, drums };
        fx.use_kit(KIT, "Mine", rows);
        fx
    }

    fn use_kit(&mut self, id: &str, name: &str, rows: Vec<DrumRow>) {
        let preset = DrumMap { id: id.into(), name: name.into(), rows, audio: Vec::new() };
        preset.validate().unwrap();
        self.drums.per_diff.insert(self.map.clone(), Kit { preset, enabled: true, auto_detected: false });
        self.drums.persist_per_diff(&mut self.app);
        self.drums.sync_app(&mut self.app);
    }

    /// Draws a hit of `lane` on the circle at `ms`.
    fn hit(&mut self, lane: &SampleIdentity, ms: f64, volume: i32, drawn_for: Option<(u8, u8)>) {
        let row = |n: u8| self.rows()[usize::from(n)].id.clone();
        let strike = drawn_for.map(|(n, velocity)| DrumStrike { velocity, row_id: Some(row(n)) });
        let composer = &mut self.app.doc_session.document.as_mut().unwrap().composer;
        let at = composer.hitsounds().moments().iter().position(|m| (m.time().ms() - ms).abs() < 1.0).unwrap();
        composer.apply("Draw", |hits| {
            hits.ensure_virtual_lane(lane);
            hits.add_hit_with_volume(MomentId(at), lane.clone(), volume);
            if let Some(strike) = strike {
                assert!(hits.set_strike(MomentId(at), lane, strike));
            }
        });
        if !composer.lanes.contains(lane) {
            composer.lanes.push(lane.clone());
        }
    }

    /// Takes osu!'s normal-hitnormal off the circle at `ms`.
    fn no_normal(&mut self, ms: f64) {
        let normal = skin(SampleSet::Normal, Hitsound::Normal);
        self.app.doc_session.document.as_mut().unwrap().composer.apply("Take off", |hits| {
            let at = hits.moments().iter().position(|m| (m.time().ms() - ms).abs() < 1.0).unwrap();
            hits.remove_hit(MomentId(at), &normal);
        });
    }

    fn rows(&self) -> Vec<DrumRow> {
        self.drums.per_diff[&self.map].preset.rows.clone()
    }

    fn lanes(&self) -> Vec<Option<String>> {
        self.rows().into_iter().map(|r| r.lane).collect()
    }

    fn hits(&self, ms: f64) -> Vec<(SampleIdentity, HitState)> {
        let hits = self.app.document().unwrap().composer.hitsounds();
        let moment = hits.moments().iter().find(|m| (m.time().ms() - ms).abs() < 1.0).unwrap();
        moment.hits().map(|lane| (lane.clone(), (moment.hit_volume(lane), moment.hit_color(lane).map(str::to_owned), moment.strike(lane).cloned()))).collect()
    }

    fn state(&self, ms: f64, lane: &SampleIdentity) -> Option<HitState> {
        self.hits(ms).into_iter().find(|(l, _)| l == lane).map(|(_, state)| state)
    }

    fn all_hits(&self) -> Vec<Vec<(SampleIdentity, HitState)>> {
        [1000., 1500., 2000.].map(|ms| self.hits(ms)).into()
    }

    fn apply(&mut self, replace: bool) -> Result<usize, String> {
        self.drums.apply_defaults_here(&mut self.app, &self.map, replace)
    }

    fn after(&self, replace: bool) -> Vec<AfterApply> {
        self.drums.defaults_preview(&self.app, replace).unwrap().rows.into_iter().map(|r| r.after).collect()
    }

    fn position(&self) -> usize {
        self.app.document().unwrap().composer.history.position()
    }

    fn command(&mut self, command: &str) {
        self.app.command(command);
        self.drums.sync_on_document_open(&mut self.app);
        assert!(self.app.shell.error.is_none(), "{:?}", self.app.shell.error);
    }

    fn save_and_restart(&mut self) {
        save_through_summary(&mut self.app, self.scratch.path("backups"));
        assert!(self.app.shell.error.is_none(), "{:?}", self.app.shell.error);
        self.app = Application::headless();
        (self.app, self.drums) = open_drums(&self.scratch, &self.map);
    }
}

fn kick() -> SampleIdentity {
    skin(SampleSet::Drum, Hitsound::Normal)
}

fn snare() -> SampleIdentity {
    skin(SampleSet::Soft, Hitsound::Clap)
}

fn goes(lane: &str) -> AfterApply {
    AfterApply::GoesTo(lane.into())
}

fn some(lanes: &[&str]) -> Vec<Option<String>> {
    lanes.iter().map(|lane| Some((*lane).to_owned())).collect()
}

/// The Kick plays the Snare's sound and the other way round.
fn swapped(name: &str) -> Fx {
    let mut fx = Fx::new(name, vec![row(1, "Kick", Some("Skin|soft-hitclap")), row(2, "Snare", Some("Skin|drum-hitnormal"))], &[]);
    fx.hit(&snare(), 1000., 31, Some((0, 99)));
    fx.hit(&kick(), 1000., 80, Some((1, 45)));
    fx.hit(&kick(), 1500., 55, None);
    let hits = &mut fx.app.doc_session.document.as_mut().unwrap().composer.history;
    hits.apply("Color", false, |hits| Ok::<_, ()>(hits.set_hit_color(MomentId(0), &snare(), Some("#102030")))).unwrap();
    fx
}

#[test]
fn looking_changes_nothing() {
    let fx = swapped("drum-defaults-look");
    let session = fx.app.saved_drum_map().0.map(str::to_owned);
    let (version, lanes, hits) = (fx.app.document().unwrap().composer.history.version(), fx.lanes(), fx.all_hits());
    let preview = fx.drums.defaults_preview(&fx.app, false).unwrap();
    assert_eq!((preview.name.as_str(), preview.changes), ("Mine", 0));
    let shown: Vec<_> = preview.rows.iter().map(|r| (r.row.name.as_str(), r.row.lane_key.as_deref(), r.row.midi_note, r.default.as_str(), r.own)).collect();
    assert_eq!(
        shown,
        [("Kick", Some("Skin|soft-hitclap"), Some(38), "drum-hitnormal", false), ("Snare", Some("Skin|drum-hitnormal"), Some(38), "soft-hitclap", false)]
    );
    assert_eq!(fx.after(false), [AfterApply::Keeps, AfterApply::Keeps]);
    assert_eq!(fx.after(true), [goes("drum-hitnormal"), goes("soft-hitclap")]);
    assert_eq!(fx.app.document().unwrap().composer.history.version(), version);
    assert_eq!((fx.lanes(), fx.all_hits()), (lanes, hits));
    assert_eq!(fx.app.saved_drum_map().0.map(str::to_owned), session);
}

#[test]
fn a_swap_keeps_everything_of_each_hit_and_is_one_undo_step_with_the_rows() {
    let mut fx = swapped("drum-defaults-swap");
    let (before, rows, position) = (fx.all_hits(), fx.rows(), fx.position());
    let (kick_hit, snare_hit) = (fx.state(1000., &snare()).unwrap(), fx.state(1000., &kick()).unwrap());
    assert_eq!((kick_hit.0, kick_hit.1.as_deref()), (31, Some("#102030")));

    assert_eq!(fx.apply(false), Ok(0), "both have a lane");
    assert_eq!((fx.all_hits(), fx.position()), (before.clone(), position));
    assert_eq!(fx.apply(true), Ok(2));
    assert_eq!(fx.lanes(), some(&["Skin|drum-hitnormal", "Skin|soft-hitclap"]));
    assert_eq!((fx.state(1000., &kick()), fx.state(1000., &snare())), (Some(kick_hit), Some(snare_hit)));
    assert_eq!(fx.state(1500., &snare()).unwrap().0, 55, "a hit without a strength moves too");
    assert_eq!(fx.position(), position + 1);
    assert_eq!(fx.rows().iter().map(|r| &r.id).collect::<Vec<_>>(), rows.iter().map(|r| &r.id).collect::<Vec<_>>());
    let after = fx.all_hits();

    // A new name since then stays: Undo takes back the lanes only.
    fx.drums.apply_action_and_sync(&mut fx.app, &fx.map, DrumMapAction::RenameRow { row_index: 0, name: "Big Kick".into() }).unwrap();
    fx.command("undo");
    assert_eq!((fx.all_hits(), fx.lanes()), (before, some(&["Skin|soft-hitclap", "Skin|drum-hitnormal"])));
    assert_eq!(fx.rows()[0].name, "Big Kick");
    fx.command("redo");
    assert_eq!((fx.all_hits(), fx.lanes()), (after, some(&["Skin|drum-hitnormal", "Skin|soft-hitclap"])));
    assert_eq!(fx.apply(true), Ok(0), "a second time changes nothing");
    assert!(fx.drums.can_undo_defaults(&fx.app));
    fx.drums.undo_defaults(&mut fx.app).unwrap();
    assert_eq!(fx.lanes(), some(&["Skin|soft-hitclap", "Skin|drum-hitnormal"]));
    assert!(fx.drums.undo_defaults(&mut fx.app).is_err(), "only its own step");

    // With Drums off the same swap leaves them off, and a refusal changes nothing.
    {
        let mut fx = swapped("drum-defaults-off");
        fx.drums.per_diff.get_mut(&fx.map).unwrap().enabled = false;
        let (before, lanes) = (fx.all_hits(), fx.lanes());
        fx.app.jobs.busy = true;
        assert!(fx.apply(true).is_err());
        fx.app.jobs.busy = false;
        assert_eq!((fx.all_hits(), fx.lanes()), (before, lanes));
        assert_eq!(fx.apply(true), Ok(2));
        assert!(!fx.drums.per_diff[&fx.map].enabled && fx.drums.active_map(&fx.app).is_none());
        fx.command("undo");
        assert!(!fx.drums.per_diff[&fx.map].enabled);
    }
}

/// The Kick on soft-hitwhistle, and normal-hitnormal chosen for every Kick. The map has its own
/// normal-hitnormal on all three circles.
fn kick_to_normal(name: &str, drawn_for: Option<(u8, u8)>) -> Fx {
    let mut fx = Fx::new(name, vec![row(1, "Kick", Some("Skin|soft-hitwhistle"))], &[]);
    fx.hit(&skin(SampleSet::Soft, Hitsound::Whistle), 1000., 100, drawn_for);
    fx.app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
    fx
}

#[test]
fn a_chosen_family_sound_is_always_given_and_takes_the_hits_along_where_it_can() {
    let mut fx = kick_to_normal("drum-defaults-family-shared", None);
    let before = fx.all_hits();
    assert_eq!(fx.after(false), [AfterApply::Keeps]);
    assert_eq!(fx.after(true), [AfterApply::HitsStay("normal-hitnormal".into())]);
    assert_eq!(fx.apply(true), Ok(1));
    assert_eq!((fx.lanes(), fx.all_hits()), (some(&["Skin|normal-hitnormal"]), before.clone()));
    assert_eq!(fx.apply(true), Ok(0), "a second time changes nothing");
    fx.command("undo");
    assert_eq!((fx.lanes(), fx.all_hits()), (some(&["Skin|soft-hitwhistle"]), before.clone()));
    fx.command("redo");
    fx.save_and_restart();
    assert_eq!((fx.lanes(), fx.all_hits()), (some(&["Skin|normal-hitnormal"]), before));

    // Where none is in the way, the hits go along.
    {
        let mut fx = kick_to_normal("drum-defaults-family-moved", None);
        fx.no_normal(1000.);
        let (before, whistle) = (fx.all_hits(), skin(SampleSet::Soft, Hitsound::Whistle));
        assert_eq!(fx.after(true), [goes("normal-hitnormal")]);
        assert_eq!(fx.apply(true), Ok(1));
        assert_eq!(fx.state(1000., &whistle), None);
        assert_eq!(fx.state(1000., &skin(SampleSet::Normal, Hitsound::Normal)).unwrap().0, 100);
        assert_eq!(fx.all_hits()[1..], before[1..]);
    }
}

#[test]
fn hits_never_land_on_the_hits_of_others() {
    let mut fx = kick_to_normal("drum-defaults-family-own-hits", Some((0, 90)));
    let (own, normal) = (fx.state(1000., &skin(SampleSet::Soft, Hitsound::Whistle)), skin(SampleSet::Normal, Hitsound::Normal));
    let other = fx.state(1000., &normal);
    assert_eq!(fx.after(true), [goes("normal-hitnormal2")]);
    assert_eq!(fx.apply(true), Ok(1));
    assert_eq!(fx.state(1000., &standard(SampleSet::Normal, Hitsound::Normal, 2)), own);
    assert_eq!(fx.state(1000., &normal), other);

    // Hits of no row keep their sound, and no row lands on them.
    {
        let mut fx = Fx::new("drum-defaults-other-hits", vec![row(1, "Kick", Some("Skin|normal-hitwhistle")), row(2, "Bell", None)], &[]);
        let whistle = skin(SampleSet::Normal, Hitsound::Whistle);
        fx.hit(&whistle, 1000., 40, None);
        fx.hit(&kick(), 1000., 70, None);
        let other = fx.state(1000., &kick());
        assert_eq!(fx.apply(true), Ok(2));
        assert_eq!(fx.lanes()[0].as_deref(), Some("Skin|drum-hitnormal2"));
        assert_eq!(fx.state(1000., &kick()), other);
        assert_eq!(fx.state(1000., &standard(SampleSet::Drum, Hitsound::Normal, 2)).unwrap().0, 40);
        assert_eq!(fx.state(1000., &whistle), None);
        assert!(fx.lanes()[1].is_some());
    }
}

#[test]
fn a_default_in_one_detected_drum_map_never_reaches_another() {
    let mut fx = Fx::new("drum-defaults-detected", Vec::new(), &[]);
    let first = fx.map.clone();
    let folder = fx.scratch.path("another mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let second = folder.join("Artist - Other (Mapper) [Hard].osu");
    std::fs::copy(&first, &second).unwrap();
    let show = |fx: &mut Fx, map: &Path| {
        open(&mut fx.app, map.to_path_buf());
        fx.map = fx.app.document().unwrap().path.clone();
        fx.drums.sync_on_document_open(&mut fx.app);
    };
    let detect = |fx: &mut Fx| {
        let map = fx.map.clone();
        fx.drums.apply_action_and_sync(&mut fx.app, &map, DrumMapAction::AutoDetect).unwrap();
        fx.drums.per_diff[&map].preset.clone()
    };
    let kick_of = |fx: &Fx| fx.rows().iter().position(|r| r.name == "Kick").expect("a Kick row");
    let own = |fx: &Fx| fx.drums.defaults_preview(&fx.app, true).unwrap().rows.into_iter().filter(|r| r.own).map(|r| r.row.name).collect::<Vec<_>>();
    let pick = |fx: &mut Fx| {
        let (map, kick) = (fx.map.clone(), kick_of(fx));
        fx.drums.set_row_default(&mut fx.app, &map, kick, Some((SampleSet::Drum, Hitsound::Finish))).unwrap();
    };

    let one = detect(&mut fx);
    pick(&mut fx);
    assert_eq!(fx.drums.per_diff[&fx.map].preset, one, "a pick changes the preferences only");
    show(&mut fx, &second);
    let two = detect(&mut fx);
    let names = |map: &DrumMap| map.rows.iter().map(|r| (r.id.clone(), r.name.clone())).collect::<Vec<_>>();
    assert_eq!(names(&one), names(&two), "the same rows");
    assert_ne!(one.id, two.id);
    assert_eq!(own(&fx), [""; 0]);
    pick(&mut fx);
    let map = fx.map.clone();
    fx.drums.reset_row_defaults(&mut fx.app, &map).unwrap();
    assert_eq!(own(&fx), [""; 0]);

    show(&mut fx, &first);
    assert_eq!(own(&fx), ["Kick"], "the reset was for the other drum map");
    let (map, from_index, to_index) = (fx.map.clone(), kick_of(&fx), fx.rows().len() - 1);
    fx.drums.apply_action_and_sync(&mut fx.app, &map, DrumMapAction::MoveRow { from_index, to_index }).unwrap();
    assert_eq!((kick_of(&fx), own(&fx)), (to_index, vec!["Kick".to_owned()]), "it moves with its row");
    assert_eq!(detect(&mut fx).id, one.id, "the next Auto-detect here is the same drum map");
    assert_eq!(own(&fx), ["Kick"]);

    // Another DrumView knows the drum map from the session file only.
    fx.app.save_session().unwrap();
    disk_opened_again(&mut fx);
    assert_eq!(fx.drums.per_diff[&fx.map].preset.id, one.id);
    assert_eq!(detect(&mut fx).id, one.id);
}

#[test]
fn a_drum_map_with_the_old_shared_id_has_private_defaults_without_changing_the_kit() {
    let mut fx = Fx::new("drum-defaults-old-detected", Vec::new(), &[]);
    let reopen = |fx: &mut Fx| {
        // Unlike headless_with_projects, this also reads and writes the mapper's preferences.
        fx.app = Application::headless_persistent(fx.scratch.path("data"));
        open(&mut fx.app, fx.map.clone());
        fx.drums = DrumView::for_editor();
        fx.drums.sync_on_document_open(&mut fx.app);
    };
    reopen(&mut fx);
    fx.use_kit(AUTO_DETECTED_KIT_ID, "Auto-detected kit", vec![row(1, "Kick", None)]);
    let rows = fx.rows();
    let (key, map) = (format!("{}|kick", rows[0].id), fx.map.clone());
    let choices = std::collections::BTreeMap::from([(key, "drum-hitfinish".to_owned())]);
    fx.app.shell.preferences.drum_row_defaults = DrumRowChoices::from([(AUTO_DETECTED_KIT_ID.to_owned(), choices)]);
    assert!(!fx.drums.defaults_preview(&fx.app, true).unwrap().rows[0].own);
    fx.drums.set_row_default(&mut fx.app, &map, 0, Some((SampleSet::Drum, Hitsound::Finish))).unwrap();
    assert!(fx.drums.defaults_preview(&fx.app, true).unwrap().rows[0].own);
    fx.app.save_session().unwrap();
    reopen(&mut fx);
    assert_eq!((fx.rows(), fx.drums.per_diff[&map].preset.id.as_str()), (rows, AUTO_DETECTED_KIT_ID));
    let preview = fx.drums.defaults_preview(&fx.app, true).unwrap();
    assert!(preview.rows[0].own);
    assert_eq!(preview.rows[0].default, "drum-hitfinish");
    let other = map.with_file_name("Another [Hard].osu");
    std::fs::copy(&map, &other).unwrap();
    open(&mut fx.app, other);
    fx.map = fx.app.document().unwrap().path.clone();
    fx.drums.sync_on_document_open(&mut fx.app);
    fx.use_kit(AUTO_DETECTED_KIT_ID, "Auto-detected kit", vec![row(1, "Kick", None)]);
    assert!(!fx.drums.defaults_preview(&fx.app, true).unwrap().rows[0].own);
    fx.map = map.clone();
    reopen(&mut fx);
    assert!(fx.drums.defaults_preview(&fx.app, true).unwrap().rows[0].own);
    fx.drums.reset_row_defaults(&mut fx.app, &map).unwrap();
    assert!(!fx.drums.defaults_preview(&fx.app, true).unwrap().rows[0].own);
    reopen(&mut fx);
    assert!(!fx.drums.defaults_preview(&fx.app, true).unwrap().rows[0].own);
    fx.drums.apply_action_and_sync(&mut fx.app, &map, DrumMapAction::AutoDetect).unwrap();
    assert_ne!(fx.drums.per_diff[&map].preset.id, AUTO_DETECTED_KIT_ID);
    fx.drums.set_row_default(&mut fx.app, &map, 0, Some((SampleSet::Drum, Hitsound::Finish))).unwrap();
}

#[test]
fn legacy_kit_defaults_follow_a_project_across_its_temporary_working_folders() {
    let mut fx = Fx::new("legacy-kit-wrapper", Vec::new(), &[("audio.wav", 400)]);
    fx.app = Application::headless_persistent(fx.scratch.path("data"));
    let text = std::fs::read_to_string(&fx.map).unwrap().replace("audio.mp3", "audio.wav");
    std::fs::write(&fx.map, text).unwrap();
    open(&mut fx.app, &fx.map);
    fx.use_kit(AUTO_DETECTED_KIT_ID, "Auto-detected kit", vec![row(1, "Kick", None), row(2, "Snare", None)]);
    fx.drums.set_row_default(&mut fx.app, &fx.map, 0, Some((SampleSet::Soft, Hitsound::Finish))).unwrap();
    let file = fx.scratch.path("My kit.dawsuhs");
    fx.app.save_project_as(file.clone());
    wait(&mut fx.app);
    assert_eq!(fx.app.error(), None);
    assert_eq!(fx.app.project_file(), Some(file.as_path()));
    let working = fx.app.document().unwrap().path.clone();
    fx.drums.sync_on_document_open(&mut fx.app);
    let own = |fx: &Fx| fx.drums.defaults_preview(&fx.app, true).unwrap().rows.into_iter().filter(|row| row.own).map(|row| row.default).collect::<Vec<_>>();
    assert_eq!(own(&fx), ["soft-hitfinish"], "Save project as keeps this kit's preferences");
    fx.drums.set_row_default(&mut fx.app, &working, 1, Some((SampleSet::Drum, Hitsound::Whistle))).unwrap();
    fx.app = Application::headless_persistent(fx.scratch.path("data"));
    open(&mut fx.app, file);
    fx.drums = DrumView::for_editor();
    fx.drums.sync_on_document_open(&mut fx.app);
    assert_ne!(fx.app.document().unwrap().path, working, "the project opened in a new folder");
    assert_eq!(own(&fx), ["soft-hitfinish", "drum-hitwhistle"]);
    open(&mut fx.app, &fx.map);
    fx.drums.sync_on_document_open(&mut fx.app);
    assert_eq!(own(&fx), ["soft-hitfinish"], "picking a default in the project left the other kit alone");
}

/// A Snare and its Ghost on one lane and one pitch.
#[test]
fn two_rows_on_one_lane_only_part_when_every_hit_says_whose_it_is() {
    let rows = || vec![row(1, "Snare", Some("Skin|drum-hitclap")), row(2, "Snare Ghost", Some("Skin|drum-hitclap"))];
    let clap = skin(SampleSet::Drum, Hitsound::Clap);
    let ghost = standard(SampleSet::Soft, Hitsound::Clap, 2);

    let mut fx = Fx::new("drum-defaults-alias-known", rows(), &[]);
    fx.hit(&clap, 1000., 80, Some((0, 100)));
    fx.hit(&clap, 1500., 30, Some((1, 40)));
    assert_eq!(fx.apply(true), Ok(2));
    assert_eq!(fx.lanes(), some(&["Skin|soft-hitclap", "Skin|soft-hitclap2"]));
    assert_eq!((fx.state(1000., &snare()).unwrap().0, fx.state(1000., &ghost)), (80, None));
    assert_eq!((fx.state(1500., &ghost).unwrap().0, fx.state(1500., &snare())), (30, None));

    let mut fx = Fx::new("drum-defaults-alias-unclear", rows(), &[]);
    fx.hit(&clap, 1000., 80, Some((0, 100)));
    fx.hit(&clap, 1500., 30, None);
    let along = AfterApply::Along { with: "Snare".into(), lane: Some("soft-hitclap".into()) };
    assert_eq!(fx.after(true), [goes("soft-hitclap"), along]);
    let count: usize = fx.all_hits().iter().map(Vec::len).sum();
    assert_eq!(fx.apply(true), Ok(2));
    assert_eq!(fx.lanes(), some(&["Skin|soft-hitclap", "Skin|soft-hitclap"]));
    assert_eq!(fx.all_hits().iter().map(Vec::len).sum::<usize>(), count, "no hit is doubled or lost");
    assert_eq!(fx.state(1500., &snare()).unwrap().0, 30);
}

#[test]
fn applied_defaults_keep_samples_and_strengths_through_save_and_reopening() {
    let named = "BeatmapFile|boom.wav";
    let mut fx = Fx::new("drum-defaults-own-file", vec![row(1, "Kick", Some(named)), row(2, "Snare", None)], &[("boom.wav", 900)]);
    let boom = SampleIdentity::File("boom.wav".into());
    fx.no_normal(1000.);
    fx.hit(&boom, 1000., 100, Some((0, 90)));
    let hit = fx.state(1000., &boom);
    assert_eq!(fx.apply(true), Ok(2));
    assert_eq!(fx.lanes(), some(&["Skin|drum-hitnormal", "Skin|soft-hitclap"]));
    let check = |fx: &Fx, when: &str| {
        let hits = fx.app.document().unwrap().composer.hitsounds();
        assert_eq!(hits.lane_slot(&boom), Some(&kick()), "{when}");
        assert_eq!(hits.lane(&boom).unwrap().source, LaneSource::File("boom.wav".into()), "{when}");
        assert_eq!(fx.state(1000., &boom).map(|s| s.0), hit.as_ref().map(|s| s.0), "{when}");
        let preview = fx.drums.defaults_preview(&fx.app, true).unwrap();
        assert_eq!(preview.rows[0].row.sample_label.as_deref(), Some("boom.wav"), "{when}");
        assert_eq!((preview.rows[0].after.clone(), preview.changes), (AfterApply::There, 0), "{when}");
    };
    check(&fx, "applied");
    fx.save_and_restart();
    check(&fx, "reopened");
    assert_eq!(fx.lanes(), some(&["Skin|drum-hitnormal", "Skin|soft-hitclap"]));

    // So do osu!'s own sounds, with the strength of each hit.
    {
        let mut fx = Fx::new("drum-defaults-reopen", vec![row(1, "Kick", Some("Skin|normal-hitnormal")), row(2, "Snare", Some("Skin|normal-hitclap"))], &[]);
        fx.hit(&skin(SampleSet::Normal, Hitsound::Normal), 1500., 100, Some((0, 45)));
        fx.hit(&skin(SampleSet::Normal, Hitsound::Clap), 1000., 100, Some((1, 120)));
        assert_eq!(fx.apply(true), Ok(2));
        let (before, rows) = (fx.all_hits(), fx.rows());
        assert_eq!(fx.state(1000., &snare()).unwrap().2.unwrap().velocity, 120);
        assert!([1000., 1500., 2000.].iter().all(|&ms| fx.state(ms, &kick()).is_some()));
        fx.save_and_restart();
        assert_eq!((fx.all_hits(), fx.rows()), (before, rows));
        assert_eq!(fx.after(true), [AfterApply::There, AfterApply::There]);
    }
}

#[test]
fn a_replaced_sample_is_never_left_behind() {
    let mut fx = Fx::new("drum-defaults-replaced", vec![row(1, "Kick", Some("Skin|soft-hitclap")), row(2, "Snare", Some("Skin|soft-hitclap4"))], &[]);
    // What Replace sample leaves: soft-hitclap3.wav plays in the place of soft-hitclap.
    let file = standard(SampleSet::Soft, Hitsound::Clap, 3);
    fx.hit(&file, 1000., 60, None);
    fx.hit(&standard(SampleSet::Soft, Hitsound::Clap, 4), 1500., 60, None);
    fx.app.doc_session.document.as_mut().unwrap().composer.apply("Bind", |hits| hits.bind_lane_slot(file.clone(), snare()));
    let before = fx.all_hits();
    assert_eq!(fx.after(true), [AfterApply::OwnSample, goes("soft-hitclap2")], "drum-hitnormal would play another file");
    assert_eq!(fx.apply(true), Ok(1));
    assert_eq!(fx.lanes(), some(&["Skin|soft-hitclap", "Skin|soft-hitclap2"]));
    assert_eq!(fx.hits(1000.), before[0]);
    assert_eq!(fx.app.document().unwrap().composer.hitsounds().lane_slot(&file), Some(&snare()));

    // A mapset file without a number is the default already.
    {
        let mut fx = Fx::new("drum-defaults-index-one", vec![row(1, "Snare", Some("BeatmapFile|soft-hitclap.wav"))], &[("soft-hitclap.wav", 900)]);
        fx.hit(&standard(SampleSet::Soft, Hitsound::Clap, 1), 1000., 60, None);
        assert_eq!(fx.after(true), [AfterApply::There]);
    }
}

#[test]
fn a_rows_own_default_is_only_a_proposal_until_apply_and_can_be_reset() {
    let rows = vec![row(1, "Kick", Some("Skin|drum-hitnormal")), row(2, "Snare", Some("Skin|soft-hitclap")), row(3, "Snare", None)];
    let mut fx = Fx::new("drum-defaults-own-row", rows, &[]);
    let (lanes, hits, position) = (fx.lanes(), fx.all_hits(), fx.position());
    let defaults = |fx: &Fx| fx.drums.defaults_preview(&fx.app, true).unwrap().rows.into_iter().map(|r| (r.default, r.own)).collect::<Vec<_>>();
    let family = defaults(&fx);
    fx.drums.set_row_default(&mut fx.app, &fx.map, 2, Some((SampleSet::Drum, Hitsound::Normal))).unwrap();
    assert_eq!(defaults(&fx)[2], ("drum-hitnormal2".into(), true));
    assert_eq!(defaults(&fx)[..2], family[..2], "the other rows keep theirs");
    assert_eq!((fx.lanes(), fx.all_hits(), fx.position()), (lanes.clone(), hits, position));

    assert_eq!(fx.apply(false), Ok(1));
    assert_eq!(fx.lanes(), [lanes[0].clone(), lanes[1].clone(), Some("Skin|drum-hitnormal2".into())]);
    fx.drums.set_row_default(&mut fx.app, &fx.map, 2, None).unwrap();
    assert_eq!(defaults(&fx), family);
    assert!(fx.app.shell.preferences.drum_row_defaults.is_empty());
    fx.drums.set_row_default(&mut fx.app, &fx.map, 0, Some((SampleSet::Soft, Hitsound::Finish))).unwrap();
    fx.drums.reset_row_defaults(&mut fx.app, &fx.map).unwrap();
    assert_eq!(defaults(&fx), family);
}

#[test]
fn the_library_and_another_drum_map_stay_as_they_are() {
    let mut fx = Fx::new("drum-defaults-library-kept", Vec::new(), &[]);
    let map = fx.map.clone();
    fx.drums.apply_action_and_sync(&mut fx.app, &map, DrumMapAction::NewMap).unwrap();
    let mine = fx.drums.per_diff[&map].preset.clone();
    let file = fx.app.data_root().join("drum-maps").join(format!("{}.dawsudrum", mine.id));
    let saved = std::fs::read(&file).unwrap();
    fx.app.set_drum_sound_default("kick", "normal-hitfinish").unwrap();
    assert_eq!(fx.apply(true), Ok(1));
    assert_eq!(std::fs::read(&file).unwrap(), saved, "only the difficulty changed");
    let session = read_dawsudrum(fx.app.saved_drum_map().0.unwrap()).unwrap();
    assert_eq!(session.rows[0].lane.as_deref(), Some("Skin|normal-hitfinish"));

    // Undo after a switch to another drum map leaves that one alone.
    fx.use_kit(KIT, "Other", mine.rows.clone());
    let other = fx.rows();
    fx.command("undo");
    assert_eq!(fx.rows(), other);
}

#[test]
fn own_defaults_survive_a_restart_and_old_preferences_still_open() {
    let mut fx = Fx::new("drum-defaults-prefs", vec![row(1, "Kick", None)], &[]);
    let root = fx.scratch.path("prefs");
    std::fs::create_dir_all(&root).unwrap();
    let old = Application::headless_persistent(root.clone());
    old_file_has_no_row_defaults(&old);
    fx.app = old;
    // The preferences file is what is tested here, so the choice goes in as the window puts it.
    let rows = std::collections::BTreeMap::from([("r1".to_owned(), "soft-hitclap2".to_owned()), ("r2".to_owned(), "kick.wav".to_owned())]);
    fx.app.shell.preferences.drum_row_defaults = DrumRowChoices::from([(KIT.to_owned(), rows)]);
    fx.app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
    drop(fx.app);
    let app = Application::headless_persistent(root);
    assert_eq!(app.shell.preferences.drum_row_defaults[KIT].len(), 1, "what is no osu! hitsound is dropped");
    assert_eq!(app.shell.preferences.drum_row_defaults[KIT]["r1"], "soft-hitclap2");
    assert_eq!(app.drum_sound_choices()["kick"], "normal-hitnormal");
}

fn old_file_has_no_row_defaults(app: &Application) {
    let text = serde_json::to_string(&app.shell.preferences).unwrap();
    assert!(!text.contains("drum_row_defaults"), "nothing is written until a row has a default");
    let back: Preferences = serde_json::from_str(&text).unwrap();
    assert!(back.drum_row_defaults.is_empty());
}

/// The drum map as the session file on disk has it.
fn stored_rows(app: &Application, map: &Path) -> Vec<DrumRow> {
    let project = crate::project::Project::load(app.doc_session.project_root.as_deref().unwrap(), None, map).unwrap();
    read_dawsudrum(project.settings.drum_map_json.as_deref().expect("a saved drum map")).unwrap().rows
}

/// A Kick, a Snare and a Bell without a lane, saved and opened again.
fn saved_kit(name: &str) -> Fx {
    let rows = vec![row(1, "Kick", Some("Skin|normal-hitnormal")), row(2, "Snare", Some("Skin|normal-hitclap")), row(3, "Bell", None)];
    let mut fx = Fx::new(name, rows, &[]);
    fx.hit(&skin(SampleSet::Normal, Hitsound::Normal), 1500., 100, Some((0, 45)));
    fx.hit(&skin(SampleSet::Normal, Hitsound::Clap), 1000., 100, Some((1, 120)));
    fx.save_and_restart();
    fx
}

fn disk_opened_again(fx: &mut Fx) {
    fx.app = Application::headless();
    (fx.app, fx.drums) = open_drums(&fx.scratch, &fx.map);
}

#[test]
fn cancel_or_refuse_a_save_then_undo_leaves_no_moves_in_recovery() {
    for review in [true, false] {
        let mut fx = saved_kit("drum-cancel-moved-lanes");
        fx.apply(true).unwrap();
        assert!(!fx.app.document().unwrap().unsaved_lanes.moves().is_empty());
        if review {
            fx.app.review_save();
            wait(&mut fx.app);
            assert!(fx.app.save_review_pending(), "{:?}", fx.app.error());
            fx.app.answer_save_review(false);
        } else {
            let old = std::fs::read(&fx.map).unwrap();
            std::fs::write(&fx.map, [&old[..], b"\n"].concat()).unwrap();
            fx.app.save();
            wait(&mut fx.app);
            assert!(fx.app.error().is_some());
            fx.app.clear_error();
        }
        fx.command("undo");
        assert!(fx.app.document().unwrap().unsaved_lanes.moves().is_empty(), "review {review}");
    }
}

#[test]
fn a_discarded_swap_keeps_each_saved_hits_color_even_after_undoing_a_save() {
    for undo in [false, true] {
        let mut fx = swapped("drum-defaults-dropped-colors");
        fx.save_and_restart();
        let old = fx.all_hits();
        assert_eq!(fx.state(1000., &snare()).unwrap().1.as_deref(), Some("#102030"));
        assert_eq!(fx.apply(true), Ok(2));
        let moved = fx.all_hits();
        assert_eq!(fx.state(1000., &kick()).unwrap().1.as_deref(), Some("#102030"));
        if undo {
            save_through_summary(&mut fx.app, fx.scratch.path("backups"));
            fx.command("undo");
            assert_eq!(fx.all_hits(), old);
        }
        fx.app.save_session().unwrap();
        disk_opened_again(&mut fx);
        assert_eq!(fx.all_hits(), if undo { moved } else { old }, "undo {undo}");
    }
}

/// Closing, switching the difficulty and Reload from disk all drop unsaved hits. The rows then have
/// the lanes of the hits in the map, and keep what was changed on them by hand.
#[test]
fn dropped_edits_leave_the_rows_with_the_saved_hits() {
    for way in ["close", "switch", "reload"] {
        let mut fx = saved_kit(&format!("drum-defaults-drop-{way}"));
        let (hits, before) = (fx.all_hits(), fx.rows());
        assert_eq!(fx.apply(true), Ok(3), "{way}");
        let applied = fx.lanes();
        assert_eq!(applied[..2], some(&["Skin|drum-hitnormal", "Skin|soft-hitclap"])[..], "{way}");
        assert_eq!(stored_rows(&fx.app, &fx.map), before, "{way}: the map still has the old hits");

        let map = fx.map.clone();
        let bell = fx.app.ensure_drum_target_lane(&skin(SampleSet::Normal, Hitsound::Finish)).unwrap();
        for action in [
            DrumMapAction::RenameRow { row_index: 0, name: "Big Kick".into() },
            DrumMapAction::SetRowColor { row_index: 1, color: Some("#102030".into()) },
            DrumMapAction::AssignRow { row_index: 2, lane_key: Some(bell.clone()) },
            DrumMapAction::MoveRow { from_index: 2, to_index: 0 },
        ] {
            fx.drums.apply_action_and_sync(&mut fx.app, &map, action).unwrap();
        }
        let mut expected = fx.rows();
        assert_eq!(expected.iter().map(|r| &r.id).collect::<Vec<_>>(), [&before[2].id, &before[0].id, &before[1].id], "{way}");
        assert_eq!((expected[0].lane.as_ref(), expected[1].lane.clone(), expected[2].lane.clone()), (Some(&bell), applied[0].clone(), applied[1].clone()));
        expected[1].lane.clone_from(&before[0].lane);
        expected[2].lane.clone_from(&before[1].lane);
        fx.app.save_session().unwrap();
        assert_eq!(stored_rows(&fx.app, &map), expected, "{way}: a session is stored without a Save");

        match way {
            "close" => {
                fx.app.close_document();
                disk_opened_again(&mut fx);
            }
            "switch" => {
                let other = map.with_file_name("Artist - Test (Mapper) [Easy].osu");
                std::fs::write(&other, sample_osu("Easy", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
                fx.app.request_open(other);
                fx.app.discard_and_open();
                wait(&mut fx.app);
                fx.drums.sync_on_document_open(&mut fx.app);
                assert_eq!(fx.app.document().unwrap().version(), "Easy");
                open(&mut fx.app, map.clone());
                fx.drums.sync_on_document_open(&mut fx.app);
            }
            _ => {
                fx.app.reload_from_disk();
                wait(&mut fx.app);
                fx.drums.sync_on_document_open(&mut fx.app);
            }
        }
        assert!(fx.app.shell.error.is_none(), "{way}: {:?}", fx.app.shell.error);
        assert_eq!((fx.rows(), fx.all_hits()), (expected, hits), "{way}");
        assert!(!fx.app.has_dirty_beatmap(), "{way}");
    }
}

#[test]
fn undo_and_redo_around_a_save_keep_the_stored_rows_with_the_stored_hits() {
    let mut fx = saved_kit("drum-defaults-undo-save");
    let old = (fx.rows(), fx.all_hits());
    assert_eq!(fx.apply(true), Ok(3));
    let new = (fx.rows(), fx.all_hits());
    fx.command("undo");
    assert_eq!(((fx.rows(), fx.all_hits()), stored_rows(&fx.app, &fx.map)), (old.clone(), old.0.clone()));
    fx.command("redo");
    assert_eq!(((fx.rows(), fx.all_hits()), stored_rows(&fx.app, &fx.map)), (new.clone(), old.0.clone()));

    save_through_summary(&mut fx.app, fx.scratch.path("backups"));
    fx.drums.sync_on_document_open(&mut fx.app);
    assert_eq!(((fx.rows(), fx.all_hits()), stored_rows(&fx.app, &fx.map)), (new.clone(), new.0.clone()));

    // The map on disk has the new hits now, so the old lanes are what waits for a Save.
    fx.command("undo");
    fx.app.save_session().unwrap();
    assert_eq!(((fx.rows(), fx.all_hits()), stored_rows(&fx.app, &fx.map)), (old.clone(), new.0.clone()));
    disk_opened_again(&mut fx);
    assert_eq!((fx.rows(), fx.all_hits()), new);

    // Undone and saved, the old lanes are back for good.
    let mut fx = saved_kit("drum-defaults-undo-then-save");
    assert_eq!(fx.apply(true), Ok(3));
    save_through_summary(&mut fx.app, fx.scratch.path("backups"));
    fx.command("undo");
    fx.save_and_restart();
    assert_eq!((fx.rows(), fx.all_hits()), old);

    // A new name of the kit stays, and its lanes still come back with the hits.
    {
        let mut fx = saved_kit("drum-defaults-kit-renamed");
        let original = (fx.lanes(), fx.all_hits());
        fx.apply(true).unwrap();
        fx.drums.per_diff.get_mut(&fx.map).unwrap().preset.name = "Renamed".into();
        fx.drums.persist_per_diff(&mut fx.app);
        fx.command("undo");
        assert_eq!((fx.lanes(), fx.all_hits()), original);
        assert_eq!(fx.drums.per_diff[&fx.map].preset.name, "Renamed");
    }
}

#[test]
fn a_recovery_copy_brings_the_rows_along_with_the_hits() {
    let mut fx = saved_kit("drum-defaults-recovery");
    let old = (fx.rows(), fx.all_hits());
    let copy_of = |app: &mut Application| {
        app.autosave_recovery_now();
        let offers = app.recovery_offers().unwrap();
        assert_eq!(offers.len(), 1);
        let bytes = std::fs::read(app.data_root().join("recovery").join(&offers[0].id)).unwrap();
        (offers[0].id.clone(), serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
    };
    // Without moved rows the copy is one that older builds read.
    fx.no_normal(2000.);
    let (_, plain) = copy_of(&mut fx.app);
    assert!(plain["version"] == 1 && plain["checkpoint"].get("lane_moves").is_none(), "{plain}");
    fx.command("undo");

    assert_eq!(fx.apply(true), Ok(3));
    let map = fx.map.clone();
    fx.drums.apply_action_and_sync(&mut fx.app, &map, DrumMapAction::RenameRow { row_index: 0, name: "Big Kick".into() }).unwrap();
    let new = (fx.rows(), fx.all_hits());
    let (id, copy) = copy_of(&mut fx.app);
    assert_eq!(copy["version"], 2, "an older build leaves this copy alone");
    assert_eq!(copy["checkpoint"]["lane_moves"].as_array().unwrap().len(), 3);

    // The program stops here.
    fx.app = Application::headless();
    fx.app = Application::headless_with_projects(fx.scratch.path("data"));
    fx.drums = DrumView::for_editor();
    fx.app.restore_recovery(&id).unwrap();
    wait(&mut fx.app);
    assert!(fx.app.shell.error.is_none(), "{:?}", fx.app.shell.error);
    fx.drums.sync_on_document_open(&mut fx.app);
    assert_eq!((fx.rows(), fx.all_hits()), new);
    fx.app.save_session().unwrap();
    assert_eq!(stored_rows(&fx.app, &map)[..].iter().map(|r| &r.lane).collect::<Vec<_>>(), old.0.iter().map(|r| &r.lane).collect::<Vec<_>>());

    fx.command("undo");
    assert_eq!((fx.lanes(), fx.all_hits()), (old.0.iter().map(|r| r.lane.clone()).collect(), old.1));
    assert_eq!(fx.rows()[0].name, "Big Kick");
    fx.command("redo");
    assert_eq!((fx.rows(), fx.all_hits()), new);
    fx.save_and_restart();
    assert_eq!((fx.rows(), fx.all_hits()), new);
}

#[test]
fn save_project_as_takes_the_moved_rows_and_leaves_the_map_its_own() {
    let mut fx = saved_kit("drum-defaults-save-as");
    std::fs::write(fx.map.with_file_name("audio.mp3"), wave(100)).unwrap();
    let (source, old) = (fx.map.clone(), (fx.rows(), fx.all_hits()));
    assert_eq!(fx.apply(true), Ok(3));
    let new = (fx.rows(), fx.all_hits());
    let target = fx.scratch.path("Mine.dawsuhs");
    fx.app.save_project_as(target.clone());
    let done = |app: &mut Application| !app.is_mapset_busy() && !app.is_song_loading();
    poll_until(&mut fx.app, "Save project as", done);
    assert_eq!(fx.app.project_file(), Some(target.as_path()), "{:?}", fx.app.shell.error);
    assert!(!fx.app.is_dirty(), "{}", fx.app.status());
    let working = |fx: &mut Fx| {
        fx.map = fx.app.document().unwrap().path.clone();
        fx.drums.sync_on_document_open(&mut fx.app);
        (fx.rows(), fx.all_hits())
    };
    assert_eq!(working(&mut fx), new);
    assert_eq!(stored_rows(&fx.app, &source), old.0, "the map outside the project");

    fx.app = Application::headless();
    fx.app = Application::headless_with_projects(fx.scratch.path("data"));
    fx.drums = DrumView::for_editor();
    fx.app.request_open(target);
    poll_until(&mut fx.app, "the project", done);
    assert_eq!(working(&mut fx), new);

    fx.map = source;
    disk_opened_again(&mut fx);
    assert_eq!((fx.rows(), fx.all_hits()), old);
}
