//! A renamed difficulty or a moved mapset is found again, and every record comes along.

use super::*;
use crate::open_project::{OpenFailed, Roots};
use crate::original_snapshot::{META_FILE, capture_once, snapshot_dir};
use crate::project::HsCircleOwnership;
use crate::project_file::moved::find::{Same, same};
use crate::project_file::moved::{Answer, Moved, MovedQuestion, STOP_AFTER, Search, Was};
use dawsu_foundation::safe_write::{self, BackupPolicy};
use dawsu_osu_format::OsuFile;
use std::fs;

const SONG: &str = "Artist - Song (Mapper)";

/// A map with circles at these times and places.
fn map_text(version: &str, id: i64, circles: impl Iterator<Item = (i64, i64)>) -> String {
    let circles: String = circles.map(|(time, x)| format!("{x},100,{time},1,0,0:0:0:0:\r\n")).collect();
    format!(
        "osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\nMode: 0\r\n\r\n[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:{version}\r\nBeatmapID:{id}\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n{circles}"
    )
}

fn hard() -> impl Iterator<Item = (i64, i64)> {
    (0..40).map(|n| (1000 + 250 * n, 10 + (n * 37) % 400))
}

fn normal() -> impl Iterator<Item = (i64, i64)> {
    (0..20).map(|n| (1000 + 500 * n, 15 + (n * 91) % 400))
}

/// A mapset in a scratch folder, and dawsu!'s data beside it.
struct Set {
    scratch: Scratch,
    here: Computer,
    folder: PathBuf,
    recent: Vec<PathBuf>,
}

impl Set {
    /// Each difficulty was opened, and has a song offset of its own to tell it by.
    fn new(name: &str, difficulties: &[(&str, String, f64)]) -> Self {
        let scratch = Scratch::new(name);
        let here = Computer::new(&scratch, "data");
        let folder = scratch.path("Songs/1 Artist - Song");
        fs::create_dir_all(&folder).unwrap();
        let folder = folder.canonicalize().unwrap();
        let set = Self { scratch, here, folder, recent: Vec::new() };
        for (version, text, _) in difficulties {
            fs::write(set.map(version), text).unwrap();
        }
        capture_once(&set.here.data, &set.folder).unwrap();
        for (version, _, offset) in difficulties {
            set.work(version, *offset);
        }
        set
    }

    fn map(&self, version: &str) -> PathBuf {
        self.folder.join(format!("{SONG} [{version}].osu"))
    }

    /// As if the difficulty was never opened.
    fn forget_session(&self, version: &str) {
        for file in Project::files(&self.here.projects, &self.map(version)) {
            let _ = fs::remove_file(file);
        }
    }

    fn work(&self, version: &str, offset: f64) {
        self.here.save_session(&self.map(version), |settings| settings.song_offset = offset);
    }

    /// osu! gives a difficulty another name and saves `text`.
    fn rename(&self, old: &str, new: &str, text: &str) {
        fs::remove_file(self.map(old)).unwrap();
        fs::write(self.map(new), text.replace(&format!("Version:{old}"), &format!("Version:{new}"))).unwrap();
    }

    fn search(&self) -> Search {
        let roots = Roots { data: self.here.data.clone(), projects: self.here.projects.clone(), legacy: None };
        Search { roots: Some(roots), backups: self.here.data.join("backups"), recent: self.recent.clone(), may_ask: true, ..Search::default() }
    }

    fn open(&self, version: &str) -> Result<Moved, OpenFailed> {
        self.search().run(&self.map(version), None)
    }

    /// Opens a difficulty where nothing is asked, and leaves every map file as it was.
    fn opens(&self, version: &str) -> Moved {
        let maps = tree(&self.folder);
        let moved = self.open(version).unwrap();
        assert_eq!(tree(&self.folder), maps, "opening writes nothing into the map folder");
        moved
    }

    fn asks(&self, version: &str) -> MovedQuestion {
        let records = self.records();
        let Err(OpenFailed::AskMoved(question)) = self.open(version) else { panic!("[{version}] does not ask") };
        assert_eq!(self.records(), records, "nothing moves before the answer");
        question
    }

    fn records(&self) -> BTreeMap<String, Vec<u8>> {
        tree(&self.here.data)
    }

    /// The song offset that dawsu! keeps for a map, if it has work for it.
    fn offset_at(&self, map: &Path) -> Option<f64> {
        let project = Project::load(&self.here.projects, None, map).unwrap();
        project.has_saved_file.then_some(project.settings.song_offset)
    }

    fn offset(&self, version: &str) -> Option<f64> {
        self.offset_at(&self.map(version))
    }

    /// The whole folder goes to another place.
    fn move_to(&mut self, place: &str) -> PathBuf {
        let new = self.scratch.path(place);
        fs::create_dir_all(new.parent().unwrap()).unwrap();
        fs::rename(&self.folder, &new).unwrap();
        std::mem::replace(&mut self.folder, new.canonicalize().unwrap())
    }
}

fn names(moved: &Moved) -> Vec<(String, String)> {
    let name = |map: &Path| crate::project_file::moved::difficulty_name(map);
    moved.maps.iter().map(|(old, new)| (name(old), name(new))).collect()
}

fn called(question: &MovedQuestion) -> Vec<String> {
    let Was::Called(names) = &question.was else { panic!("{question:?}") };
    names.iter().map(|map| crate::project_file::moved::difficulty_name(map)).collect()
}

fn read(text: &str) -> OsuFile {
    OsuFile::read(text.as_bytes().to_vec()).file
}

#[test]
fn a_difficulty_name_keeps_its_own_brackets() {
    let map = PathBuf::from(format!("{SONG} [Hard [v2]].osu"));
    assert_eq!(crate::project_file::moved::difficulty_name(&map), "Hard [v2]");
}

#[test]
fn a_renamed_difficulty_is_found_whatever_else_changed_in_it() {
    let text = map_text("Hard", 0, hard());
    let moved = map_text("Hard", 0, hard().map(|(time, x)| if time < 2000 { (time, 450) } else { (time, x) }));
    let later = map_text("Hard", 0, hard().map(|(time, x)| (time + 12, x)));
    for (n, now) in [text.clone(), moved, later].iter().enumerate() {
        let set = Set::new(&format!("moved-sure-{n}"), &[("Hard", text.clone(), -77.), ("Normal", map_text("Normal", 0, normal()), -5.)]);
        set.rename("Hard", "Insane", now);
        let moved = set.opens("Insane");
        assert_eq!(names(&moved), [("Hard".into(), "Insane".into())], "case {n}");
        assert_eq!((set.offset("Insane"), set.offset("Hard"), set.offset("Normal")), (Some(-77.), None, Some(-5.)));
        assert!(moved.notices[0].body.contains("It was called [Hard] before."), "{:?}", moved.notices);
        // The session says which map it is for now, so the next move finds it, too.
        assert_eq!(Project::map_of(&Project::files(&set.here.projects, &set.map("Insane"))[0]), Some(set.map("Insane")));
    }

    // The same bytes under a new name, as a program that is not osu! does it.
    let set = Set::new("moved-sure-bytes", &[("Hard", map_text("Hard", 0, hard().take(1)), -77.)]);
    fs::rename(set.map("Hard"), set.map("Insane")).unwrap();
    set.opens("Insane");
    assert_eq!(set.offset("Insane"), Some(-77.));
}

