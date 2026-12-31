//! Empty folders and the difficulties dawsu! made: both go along in the project file, and nothing
//! else changes for a project that has neither.

use super::*;
use crate::original_snapshot::{self, record_map, snapshot_dir};
use dawsu_foundation::digest::sha256_hex;

const MADE: &str = "Song [Hitsounds].osu";

fn made_text() -> String {
    MAP_TEXT.replace("Hard", "Hitsounds")
}

/// A new difficulty beside `map`, as Create Hitsounds difficulty records it.
fn make(computer: &Computer, map: &Path) -> PathBuf {
    let path = map.with_file_name(MADE);
    original_snapshot::capture_once(&computer.data, map.parent().unwrap()).unwrap();
    std::fs::write(&path, made_text()).unwrap();
    record_map(&computer.data, &path, true).unwrap();
    path
}

fn manifest(file: &Path) -> Value {
    serde_json::from_slice(&entries(file)[MANIFEST]).unwrap()
}

/// What the project file says of who made the difficulty `name`.
fn created(file: &Path, name: &str) -> Option<String> {
    let manifest = manifest(file);
    let row = manifest["difficulties"].as_array().unwrap().iter().find(|row| row["file"] == name).unwrap();
    row.get("created").map(|hash| hash.as_str().unwrap().to_owned())
}

/// The record that Delete difficulty and Revert read.
fn record(computer: &Computer, folder: &Path) -> Option<BTreeMap<String, String>> {
    let bytes = std::fs::read(snapshot_dir(&computer.data, folder).join("created.json")).ok()?;
    Some(serde_json::from_slice(&bytes).unwrap())
}

fn working_folder(computer: &Computer, name: &str) -> PathBuf {
    computer.data.join("open-projects").join(name)
}

fn is_empty_folder(path: &Path) -> bool {
    path.is_dir() && std::fs::read_dir(path).unwrap().count() == 0
}

fn pack_again(computer: &Computer, opened: &Opened, out: &Path) {
    let request = PackRequest { map: &opened.map, roots: computer.roots(), open_keysounds: None, origin: Some(&opened.origin), plugins: &[] };
    pack_project(&request, out, RUN, &mut |_, _| {}).unwrap();
}

#[test]
fn a_project_without_them_is_still_one_that_an_older_dawsu_opens() {
    let scratch = Scratch::new("project-file-portable-none");
    let here = Computer::new(&scratch, "here");
    let file = scratch.path("Song.dawsuhs");
    here.pack(&mapset(&scratch), &file).unwrap();
    let manifest = manifest(&file);
    assert_eq!(manifest["format"], 1);
    assert!(manifest.get("empty_folders").is_none());
    assert!(manifest["difficulties"].as_array().unwrap().iter().all(|row| row.get("created").is_none()));
}

#[test]
fn picked_drums_need_the_newer_format() {
    let scratch = Scratch::new("project-file-portable-picks");
    let here = Computer::new(&scratch, "here");
    let map = mapset(&scratch);
    here.save_session(&map, |s| s.silent_rows = Some(Default::default()));
    let file = scratch.path("Song.dawsuhs");
    here.pack(&map, &file).unwrap();
    assert_eq!(manifest(&file)["format"], 2);
}

#[test]
fn empty_folders_come_back_and_are_saved_again() {
    let scratch = Scratch::new("project-file-empty-folders");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    for folder in ["Kicks/Deep", "sb/spare"] {
        std::fs::create_dir_all(map.with_file_name(folder)).unwrap();
    }
    let first = scratch.path("a.dawsuhs");
    here.pack(&map, &first).unwrap();
    let list = json!(["Kicks/Deep", "sb/spare"]);
    assert_eq!((&manifest(&first)["format"], &manifest(&first)["empty_folders"]), (&json!(2), &list));
    assert!(entries(&first).keys().all(|name| !name.contains("Kicks") && !name.contains("spare")), "no marker files");
    assert!(is_empty_folder(&map.with_file_name("Kicks").join("Deep")), "packing only reads");

    let opened = there.open(&first, &working_folder(&there, "one")).unwrap();
    let folder = opened.map.parent().unwrap();
    assert!(is_empty_folder(&folder.join("Kicks").join("Deep")) && is_empty_folder(&folder.join("sb").join("spare")));
    assert!(folder.join("sb").join("bg.png").is_file());

    std::fs::remove_dir(folder.join("sb").join("spare")).unwrap();
    let second = scratch.path("b.dawsuhs");
    pack_again(&there, &opened, &second);
    assert_eq!(manifest(&second)["empty_folders"], json!(["Kicks/Deep"]));
}

