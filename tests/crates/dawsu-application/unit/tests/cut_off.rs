//! A write that was cut off: what a look at its marker clears by itself, and what it asks. The
//! answers are for Save, Export, Export to osu! (`project_file/tests/to_osu.rs`), Revert and
//! Generate keysounds (`keysound_session/generation_tests.rs`).

use super::*;
use crate::export::transaction::{
    self, Journal, put_back,
    settle::{self, Clear, CutOffKind, Look},
};
use crate::original_snapshot::{self, recovery_set::STOP_AFTER};
use dawsu_foundation::digest::sha256_hex;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;

/// Every file of a folder as it is. Locks and the records of open windows are left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frozen {
    root: PathBuf,
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl Frozen {
    pub(crate) fn of(root: &Path) -> Self {
        fn read(folder: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for path in fs::read_dir(folder).into_iter().flatten().map(|entry| entry.unwrap().path()) {
                if path.is_dir() {
                    if !path.ends_with("sessions") {
                        read(&path, files);
                    }
                } else if path.extension().map_or(!folder.ends_with("mapset-locks"), |e| e != "lock") {
                    let bytes = fs::read(&path).unwrap();
                    files.insert(path, bytes);
                }
            }
        }
        let mut files = BTreeMap::new();
        read(root, &mut files);
        Self { root: root.to_path_buf(), files }
    }

    pub(crate) fn bring_back(&self) {
        let now = Self::of(&self.root);
        for path in now.files.keys().filter(|path| !self.files.contains_key(*path)) {
            fs::remove_file(path).unwrap();
        }
        for (path, bytes) in self.files.iter().filter(|(path, bytes)| now.files.get(*path) != Some(*bytes)) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }
}

fn markers(data: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(data.join("mapset-locks")).into_iter().flatten().map(|entry| entry.unwrap().path());
    entries.filter(|path| path.extension().is_some_and(|e| e == "journal")).collect()
}

/// The folders with older copies that writes left behind.
fn copies(data: &Path) -> usize {
    fs::read_dir(data.join("mapset-locks")).unwrap().filter(|entry| entry.as_ref().unwrap().file_name().to_string_lossy().starts_with("write-")).count()
}

/// A write that ran to its end, and can be laid out again as if it had stopped on the way.
pub(crate) struct Stopped {
    /// dawsu!'s data with the marker, before any file was written.
    armed: Frozen,
    /// Data and map when the write last asked whether to go on.
    last: (Frozen, Frozen),
    before: Frozen,
    after: Frozen,
}

impl Stopped {
    pub(crate) fn record(data: &Path, folder: &Path, write: impl FnOnce(&dyn Fn() -> bool)) -> Self {
        let before = Frozen::of(folder);
        let asked: RefCell<Vec<(Frozen, Frozen)>> = RefCell::default();
        write(&|| {
            if !markers(data).is_empty() {
                asked.borrow_mut().push((Frozen::of(data), Frozen::of(folder)));
            }
            false
        });
        let mut asked = asked.into_inner();
        let last = asked.last().expect("the write asked while its marker was there").clone();
        let armed = asked.swap_remove(0);
        assert_eq!(armed.1, before, "nothing was written yet");
        assert!(markers(data).is_empty(), "the write ended well");
        Self { armed: armed.0, last, before, after: Frozen::of(folder) }
    }

    /// The files the write changed: the sounds, and then the difficulties.
    pub(crate) fn changed(&self) -> Vec<&Path> {
        let paths: BTreeSet<&PathBuf> = self.before.files.keys().chain(self.after.files.keys()).collect();
        let mut changed: Vec<&Path> =
            paths.into_iter().filter(|path| self.before.files.get(*path) != self.after.files.get(*path)).map(PathBuf::as_path).collect();
        changed.sort_by_key(|path| path.extension().is_some_and(|e| e == "osu"));
        changed
    }

    /// The disk as if the PC had stopped after `count` files. No record was written by then.
    pub(crate) fn after(&self, count: usize) {
        self.armed.bring_back();
        let mut map = self.before.clone();
        for path in &self.changed()[..count] {
            match self.after.files.get(*path) {
                Some(bytes) => map.files.insert(path.to_path_buf(), bytes.clone()),
                None => map.files.remove(*path),
            };
        }
        map.bring_back();
    }

    /// The disk as it was when the write last asked whether to go on.
    pub(crate) fn at_last_question(&self) {
        self.last.0.bring_back();
        self.last.1.bring_back();
    }

    pub(crate) fn before(&self) -> &Frozen {
        &self.before
    }
}