#[test]
fn another_difficulty_gets_nothing_and_nothing_is_asked() {
    let set = Set::new("moved-other", &[("Hard", map_text("Hard", 0, hard()), -77.)]);
    fs::remove_file(set.map("Hard")).unwrap();
    fs::write(set.map("Extra"), map_text("Extra", 0, normal())).unwrap();
    assert!(set.opens("Extra").maps.is_empty());
    assert_eq!((set.offset("Hard"), set.offset("Extra")), (Some(-77.), None));

    // The old one is still there: a copy, which starts new.
    let set = Set::new("moved-copy", &[("Hard", map_text("Hard", 0, hard()), -77.)]);
    fs::copy(set.map("Hard"), set.map("Copy")).unwrap();
    assert!(set.opens("Copy").maps.is_empty());
    assert_eq!((set.offset("Hard"), set.offset("Copy")), (Some(-77.), None));
}

#[test]
fn with_two_that_fit_dawsu_asks() {
    let text = map_text("Hard", 0, hard());
    // Two old names.
    let set = Set::new("moved-two-old", &[("Hard", text.clone(), -77.), ("Hard2", text.replace("Version:Hard", "Version:Hard2"), -5.)]);
    fs::remove_file(set.map("Hard2")).unwrap();
    set.rename("Hard", "Insane", &text);
    let question = set.asks("Insane");
    let mut both = called(&question);
    both.sort();
    assert_eq!(both, ["Hard", "Hard2"]);
    set.search().run(&set.map("Insane"), Some(&Answer::Was(set.map("Hard2")))).unwrap();
    assert_eq!((set.offset("Insane"), set.offset("Hard"), set.offset("Hard2")), (Some(-5.), Some(-77.), None));

    // Two new names.
    let set = Set::new("moved-two-new", &[("Hard", text.clone(), -77.)]);
    fs::copy(set.map("Hard"), set.map("Extra")).unwrap();
    set.rename("Hard", "Insane", &text);
    assert_eq!(called(&set.asks("Insane")), ["Hard"]);
    assert_eq!(called(&set.asks("Extra")), ["Hard"]);
    assert!(set.search().run(&set.map("Insane"), Some(&Answer::New)).unwrap().maps.is_empty());
    assert_eq!((set.offset("Insane"), set.offset("Hard")), (None, Some(-77.)));

    // A copy that has work of its own fits as well.
    let set = Set::new("moved-copy-with-work", &[("Hard", text.clone(), -77.), ("Copy", text.replace("Version:Hard", "Version:Copy"), -5.)]);
    set.rename("Hard", "Insane", &text);
    assert_eq!(called(&set.asks("Insane")), ["Hard"]);
}

#[test]
fn only_real_ids_say_something() {
    let map = |id, circles: &mut dyn Iterator<Item = (i64, i64)>| read(&map_text("Hard", id, circles));
    assert_eq!(same(&map(5, &mut hard()), &map(6, &mut hard()), true), Same::No, "two real IDs that differ");
    assert_eq!(same(&map(5, &mut hard().take(3)), &map(5, &mut hard().take(4)), true), Same::Sure);
    for none in [0, -1] {
        assert_eq!(same(&map(none, &mut hard().take(3)), &map(none, &mut hard().take(4)), true), Same::Maybe);
        assert_eq!(same(&map(none, &mut hard()), &map(7, &mut hard()), true), Same::Sure, "uploaded since");
        assert_eq!(same(&map(none, &mut hard()), &map(none, &mut normal()), true), Same::No);
    }
    assert_eq!(same(&map(5, &mut hard()), &map(5, &mut normal()), true), Same::Maybe, "mapped anew under one ID");
    assert_eq!(same(&map(5, &mut hard().take(3)), &map(5, &mut hard().take(4)), false), Same::Maybe, "in another folder");
    let taiko = read(&map_text("Hard", 0, hard()).replace("Mode: 0", "Mode: 1"));
    assert_eq!(same(&map(0, &mut hard()), &taiko, true), Same::No);
}

#[test]
fn a_hitsound_difficulty_that_was_saved_once_is_found_by_its_circles() {
    let empty = map_text("Hitsounds", 0, std::iter::empty());
    let circles = |n: i64| (0..n).map(|n| format!("256,192,{},1,8,0:0:0:0:\r\n", 1000 + 250 * n)).collect::<String>();
    for with_times in [true, false] {
        let set = Set::new("moved-hitsounds", &[("Hitsounds", empty.clone(), -77.)]);
        let saved = format!("{empty}{}", circles(20));
        let file = read(&saved);
        let made = file.hit_objects().iter().map(|object| object.line()).collect();
        let owned = HsCircleOwnership::capture(&file, saved.as_bytes(), &made).unwrap();
        let owned = if with_times { owned.with_times(&file) } else { owned };
        set.here.save_session(&set.map("Hitsounds"), |settings| settings.hs_circle_ownership = Some(owned));
        // One circle more, and another name.
        set.rename("Hitsounds", "HS", &format!("{empty}{}", circles(21)));
        if with_times {
            set.opens("HS");
            assert_eq!(set.offset("HS"), Some(-77.));
        } else {
            assert_eq!(called(&set.asks("HS")), ["Hitsounds"]);
        }
    }
}

#[cfg(windows)]
#[test]
fn an_open_without_a_gone_name_reads_no_other_difficulty() {
    use std::os::windows::fs::OpenOptionsExt;
    let set = Set::new("moved-no-reads", &[("Hard", map_text("Hard", 0, hard()), -77.), ("Easy", map_text("Easy", 0, normal()), -5.)]);
    // Another program holds the one that opens: reading it would fail, and it is read with the others.
    let _held = fs::OpenOptions::new().read(true).share_mode(0).open(set.map("Hard")).unwrap();
    assert!(set.open("Hard").unwrap().maps.is_empty());
    fs::remove_file(set.map("Easy")).unwrap();
    assert!(
        matches!(set.open("Hard"), Err(OpenFailed::Error(error)) if error.starts_with("dawsu! found earlier work") && error.ends_with("Nothing is lost. Try again."))
    );
}

