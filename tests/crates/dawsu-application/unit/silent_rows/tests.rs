use super::*;
use crate::drum_view::{DrumMapAction, Kit};
use crate::project::{Project, encode, parse};
use crate::tests::{open, poll_until, wave};
use dawsu_hitsounding::MomentId;
use dawsu_test_support::Scratch;
use std::path::{Path, PathBuf};

const MAP: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Soft\n[Metadata]\nTitle:Song\nArtist:Artist\nVersion:Hard\n[Difficulty]\nSliderMultiplier:1\n[TimingPoints]\n0,500,4,2,0,80,1,0\n[HitObjects]\n186,85,1000,1,0,0:0:0:0:\n186,85,2000,1,0,0:0:0:0:\n";
const KIT: &str = "11111111-0000-4000-8000-000000000001";
/// Name, lane and note. The two snares are on one note.
const ROWS: [(&str, Option<&str>, u8); 7] = [
    ("Kick", Some("Skin|drum-hitnormal"), 36),
    ("Snare", Some("BeatmapFile|drum-hitclap5.wav"), 38),
    ("Snare Ghost", Some("BeatmapFile|soft-hitclap6.wav"), 38),
    ("Hat", Some("BeatmapFile|soft-hitwhistle7.wav"), 42),
    ("Floor Tom", Some("BeatmapFile|drum-hitfinish8.wav"), 41),
    ("Hat again", Some("BeatmapFile|soft-hitwhistle7.wav"), 44),
    ("Crash", None, 49),
];

fn row(at: usize, name: &str, lane: Option<&str>, note: u8) -> DrumRow {
    DrumRow {
        id: format!("22222222-0000-4000-8000-{:012}", at + 1),
        name: name.into(),
        lane: lane.map(str::to_owned),
        slot: None,
        midi_note: Some(note),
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

fn kit_of(id: &str, rows: &[(&str, Option<&str>, u8)]) -> DrumMap {
    let rows = rows.iter().enumerate().map(|(at, &(name, lane, note))| row(at, name, lane, note)).collect();
    DrumMap { id: id.into(), name: "Test kit".into(), rows, audio: Vec::new() }
}

fn lane(name: &str) -> SampleIdentity {
    DrumFamily::osu_lane_of_key(&format!("Skin|{name}")).unwrap()
}

fn lanes(names: &[&str]) -> Option<BTreeSet<SampleIdentity>> {
    Some(names.iter().map(|name| lane(name)).collect())
}

struct Desk {
    scratch: Scratch,
    map: PathBuf,
    app: Application,
    drums: DrumView,
}

impl Desk {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let folder = scratch.path("map");
        std::fs::create_dir(&folder).unwrap();
        let map = folder.join("test [Hard].osu");
        std::fs::write(&map, MAP).unwrap();
        for (at, (_, lane, _)) in ROWS.iter().enumerate() {
            if let Some(file) = lane.and_then(|lane| lane.strip_prefix("BeatmapFile|")) {
                std::fs::write(folder.join(file), wave(1000 + at as i16 * 100)).unwrap();
            }
        }
        let (app, drums) = window(&scratch, &map);
        let mut desk = Self { scratch, map, app, drums };
        desk.load(kit_of(KIT, &ROWS));
        desk
    }

    fn path(&self) -> PathBuf {
        self.app.document().unwrap().path.clone()
    }

    /// The Drums view stays off.
    fn load(&mut self, preset: DrumMap) {
        self.drums.per_diff.insert(self.path(), Kit { preset, enabled: false, auto_detected: false });
        self.drums.persist_per_diff(&mut self.app);
        self.drums.bump_revision();
    }

    fn act(&mut self, action: DrumMapAction) {
        let map = self.path();
        self.drums.apply_action_and_sync(&mut self.app, &map, action).unwrap();
    }

    fn try_pick(&mut self, name: &str, on: bool) -> Result<(), String> {
        let ids: Vec<String> = self.shown().drums.iter().filter(|drum| drum.name == name).map(|drum| drum.id.clone()).collect();
        assert_eq!(ids.len(), 1, "{name}");
        self.app.pick_silent_drums(&self.drums, &ids, on)
    }

    fn pick(&mut self, name: &str, on: bool) {
        self.try_pick(name, on).unwrap();
    }

    fn shown(&self) -> Arc<SilentDrums> {
        self.app.silent_drums(&self.drums)
    }

    fn on(&self) -> Vec<String> {
        self.shown().drums.iter().filter(|drum| drum.on).map(|drum| drum.name.clone()).collect()
    }

    fn picked(&self) -> Option<BTreeSet<SampleIdentity>> {
        self.app.silent_drum_lanes()
    }

    fn save(&mut self) {
        save(&mut self.app);
    }

    /// Closes the window and opens the difficulty again.
    fn reopen(&mut self) {
        self.app.save_session().unwrap();
        self.restart();
    }

    /// The same after a crash: nothing is written first.
    fn restart(&mut self) {
        self.app = Application::headless();
        (self.app, self.drums) = window(&self.scratch, &self.map);
    }

    fn session_file(&self) -> PathBuf {
        Project::files(self.app.doc_session.project_root.as_deref().unwrap(), &self.path()).swap_remove(0)
    }

    fn version(&self) -> serde_json::Value {
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(self.session_file()).unwrap()).unwrap();
        file["version"].clone()
    }
}

