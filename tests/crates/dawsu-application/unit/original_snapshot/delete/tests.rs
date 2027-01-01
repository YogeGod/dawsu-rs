use super::*;
use crate::export::last_export;
use crate::export::transaction::put_back;
use crate::export_manifest::{ExportOwnershipManifest, load_manifest, save_manifest};
use crate::mapset_overview::volume_curves;
use crate::pending::Presence;
use crate::project::HsStarterMode;
use crate::project_file::{DataRoots, records_of_map};
use crate::tests::{poll_until, wait, wave};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_test_support::Scratch;
use std::fs;

const HARD: &str = "osu file format v14\n\n[General]\nMode: 0\n\n[Metadata]\nTitle:Song\nArtist:Artist\nCreator:Mapper\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n";

type Files = BTreeMap<PathBuf, Vec<u8>>;

struct Desk {
    scratch: Scratch,
    /// The canonical mapset folder.
    folder: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        fs::create_dir_all(scratch.path("Songs/1 Song")).unwrap();
        let folder = scratch.path("Songs/1 Song").canonicalize().unwrap();
        fs::write(folder.join("hard.osu"), HARD).unwrap();
        fs::write(folder.join("easy.osu"), HARD.replace("Version:Hard", "Version:Easy")).unwrap();
        fs::write(folder.join("soft-hitclap2.wav"), wave(200)).unwrap();
        fs::write(folder.join("story.osb"), "[Events]\n").unwrap();
        Self { scratch, folder }
    }

    fn data(&self) -> PathBuf {
        self.scratch.path("data")
    }

    fn projects(&self) -> PathBuf {
        self.data().join("projects")
    }

    fn open(&self, name: &str) -> Application {
        let mut app = Application::headless_with_projects(self.data());
        app.request_open(self.folder.join(name));
        wait(&mut app);
        assert_eq!(app.error(), None);
        app
    }

    /// Makes a hitsound difficulty in the window, which opens it.
    fn make(&self, app: &mut Application) -> PathBuf {
        let before = app.document().unwrap().path.clone();
        app.begin_create_hitsound_diff(self.folder.join("hard.osu"), HsStarterMode::Default12).unwrap();
        poll_until(app, "the new difficulty", |app| !app.is_busy() && app.document().is_some_and(|d| d.path != before));
        assert_eq!(app.error(), None);
        app.document().unwrap().path.clone()
    }

    fn created(&self) -> BTreeMap<String, String> {
        created_maps(&self.data(), &self.folder).unwrap()
    }

    fn files(&self) -> Files {
        files(&self.folder)
    }

    fn backups(&self) -> Vec<PathBuf> {
        let folder = self.data().join("backups").join(BACKUPS);
        let mut found: Vec<_> = fs::read_dir(folder).into_iter().flatten().map(|entry| entry.unwrap().path()).collect();
        found.sort();
        found
    }

    /// Every kind of record there is about the difficulty, and the same for easy.osu.
    fn fill_records(&self, map: &Path) {
        let easy = self.folder.join("easy.osu");
        let (data, projects) = (self.data(), self.projects());
        let roots = DataRoots { data: &data, projects: &projects, legacy: None };
        let write = |path: &Path, bytes: &[u8]| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        };
        for map in [map, &easy] {
            let [keysounds, generated] = records_of_map(&roots, map);
            write(&keysounds, dawsu_keysounding::KeysoundProject::new("", "Mine").to_json().unwrap().as_bytes());
            let receipt = serde_json::json!({ "version": 1, "file_name": "other.osu", "sha256": "", "mixes": [] });
            write(&generated, receipt.to_string().as_bytes());
            let record = last_export::encode(&fs::read(map).unwrap(), &Default::default()).unwrap();
            last_export::save(&data, map, &record).unwrap();
        }
        // Generate made the difficulty from hard.osu.
        let [_, from_hard] = records_of_map(&roots, &self.folder.join("hard.osu"));
        let receipt = serde_json::json!({ "version": 1, "file_name": file_name(map), "sha256": "", "mixes": ["mix.wav"] });
        write(&from_hard, receipt.to_string().as_bytes());

        let mut layer = crate::base_layer::SharedBaseLayer::default();
        let mut manifest = ExportOwnershipManifest::default();
        manifest.owned_samples.insert("soft-hitclap2.wav".into(), sha256_hex(&wave(200)));
        for name in [file_name(map), "easy.osu".into()] {
            layer.overrides_by_diff.insert(name.to_ascii_lowercase(), [1000].into());
            manifest.slider_history.tick_times_by_diff.insert(name, vec![1000]);
        }
        write(&crate::base_layer::folder_storage_path(&projects, &self.folder), &serde_json::to_vec(&layer).unwrap());
        save_manifest(&data, &self.folder, &manifest).unwrap();
        let point = serde_json::json!([{ "timeMs": 0, "volume": 50, "curve": "step" }]);
        let curves = serde_json::json!({ "version": 1, "curves": { (file_name(map).to_lowercase()): { "points": point }, "easy.osu": { "points": point } } });
        write(&volume_curves::storage_path(&projects, &self.folder), curves.to_string().as_bytes());
        assert_eq!(self.curves().len(), 2);
    }

    fn curves(&self) -> volume_curves::Curves {
        volume_curves::load(&volume_curves::storage_path(&self.projects(), &self.folder)).into_result().unwrap()
    }

    fn job(&self, app: &Application, target: &Path) -> Job {
        Job {
            data: self.data(),
            projects: self.projects(),
            presence: app.document().unwrap().presence.clone(),
            target: target.to_path_buf(),
            open: false,
            project: None,
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

fn files(folder: &Path) -> Files {
    let mut found = Files::new();
    for entry in fs::read_dir(folder).into_iter().flatten().map(Result::unwrap) {
        if entry.file_type().unwrap().is_dir() {
            found.extend(files(&entry.path()));
        } else if entry.path().extension().is_none_or(|e| e != "lock") {
            found.insert(entry.path(), fs::read(entry.path()).unwrap_or_default());
        }
    }
    found
}

fn review(app: &mut Application, path: &Path) -> DeletePreview {
    app.preview_difficulty_delete(path.to_path_buf()).unwrap();
    wait(app);
    assert_eq!(app.error(), None);
    app.difficulty_to_delete().expect("the question").clone()
}

/// Why dawsu! does not even ask.
fn refused(app: &mut Application, path: &Path) -> String {
    if let Err(error) = app.preview_difficulty_delete(path.to_path_buf()) {
        return error;
    }
    wait(app);
    assert!(app.difficulty_to_delete().is_none());
    let error = app.error().expect("a reason").to_owned();
    app.clear_error();
    error
}

fn confirm(app: &mut Application) {
    app.delete_difficulty().unwrap();
    wait(app);
}

/// A clap that is not saved yet.
fn draw(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| {
        // A new hitsound difficulty has none.
        let moment = if hits.moments().is_empty() { hits.add_moment(SongTime::from_ms(1250.0), 60) } else { dawsu_hitsounding::MomentId(0) };
        hits.add_hit(
            moment,
            SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(2) },
        );
    });
    assert!(app.has_dirty_beatmap());
}