/// What a look answers, as one line. The map folder has to stay as it is.
pub(crate) fn look(data: &Path, folder: &Path, clear: Clear) -> String {
    let before = Frozen::of(folder);
    let answer = match settle::look(data, folder, clear).unwrap() {
        Look::Nothing => "nothing".to_owned(),
        Look::Cleared(text) => format!("cleared: {}", text.unwrap_or_default()),
        Look::Ask(card) => format!("{:?} new {:?} old {:?} changed {:?}", card.kind, card.new, card.old, card.changed),
    };
    assert_eq!(Frozen::of(folder), before, "a look writes nothing into the map folder");
    answer
}

pub(crate) const UNSTARTED: &str = "cleared: The last write to this map was cut off before it changed a difficulty. Save or export again.";
pub(crate) const COMPLETE: &str = "cleared: The last write to this map was cut off at the very end. All files are complete.";

const HEAD: &str = "osu file format v14\n\n[General]\nMode:0\nSampleSet:Normal\n\n[Metadata]\nArtist:A\nTitle:T\nCreator:M\nVersion:DIFF\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

/// A map folder with three difficulties and a sound. The [A] has a clap, the others have none.
struct Desk {
    scratch: Scratch,
    data: PathBuf,
    folder: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        fs::create_dir(scratch.path("map")).unwrap();
        let folder = scratch.path("map").canonicalize().unwrap();
        for (name, sound) in [("a", 8), ("b", 0), ("c", 0)] {
            fs::write(folder.join(format!("{name}.osu")), format!("{}100,100,1000,1,{sound},0:0:0:0:\n", HEAD.replace("DIFF", name))).unwrap();
        }
        wav(&folder.join("own.wav"), 100);
        let data = scratch.path("data");
        fs::create_dir(&data).unwrap();
        drop(original_snapshot::writer(&data, &folder).unwrap());
        Self { scratch, data, folder }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// An app that has the [A] open.
    fn app(&self) -> Application {
        let mut app = Application::headless_with_projects(self.data.clone());
        open(&mut app, self.file("a.osu"));
        app
    }

    /// Exports the clap of the [A] to the two others.
    fn export(&self) -> Stopped {
        let mut app = self.app();
        app.copy_hitsounds(vec![self.file("b.osu"), self.file("c.osu")], dawsu_hitsounding::copy::CopyOptions::default());
        wait(&mut app);
        let plan = app.save_export.output_review.take().unwrap_or_else(|| panic!("{:?}", app.shell.error));
        let backups = self.scratch.path("backups");
        Stopped::record(&self.data, &self.folder, |cancel| {
            transaction::write(&self.data, &plan, &backups, cancel, None).unwrap();
        })
    }

    /// Saves another clap in the [A].
    fn save(&self) -> Stopped {
        let mut app = self.app();
        whistle(&mut app);
        app.review_save();
        wait(&mut app);
        let save = app.save_export.pending_save_review.take().unwrap_or_else(|| panic!("{:?}", app.shell.error));
        Stopped::record(&self.data, &self.folder, |cancel| {
            assert!(matches!(save.finish(cancel), JobResult::Save { result: Ok(_), .. }));
        })
    }

    /// The marker and the copies of a write to these files, which then wrote nothing.
    fn arm(&self, files: &[(PathBuf, &[u8])]) {
        arm(&self.data, &[&self.folder], files);
    }

    fn look(&self, clear: Clear) -> String {
        look(&self.data, &self.folder, clear)
    }

    fn listed(&self) -> Vec<crate::pending::PendingSample> {
        crate::pending::Pending::for_mapset(&self.data, &self.folder).ledger().unwrap().entries().unwrap()
    }

    fn list(&self, name: &str, bytes: &[u8]) {
        let entry = crate::pending::PendingSample { name: name.into(), sha256: sha256_hex(bytes) };
        crate::pending::Pending::for_mapset(&self.data, &self.folder).ledger().unwrap().add(&[entry]).unwrap();
    }
}

pub(crate) fn arm(data: &Path, folders: &[&Path], files: &[(PathBuf, &[u8])]) {
    let mut journal = Journal::new(data).unwrap();
    for folder in folders {
        journal.folder(data, folder).unwrap();
    }
    for (path, bytes) in files {
        journal.track(path, Some(sha256_hex(bytes))).unwrap();
    }
    journal.arm().unwrap();
}

fn whistle(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Whistle", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), skin(SampleSet::Normal, Hitsound::Whistle));
    });
}

