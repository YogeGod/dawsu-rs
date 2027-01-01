//! Task 6: the working folder, its lock and state, and the clean-up.

use super::working::{self, Earlier, State, WorkingFolder};
use super::*;
use dawsu_foundation::digest::sha256_hex;
use std::process::Command;

const PROJECT: &str = "01234567-89ab-4cde-8f01-23456789abcd";

/// A working folder with a real mapset and its records, let go again.
fn folder(scratch: &Scratch, computer: &Computer, n: usize, change: impl FnOnce(&mut State)) -> PathBuf {
    let map = scratch.path("packed/hard.osu");
    let file = scratch.path("Thrash.dawsuhs");
    if !file.exists() {
        std::fs::create_dir_all(map.parent().unwrap()).unwrap();
        std::fs::write(&map, "osu file format v14\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n").unwrap();
        computer.save_session(&map, |s| s.zoom = Some(2.0));
        stores::create(&stores::last_export_path(&computer.roots(), &map).unwrap(), &last_export_record()).unwrap();
        computer.pack(&map, &file).unwrap();
    }
    let held = WorkingFolder::reserve(&computer.data, PROJECT).unwrap();
    let opened = computer.open(&file, held.path()).unwrap();
    let mut state = State::new(file, format!("save-{n}"), opened.origin, "hard.osu".into());
    change(&mut state);
    held.write_state(&state).unwrap();
    // The clean-up goes by age, and two writes in a row can have one time.
    std::thread::sleep(std::time::Duration::from_millis(30));
    held.path().to_path_buf()
}

#[test]
fn two_windows_never_share_a_folder() {
    const CHILD: &str = "DAWSU_WORKING_FOLDER";
    if let Some(folder) = std::env::var_os(CHILD) {
        let entered = WorkingFolder::enter(Path::new(&folder)).unwrap();
        // Without destructors, as in a crash: Windows lets the lock go.
        std::process::exit(if entered.is_some() { 42 } else { 41 });
    }
    let scratch = Scratch::new("project-folder-two-windows");
    let here = Computer::new(&scratch, "here");
    let path = folder(&scratch, &here, 1, |_| {});
    let file = scratch.path("Thrash.dawsuhs");
    let other_window = || {
        Command::new(std::env::current_exe().unwrap())
            .env(CHILD, &path)
            .args(["--exact", "project_file::tests::working_folder::two_windows_never_share_a_folder"])
            .status()
            .unwrap()
            .code()
    };
    let (held, _) = WorkingFolder::enter(&path).unwrap().expect("free");
    assert_eq!(other_window(), Some(41), "another process cannot take it");
    assert!(WorkingFolder::enter(&path).unwrap().is_none(), "nor can a second open in this one");
    assert_eq!(working::earlier(&here.data, &file, PROJECT, "save-1", None).unwrap(), Some(Earlier::Open));
    assert_eq!(working::earlier(&here.data, &file, PROJECT, "save-1", Some(held.path())).unwrap(), None, "the window's own folder does not count");
    assert!(working::is_open_elsewhere(&here.data, &file, None));
    drop(held);
    assert_eq!(other_window(), Some(42));
    assert!(WorkingFolder::enter(&path).unwrap().is_some(), "a crash lets the folder go");
}

#[test]
fn each_open_gets_its_own_folder_and_unsaved_work_is_found_again() {
    let scratch = Scratch::new("project-folder-earlier");
    let here = Computer::new(&scratch, "here");
    let file = scratch.path("Thrash.dawsuhs");
    let clean = folder(&scratch, &here, 1, |_| {});
    assert_eq!(working::earlier(&here.data, &file, PROJECT, "save-1", None).unwrap(), None, "nothing unsaved");

    let first = folder(&scratch, &here, 1, |s| s.unsaved = true);
    let second = folder(&scratch, &here, 1, |s| s.unsaved = true);
    assert!(clean != first && first != second);
    let found = |file: &Path, save: &str| match working::earlier(&here.data, file, PROJECT, save, None).unwrap() {
        Some(Earlier::Unsaved(folder, _)) => Some(folder),
        other => panic!("{other:?}"),
    };
    assert_eq!(found(&file, "a later save"), Some(second.clone()), "the newest, also when the file was saved again since");
    assert_eq!(found(&scratch.path("moved/Renamed.dawsuhs"), "save-1"), Some(second.clone()), "and after the file was renamed");
    assert_eq!(working::earlier(&here.data, &scratch.path("Other.dawsuhs"), PROJECT, "other", None).unwrap(), None);
    assert_eq!(working::earlier(&here.data, &file, "f1234567-89ab-4cde-8f01-23456789abcd", "save-1", None).unwrap(), None);

    let map = second.join("map").join("hard.osu");
    assert_eq!(working::containing(&here.data, &map), Some(second));
    assert_eq!(working::containing(&here.data, &scratch.path("packed/hard.osu")), None);
}