#[test]
fn the_open_hitsound_difficulty_goes_after_a_yes_and_another_one_opens() {
    let desk = Desk::new("delete-open");
    let mut app = desk.open("easy.osu");
    let hs = desk.make(&mut app);
    desk.fill_records(&hs);
    app.invalidate_shared_base();
    let (before, bytes) = (desk.files(), fs::read(&hs).unwrap());

    let view = review(&mut app, &hs);
    assert_eq!((view.file.as_str(), view.open, view.project.as_deref()), (file_name(&hs).as_str(), true, None));
    assert_eq!(view.folder, desk.folder);
    assert_eq!(view.remaining, ["Easy", "Hard"]);
    assert!(view.reopen.is_some());
    app.dismiss_difficulty_delete();
    assert!(app.difficulty_to_delete().is_none() && app.delete_difficulty().is_err(), "no delete without the question");
    assert_eq!(desk.files(), before, "Cancel changes nothing");
    assert!(desk.backups().is_empty());

    review(&mut app, &hs);
    confirm(&mut app);
    assert_eq!(app.error(), None);
    let open = app.document().unwrap();
    assert!(open.path == desk.folder.join("easy.osu") || open.path == desk.folder.join("hard.osu"), "{:?}", open.path);
    assert!(!open.difficulties.contains(&hs));
    let mut left = before.clone();
    left.remove(&hs);
    assert_eq!(desk.files(), left, "every other file stays as it was");
    assert!(!app.preferences().recent.contains(&hs));

    let done = app.take_deleted_difficulty().expect("what to tell the mapper");
    assert!(app.take_deleted_difficulty().is_none());
    assert_eq!(desk.backups(), std::slice::from_ref(&done.backup));
    assert_eq!(fs::read(done.backup.join(file_name(&hs))).unwrap(), bytes);
    let note: serde_json::Value = serde_json::from_slice(&fs::read(done.backup.join(NOTE)).unwrap()).unwrap();
    for file in note["files"].as_array().unwrap() {
        let copy = fs::read(done.backup.join(file["copy"].as_str().unwrap())).unwrap();
        assert_eq!(sha256_hex(&copy), file["sha256"].as_str().unwrap(), "{file}");
    }

    // Its records are gone, and those of the other difficulties are not.
    let (data, projects) = (desk.data(), desk.projects());
    let roots = DataRoots { data: &data, projects: &projects, legacy: None };
    assert!(desk.created().is_empty());
    assert!(crate::project_file::records_without_map(&roots, &hs).unwrap().is_empty());
    let easy = desk.folder.join("easy.osu");
    assert!(records_of_map(&roots, &easy).iter().all(|path| path.exists()));
    assert!(last_export::path(&data, &easy).unwrap().exists());
    assert_eq!(desk.curves().keys().collect::<Vec<_>>(), ["easy.osu"]);
    let manifest = load_manifest(&data, &desk.folder);
    assert_eq!(manifest.slider_history.tick_times_by_diff.keys().collect::<Vec<_>>(), ["easy.osu"]);
    assert_eq!(manifest.owned_samples.len(), 1, "the sounds stay dawsu!'s");
    let base = crate::base_layer::parse_base(&fs::read(crate::base_layer::folder_storage_path(&projects, &desk.folder)).unwrap()).unwrap();
    assert_eq!(base.overrides_by_diff.keys().collect::<Vec<_>>(), ["easy.osu"]);

    // After a restart the name is free for a new one, which starts without the old work.
    drop(app);
    let mut app = desk.open("hard.osu");
    assert!(!app.document().unwrap().difficulties.contains(&hs));
    assert_eq!(desk.make(&mut app), hs);
    assert_eq!(app.error(), None);
    assert!(desk.created().contains_key(&file_name(&hs)));
    review(&mut app, &hs);
}