/// The folder of `set` is gone, and one from the internet has a difficulty with this text.
fn downloaded(set: &mut Set, version: &str, text: &str) {
    set.move_to("Downloads/1 Artist - Song");
    fs::write(set.map(version), text).unwrap();
}

#[test]
fn a_folder_with_a_copied_id_gets_no_work_without_the_question() {
    let some = hard().enumerate().map(|(n, (time, x))| if n % 10 < 7 { (time, x) } else { (time, 450) });
    let few: Vec<_> = hard().take(3).collect();
    for (n, circles) in [few, some.collect(), normal().collect()].into_iter().enumerate() {
        let mut set = Set::new(&format!("moved-copied-id-{n}"), &[("Hard", map_text("Hard", 5, hard()), -77.)]);
        downloaded(&mut set, "Hard", &map_text("Hard", 5, circles.into_iter()));
        assert!(matches!(set.asks("Hard").was, Was::In(_)), "case {n}");
    }

    // The same names and nothing else.
    let mut set = Set::new("moved-copied-name", &[("Hard", map_text("Hard", 0, hard()), -77.)]);
    downloaded(&mut set, "Hard", &map_text("Hard", 0, normal()));
    let records = set.records();
    assert!(set.opens("Hard").maps.is_empty());
    assert_eq!(set.records(), records);
}

#[test]
fn a_difficulty_full_of_circles_is_not_every_hitsound_difficulty() {
    let empty = map_text("Hitsounds", 0, std::iter::empty());
    let circles = |step: usize| (1000..6000).step_by(step).map(|time| format!("256,192,{time},1,8,0:0:0:0:\r\n")).collect::<String>();
    let mut set = Set::new("moved-full-of-circles", &[("Hitsounds", empty.clone(), -77.)]);
    let saved = format!("{empty}{}", circles(250));
    let file = read(&saved);
    let made = file.hit_objects().iter().map(|object| object.line()).collect();
    let owned = HsCircleOwnership::capture(&file, saved.as_bytes(), &made).unwrap().with_times(&file);
    set.here.save_session(&set.map("Hitsounds"), |settings| settings.hs_circle_ownership = Some(owned));
    downloaded(&mut set, "Hitsounds", &format!("{empty}{}", circles(2)));
    set.asks("Hitsounds");
}

#[cfg(windows)]
#[test]
fn a_huge_file_in_the_folder_is_not_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let text = map_text("Hard", 0, hard());
    let set = Set::new("moved-huge", &[("Hard", text.clone(), -77.)]);
    set.rename("Hard", "Insane", &text);
    // Reading it would fail.
    let huge = fs::OpenOptions::new().write(true).create_new(true).share_mode(0).open(set.map("Huge")).unwrap();
    huge.set_len(33 * 1024 * 1024).unwrap();
    set.open("Insane").unwrap();
    assert_eq!(set.offset("Insane"), Some(-77.));
}

fn write_keysounds(set: &Set, version: &str, text: &str) {
    stores::create(&stores::keysounds_path(&set.here.roots(), &set.map(version)), text.as_bytes()).unwrap();
}

fn keysounds(set: &Set, version: &str) -> Option<String> {
    stores::read(&stores::keysounds_path(&set.here.roots(), &set.map(version))).unwrap().map(|bytes| String::from_utf8(bytes).unwrap())
}

#[test]
fn a_chain_of_new_names_gives_each_difficulty_its_own() {
    let (hard, normal) = (map_text("Hard", 0, hard()), map_text("Normal", 0, normal()));
    for opened in ["Insane", "Hard"] {
        let set = Set::new("moved-chain", &[("Hard", hard.clone(), -77.), ("Normal", normal.clone(), -5.)]);
        write_keysounds(&set, "Normal", "of normal");
        set.rename("Hard", "Insane", &hard);
        set.rename("Normal", "Hard", &normal);
        set.opens(opened);
        assert_eq!((set.offset("Insane"), set.offset("Hard"), set.offset("Normal")), (Some(-77.), Some(-5.), None), "{opened} first");
        assert_eq!((keysounds(&set, "Insane"), keysounds(&set, "Hard")), (None, Some("of normal".into())));

        // The original files still say that [Hard] was the other one. Its work stays all the same.
        set.rename("Insane", "Extreme", &hard);
        set.opens("Extreme");
        assert_eq!((set.offset("Extreme"), set.offset("Hard"), set.offset("Insane")), (Some(-77.), Some(-5.), None));
    }
}

#[test]
fn a_chain_with_a_difficulty_that_was_never_opened_mixes_nothing_up() {
    let (hard, normal) = (map_text("Hard", 0, hard()), map_text("Normal", 0, normal()));
    for opened in ["Insane", "Hard"] {
        let set = Set::new("moved-chain-unopened", &[("Hard", hard.clone(), -77.), ("Normal", normal.clone(), -5.)]);
        set.forget_session("Normal");
        set.rename("Hard", "Insane", &hard);
        set.rename("Normal", "Hard", &normal);
        set.opens(opened);
        assert_eq!((set.offset("Insane"), set.offset("Hard")), (Some(-77.), None), "{opened} first");
    }
    // A difficulty that was only deleted changes nothing for the others.
    let set = Set::new("moved-only-deleted", &[("Hard", hard, -77.), ("Normal", normal, -5.)]);
    set.forget_session("Normal");
    fs::remove_file(set.map("Normal")).unwrap();
    assert!(set.opens("Hard").maps.is_empty());
    assert_eq!(set.offset("Hard"), Some(-77.));
}

#[test]
fn a_difficulty_that_was_mapped_anew_keeps_its_work_beside_a_copy_of_the_old_one() {
    let text = map_text("Hard", 0, hard());
    for normal_had_work in [false, true] {
        let set = Set::new("moved-mapped-anew", &[("Hard", text.clone(), -77.), ("Normal", map_text("Normal", 0, normal()), -5.)]);
        if !normal_had_work {
            set.forget_session("Normal");
        }
        fs::remove_file(set.map("Normal")).unwrap();
        fs::write(set.map("Hard old"), text.replace("Version:Hard", "Version:Hard old")).unwrap();
        // The same rhythm at other places.
        fs::write(set.map("Hard"), map_text("Hard", 0, hard().map(|(time, x)| (time, x + 60)))).unwrap();
        assert!(set.opens("Hard").maps.is_empty());
        assert_eq!((set.offset("Hard"), set.offset("Hard old")), (Some(-77.), None));
    }
}