fn window(scratch: &Scratch, map: &Path) -> (Application, DrumView) {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    (app, drums)
}

fn save(app: &mut Application) {
    let settled = |app: &mut Application| !app.is_mapset_busy() && !app.is_song_loading();
    app.save();
    poll_until(app, "the Save", settled);
    if app.save_review_pending() {
        app.answer_save_review(true);
        poll_until(app, "the answered Save", settled);
    }
    assert!(app.error().is_none(), "{:?}", app.error());
}

#[test]
fn until_a_drum_is_picked_every_hit_counts_and_the_session_is_the_old_one() {
    let desk = Desk::new("silent-rows-none");
    assert_eq!(desk.picked(), None);
    assert!(!desk.app.is_dirty() && !desk.shown().selected && desk.on().is_empty());
    assert_eq!(desk.version(), 1);
    assert!(!std::fs::read_to_string(desk.session_file()).unwrap().contains("silent_rows"));
}

#[test]
fn a_picked_drum_is_its_lane_and_never_the_one_on_the_same_note() {
    let mut desk = Desk::new("silent-rows-pick");
    desk.app.set_silent_by_drum(&desk.drums, true).unwrap();
    assert_eq!(desk.picked(), lanes(&[]), "none is not every hit");
    desk.pick("Snare", true);
    assert_eq!((desk.picked(), desk.on()), (lanes(&["drum-hitclap5"]), vec!["Snare".to_owned()]));
    desk.app.set_silent_hitnormals(false);
    assert_eq!(desk.picked(), lanes(&["drum-hitclap5"]), "the picks do not depend on the switch");

    desk.app.set_silent_by_drum(&desk.drums, false).unwrap();
    assert_eq!((desk.picked(), desk.on()), (None, vec!["Snare".to_owned()]), "every hit again, and the picks wait");
    desk.app.set_silent_by_drum(&desk.drums, true).unwrap();
    assert_eq!(desk.picked(), lanes(&["drum-hitclap5"]));
}

#[test]
fn kick_snare_and_toms_takes_every_sound_of_them_and_each_can_go_again() {
    let mut desk = Desk::new("silent-rows-body");
    let mut kit = kit_of(KIT, &ROWS);
    kit.rows[6].name = "Quiet".into();
    kit.rows[6].kind = DrumKind::Other;
    kit.rows[6].piece = Some("Snare".into());
    desk.load(kit);
    desk.app.pick_silent_kick_snare_toms(&desk.drums).unwrap();
    assert_eq!(desk.on(), ["Kick", "Snare", "Snare Ghost", "Floor Tom", "Quiet"]);
    assert_eq!(desk.picked(), lanes(&["drum-hitnormal", "drum-hitclap5", "soft-hitclap6", "drum-hitfinish8"]));
    desk.pick("Snare Ghost", false);
    assert_eq!(desk.picked(), lanes(&["drum-hitnormal", "drum-hitclap5", "drum-hitfinish8"]));
    let shown = desk.shown();
    assert!(shown.drums[0].is_hitnormal && !shown.drums[1].is_hitnormal);
    assert_eq!(shown.drums[6].sound, None, "a drum without a hitsound can be picked, too");
}

#[test]
fn kick_snare_and_toms_selects_only_those_drums_even_after_a_manual_pick() {
    let mut desk = Desk::new("silent-rows-shortcut");
    desk.pick("Hat", true);
    desk.app.pick_silent_kick_snare_toms(&desk.drums).unwrap();
    assert_eq!(desk.on(), ["Kick", "Snare", "Snare Ghost", "Floor Tom"]);
    desk.pick("Snare Ghost", false);
    desk.save();
    desk.reopen();
    assert_eq!(desk.on(), ["Kick", "Snare", "Floor Tom"]);
}