#[test]
fn another_difficulty_goes_and_the_open_one_keeps_its_unsaved_edits() {
    let desk = Desk::new("delete-other");
    let mut app = desk.open("easy.osu");
    let hs = desk.make(&mut app);
    // A Save in dawsu! keeps the proof.
    draw(&mut app);
    app.save();
    wait(&mut app);
    assert!(app.error().is_none() && !app.has_dirty_beatmap(), "{:?} {}", app.error(), app.status());
    app.request_open(desk.folder.join("easy.osu"));
    wait(&mut app);
    draw(&mut app);
    let before = desk.files();

    assert!(!review(&mut app, &hs).open);
    confirm(&mut app);
    assert_eq!(app.error(), None);
    let mut left = before;
    left.remove(&hs);
    assert_eq!(desk.files(), left);
    let open = app.document().unwrap();
    assert_eq!(open.path, desk.folder.join("easy.osu"));
    assert!(!open.difficulties.contains(&hs) && !open.hs_difficulties.contains(&hs));
    assert!(app.has_dirty_beatmap(), "the unsaved edits stay");
    app.save();
    wait(&mut app);
    assert!(app.error().is_none() && !app.has_dirty_beatmap(), "{:?} {}", app.error(), app.status());
    assert!(!hs.exists());
}

#[test]
fn only_a_difficulty_that_dawsu_surely_made_can_go() {
    let desk = Desk::new("delete-proof");
    let mut app = desk.open("easy.osu");
    let hs = desk.make(&mut app);
    app.request_open(desk.folder.join("easy.osu"));
    wait(&mut app);
    let hard = desk.folder.join("hard.osu");
    // A name says nothing.
    let named = desk.folder.join("Artist - Song (Mapper) [Hitsounds 9].osu");
    fs::write(&named, HARD).unwrap();
    let before = desk.files();
    assert!(refused(&mut app, &hard).contains("can't prove"));
    assert!(refused(&mut app, &named).contains("can't prove"));

    // An original stays, whatever the record says.
    let record = snapshot_dir(&desk.data(), &desk.folder).join("created.json");
    let good = fs::read(&record).unwrap();
    record_map(&desk.data(), &hard, true).unwrap();
    assert!(refused(&mut app, &hard).contains("before dawsu! first opened"));

    for bad in [&b"{"[..], b"{}"] {
        fs::write(&record, bad).unwrap();
        refused(&mut app, &hs);
    }
    fs::write(&record, &good).unwrap();
    assert_eq!(desk.files(), before);

    // osu! saved it.
    let bytes = fs::read(&hs).unwrap();
    fs::write(&hs, [&bytes[..], b"\n"].concat()).unwrap();
    assert!(refused(&mut app, &hs).contains("changed outside dawsu!"));
    fs::write(&hs, &bytes).unwrap();

    // It changed, or a difficulty came or went, after the question.
    review(&mut app, &hs);
    fs::write(&hs, [&bytes[..], b"\n"].concat()).unwrap();
    confirm(&mut app);
    assert!(app.error().is_some() && hs.exists());
    app.clear_error();
    fs::write(&hs, &bytes).unwrap();
    review(&mut app, &hs);
    fs::remove_file(&named).unwrap();
    confirm(&mut app);
    assert!(app.error().unwrap().contains("Look at it again") && hs.exists());
    app.clear_error();
    assert!(desk.backups().is_empty(), "nothing was started");
    assert!(app.preview_difficulty_delete(desk.scratch.path("Songs/hard.osu")).is_err(), "another folder");
    review(&mut app, &hs);
}