#[test]
fn a_typo_and_back_shows_the_newest_work() {
    let text = map_text("Hard", 0, hard());
    let set = Set::new("moved-typo", &[("Hard", text.clone(), -77.)]);
    set.rename("Hard", "Hrad", &text);
    set.opens("Hrad");
    set.work("Hrad", -12.);
    set.rename("Hrad", "Hard", &text);
    // The original files have a [Hard] too, so it could have been there all the time.
    assert_eq!(called(&set.asks("Hard")), ["Hrad"]);
    set.search().run(&set.map("Hard"), Some(&Answer::Was(set.map("Hrad")))).unwrap();
    assert_eq!((set.offset("Hard"), set.offset("Hrad")), (Some(-12.), None));
}

#[test]
fn the_rows_of_a_renamed_difficulty_in_the_mapsets_records_follow() {
    let text = map_text("Hard", 0, hard());
    let set = Set::new("moved-rows", &[("Hard", text.clone(), -77.)]);
    let roots = set.here.roots();
    let file = |version: &str| format!("{SONG} [{version}].osu");
    let (old, lower) = (file("Hard"), file("Hard").to_lowercase());
    let write = |store: stores::MapsetStore, value: Value| stores::create(&store.path(&roots, &set.folder), &serde_json::to_vec(&value).unwrap()).unwrap();
    write(
        stores::MapsetStore::SharedBase,
        json!({"version": 1, "enabled": true, "source_difficulty": "Hard", "moments": [], "overrides_by_diff": {lower.clone(): [1000]}}),
    );
    write(stores::MapsetStore::VolumeCurves, json!({"version": 1, "curves": {lower: {"points": [{"timeMs": 1000, "volume": 40, "curve": "step"}]}}}));
    write(stores::MapsetStore::ExportManifest, json!({"version": 1, "sliderHistory": {"tickIndices": [3], "tickTimesByDiff": {old: [1500]}}}));
    set.rename("Hard", "Insane", &text);
    set.opens("Insane");
    let value = |store: stores::MapsetStore| serde_json::from_slice::<Value>(&fs::read(store.path(&roots, &set.folder)).unwrap()).unwrap();
    let rows = |value: &Value| value.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(rows(&value(stores::MapsetStore::SharedBase)["overrides_by_diff"]), [file("Insane").to_lowercase()]);
    assert_eq!(rows(&value(stores::MapsetStore::VolumeCurves)["curves"]), [file("Insane").to_lowercase()]);
    assert_eq!(rows(&value(stores::MapsetStore::ExportManifest)["sliderHistory"]["tickTimesByDiff"]), [file("Insane")]);
}

/// Runs `open` with a stop after 0, 1, 2… records, each on a fresh set, until it gets through.
fn stopped_after_each(mut check: impl FnMut(&mut dyn FnMut(&Set, &str) -> bool)) {
    for records in 0.. {
        let mut finished = false;
        check(&mut |set, version| {
            STOP_AFTER.set(Some(records));
            finished = set.open(version).is_ok();
            STOP_AFTER.set(None);
            finished
        });
        if finished {
            assert!(records > 3, "it stopped at least a few times");
            return;
        }
    }
}

#[test]
fn a_rename_that_was_cut_off_goes_on_at_the_next_open() {
    let text = map_text("Hard", 0, hard());
    stopped_after_each(|open| {
        let set = Set::new("moved-cut-off", &[("Hard", text.clone(), -77.)]);
        write_keysounds(&set, "Hard", "of hard");
        let roots = set.here.roots();
        stores::create(&stores::last_export_path(&roots, &set.map("Hard")).unwrap(), &last_export_record()).unwrap();
        set.rename("Hard", "Insane", &text);
        let places = || {
            let [old, new] = ["Hard", "Insane"].map(|version| {
                let map = set.map(version);
                let mut all = Project::files(&set.here.projects, &map);
                all.extend([stores::keysounds_path(&roots, &map), stores::last_export_path(&roots, &map).unwrap()]);
                all
            });
            old.into_iter().zip(new)
        };
        open(&set, "Insane");
        for (old, new) in places() {
            assert!(old.exists() != new.exists(), "{} is in exactly one place", old.display());
        }
        set.opens("Insane");
        assert!(places().all(|(old, new)| !old.exists() && new.exists()));
        assert_eq!((set.offset("Insane"), keysounds(&set, "Insane")), (Some(-77.), Some("of hard".into())));
    });
}

#[test]
fn a_record_at_the_new_name_is_never_replaced() {
    let text = map_text("Hard", 0, hard());
    let set = Set::new("moved-taken", &[("Hard", text.clone(), -77.)]);
    write_keysounds(&set, "Hard", "of hard");
    write_keysounds(&set, "Insane", "there already");
    set.rename("Hard", "Insane", &text);
    let moved = set.opens("Insane");
    assert_eq!((keysounds(&set, "Hard"), keysounds(&set, "Insane")), (Some("of hard".into()), Some("there already".into())));
    assert_eq!(set.offset("Insane"), Some(-77.));
    assert!(moved.notices.iter().any(|note| note.stays && note.body.contains("The work for [Hard] is still kept")), "{:?}", moved.notices);
}

/// Two difficulties with every record that dawsu! can keep.
fn full_set(name: &str) -> Set {
    let set = Set::new(name, &[("Easy", map_text("Easy", 0, normal()), -5.), ("Hard", map_text("Hard", 0, hard()), -77.)]);
    let sha256 = fill_records(&set.here, &set.map("Hard"));
    let roots = set.here.roots();
    for version in ["Easy", "Hard"] {
        write_keysounds(&set, version, version);
    }
    let generated = json!({"version": 1, "file_name": "Hitsounds.osu", "sha256": sha256, "mixes": []});
    stores::create(&stores::generated_path(&roots, &set.map("Easy")), &serde_json::to_vec(&generated).unwrap()).unwrap();
    let key = crate::pending::mapset_key(&set.folder);
    stores::create(&set.here.data.join("pending-names").join(key).join("soft-hitclap9.wav"), b"").unwrap();
    set
}

/// The records of the mapset in its folder that move: not the locks, the journal and who has it open.
fn moving(set: &Set) -> Vec<PathBuf> {
    let stays = |path: &PathBuf| {
        path.extension().is_some_and(|e| e == "lock") || ["mapset-locks", "sessions"].iter().any(|dir| path.starts_with(set.here.data.join(dir)))
    };
    let mut records = stores::records(&set.here.roots(), &set.folder);
    records.retain(|path| !stays(path));
    records
}