#[test]
fn the_clean_up_keeps_five_and_never_removes_unsaved_work() {
    let scratch = Scratch::new("project-folder-clean-up");
    let here = Computer::new(&scratch, "here");
    let unsaved = folder(&scratch, &here, 0, |s| s.unsaved = true);
    let recovery = folder(&scratch, &here, 0, |_| {});
    let interrupted = folder(&scratch, &here, 0, |_| {});
    let damaged = folder(&scratch, &here, 0, |_| {});
    let open = folder(&scratch, &here, 0, |_| {});
    let unfinished = folder(&scratch, &here, 0, |_| {});
    let old: Vec<PathBuf> = (1..=7).map(|n| folder(&scratch, &here, n, |_| {})).collect();

    std::fs::write(damaged.join("state.json"), b"{").unwrap();
    std::fs::remove_file(unfinished.join("state.json")).unwrap();
    let map = |folder: &Path| folder.join("map").canonicalize().unwrap();
    let journal = stores::lock_files(&here.roots(), &map(&interrupted))[1].clone();
    stores::create(&journal, b"unfinished").unwrap();
    // Opened with another data folder: an open cleans up in its own, at a time of its choosing.
    let mut app = crate::Application::headless_with_projects(scratch.path("other data"));
    app.request_open(recovery.join("map/hard.osu"));
    while app.jobs.busy {
        app.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    crate::recovery::Checkpoint::new(app.document().unwrap()).write(&here.data).unwrap();
    drop(app);
    let held = WorkingFolder::enter(&open).unwrap().unwrap();
    let records = |folder: &Path| stores::records(&here.roots(), &map(folder)).into_iter().filter(|path| path.exists()).collect::<Vec<_>>();
    let removed: Vec<PathBuf> = [&unfinished, &old[0], &old[1]].into_iter().flat_map(|folder| records(folder)).collect();
    assert!(removed.len() >= 3, "each has a session: {removed:?}");
    assert_eq!(removed.iter().filter(|path| path.is_dir()).count(), 3, "each has records of the last Export: {removed:?}");
    let source = here.session(&scratch.path("packed/hard.osu"));

    working::clean_up(&here.roots());

    for (kept, why) in
        [(&unsaved, "unsaved work"), (&recovery, "a recovery copy"), (&interrupted, "an interrupted Save"), (&damaged, "an unreadable state"), (&open, "open")]
    {
        assert!(kept.join("map/hard.osu").is_file(), "{why}");
        assert!(!records(kept).is_empty(), "{why}");
    }
    assert!(old[2..].iter().all(|folder| folder.join("map/hard.osu").is_file()), "the five newest stay");
    for gone in [&unfinished, &old[0], &old[1]] {
        assert!(!gone.exists() && !gone.with_file_name(format!("{}.lock", gone.file_name().unwrap().to_string_lossy())).exists(), "{gone:?}");
    }
    assert!(removed.iter().all(|record| !record.exists()), "their records are gone too");
    let file = scratch.path("Thrash.dawsuhs");
    std::fs::remove_file(unsaved.join("state.json")).unwrap();
    drop(held);
    let offered = working::earlier(&here.data, &file, PROJECT, "save-0", None).unwrap();
    assert!(matches!(&offered, Some(Earlier::Unsaved(folder, _)) if *folder == recovery), "a recovery copy is unsaved work, too: {offered:?}");
    assert_eq!(here.session(&scratch.path("packed/hard.osu")), source, "no other map's record is touched");
}

/// An Export of `difficulties`, each with a text of its own and one hit of the mapper.
fn exported(difficulties: std::ops::Range<usize>) -> links::Exported {
    let mut exported = links::Exported::default();
    for n in difficulties {
        let content = MAP_TEXT.replace("Version:Hard", &format!("Version:{n}")).into_bytes();
        let sha256 = sha256_hex(&content);
        exported.versions.insert(sha256.clone(), (content, OwnChanges::from_entries([((0, 0), Parts::CLAP)])));
        exported.difficulties.insert(format!("{n}.osu"), links::ExportedDifficulty { sha256, whole: true, timed: Default::default() });
    }
    exported
}

#[test]
fn a_version_comes_back_by_its_hash_and_a_damaged_one_counts_as_none() {
    let scratch = Scratch::new("project-versions");
    let data = scratch.path("data");
    let export = exported(0..1);
    let (sha256, (content, own)) = export.versions.first_key_value().map(|(sha256, version)| (sha256.clone(), version.clone())).unwrap();
    links::remember_export(&data, PROJECT, export.clone()).unwrap();
    let known = || links::known(&data, PROJECT, &sha256);
    let (file, there) = known().unwrap().expect("it is kept");
    assert_eq!((file.to_bytes(), there), (content, own.clone()));
    assert!(links::known(&data, PROJECT, &sha256_hex(b"another one")).unwrap().is_none());
    assert!(links::known(&data, PROJECT, "../01234567-89ab-4cde-8f01-23456789abcd").unwrap().is_none(), "a hash from a file never names a path");

    let path = data.join("project-links").join(PROJECT).join(format!("{sha256}.last"));
    let mut record = std::fs::read(&path).unwrap();
    record.pop();
    std::fs::write(&path, &record).unwrap();
    assert!(known().is_err());
    // The JSON file stays as it is, and the version comes back all the same.
    for damage in [false, true] {
        if damage {
            std::fs::remove_file(&path).unwrap();
            assert!(known().unwrap().is_none());
        }
        links::remember_export(&data, PROJECT, export.clone()).unwrap();
        assert_eq!(known().unwrap().expect("it is back").1, own);
    }

    // No record names a version that could not be kept. Else the next Export takes the mapper's hits
    // for the project's, and replaces them.
    {
        let scratch = Scratch::new("project-versions-error");
        let data = scratch.path("data");
        let export = exported(0..1);
        let folder = data.join("project-links").join(PROJECT);
        let in_the_way = folder.join(format!("{}.last", export.versions.keys().next().unwrap()));
        std::fs::create_dir_all(in_the_way).unwrap();
        assert!(links::remember_export(&data, PROJECT, export).is_err());
        assert!(links::read(&data, PROJECT).unwrap().exported.is_none());
    }
}

#[test]
fn the_versions_of_the_last_export_and_forty_older_ones_stay() {
    let scratch = Scratch::new("project-versions-tidy");
    let data = scratch.path("data");
    let count = |export: &links::Exported| export.versions.keys().filter(|sha256| links::known(&data, PROJECT, sha256).unwrap().is_some()).count();
    // Two writes in a row can have one time.
    let pause = || std::thread::sleep(std::time::Duration::from_millis(30));
    let [first, second, third] = [exported(0..45), exported(45..90), exported(90..91)];
    links::remember_export(&data, PROJECT, first.clone()).unwrap();
    assert_eq!(count(&first), 45, "also with more than forty difficulties");
    pause();
    links::remember_export(&data, PROJECT, second.clone()).unwrap();
    assert_eq!((count(&first), count(&second)), (40, 45));
    pause();
    links::remember_export(&data, PROJECT, third.clone()).unwrap();
    assert_eq!((count(&first), count(&second), count(&third)), (0, 40, 1), "the oldest go first");
}

#[test]
fn the_links_remember_the_map_and_the_files_of_this_computer_also_from_an_older_dawsu() {
    let scratch = Scratch::new("project-links");
    let data = scratch.path("data");
    let piano = scratch.path("Piano.sf2");
    std::fs::write(&piano, b"sound").unwrap();
    let file = |name: &str| NeededFile { name: name.into(), size: 5 };
    let places = BTreeMap::from([(file("Piano.sf2"), piano.clone()), (file("Gone.sf2"), scratch.path("Gone.sf2"))]);
    links::remember(&data, PROJECT, &places).unwrap();
    links::remember_export(&data, PROJECT, links::Exported { folder: scratch.path("Songs/1 Thrash"), ..Default::default() }).unwrap();
    links::remember(&data, PROJECT, &BTreeMap::new()).unwrap();
    let read = links::read(&data, PROJECT).unwrap();
    assert_eq!(read.map_folder, Some(scratch.path("Songs/1 Thrash")));
    assert_eq!(read.places(), BTreeMap::from([(file("Piano.sf2"), piano)]), "a file that is gone is not offered");
    assert!(links::read(&data, "../../elsewhere").is_err(), "an ID from a file never names a path");

    // A file of an older dawsu!, which also reads the new one.
    {
        let scratch = Scratch::new("project-versions-json");
        let data = scratch.path("data");
        let older = json!({"version": 1, "map_folder": "Songs", "exported": {"folder": "Songs", "difficulties": {"hard.osu": {"sha256": "ab", "whole": false}}, "sounds": {}}, "files": []});
        let path = links::path(&data, PROJECT).unwrap();
        stores::create(&path, &serde_json::to_vec(&older).unwrap()).unwrap();
        assert!(!links::read(&data, PROJECT).unwrap().exported.unwrap().difficulties["hard.osu"].whole);
        links::remember_export(&data, PROJECT, exported(0..1)).unwrap();
        let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["exported"].as_object().unwrap().keys().collect::<Vec<_>>(), ["difficulties", "folder", "sounds"]);
    }
}