#[test]
fn drums_on_one_lane_are_on_or_off_together() {
    let mut desk = Desk::new("silent-rows-alias");
    desk.pick("Hat again", true);
    assert_eq!(desk.on(), ["Hat", "Hat again"]);
    assert_eq!(desk.shown().drums[3].shares_with, ["Hat again"]);
    desk.pick("Hat", false);
    assert_eq!((desk.on(), desk.picked()), (vec![], lanes(&[])));

    // Put on the lane of a picked drum later: it is that sound, so it shows as picked.
    desk.pick("Snare", true);
    desk.act(DrumMapAction::AssignRow { row_index: 6, lane_key: Some("BeatmapFile|drum-hitclap5.wav".into()) });
    assert_eq!(desk.on(), ["Snare", "Crash"]);
    desk.pick("Crash", false);
    assert!(desk.on().is_empty());
}

#[test]
fn a_replaced_sample_and_a_twin_of_it_count_as_the_drum() {
    let mut desk = Desk::new("silent-rows-slot");
    std::fs::write(desk.map.with_file_name("other.wav"), wave(9000)).unwrap();
    std::fs::copy(desk.map.with_file_name("other.wav"), desk.map.with_file_name("twin.wav")).unwrap();
    desk.reopen();
    desk.pick("Snare", true);
    let other = SampleIdentity::File("other.wav".into());
    desk.app.doc_session.document.as_mut().unwrap().composer.apply("Replace", |hits| {
        hits.add_hit(MomentId(0), lane("drum-hitclap5"));
        hits.replace_lane(&lane("drum-hitclap5"), other.clone());
    });
    let picked = desk.picked().unwrap();
    assert!(picked.contains(&other), "{picked:?}");
    assert!(picked.contains(&SampleIdentity::File("twin.wav".into())), "the Drums view shows its hits in the same row: {picked:?}");
    assert!(!picked.contains(&lane("soft-hitclap6")), "{picked:?}");
    desk.save();
    desk.reopen();
    assert!(desk.picked().unwrap().contains(&other));
    assert!(!desk.app.is_dirty());
}

#[test]
fn a_pick_alone_is_unsaved_until_a_save_also_after_a_reopen() {
    let mut desk = Desk::new("silent-rows-dirty");
    desk.pick("Hat", true);
    assert!(desk.app.is_dirty(), "no hit plays it, and it is a change all the same");
    desk.pick("Hat", false);
    desk.app.set_silent_by_drum(&desk.drums, false).unwrap();
    assert!(!desk.app.is_dirty(), "back to what the last Save had");

    desk.pick("Hat", true);
    desk.restart();
    assert_eq!(desk.on(), ["Hat", "Hat again"], "a crash loses no pick");
    assert!(desk.app.is_dirty(), "the difficulty is still written the other way");
    desk.save();
    assert!(!desk.app.is_dirty());
    desk.reopen();
    assert!(!desk.app.is_dirty());
    assert_eq!(desk.picked(), lanes(&["soft-hitwhistle7"]));

    // The saved state is the picked one now.
    desk.app.set_silent_by_drum(&desk.drums, false).unwrap();
    assert!(desk.app.is_dirty());
    desk.app.set_silent_by_drum(&desk.drums, true).unwrap();
    assert!(!desk.app.is_dirty());
    // None picked is a state of its own.
    desk.pick("Hat", false);
    desk.save();
    desk.reopen();
    assert!(!desk.app.is_dirty());
    assert_eq!(desk.picked(), lanes(&[]));
}

#[test]
fn a_recovery_copy_brings_its_hits_back_and_the_picks_are_there() {
    let mut desk = Desk::new("silent-rows-recovery");
    desk.pick("Snare", true);
    desk.save();
    desk.app.doc_session.document.as_mut().unwrap().composer.apply("Later", |hits| hits.set_volume(MomentId(0), 33));
    desk.app.poll();
    let offer = desk.app.write_recovery_copy().unwrap().unwrap();
    desk.pick("Hat", true);
    let mut restored = Application::headless_with_projects(desk.scratch.path("data"));
    desk.app = Application::headless();
    restored.restore_recovery(&offer.id).unwrap();
    crate::tests::wait(&mut restored);
    assert!(restored.error().is_none(), "{:?}", restored.error());
    desk.app = restored;
    desk.drums = DrumView::for_editor();
    desk.drums.sync_on_document_open(&mut desk.app);
    assert_eq!(desk.on(), ["Snare", "Hat", "Hat again"]);
    assert!(desk.app.silent_rows_unsaved());
}