#[test]
fn every_store_comes_along_with_a_moved_folder() {
    let mut set = full_set("moved-folder");
    let before = moving(&set);
    for record in &before {
        assert!(record.exists(), "{} is not in this test. A new store must be moved, too", record.display());
    }
    set.move_to("Elsewhere/another name");
    let moved = set.opens("Hard");
    for (old, new) in before.iter().zip(moving(&set)) {
        assert!(!old.exists(), "{} stayed", old.display());
        assert!(new.exists(), "{} did not arrive", new.display());
    }
    assert_eq!((set.offset("Hard"), set.offset("Easy")), (Some(-77.), Some(-5.)));
    assert_eq!((keysounds(&set, "Hard"), keysounds(&set, "Easy")), (Some("Hard".into()), Some("Easy".into())));
    assert_eq!(moved.notices[0].title, "Found this map's earlier work");
    assert!(stores::last_export_path(&set.here.roots(), &set.map("Hard")).unwrap().exists());
}

#[test]
fn revert_goes_back_to_the_real_original_after_a_move() {
    let mut set = full_set("moved-revert");
    let original = fs::read(set.map("Hard")).unwrap();
    fs::write(set.map("Hard"), map_text("Hard", 0, hard().skip(2))).unwrap();
    set.move_to("Elsewhere/1 Artist - Song");
    set.opens("Hard");
    assert!(!capture_once(&set.here.data, &set.folder).unwrap(), "the first copy is still the original");
    assert_eq!(fs::read(snapshot_dir(&set.here.data, &set.folder).join(set.map("Hard").file_name().unwrap())).unwrap(), original);
}

#[test]
fn a_move_that_was_cut_off_goes_on_at_the_next_open() {
    stopped_after_each(|open| {
        let mut set = full_set("moved-folder-cut-off");
        let before = moving(&set);
        set.move_to("Elsewhere/another name");
        let after = moving(&set);
        open(&set, "Hard");
        for (old, new) in before.iter().zip(&after) {
            assert!(old.exists() != new.exists(), "{} is in exactly one place", old.display());
        }
        let snapshot = snapshot_dir(&set.here.data, &set.folder);
        assert!(!snapshot.exists() || snapshot.join(META_FILE).is_file(), "never half");
        for version in ["Hard", "Easy"] {
            set.opens(version);
        }
        assert!(after.iter().all(|record| record.exists()) && !before.iter().any(|record| record.exists()));
    });
}

#[test]
fn a_whole_songs_folder_moves_and_every_mapset_is_found() {
    let scratch = Scratch::new("moved-songs");
    let here = Computer::new(&scratch, "data");
    let map = |songs: &str, n: i64| scratch.path(songs).join(format!("{n} Artist - Song {n}")).join(format!("Artist - Song {n} (Mapper) [Hard].osu"));
    let text = |n: i64| map_text("Hard", 0, hard().map(move |(time, x)| (time + n * 7, x + n)));
    for n in 0..6 {
        let map = map("Songs", n);
        fs::create_dir_all(map.parent().unwrap()).unwrap();
        fs::write(&map, text(n)).unwrap();
        capture_once(&here.data, map.parent().unwrap()).unwrap();
        here.save_session(&map, |settings| settings.song_offset = -10. - n as f64);
    }
    let recent = vec![map("Songs", 0).canonicalize().unwrap()];
    fs::rename(scratch.path("Songs"), scratch.path("Moved")).unwrap();
    let roots = Roots { data: here.data.clone(), projects: here.projects.clone(), legacy: None };
    let search = Search { roots: Some(roots), backups: here.data.join("backups"), recent, may_ask: true, ..Search::default() };
    for n in 0..6 {
        let moved = search.run(&map("Moved", n), None).unwrap();
        assert_eq!(moved.maps.len(), 1, "mapset {n}");
        assert_eq!(moved.recent.len(), usize::from(n == 0), "Recent follows");
        assert_eq!(here.session(&map("Moved", n)).song_offset, -10. - n as f64);
    }
}

#[test]
fn work_at_the_new_place_stays_and_the_rest_comes_along() {
    let mut set = full_set("moved-has-work");
    let old = set.move_to("Elsewhere/1 Artist - Song");
    set.work("Hard", -1.);
    let moved = set.opens("Easy");
    assert_eq!((set.offset("Easy"), set.offset("Hard")), (Some(-5.), Some(-1.)));
    assert_eq!(set.offset_at(&old.join(set.map("Hard").file_name().unwrap())), Some(-77.), "the older work is kept");
    let [note] = &moved.notices[..] else { panic!("{:?}", moved.notices) };
    assert_eq!((note.title.as_str(), note.stays), ("Some difficulties already have work here", true));
    assert_eq!(note.body, "dawsu! did not replace it. The work for [Hard] is still kept for the old folder.");
}

#[test]
fn the_marker_of_a_cut_off_write_stays_with_the_old_folder() {
    let mut set = full_set("moved-marker");
    let [_, marker] = stores::lock_files(&set.here.roots(), &set.folder);
    stores::create(&marker, b"[]").unwrap();
    set.move_to("Elsewhere/1 Artist - Song");
    set.opens("Hard");
    assert_eq!(set.offset("Hard"), Some(-77.));
    assert!(marker.exists());
    crate::original_snapshot::lock(&set.here.data, &set.folder).unwrap();
}

#[test]
fn a_mapset_that_was_copied_opens_as_new() {
    let mut set = full_set("moved-copied-set");
    let copy = set.scratch.path("Elsewhere/1 Artist - Song");
    fs::create_dir_all(&copy).unwrap();
    for version in ["Easy", "Hard"] {
        fs::copy(set.map(version), copy.join(set.map(version).file_name().unwrap())).unwrap();
    }
    let old = std::mem::replace(&mut set.folder, copy.canonicalize().unwrap());
    let records = set.records();
    assert!(set.opens("Hard").maps.is_empty());
    assert_eq!(set.records(), records);
    assert_eq!(set.offset_at(&old.join(set.map("Hard").file_name().unwrap())), Some(-77.));
}

#[test]
fn a_mapset_that_is_open_in_another_window_is_left_alone() {
    let mut set = full_set("moved-open");
    let marks = set.here.data.join("sessions").join(crate::pending::mapset_key(&set.folder));
    set.move_to("Elsewhere/1 Artist - Song");
    fs::create_dir_all(&marks).unwrap();
    let mark = fs::File::create(marks.join("99999999-0.lock")).unwrap();
    mark.try_lock().unwrap();
    assert!(matches!(set.open("Hard"), Err(OpenFailed::Error(error)) if error.contains("open at its old place in another dawsu! window")));
    assert_eq!((set.offset("Hard"), set.offset("Easy"), keysounds(&set, "Hard")), (None, None, None), "nothing moved");
    drop(mark);
    set.opens("Hard");
    assert_eq!(set.offset("Hard"), Some(-77.));
}