#[test]
fn a_difficulty_dawsu_made_is_still_its_own_after_each_save_and_open() {
    let scratch = Scratch::new("project-file-created");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    make(&here, &map);
    let source = record(&here, map.parent().unwrap());
    let first = scratch.path("a.dawsuhs");
    here.pack(&map, &first).unwrap();
    assert_eq!(manifest(&first)["format"], 2);
    assert_eq!(created(&first, MADE), Some(sha256_hex(made_text().as_bytes())));
    assert_eq!(created(&first, "hard.osu"), None);

    let opened = there.open(&first, &working_folder(&there, "one")).unwrap();
    let folder = opened.map.parent().unwrap();
    assert_eq!(record(&there, folder), source, "for the working folder");
    // The first write here copies the originals. This difficulty is one of those files by now.
    assert!(original_snapshot::capture_once(&there.data, folder).unwrap());
    let edited = made_text().replace("1000,1,0,", "1000,1,8,");
    std::fs::write(folder.join(MADE), &edited).unwrap();
    record_map(&there.data, &folder.join(MADE), false).unwrap();
    let second = scratch.path("b.dawsuhs");
    pack_again(&there, &opened, &second);
    assert_eq!(created(&second, MADE), Some(sha256_hex(edited.as_bytes())));

    let again = there.open(&second, &working_folder(&there, "two")).unwrap();
    assert_eq!(record(&there, again.map.parent().unwrap()).unwrap().keys().collect::<Vec<_>>(), [MADE]);
    assert_eq!(record(&here, map.parent().unwrap()), source, "the map in osu! keeps its own record");
}

#[test]
fn only_a_record_of_exactly_this_file_counts() {
    type Change = fn(&Computer, &Path);
    let changes: [(&str, Change); 6] = [
        ("changed-later", |_, made| std::fs::write(made, made_text() + "256,192,2000,1,0,0:0:0:0:\r\n").unwrap()),
        ("other-capitals", |_, made| std::fs::rename(made, made.with_file_name(MADE.to_uppercase().replace(".OSU", ".osu"))).unwrap()),
        ("no-record", |here, made| std::fs::remove_file(snapshot_dir(&here.data, made.parent().unwrap()).join("created.json")).unwrap()),
        ("damaged-record", |here, made| std::fs::write(snapshot_dir(&here.data, made.parent().unwrap()).join("created.json"), b"{").unwrap()),
        ("no-first-copy", |here, made| std::fs::remove_file(snapshot_dir(&here.data, made.parent().unwrap()).join(original_snapshot::META_FILE)).unwrap()),
        // It took the place of a difficulty that was there at the first opening.
        ("was-there", |here, made| {
            let hard = made.with_file_name("hard.osu");
            record_map(&here.data, &hard, true).unwrap();
            std::fs::remove_file(made).unwrap();
        }),
    ];
    for (name, change) in changes {
        let scratch = Scratch::new(&format!("project-file-created-{name}"));
        let here = Computer::new(&scratch, "here");
        let map = mapset(&scratch);
        change(&here, &make(&here, &map));
        let file = scratch.path("Song.dawsuhs");
        here.pack(&map, &file).unwrap();
        assert_eq!(manifest(&file)["format"], 1, "{name}");
    }
}

#[test]
fn a_file_changed_inside_the_project_and_a_folder_elsewhere_get_no_record() {
    let scratch = Scratch::new("project-file-created-refused");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    make(&here, &map);
    let file = scratch.path("Song.dawsuhs");
    here.pack(&map, &file).unwrap();

    let opened = there.open(&file, &scratch.path("elsewhere")).unwrap();
    assert_eq!(record(&there, opened.map.parent().unwrap()), None, "only a working folder gets one");

    let mut changed = entries(&file);
    changed.insert(format!("{MAP}{MADE}"), MAP_TEXT.as_bytes().to_vec());
    write_file(&scratch.path("changed.dawsuhs"), &changed);
    let opened = there.open(&scratch.path("changed.dawsuhs"), &working_folder(&there, "one")).unwrap();
    assert_eq!(record(&there, opened.map.parent().unwrap()), None, "someone else changed it since");
    assert!(opened.map.with_file_name(MADE).is_file(), "and it still opens");
}

#[test]
fn a_failed_open_leaves_no_record_and_a_record_that_is_there_stays() {
    let scratch = Scratch::new("project-file-created-failed");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    make(&here, &map);
    let sha256 = fill_records(&here, &map);
    here.save_session(&map, |s| s.pending_samples = Some(vec![crate::pending::PendingSample { name: "soft-hitclap5.wav".into(), sha256 }]));
    let file = scratch.path("Song.dawsuhs");
    here.pack(&map, &file).unwrap();

    // The sounds come after the records, and a file is where they go.
    stores::create(&there.data.join("pending-samples"), b"in the way").unwrap();
    let folder = working_folder(&there, "one");
    assert!(there.open(&file, &folder).is_err());
    assert!(!folder.exists());
    assert_eq!(std::fs::read_dir(there.data.join("original-snapshots")).unwrap().count(), 0);

    std::fs::remove_file(there.data.join("pending-samples")).unwrap();
    std::fs::create_dir_all(folder.join("map")).unwrap();
    let theirs = snapshot_dir(&there.data, &folder.join("map")).join("created.json");
    std::fs::remove_dir_all(&folder).unwrap();
    stores::create(&theirs, b"{}").unwrap();
    assert!(there.open(&file, &folder).is_err());
    assert_eq!(std::fs::read(&theirs).unwrap(), b"{}");
}