#[test]
fn a_save_that_runs_holds_the_picks_and_clears_only_its_own() {
    let mut desk = Desk::new("silent-rows-flight");
    desk.pick("Snare", true);
    desk.app.save();
    assert!(desk.app.is_busy());
    assert!(desk.try_pick("Hat", true).is_err());
    assert_eq!(desk.on(), ["Snare"]);
    poll_until(&mut desk.app, "the Save", |app| !app.is_busy());
    assert!(!desk.app.is_dirty());

    // Even if one came in between, it would stay unsaved.
    let sent = desk.app.session_settings(None, None, None, None).unwrap();
    desk.pick("Hat", true);
    let rows = &mut desk.app.doc_session.document.as_mut().unwrap().silent_rows;
    rows.mark_written(Some(&sent));
    assert!(rows.unsaved());
    let sent = desk.app.session_settings(None, None, None, None).unwrap();
    let rows = &mut desk.app.doc_session.document.as_mut().unwrap().silent_rows;
    rows.mark_written(Some(&sent));
    assert!(!rows.unsaved());
}

#[test]
fn a_pick_that_cannot_be_kept_is_refused() {
    let mut desk = Desk::new("silent-rows-refused");
    desk.pick("Snare", true);
    let mut other = std::fs::read(desk.session_file()).unwrap();
    other.push(b'\n');
    std::fs::write(desk.session_file(), &other).unwrap();
    assert!(desk.try_pick("Hat", true).unwrap_err().contains("changed on disk"));
    assert_eq!(desk.on(), ["Snare"]);
    assert_eq!(std::fs::read(desk.session_file()).unwrap(), other);
}

#[test]
fn renamed_moved_and_reassigned_drums_keep_their_pick() {
    let mut desk = Desk::new("silent-rows-edits");
    desk.pick("Snare", true);
    desk.save();
    desk.act(DrumMapAction::RenameRow { row_index: 1, name: "Backbeat".into() });
    desk.act(DrumMapAction::MoveRow { from_index: 1, to_index: 5 });
    assert_eq!((desk.on(), desk.app.is_dirty()), (vec!["Backbeat".to_owned()], false), "it is written the same way");
    desk.act(DrumMapAction::AssignRow { row_index: 5, lane_key: Some("BeatmapFile|soft-hitclap6.wav".into()) });
    assert!(desk.picked().unwrap().contains(&lane("soft-hitclap6")));
    assert!(!desk.picked().unwrap().contains(&lane("drum-hitclap5")));
    assert!(desk.app.is_dirty(), "the next Save writes other hits alone");
    desk.reopen();
    assert!(desk.on().contains(&"Backbeat".to_owned()));
}

#[test]
fn a_removed_or_unassigned_drum_keeps_its_pick_for_when_it_comes_back() {
    let mut desk = Desk::new("silent-rows-gone");
    desk.pick("Snare", true);
    let before = kit_of(KIT, &ROWS);
    desk.act(DrumMapAction::AssignRow { row_index: 1, lane_key: None });
    assert_eq!((desk.on(), desk.picked()), (vec!["Snare".to_owned()], lanes(&[])));
    desk.load(before.clone());
    assert_eq!(desk.picked(), lanes(&["drum-hitclap5"]));
    desk.act(DrumMapAction::RemoveRows { row_indexes: vec![1] });
    assert_eq!((desk.on(), desk.picked()), (vec![], lanes(&[])));
    desk.reopen();
    desk.load(before);
    assert_eq!(desk.on(), ["Snare"]);
}

/// Auto-detect calls its rows 1, 2, 3 again each time, in the same drum map id.
#[test]
fn an_id_that_now_means_another_drum_is_not_picked() {
    let mut desk = Desk::new("silent-rows-ids");
    desk.pick("Snare", true);
    let mut shifted = ROWS.to_vec();
    shifted.insert(0, ("Ride", Some("BeatmapFile|soft-hitfinish9.wav"), 51));
    desk.load(kit_of(KIT, &shifted));
    assert_eq!(desk.on(), ["Snare"], "the same drum under its new number");
    desk.load(kit_of(KIT, &[("Ride", Some("BeatmapFile|soft-hitfinish9.wav"), 51), ("Hat", Some("BeatmapFile|soft-hitwhistle7.wav"), 42)]));
    assert_eq!((desk.on(), desk.picked()), (vec![], lanes(&[])));
    desk.load(kit_of(KIT, &ROWS));
    assert_eq!(desk.on(), ["Snare"]);
}