#[test]
fn saving_an_outside_replacement_does_not_make_it_ours_to_delete() {
    let desk = Desk::new("delete-after-foreign-save");
    let mut app = desk.open("hard.osu");
    let hs = desk.make(&mut app);
    drop(app);
    let other = HARD.replace("Version:Hard", "Version:Another mapper");
    fs::write(&hs, &other).unwrap();
    let mut app = desk.open(&file_name(&hs));
    draw(&mut app);
    app.save();
    wait(&mut app);
    assert_eq!(app.error(), None);
    let saved = fs::read(&hs).unwrap();
    assert_ne!(saved, other.as_bytes());
    refused(&mut app, &hs);
    assert_eq!(fs::read(&hs).unwrap(), saved);
    assert!(!desk.created().contains_key(&file_name(&hs)));
}

#[test]
fn an_unreadable_protection_check_after_preview_leaves_the_map_and_receipt() {
    for check in ["recovery", "lock"] {
        let desk = Desk::new("delete-blocked-check");
        let mut app = desk.open("easy.osu");
        let hs = desk.make(&mut app);
        let before = (desk.files(), desk.created());
        review(&mut app, &hs);
        if check == "recovery" {
            let folder = desk.data().join("recovery");
            if folder.exists() {
                fs::rename(&folder, folder.with_extension("hidden")).unwrap();
            }
            fs::write(folder, b"cannot list this").unwrap();
        } else {
            let locks = desk.data().join("sessions").join(crate::pending::mapset_key(&desk.folder));
            fs::create_dir(locks.join("unreadable.lock")).unwrap();
        }
        confirm(&mut app);
        assert!(app.error().is_some(), "{check} failed but deletion went ahead");
        assert_eq!((desk.files(), desk.created()), before, "{check}");
        assert!(desk.backups().is_empty());
    }
}