/// With one object nothing is sure, so the folder is a question.
#[test]
fn a_folder_that_only_might_be_the_one_is_asked_about() {
    let text = map_text("Hard", 0, hard().take(1));
    let mut set = Set::new("moved-ask-folder", &[("Hard", text.clone(), -77.)]);
    let old = set.move_to("Elsewhere/another name");
    set.rename("Hard", "Insane", &map_text("Hard", 0, hard().take(2)));
    let question = set.asks("Insane");
    assert_eq!(question.was, Was::In(old.clone()));
    assert_eq!(question.title(), "Did you move this map here?");
    let said = question.yes(0).unwrap();
    let moved = set.search().run(&set.map("Insane"), Some(&said)).unwrap();
    assert_eq!((names(&moved), set.offset("Insane")), (vec![("Hard".into(), "Insane".into())], Some(-77.)));
}

#[test]
fn a_renamed_difficulty_in_a_moved_folder_is_found_beside_its_sibling() {
    let mut set = full_set("moved-and-renamed");
    set.move_to("Elsewhere/another name");
    set.rename("Hard", "Insane", &map_text("Hard", 0, hard()));
    set.opens("Easy");
    assert_eq!((set.offset("Insane"), set.offset("Easy")), (Some(-77.), Some(-5.)));
}

/// Folders as osu!lazer makes them for Edit externally; removed again at the end.
struct LazerFolders(Vec<PathBuf>);

impl LazerFolders {
    fn new(names: [&str; 2]) -> Self {
        Self(names.map(|name| std::env::temp_dir().join(dawsu_foundation::digest::sha256_hex(format!("{name}-{}", std::process::id()).as_bytes()))).to_vec())
    }
}