#[test]
fn each_drum_map_has_its_own_picks() {
    let mut desk = Desk::new("silent-rows-kits");
    desk.pick("Snare", true);
    // Another kit whose rows have ids of their own, with a Snare as well.
    let mut other = kit_of("11111111-0000-4000-8000-000000000002", &ROWS[1..4]);
    for row in &mut other.rows {
        row.id = row.id.replace("22222222", "33333333");
    }
    desk.load(other);
    assert!(desk.on().is_empty(), "a name alone does not pick a drum");
    assert!(desk.shown().picked_elsewhere);
    desk.pick("Hat", true);
    desk.load(kit_of(KIT, &ROWS));
    assert_eq!(desk.on(), ["Snare"]);

    // A rebuilt map has a new id and the same rows. A copy has new ids for both.
    desk.load(kit_of("11111111-0000-4000-8000-000000000003", &ROWS));
    assert_eq!(desk.on(), ["Snare"]);
    desk.act(DrumMapAction::CopyActiveMap);
    assert_eq!(desk.on(), ["Snare"]);
}

#[test]
fn an_older_build_refuses_the_session_and_an_unknown_one_stays_as_it_is() {
    let mut desk = Desk::new("silent-rows-version");
    desk.pick("Snare", true);
    assert_eq!(desk.version(), 3, "1 and 2 are what older builds read");
    let settings = desk.app.session_settings(None, None, None, None).unwrap();
    let bytes = encode(&settings).unwrap();
    assert_eq!(parse(&bytes).unwrap(), settings);
    let as_version = |version: u32| {
        let mut file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        file["version"] = version.into();
        serde_json::to_vec(&file).unwrap()
    };
    for version in [1, 2, 4] {
        assert_eq!(parse(&as_version(version)).unwrap_err(), format!("Unsupported session file version {version}"));
    }

    let file = desk.session_file();
    std::fs::write(&file, as_version(4)).unwrap();
    desk.restart();
    assert!(desk.app.document().unwrap().project_save_block.is_some());
    assert!(desk.app.set_silent_by_drum(&desk.drums, false).unwrap_err().contains("version 4"));
    desk.app.save();
    assert!(desk.app.error().unwrap().contains("version 4"), "{:?}", desk.app.error());
    assert_eq!(std::fs::read(&file).unwrap(), as_version(4));
}

#[test]
fn a_project_file_takes_the_picks_along_and_a_pick_is_unsaved_work_in_it() {
    let mut desk = Desk::new("silent-rows-project");
    desk.pick("Snare", true);
    desk.save();
    let target = desk.scratch.path("Song.dawsuhs");
    desk.app.save_project_as(target.clone());
    let settled = |app: &mut Application| !app.is_mapset_busy() && !app.is_song_loading();
    poll_until(&mut desk.app, "Save project as", settled);
    assert!(desk.app.error().is_none(), "{:?}", desk.app.error());
    assert_eq!(desk.app.project_file(), Some(target.as_path()));
    desk.drums.sync_on_document_open(&mut desk.app);
    assert_eq!(desk.on(), ["Snare"]);
    desk.app.check_project_now();
    assert!(!desk.app.is_dirty(), "{}", desk.app.status());

    desk.pick("Floor Tom", true);
    desk.app.check_project_now();
    assert!(desk.app.project_unsaved());
    save(&mut desk.app);
    desk.app.check_project_now();
    assert!(!desk.app.is_dirty(), "{}", desk.app.status());

    // On another computer.
    desk.app = Application::headless();
    let mut there = Application::headless_with_projects(desk.scratch.path("there"));
    there.request_open(target);
    poll_until(&mut there, "the project", settled);
    assert!(there.error().is_none(), "{:?}", there.error());
    desk.app = there;
    desk.drums = DrumView::for_editor();
    desk.drums.sync_on_document_open(&mut desk.app);
    assert_eq!((desk.on(), desk.picked()), (vec!["Snare".to_owned(), "Floor Tom".into()], lanes(&["drum-hitclap5", "drum-hitfinish8"])));
    assert!(!desk.app.is_dirty());
}

#[test]
fn picks_wait_for_a_kit_when_the_difficulty_has_none_saved() {
    let mut desk = Desk::new("silent-rows-no-kit");
    desk.app.set_saved_drum_map(None, None);
    desk.drums.per_diff.clear();
    desk.drums.bump_revision();
    assert!(desk.shown().drums.is_empty());
    assert!(desk.app.set_silent_by_drum(&desk.drums, true).is_err());
    let map = desk.path();
    desk.drums.ensure_initialized(&mut desk.app, &map).unwrap();
    assert!(!desk.shown().drums.is_empty(), "Drum Map Setup shows one before it is saved");
    assert_eq!(desk.app.saved_drum_map(), (None, None), "looking saves nothing");
    desk.app.pick_silent_kick_snare_toms(&desk.drums).unwrap();
    assert!(desk.app.saved_drum_map().0.is_some());
    assert!(!desk.on().is_empty());
}