#[test]
fn a_redirected_mapset_or_a_name_with_two_spellings_offers_no_difficulty() {
    let desk = Desk::new("delete-redirected-parent");
    let alias = desk.scratch.path("Songs/redirect");
    #[cfg(windows)]
    {
        let destination = desk.scratch.path("Songs/1 Song");
        let output = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(alias.to_string_lossy().replace('/', "\\"))
            .arg(destination.to_string_lossy().replace('/', "\\"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&desk.folder, &alias).unwrap();
    let job = Job { data: desk.data(), projects: desk.projects(), presence: None, target: alias.join("easy.osu"), open: false, project: None };
    assert!(place(&job).is_err());
    assert_eq!(fs::read_to_string(desk.folder.join("easy.osu")).unwrap(), HARD.replace("Version:Hard", "Version:Easy"));

    #[cfg(unix)]
    {
        let desk = Desk::new("delete-case-clash");
        let mut app = desk.open("hard.osu");
        let made = desk.make(&mut app);
        let other = made.with_file_name(file_name(&made).to_uppercase());
        // A disk that takes both spellings for one file has no such clash.
        if !other.exists() {
            fs::copy(&made, &other).unwrap();
            let original = desk.files();
            assert!(refused(&mut app, &made).contains("Ambiguous"));
            assert_eq!(desk.files(), original);
        }
    }
}

#[test]
fn unsaved_work_another_window_and_a_running_job_stop_it() {
    let desk = Desk::new("delete-guards");
    let mut app = desk.open("easy.osu");
    let hs = desk.make(&mut app);
    let bytes = fs::read(&hs).unwrap();

    app.set_busy_for_test(true);
    assert!(app.preview_difficulty_delete(hs.clone()).is_err());
    app.set_busy_for_test(false);

    let other = Presence::enter(&desk.data(), &desk.folder).unwrap();
    assert!(refused(&mut app, &hs).contains("another dawsu! window"));
    drop(other);

    review(&mut app, &hs);
    draw(&mut app);
    assert!(app.delete_difficulty().unwrap_err().contains("unsaved"));
    assert!(refused(&mut app, &hs).contains("unsaved"));

    // The window stops, and leaves the work in a recovery copy.
    app.write_recovery_copy().unwrap().unwrap();
    drop(app);
    let mut app = desk.open("easy.osu");
    assert!(refused(&mut app, &hs).contains("unsaved work"));
    let copy = app.recovery_offers().unwrap().remove(0);
    crate::recovery::archive(&desk.data(), &copy.id).unwrap();
    review(&mut app, &hs);
    assert_eq!(fs::read(&hs).unwrap(), bytes);
}

#[test]
fn the_last_difficulty_to_play_stays() {
    let desk = Desk::new("delete-last");
    let mut app = desk.open("easy.osu");
    let hs = desk.make(&mut app);
    draw(&mut app);
    app.save();
    wait(&mut app);
    fs::remove_file(desk.folder.join("hard.osu")).unwrap();
    // One without objects is left.
    let empty = HARD.split("256,192").next().unwrap().replace("Version:Hard", "Version:Easy");
    fs::write(desk.folder.join("easy.osu"), empty).unwrap();
    assert!(refused(&mut app, &hs).contains("last difficulty"));
    fs::remove_file(desk.folder.join("easy.osu")).unwrap();
    assert!(refused(&mut app, &hs).contains("last difficulty"));
    assert!(hs.exists());
}

#[test]
fn a_failure_at_any_file_puts_everything_back() {
    let desk = Desk::new("delete-failure");
    let mut app = desk.open("easy.osu");
    let hs = desk.make(&mut app);
    app.request_open(desk.folder.join("easy.osu"));
    wait(&mut app);
    desk.fill_records(&hs);
    let job = desk.job(&app, &hs);
    let Completion::Deletable(view) = run(&job, None).unwrap() else { panic!() };
    let data = || {
        let mut found = files(&desk.data());
        found.retain(|path, _| !path.starts_with(desk.data().join("backups")));
        found
    };
    let (map, records) = (desk.files(), data());
    let steps = check(&job, &place(&job).unwrap()).unwrap().changes.len();
    assert!(steps >= 10, "{steps} files");
    for failing in 0..steps {
        recovery_set::FAIL_AFTER.set(Some(failing));
        let result = run(&job, Some(&view));
        recovery_set::FAIL_AFTER.set(None);
        assert!(result.is_err());
        assert_eq!((desk.files(), data()), (map.clone(), records.clone()), "after {failing} files");
        assert!(lock(&desk.data(), &desk.folder).is_ok(), "nothing waits for an answer");
    }
    // A stop in the middle is a question at the next look, and its answer puts all of it back.
    for stop in [1, steps - 1] {
        recovery_set::STOP_AFTER.set(Some(stop));
        let result = run(&job, Some(&view));
        recovery_set::STOP_AFTER.set(None);
        assert!(result.is_err());
        assert!(run(&job, Some(&view)).err().unwrap().contains(INTERRUPTED));
        let settle::Look::Ask(card) = settle::look(&desk.data(), &desk.folder, settle::Clear::All).unwrap() else { panic!() };
        put_back::put_back(&desk.data(), &card, &desk.scratch.path("put-back")).unwrap();
        assert_eq!((desk.files(), data()), (map.clone(), records.clone()), "after {stop} files");
    }
    assert!(matches!(run(&job, Some(&view)), Ok(Completion::Deleted(..))));
    assert!(!hs.exists());
}

/// Undo revert checks the files against its own list, so that list has to know of the delete.
#[test]
fn undo_revert_still_works_after_a_delete() {
    let desk = Desk::new("delete-undo-revert");
    let mut app = desk.open("hard.osu");
    draw(&mut app);
    app.save();
    wait(&mut app);
    let edited = fs::read(desk.folder.join("hard.osu")).unwrap();
    restore(&desk.data(), &desk.folder).unwrap();
    app.request_open(desk.folder.join("easy.osu"));
    wait(&mut app);
    let hs = desk.make(&mut app);
    review(&mut app, &hs);
    confirm(&mut app);
    assert!(app.error().is_none() && !hs.exists(), "{:?}", app.error());
    undo_revert(&desk.data(), &desk.folder).unwrap();
    assert_eq!(fs::read(desk.folder.join("hard.osu")).unwrap(), edited);
    assert!(!hs.exists());
}