impl Drop for LazerFolders {
    fn drop(&mut self) {
        for folder in &self.0 {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

#[test]
fn a_new_folder_of_osu_lazer_is_the_same_mapset_also_while_the_old_one_is_there() {
    for old_stays in [false, true] {
        let folders = LazerFolders::new(["moved-lazer-old", "moved-lazer-new"]);
        let mut set = full_set("moved-lazer");
        let records = moving(&set);
        // As if all of that had happened in the first of the two folders.
        fs::create_dir(&folders.0[0]).unwrap();
        for version in ["Easy", "Hard"] {
            fs::rename(set.map(version), folders.0[0].join(set.map(version).file_name().unwrap())).unwrap();
        }
        set.folder = folders.0[0].canonicalize().unwrap();
        set.opens("Hard");
        assert!(!records.iter().any(|record| record.exists()));

        fs::create_dir(&folders.0[1]).unwrap();
        let easy = fs::read(set.map("Easy")).unwrap();
        let name = set.map("Easy").file_name().unwrap().to_owned();
        if !old_stays {
            fs::remove_dir_all(&folders.0[0]).unwrap();
        }
        set.folder = folders.0[1].canonicalize().unwrap();
        fs::write(set.folder.join(name), easy).unwrap();
        // One circle more.
        fs::write(set.map("Hard"), map_text("Hard", 0, hard().chain([(20_000, 300)]))).unwrap();
        set.opens("Hard");
        assert_eq!((set.offset("Hard"), set.offset("Easy")), (Some(-77.), Some(-5.)), "old folder there: {old_stays}");
        assert_eq!(keysounds(&set, "Hard"), Some("Hard".into()));
    }
}

#[cfg(windows)]
#[test]
fn from_a_disk_that_is_not_connected_the_work_is_copied() {
    let Some(disk) = ('D'..='Z').map(|letter| PathBuf::from(format!(r"\\?\{letter}:\"))).find(|disk| !disk.exists()) else { return };
    let set = Set::new("moved-disk", &[("Hard", map_text("Hard", 0, hard()), -77.)]);
    let away = disk.join("Songs").join("1 Artist - Song");
    let roots = set.here.roots();
    // As if it had been opened there: the records get the names of that place.
    fs::rename(snapshot_dir(&set.here.data, &set.folder), stores::snapshot(&roots, &away)).unwrap();
    let old = away.join(set.map("Hard").file_name().unwrap());
    for (from, to) in Project::files(&set.here.projects, &set.map("Hard")).into_iter().zip(Project::files(&set.here.projects, &old)) {
        fs::rename(from, to).unwrap();
    }
    Project::set_map(&set.here.projects, &old).unwrap();
    stores::create(&stores::keysounds_path(&roots, &old), b"of hard").unwrap();
    let before = set.records();

    // Cut off before the list of the original files: the next open does it again.
    STOP_AFTER.set(Some(1));
    assert!(set.open("Hard").is_err());
    STOP_AFTER.set(None);
    assert!(!snapshot_dir(&set.here.data, &set.folder).join(META_FILE).exists());
    set.opens("Hard");
    assert_eq!((set.offset("Hard"), keysounds(&set, "Hard")), (Some(-77.), Some("of hard".into())));
    assert!(snapshot_dir(&set.here.data, &set.folder).join(META_FILE).is_file());
    let after = set.records();
    for (name, bytes) in before {
        assert_eq!(after.get(&name), Some(&bytes), "{name} is still there for when the disk is back");
    }
}

/// As v2.4.0-beta.1 wrote a session: it does not say which map it is for.
fn without_its_map(set: &Set, map: &Path) {
    let file = Project::files(&set.here.projects, map).swap_remove(0);
    let mut session: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    session.as_object_mut().unwrap().remove("map").unwrap();
    fs::write(&file, serde_json::to_vec(&session).unwrap()).unwrap();
}

/// Keysounds and the original files are named after the exact text of a path.
#[cfg(windows)]
#[test]
fn records_are_found_under_every_spelling_of_the_old_path() {
    let mut set = full_set("moved-spelling");
    let old = set.move_to("Elsewhere/1 Artist - Song");
    // Recent of an older dawsu! has the path without the prefix, and its session files say nothing.
    let plain = dawsu_foundation::path::plain_os_path(&old);
    assert_ne!(plain, old);
    for version in ["Easy", "Hard"] {
        without_its_map(&set, &old.join(set.map(version).file_name().unwrap()));
    }
    set.recent = vec![plain.join(set.map("Hard").file_name().unwrap())];
    let moved = set.opens("Hard");
    assert_eq!(moved.recent, [(set.recent[0].clone(), set.map("Hard"))]);
    assert_eq!((set.offset("Hard"), keysounds(&set, "Hard")), (Some(-77.), Some("Hard".into())));
    assert_eq!((set.offset("Easy"), keysounds(&set, "Easy")), (Some(-5.), Some("Easy".into())));
    assert!(snapshot_dir(&set.here.data, &set.folder).join(META_FILE).is_file());
}

#[test]
fn two_opens_at_once_end_with_one_whole_session() {
    let mut set = full_set("moved-twice");
    let before = moving(&set);
    set.move_to("Elsewhere/another name");
    let (search, map) = (set.search(), set.map("Hard"));
    std::thread::scope(|scope| {
        let opens = [scope.spawn(|| search.run(&map, None).is_ok()), scope.spawn(|| search.run(&map, None).is_ok())];
        assert!(opens.into_iter().any(|open| open.join().unwrap()));
    });
    set.opens("Hard");
    assert_eq!((set.offset("Hard"), set.offset("Easy")), (Some(-77.), Some(-5.)));
    assert!(!before.iter().any(|record| record.exists()) && moving(&set).iter().all(|record| record.exists()));
}

/// Export wrote [`text`] into a difficulty that was never opened in dawsu!.
fn only_exported(set: &Set, version: &str, text: &str) {
    set.forget_session(version);
    let record = crate::export::last_export::encode(text.as_bytes(), &OwnChanges::default()).unwrap();
    stores::create(&stores::last_export_path(&set.here.roots(), &set.map(version)).unwrap(), &record).unwrap();
}

fn is_exported(set: &Set, version: &str) -> bool {
    stores::last_export_path(&set.here.roots(), &set.map(version)).unwrap().exists()
}

#[test]
fn export_still_knows_a_difficulty_that_was_never_opened() {
    let (hard, normal) = (map_text("Hard", 0, hard()), map_text("Normal", 0, normal()));
    let new = |name: &str| {
        let set = Set::new(name, &[("Hard", hard.clone(), -77.), ("Normal", normal.clone(), -5.)]);
        only_exported(&set, "Normal", &normal);
        set
    };
    let mut set = new("moved-export-target");
    let old = stores::last_exports(&set.here.roots(), &set.folder);
    set.move_to("Elsewhere/1 Artist - Song");
    set.opens("Hard");
    assert!(is_exported(&set, "Normal") && !old.exists());

    // Renamed in its folder, and any of the two opens first.
    for opened in ["Hard", "Light"] {
        let set = new("moved-export-renamed");
        set.rename("Normal", "Light", &normal);
        let moved = set.opens(opened);
        assert!(is_exported(&set, "Light") && !is_exported(&set, "Normal"), "{opened} first");
        assert!(moved.notices.is_empty(), "there were no lanes and hits: {:?}", moved.notices);
        assert_eq!((set.offset("Hard"), set.offset("Light")), (Some(-77.), None));
    }

    // Not the same one for sure: nothing moves, and nothing is asked about work that there is not.
    let set = new("moved-export-unsure");
    set.rename("Normal", "Light", &half_changed("Normal", self::normal()));
    set.opens("Light");
    assert!(is_exported(&set, "Normal") && !is_exported(&set, "Light"));
}

/// Half of the circles are somewhere else, so it can be the same difficulty.
fn half_changed(version: &str, circles: impl Iterator<Item = (i64, i64)>) -> String {
    map_text(version, 0, circles.enumerate().map(|(n, (time, x))| (time, if n % 2 == 0 { x } else { 450 })))
}

#[test]
fn a_twin_that_was_there_from_the_start_gets_no_work_without_the_question() {
    let text = map_text("Hitsounds", 0, hard());
    let new = |name: &str| {
        let set = Set::new(name, &[("Hitsounds", text.clone(), -77.), ("Insane", text.replace("Version:Hitsounds", "Version:Insane"), -5.)]);
        set.forget_session("Insane");
        fs::remove_file(set.map("Hitsounds")).unwrap();
        set
    };
    let set = new("moved-twin");
    assert_eq!(called(&set.asks("Insane")), ["Hitsounds"]);
    assert_eq!((set.offset("Hitsounds"), set.offset("Insane")), (Some(-77.), None));

    // As before: with two that fit, it asks about the one that really was renamed, too.
    fs::write(set.map("HS"), text.replace("Version:Hitsounds", "Version:HS")).unwrap();
    assert_eq!(called(&set.asks("HS")), ["Hitsounds"]);

    let mut set = new("moved-twin-folder");
    let old = set.move_to("Elsewhere/1 Artist - Song");
    assert_eq!(set.asks("Insane").was, Was::In(old));
}

fn wants(set: &Set, version: &str, name: &str) {
    let sample = crate::pending::PendingSample { name: name.into(), sha256: "0".repeat(64) };
    set.here.save_session(&set.map(version), |settings| settings.pending_samples = Some(vec![sample]));
}

fn reserved(set: &Set) -> Vec<String> {
    crate::app_save_io::recorded_pending(Some(&set.here.projects), &set.here.data, &set.folder).unwrap().into_iter().collect()
}

#[test]
fn the_sample_numbers_of_a_difficulty_that_waits_for_the_question_stay_reserved() {
    let new = |name: &str| {
        let set = Set::new(name, &[("Hard", map_text("Hard", 0, hard()), -77.), ("Easy", map_text("Easy", 0, normal()), -5.)]);
        wants(&set, "Hard", "soft-hitclap9.wav");
        assert_eq!(reserved(&set), ["soft-hitclap9.wav"]);
        set.rename("Hard", "Insane", &half_changed("Hard", hard()));
        set
    };
    let set = new("moved-reserved");
    assert_eq!(reserved(&set), ["soft-hitclap9.wav"]);

    let mut set = new("moved-reserved-folder");
    write_keysounds(&set, "Hard", "of hard");
    set.move_to("Elsewhere/1 Artist - Song");
    let moved = set.opens("Easy");
    assert_eq!(reserved(&set), ["soft-hitclap9.wav"]);
    assert_eq!((set.offset("Easy"), set.offset("Hard"), set.offset("Insane")), (Some(-5.), Some(-77.), None));
    let [note] = &moved.notices[..] else { panic!("{:?}", moved.notices) };
    assert_eq!((note.title.as_str(), note.body.as_str()), ("Found this map's earlier work", "Its folder was moved or renamed."));

    // The question is about the difficulty now, and yes brings all of it.
    assert_eq!(called(&set.asks("Insane")), ["Hard"]);
    set.search().run(&set.map("Insane"), Some(&Answer::Was(set.map("Hard")))).unwrap();
    assert_eq!((set.offset("Insane"), set.offset("Hard"), keysounds(&set, "Insane")), (Some(-77.), None, Some("of hard".into())));
}

#[test]
fn the_sounds_of_a_renamed_difficulty_stay_when_an_older_dawsu_wrote_its_session() {
    let set = Set::new("moved-reserved-older", &[("Hard", map_text("Hard", 0, hard()), -77.), ("Easy", map_text("Easy", 0, normal()), -5.)]);
    wants(&set, "Hard", "soft-hitclap9.wav");
    without_its_map(&set, &set.map("Hard"));
    set.rename("Hard", "Insane", &half_changed("Hard", hard()));
    assert_eq!(reserved(&set), ["soft-hitclap9.wav"]);
    let clean_up =
        crate::sweep::project_texts(Some(&set.here.projects), &set.here.data, &set.folder, Some(&set.map("Easy")), crate::sweep::HiddenRows::All).unwrap();
    assert!(clean_up.iter().any(|text| text.contains("soft-hitclap9.wav")));
}

#[test]
fn a_difficulty_that_waits_after_a_move_is_still_known_by_its_last_version() {
    let mut set = Set::new("moved-waits-proof", &[("Hard", map_text("Hard", 0, hard()), -77.), ("Easy", map_text("Easy", 0, normal()), -5.)]);
    // Every circle is somewhere else since the first open.
    let remapped = || hard().map(|(time, x)| (time, x + 60));
    let backups = BackupPolicy::new(set.here.data.join("backups"), 20);
    safe_write::keep_version(&set.map("Hard"), map_text("Hard", 0, remapped()).as_bytes(), &backups).unwrap();
    set.rename("Hard", "Insane", &half_changed("Hard", remapped()));
    // A stranger: neither the first nor the last version of [Hard].
    fs::write(set.map("Other"), map_text("Other", 0, (0..40).map(|n| (90_000 + 700 * n, 300)))).unwrap();
    set.move_to("Elsewhere/1 Artist - Song");
    set.opens("Easy");
    assert_eq!(called(&set.asks("Insane")), ["Hard"]);
    set.opens("Other");
    assert_eq!((set.offset("Hard"), set.offset("Other")), (Some(-77.), None));
}

#[test]
fn that_all_difficulties_have_their_work_is_only_said_when_it_is_true() {
    let all = "Its folder was moved or renamed. All difficulties have their lanes, hits and keysounds again.";
    for has_base in [false, true] {
        let mut set = full_set("moved-all");
        set.move_to("Elsewhere/1 Artist - Song");
        if has_base {
            stores::create(&stores::MapsetStore::SharedBase.path(&set.here.roots(), &set.folder), b"{}").unwrap();
        }
        let moved = set.opens("Hard");
        assert_eq!(moved.notices[0].body, if has_base { "Its folder was moved or renamed." } else { all });
    }
}

#[test]
fn a_difficulty_with_other_work_under_its_new_name_says_so() {
    let set = Set::new("moved-remade", &[("Hard", map_text("Hard", 0, hard()), -77.), ("Hard2", map_text("Hard2", 0, normal()), -5.)]);
    fs::remove_file(set.map("Hard")).unwrap();
    set.rename("Hard2", "Hard", &map_text("Hard2", 0, normal()));
    let moved = set.opens("Hard");
    assert_eq!((set.offset("Hard"), set.offset("Hard2")), (Some(-77.), Some(-5.)));
    let [note] = &moved.notices[..] else { panic!("{:?}", moved.notices) };
    assert_eq!((note.title.as_str(), note.stays), ("Some difficulties already have work here", true));
    assert_eq!(note.body, "dawsu! did not replace it. The work for [Hard2] is still kept under its old name.");
    let reload = Search { may_ask: false, ..set.search() };
    assert!(reload.run(&set.map("Hard"), None).unwrap().notices.is_empty(), "not at each reload");
}

#[test]
fn a_rename_after_a_revert_leaves_the_sample_names_trusted() {
    let text = map_text("Hard", 0, hard());
    let set = Set::new("moved-after-revert", &[("Hard", text.clone(), -77.)]);
    let (data, manifest) = (&set.here.data, stores::MapsetStore::ExportManifest.path(&set.here.roots(), &set.folder));
    let ticks = json!({"version": 1, "sliderHistory": {"tickIndices": [3], "tickTimesByDiff": {format!("{SONG} [Hard].osu"): [1500]}}});
    stores::create(&manifest, &serde_json::to_vec(&ticks).unwrap()).unwrap();
    let revert = json!({"backup": "", "metadata_hash": "", "records": [null, null], "maps": {}});
    let history = snapshot_dir(data, &set.folder).join("after-revert.json");
    stores::create(&history, &serde_json::to_vec(&revert).unwrap()).unwrap();
    let is_trusted = || crate::pending::ownership::Ownership::read(data, &set.folder).is_ok();
    assert!(!is_trusted());
    crate::original_snapshot::recovery_set::update_records(data, &set.folder).unwrap();
    assert!(is_trusted());
    set.rename("Hard", "Insane", &text);
    set.opens("Insane");
    assert!(fs::read_to_string(&manifest).unwrap().contains("[Insane].osu"));
    assert!(is_trusted());
}

#[test]
fn a_move_that_was_cut_off_brings_the_others_too_when_the_same_one_opens() {
    stopped_after_each(|open| {
        let mut set = full_set("moved-cut-off-siblings");
        set.move_to("Elsewhere/another name");
        open(&set, "Easy");
        set.opens("Easy");
        assert_eq!((set.offset("Easy"), set.offset("Hard")), (Some(-5.), Some(-77.)));
    });
}

#[cfg(windows)]
#[test]
fn another_file_that_cannot_be_read_does_not_stop_the_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let hold = |path: PathBuf| fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap();
    let text = map_text("Hard", 0, hard());
    let set = Set::new("moved-held", &[("Hard", text.clone(), -77.)]);
    set.rename("Hard", "Insane", &text);
    fs::write(set.map("Extra"), map_text("Extra", 0, normal())).unwrap();
    let held = hold(set.map("Extra"));
    set.open("Insane").unwrap();
    assert_eq!(set.offset("Insane"), Some(-77.));
    drop(held);

    // In a moved folder, its name says which one it is.
    let mut set = full_set("moved-held-folder");
    set.move_to("Elsewhere/another name");
    let _held = hold(set.map("Easy"));
    set.open("Hard").unwrap();
    assert_eq!((set.offset("Hard"), set.offset("Easy")), (Some(-77.), Some(-5.)));
}

#[test]
fn a_cancelled_open_moves_nothing() {
    let text = map_text("Hard", 0, hard());
    let set = Set::new("moved-cancelled", &[("Hard", text.clone(), -77.)]);
    set.rename("Hard", "Insane", &text);
    let (records, search) = (set.records(), set.search());
    search.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(search.run(&set.map("Insane"), None), Err(OpenFailed::Error(error)) if error == "Open cancelled"));
    assert_eq!(set.records(), records);
}