#[test]
fn an_export_that_stopped_is_cleared_or_asks() {
    let desk = Desk::new("cut-off-export");
    let export = desk.export();
    assert_eq!(export.changed(), [desk.file("b.osu"), desk.file("c.osu")]);
    for (files, answer) in [(0, UNSTARTED), (1, r#"Half new ["b.osu"] old ["c.osu"] changed []"#), (2, COMPLETE)] {
        export.after(files);
        assert!(original_snapshot::lock(&desk.data, &desk.folder).unwrap_err().starts_with("Interrupted mapset change. Writing to map was cut off."));
        assert_eq!(desk.look(Clear::OnOpen), answer, "after {files} files");
        let asks = files == 1;
        assert_eq!((markers(&desk.data).len(), copies(&desk.data)), (usize::from(asks), usize::from(asks)), "after {files} files");
        assert_eq!(original_snapshot::lock(&desk.data, &desk.folder).is_ok(), !asks);
    }
    // All was written: Revert mapset takes it back, as after an Export that ended.
    original_snapshot::restore(&desk.data, &desk.folder).unwrap();
    assert_eq!(Frozen::of(&desk.folder), *export.before());
    original_snapshot::undo_revert(&desk.data, &desk.folder).unwrap();
}

#[test]
fn after_a_save_that_stopped_the_map_opens_and_saves_again() {
    let desk = Desk::new("cut-off-save");
    let original = Frozen::of(&desk.folder);
    let save = desk.save();
    for (files, says) in [(0, "before it changed a difficulty"), (1, "All files are complete.")] {
        save.after(files);
        let mut app = desk.app();
        assert!(app.shell.status.contains(says), "{}", app.shell.status);
        assert!(markers(&desk.data).is_empty());
        app.doc_session.document.as_mut().unwrap().composer.apply("Finish", |hits| {
            hits.add_hit(dawsu_hitsounding::MomentId(0), skin(SampleSet::Normal, Hitsound::Finish));
        });
        save_through_summary(&mut app, desk.scratch.path("backups"));
        assert_ne!(Frozen::of(&desk.folder), original);
        drop(app);
        original_snapshot::restore(&desk.data, &desk.folder).unwrap();
        assert_eq!(Frozen::of(&desk.folder), original, "Revert mapset after {files} files");
    }
}

#[test]
fn a_new_sound_without_a_difficulty_is_cleared_and_listed_only_when_it_was_written() {
    for written in [false, true] {
        let desk = Desk::new("cut-off-new-sound");
        desk.arm(&[(desk.file("new.wav"), b"new sound"), (desk.file("a.osu"), b"new map")]);
        desk.list("new.wav", b"new sound");
        if written {
            fs::write(desk.file("new.wav"), b"new sound").unwrap();
        }
        assert_eq!(desk.look(Clear::OnOpen), UNSTARTED, "written: {written}");
        if written {
            assert_eq!(desk.listed().len(), 1, "the clean-up may remove it later");
        } else {
            assert_eq!(desk.listed(), []);
            original_snapshot::restore(&desk.data, &desk.folder).unwrap();
        }
    }
    // One of two new sounds, and no difficulty at all.
    let desk = Desk::new("cut-off-sounds-only");
    desk.arm(&[(desk.file("a-new.wav"), b"new a"), (desk.file("b-new.wav"), b"new b")]);
    fs::write(desk.file("a-new.wav"), b"new a").unwrap();
    assert_eq!(desk.look(Clear::All), UNSTARTED);
}

#[test]
fn the_mappers_own_sound_never_gets_on_the_list() {
    let mine = |desk: &Desk| fs::read(desk.file("own.wav")).unwrap();
    // An entry from an earlier sound with that name, which can even be the one that is written now.
    for (listed, written) in [("earlier", false), ("earlier", true), ("new sound", false)] {
        let desk = Desk::new("cut-off-own-sound");
        desk.list("own.wav", listed.as_bytes());
        let mut manifest = crate::ExportOwnershipManifest::default();
        manifest.owned_samples.insert("own.wav".into(), sha256_hex(listed.as_bytes()));
        crate::export_manifest::save_manifest(&desk.data, &desk.folder, &manifest).unwrap();
        desk.arm(&[(desk.file("own.wav"), b"new sound"), (desk.file("a.osu"), b"new map")]);
        if written {
            fs::write(desk.file("own.wav"), b"new sound").unwrap();
            fs::write(desk.file("a.osu"), b"new map").unwrap();
        }
        assert_eq!(desk.look(Clear::OnOpen), if written { COMPLETE } else { UNSTARTED });
        assert_eq!(desk.listed(), [], "{listed}, written: {written}");
        assert!(transaction::strict(&desk.data, &desk.folder).unwrap().owned_samples.is_empty(), "{listed}, written: {written}");
    }
    // One that dawsu! had made is listed again as it was.
    let desk = Desk::new("cut-off-made-sound");
    let old = mine(&desk);
    desk.list("own.wav", &old);
    let mut journal = Journal::new(&desk.data).unwrap();
    journal.folder(&desk.data, &desk.folder).unwrap();
    journal.ledger(crate::pending::Pending::for_mapset(&desk.data, &desk.folder).ledger().as_ref()).unwrap();
    journal.track(&desk.file("own.wav"), Some(sha256_hex(b"new sound"))).unwrap();
    journal.arm().unwrap();
    desk.list("own.wav", b"new sound");
    assert_eq!(desk.look(Clear::OnOpen), "cleared: The last write to this map was cut off before it changed a difficulty. Save or export again.");
    assert_eq!(desk.listed()[0].sha256, sha256_hex(&old));
}

#[test]
fn a_replaced_sound_is_listed_with_what_it_holds_or_asks() {
    let desk = Desk::new("cut-off-replaced-listed");
    desk.list("own.wav", &fs::read(desk.file("own.wav")).unwrap());
    desk.arm(&[(desk.file("own.wav"), b"new sound"), (desk.file("a.osu"), b"new map")]);
    fs::write(desk.file("own.wav"), b"new sound").unwrap();
    fs::write(desk.file("a.osu"), b"new map").unwrap();
    assert_eq!(desk.look(Clear::OnOpen), COMPLETE);
    assert_eq!(desk.listed()[0].sha256, sha256_hex(b"new sound"));
    original_snapshot::restore(&desk.data, &desk.folder).unwrap();

    // With the old difficulty it asks.
    {
        let desk = Desk::new("cut-off-replaced-sound");
        desk.arm(&[(desk.file("own.wav"), b"new sound"), (desk.file("a.osu"), b"new map")]);
        fs::write(desk.file("own.wav"), b"new sound").unwrap();
        assert_eq!(desk.look(Clear::All), r#"OnlySounds new ["own.wav"] old ["a.osu"] changed []"#);
        assert_eq!(markers(&desk.data).len(), 1);
    }
}

#[test]
fn a_marker_stays_after_a_change_during_a_write_and_while_a_save_waits() {
    let desk = Desk::new("cut-off-changed");
    let save = desk.save();
    save.after(1);
    fs::write(desk.file("a.osu"), b"osu! saved this").unwrap();
    for clear in [Clear::OnOpen, Clear::All] {
        assert_eq!(desk.look(clear), r#"Changed new [] old [] changed ["a.osu"]"#);
    }
    assert!(original_snapshot::lock(&desk.data, &desk.folder).is_err());
    let Look::Ask(card) = settle::look(&desk.data, &desk.folder, Clear::All).unwrap() else { panic!("it asks") };
    assert_eq!(card.kind, CutOffKind::Changed);
    let older = fs::read_dir(card.copies.unwrap()).unwrap().map(|entry| fs::read(entry.unwrap().path()).unwrap()).collect::<Vec<_>>();
    assert!(older.contains(&save.before().files[&desk.file("a.osu")]), "the older copy is still there");

    // A write that is still running is left alone.
    {
        let desk = Desk::new("cut-off-live");
        desk.arm(&[(desk.file("a.osu"), b"new map")]);
        let running = original_snapshot::acquire_for_save(&desk.data, &desk.folder).unwrap();
        assert_eq!(desk.look(Clear::All), "nothing");
        let app = desk.app();
        assert!(!app.shell.status.contains("cut off"), "{}", app.shell.status);
        assert_eq!(markers(&desk.data).len(), 1);
        drop(running);
        assert_eq!(desk.look(Clear::OnOpen), UNSTARTED);
    }

    // One with a receipt waits for its Save, until another one changes the map.
    {
        let desk = Desk::new("cut-off-receipt");
        desk.arm(&[(desk.file("a.osu"), &fs::read(desk.file("a.osu")).unwrap())]);
        let receipt = markers(&desk.data)[0].with_extension("retry");
        fs::write(&receipt, b"receipt").unwrap();
        let mut app = desk.app();
        assert!(receipt.exists() && markers(&desk.data).len() == 1, "opening leaves both");
        whistle(&mut app);
        save_through_summary(&mut app, desk.scratch.path("backups"));
        assert!(!receipt.exists() && markers(&desk.data).is_empty());
    }
}

#[test]
fn a_marker_for_two_mapsets_asks_also_when_one_of_them_lost_it() {
    let desk = Desk::new("cut-off-two-mapsets");
    let other = desk.scratch.path("other");
    fs::create_dir(&other).unwrap();
    let other = other.canonicalize().unwrap();
    fs::write(other.join("d.osu"), b"old").unwrap();
    drop(original_snapshot::writer(&desk.data, &other).unwrap());
    for both in [true, false] {
        arm(&desk.data, &[&desk.folder, &other], &[(desk.file("a.osu"), b"new"), (other.join("d.osu"), b"new")]);
        fs::write(desk.file("a.osu"), b"new").unwrap();
        assert_eq!(markers(&desk.data).len(), 2);
        assert_eq!(desk.look(Clear::OnOpen), r#"Half new ["a.osu"] old ["d.osu"] changed []"#);
        if !both {
            let key = crate::pending::mapset_key(&other);
            fs::remove_file(desk.data.join("mapset-locks").join(key).with_extension("journal")).unwrap();
            assert_eq!(desk.look(Clear::OnOpen), r#"Half new ["a.osu"] old ["d.osu"] changed []"#, "it asks without the other marker, too");
        }
        fs::write(other.join("d.osu"), b"new").unwrap();
        assert_eq!(desk.look(Clear::OnOpen), COMPLETE, "both: {both}");
        assert!(markers(&desk.data).is_empty(), "both: {both}");
        fs::write(desk.file("a.osu"), b"old").unwrap();
        fs::write(other.join("d.osu"), b"old").unwrap();
    }
    // A file that changed asks, also when the other mapset is done.
    arm(&desk.data, &[&desk.folder, &other], &[(desk.file("a.osu"), b"new"), (other.join("d.osu"), b"new")]);
    fs::write(desk.file("a.osu"), b"osu! saved this").unwrap();
    fs::write(other.join("d.osu"), b"new").unwrap();
    fs::remove_file(desk.data.join("mapset-locks").join(crate::pending::mapset_key(&other)).with_extension("journal")).unwrap();
    for clear in [Clear::OnOpen, Clear::Refused, Clear::All] {
        assert_eq!(desk.look(clear), r#"Changed new ["d.osu"] old [] changed ["a.osu"]"#);
    }
    assert_eq!(markers(&desk.data).len(), 1);
    put_back::keep(&desk.data, &card(&desk.data, &desk.folder)).unwrap();
    assert!(markers(&desk.data).is_empty());
}

#[test]
fn a_revert_that_stopped_counts_every_record() {
    let desk = Desk::new("cut-off-revert");
    for name in ["a.osu", "b.osu"] {
        fs::write(desk.file(name), fs::read_to_string(desk.file(name)).unwrap().replace("100,100", "200,200")).unwrap();
    }
    let (data, map) = (Frozen::of(&desk.data), Frozen::of(&desk.folder));
    // The three difficulties, of which the last does not change, and then two records of dawsu!'s own.
    let answers = [
        "cleared: The last write to this map was cut off before it changed a difficulty. Try again.",
        r#"Half new ["a.osu"] old ["b.osu", "dawsu!'s own records"] changed []"#,
        r#"Half new ["a.osu", "b.osu"] old ["dawsu!'s own records"] changed []"#,
        r#"Half new ["a.osu", "b.osu"] old ["dawsu!'s own records"] changed []"#,
        r#"Half new ["a.osu", "b.osu", "dawsu!'s own records"] old ["dawsu!'s own records"] changed []"#,
        COMPLETE,
    ];
    for (files, answer) in answers.into_iter().enumerate() {
        data.bring_back();
        map.bring_back();
        STOP_AFTER.set(Some(files));
        let stopped = original_snapshot::restore(&desk.data, &desk.folder);
        STOP_AFTER.set(None);
        assert_eq!(stopped, Err("Stopped".into()));
        assert_eq!(desk.look(Clear::OnOpen), answer, "after {files} files");
    }
    original_snapshot::undo_revert(&desk.data, &desk.folder).unwrap();
    assert_eq!(Frozen::of(&desk.folder), map);
}

#[test]
fn the_marker_of_a_clean_up_is_cleared_without_a_word_and_an_unreadable_one_asks() {
    for first in ["cleanup", "sample ownership"] {
        let desk = Desk::new("cut-off-clean-up");
        desk.list("moved.wav", b"moved");
        let mut manifest = crate::ExportOwnershipManifest::default();
        manifest.owned_samples.insert("moved.wav".into(), sha256_hex(b"moved"));
        crate::export_manifest::save_manifest(&desk.data, &desk.folder, &manifest).unwrap();
        let marker = desk.data.join("mapset-locks").join(crate::pending::mapset_key(&desk.folder)).with_extension("journal");
        fs::write(&marker, serde_json::to_vec(&(first, &desk.folder, 1, 2, 3)).unwrap()).unwrap();
        assert_eq!(desk.look(Clear::OnOpen), "cleared: ");
        assert_eq!(desk.listed(), []);
        assert!(transaction::strict(&desk.data, &desk.folder).unwrap().owned_samples.is_empty());
        original_snapshot::restore(&desk.data, &desk.folder).unwrap();
    }

    // What cannot be read asks.
    {
        let desk = Desk::new("cut-off-unreadable");
        let marker = desk.data.join("mapset-locks").join(crate::pending::mapset_key(&desk.folder)).with_extension("journal");
        for bytes in [&b"unfinished"[..], b"[]", b"[1,2]", b"[\"somewhere\",3]"] {
            fs::write(&marker, bytes).unwrap();
            assert_eq!(desk.look(Clear::All), "Unreadable new [] old [] changed []");
        }
    }
}

// The answers to the card.

/// The card about `folder`.
pub(crate) fn card(data: &Path, folder: &Path) -> CutOff {
    match settle::look(data, folder, Clear::All).unwrap() {
        Look::Ask(card) => *card,
        _ => panic!("it asks"),
    }
}

fn answer(app: &mut Application, put_back: bool) {
    if put_back {
        app.put_back_cut_off()
    } else {
        app.keep_cut_off()
    }
    wait(app);
}

#[test]
fn an_export_that_stopped_is_put_back_and_exported_again() {
    let desk = Desk::new("put-back-export");
    let export = desk.export();
    let (before, exported) = (export.before().clone(), Frozen::of(&desk.folder));
    export.after(1);
    let mut app = desk.app();
    assert_eq!(app.cut_off().map(|card| (card.kind, card.name.as_str())), Some((CutOffKind::Half, "map")));
    assert_ne!(Frozen::of(&desk.folder), before, "nothing changes without a click");
    answer(&mut app, true);
    assert!(app.shell.error.is_none() && app.cut_off().is_none(), "{:?}", app.shell.error);
    assert_eq!(app.shell.status, "The old files are back. Save or export again to finish.");
    assert_eq!(Frozen::of(&desk.folder), before);
    assert_eq!((markers(&desk.data).len(), copies(&desk.data)), (0, 0));
    drop(app);
    desk.export();
    assert_eq!(Frozen::of(&desk.folder), exported);
}

#[test]
fn a_put_back_that_stops_can_be_pressed_again() {
    let desk = Desk::new("put-back-again");
    let made = desk.file("made.osu");
    let files: [(PathBuf, &[u8]); 5] = [
        (desk.file("own.wav"), b"new sound"),
        (desk.file("a.osu"), b"new a"),
        (made.clone(), b"made by the write"),
        (desk.file("b.osu"), b"new b"),
        (desk.file("c.osu"), b"new c"),
    ];
    desk.arm(&files);
    let (map, data) = (Frozen::of(&desk.folder), Frozen::of(&desk.data));
    // Two difficulties, the one the write made, and the sound go back. Then comes the marker.
    for stop in 0..=4 {
        map.bring_back();
        data.bring_back();
        for (path, bytes) in &files[..4] {
            fs::write(path, bytes).unwrap();
        }
        let asked = card(&desk.data, &desk.folder);
        put_back::STOP_AFTER.set(Some(stop));
        let stopped = put_back::put_back(&desk.data, &asked, &desk.scratch.path("backups"));
        put_back::STOP_AFTER.set(None);
        assert_eq!(stopped.err().as_deref(), Some("Stopped"), "after {stop} files");
        put_back::put_back(&desk.data, &asked, &desk.scratch.path("backups")).unwrap_or_else(|error| panic!("after {stop} files: {error}"));
        assert_eq!(Frozen::of(&desk.folder), map, "after {stop} files");
        assert!(markers(&desk.data).is_empty());
        let kept = Frozen::of(&desk.data.join("mapset-locks"));
        assert!(kept.files.values().any(|bytes| bytes == b"made by the write"), "the difficulty that went has a copy");
    }
}

#[test]
fn a_revert_that_stopped_is_put_back_with_its_records() {
    let desk = Desk::new("put-back-revert");
    fs::write(desk.file("a.osu"), fs::read_to_string(desk.file("a.osu")).unwrap().replace("100,100", "200,200")).unwrap();
    // Revert removes a difficulty that dawsu! made, and Undo revert makes it again.
    fs::write(desk.file("made.osu"), HEAD.replace("DIFF", "made")).unwrap();
    original_snapshot::record_map(&desk.data, &desk.file("made.osu"), true).unwrap();
    let aside = ["made.osu".to_owned()];
    let records = || {
        let mut records = Frozen::of(&desk.data.join("original-snapshots")).files;
        records.extend(Frozen::of(&desk.data.join("created-samples")).files);
        records
    };
    let (data, map, before) = (Frozen::of(&desk.data), Frozen::of(&desk.folder), records());
    for files in 1..=5 {
        data.bring_back();
        map.bring_back();
        STOP_AFTER.set(Some(files));
        let stopped = original_snapshot::revert_setting_aside(&desk.data, &desk.folder, &aside);
        STOP_AFTER.set(None);
        assert_eq!(stopped, Err("Stopped".into()));
        let restored = put_back::put_back(&desk.data, &card(&desk.data, &desk.folder), &desk.scratch.path("backups")).unwrap();
        assert!(restored.was_revert && !restored.files.is_empty());
        assert_eq!((Frozen::of(&desk.folder), records()), (map.clone(), before.clone()), "after {files} files");
    }
    original_snapshot::revert_setting_aside(&desk.data, &desk.folder, &aside).unwrap();
    assert!(!desk.file("made.osu").exists());
    original_snapshot::undo_revert(&desk.data, &desk.folder).unwrap();
    assert_eq!(Frozen::of(&desk.folder), map);
}

#[test]
fn nothing_is_put_back_over_a_change_or_from_a_damaged_copy() {
    let desk = Desk::new("put-back-refused");
    let export = desk.export();
    for damaged in [false, true] {
        export.after(1);
        let mut app = desk.app();
        let copies = app.cut_off().unwrap().copies.clone().unwrap();
        if damaged {
            let old = &export.before().files[&desk.file("b.osu")];
            let copy = Frozen::of(&copies).files.into_iter().find(|(_, bytes)| bytes == old).unwrap().0;
            fs::write(copy, b"damaged").unwrap();
        } else {
            fs::write(desk.file("b.osu"), b"osu! saved this").unwrap();
        }
        let map = Frozen::of(&desk.folder);
        answer(&mut app, true);
        let error = app.shell.error.clone().unwrap();
        assert!(error.contains("b.osu") && error.contains("Nothing was put back."), "{error}");
        assert_eq!(error.contains(&format!("The older copies are in {}.", dawsu_foundation::display_path(&copies))), damaged, "{error}");
        assert_eq!(Frozen::of(&desk.folder), map);
        app.poll();
        wait(&mut app);
        assert!(app.cut_off().is_none(), "the message comes first");
        app.clear_error();
        assert_eq!(app.cut_off().unwrap().kind, if damaged { CutOffKind::Half } else { CutOffKind::Changed });
        answer(&mut app, false);
        assert!(app.shell.error.is_none() && markers(&desk.data).is_empty(), "{:?}", app.shell.error);
        assert_eq!(Frozen::of(&desk.folder), map, "Keep changes no file");
        assert!(copies.is_dir(), "and the older copies stay");
        whistle(&mut app);
        save_through_summary(&mut app, desk.scratch.path("backups"));
    }
}

#[test]
fn keep_names_a_replaced_sound_and_its_older_copy() {
    let desk = Desk::new("keep-replaced-sound");
    let old = fs::read(desk.file("own.wav")).unwrap();
    desk.arm(&[(desk.file("own.wav"), b"new sound"), (desk.file("b.osu"), b"new b")]);
    fs::write(desk.file("own.wav"), b"new sound").unwrap();
    fs::write(desk.file("b.osu"), b"osu! saved this").unwrap();
    let mut app = desk.app();
    let card = app.cut_off().unwrap().clone();
    assert_eq!(card.kind, CutOffKind::Changed);
    answer(&mut app, false);
    assert_eq!(app.shell.status, "The files stay as they are.");
    let text = app.shell.error.clone().unwrap();
    let copy = Frozen::of(card.copies.as_ref().unwrap()).files.into_iter().find(|(_, bytes)| *bytes == old).unwrap().0;
    assert!(text.contains(&format!("own.wav (older copy: {})", copy.file_name().unwrap().to_str().unwrap())), "{text}");
    assert!(text.contains(&dawsu_foundation::display_path(copy.parent().unwrap())), "{text}");
    assert!(markers(&desk.data).is_empty());
}

#[test]
fn putting_back_takes_the_open_difficulty_away_but_no_unsaved_edits() {
    for work in ["none", "a hit", "a recorded tap"] {
        let unsaved = work != "none";
        let desk = Desk::new("put-back-open-made");
        let made = desk.file("made.osu");
        let bytes = fs::read_to_string(desk.file("a.osu")).unwrap().replace("Version:a", "Version:made");
        desk.arm(&[(made.clone(), bytes.as_bytes()), (desk.file("b.osu"), b"new b")]);
        fs::write(&made, &bytes).unwrap();
        let mut app = Application::headless_with_projects(desk.data.clone());
        open(&mut app, made.clone());
        match work {
            "a hit" => whistle(&mut app),
            "a recorded tap" => {
                app.toggle_tap_recording().unwrap();
                assert!(app.tap_lane(0), "it is not on its lane yet");
            }
            _ => {}
        }
        answer(&mut app, true);
        assert!(!made.exists());
        let text = app.shell.error.clone().unwrap();
        assert!(text.contains("made.osu was made by the write that was cut off"), "{text}");
        let copies = Frozen::of(&desk.data.join("mapset-locks")).files;
        let copy = copies.into_iter().find(|(_, copy)| copy == bytes.as_bytes()).unwrap().0;
        assert!(text.contains(&dawsu_foundation::display_path(&copy)), "{text}");
        assert_eq!(app.document().is_some(), unsaved, "back to Start only without unsaved edits: {work}");
        if unsaved {
            assert!(app.is_dirty());
            // As the message says.
            fs::copy(&copy, &made).unwrap();
            app.clear_error();
            save_through_summary(&mut app, desk.scratch.path("backups"));
            assert_eq!(fs::read_to_string(&made).unwrap() != bytes, work == "a hit", "a tap without an object stays in dawsu!");
        }
    }
}

#[test]
fn a_refused_save_brings_the_card_back_after_cancel() {
    let desk = Desk::new("cut-off-refused");
    desk.arm(&[(desk.file("own.wav"), b"new sound"), (desk.file("b.osu"), b"new b")]);
    fs::write(desk.file("own.wav"), b"new sound").unwrap();
    let mut app = desk.app();
    assert_eq!(app.cut_off().unwrap().kind, CutOffKind::OnlySounds);
    app.dismiss_cut_off();
    assert!(app.cut_off().is_none());
    whistle(&mut app);
    app.save_with_backups(desk.scratch.path("backups"));
    wait(&mut app);
    assert!(app.is_dirty() && app.cut_off().is_some(), "{:?}", app.shell.error);
    answer(&mut app, true);
    assert!(app.is_dirty() && app.shell.error.is_none(), "the edit is still there: {:?}", app.shell.error);
    assert!(!app.external_osu_changed(), "the open difficulty did not change on disk");
    save_through_summary(&mut app, desk.scratch.path("backups"));
}

#[test]
fn putting_the_open_difficulty_back_keeps_unsaved_hits_and_says_it_changed() {
    let desk = Desk::new("put-back-unsaved");
    let old = fs::read(desk.file("a.osu")).unwrap();
    let new = String::from_utf8(old.clone()).unwrap().replace("100,100", "200,200");
    desk.arm(&[(desk.file("a.osu"), new.as_bytes()), (desk.file("b.osu"), b"new b")]);
    fs::write(desk.file("a.osu"), &new).unwrap();
    let mut app = desk.app();
    whistle(&mut app);
    answer(&mut app, true);
    assert_eq!(fs::read(desk.file("a.osu")).unwrap(), old);
    assert!(app.is_dirty() && app.external_osu_changed());
    // "Keep my edits" puts them on the old version, and Save works.
    app.keep_my_edits();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.external_osu_changed() {
        assert!(Instant::now() < deadline, "{}", app.shell.status);
        app.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    save_through_summary(&mut app, desk.scratch.path("backups"));
    let saved = fs::read_to_string(desk.file("a.osu")).unwrap();
    assert!(saved.contains("100,100,1000,1,10,") && !saved.contains("200,200"), "{saved}");
}

/// The difficulty opens as usual, so a cut-off write asks, and both answers keep the keysounds.
#[test]
fn a_recovery_copy_with_only_keysounds_opens_with_the_question() {
    for back in [true, false] {
        let desk = Desk::new("cut-off-keysound-copy");
        let mut app = desk.app();
        app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        app.autosave_recovery_now();
        drop(app);
        let old = fs::read(desk.file("a.osu")).unwrap();
        let new = String::from_utf8(old.clone()).unwrap().replace("100,100", "200,200");
        desk.arm(&[(desk.file("a.osu"), new.as_bytes()), (desk.file("b.osu"), b"new b")]);
        fs::write(desk.file("a.osu"), &new).unwrap();

        let mut app = Application::headless_with_projects(desk.data.clone());
        let offer = app.recovery_offers().unwrap().remove(0);
        app.restore_recovery(&offer.id).unwrap();
        wait(&mut app);
        assert!(app.shell.error.is_none() && app.cut_off().is_some(), "{:?}", app.shell.error);
        answer(&mut app, back);
        assert_eq!(fs::read(desk.file("a.osu")).unwrap() == old, back);
        assert!(app.has_dirty_keysounds() && app.keysound.keysounds.document.tracks.len() == 1, "{:?}", app.shell.error);
        app.save();
        wait(&mut app);
        assert!(!app.is_dirty() && app.recovery_offers().unwrap().is_empty(), "{:?}", app.shell.error);
    }
}
