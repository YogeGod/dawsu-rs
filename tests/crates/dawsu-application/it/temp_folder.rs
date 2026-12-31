//! The folder for pamuso's temp files in the data folder.

use dawsu_application::Application;
use dawsu_osu_format::OsuFile;
use dawsu_test_support::{Scratch, file_names, sha256_hex};
use std::path::Path;
use std::time::{Duration, SystemTime};

const MAP: &[u8] = b"osu file format v14\n\n[TimingPoints]\n0,500,4,1,0,60,1,0\n\n[HitObjects]\n256,192,500,1,0,0:0:0:0:\n";

/// Runs the test `name` of this file again in a process of its own, because the first folder counts for the
/// whole process. `true`: this is that process.
fn is_own_process(name: &str) -> bool {
    const CHILD: &str = "DAWSU_TEMP_FOLDER_OWN_PROCESS";
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let name = format!("temp_folder::{name}");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&child.stdout);
    println!("{said}{}", String::from_utf8_lossy(&child.stderr));
    assert!(child.status.success() && said.contains("1 passed"));
    false
}

/// Reads `MAP`, which has to give the same as dawsu!'s own reader. Returns whether files came and went in `folder`.
fn reading_uses(folder: &Path) -> bool {
    let changed = || -> SystemTime { std::fs::metadata(folder).unwrap().modified().unwrap() };
    let before = changed();
    std::thread::sleep(Duration::from_millis(50));
    let (read, own) = (OsuFile::read(MAP.to_vec()), OsuFile::from_bytes(MAP.to_vec()));
    assert!(read.warnings.is_empty());
    assert_eq!((read.file.timing_points(), read.file.hit_objects()), (own.timing_points(), own.hit_objects()));
    assert_eq!((own.timing_points().len(), own.hit_objects().len()), (1, 1));
    assert!(file_names(folder).is_empty());
    changed() != before
}

#[test]
fn the_start_makes_the_temp_folder_and_removes_what_a_power_cut_left() {
    if !is_own_process("the_start_makes_the_temp_folder_and_removes_what_a_power_cut_left") {
        return;
    }
    let scratch = Scratch::new("temp-folder-at-start");
    let (data, temp) = (scratch.path("data"), scratch.path("data/temp"));
    drop(Application::with_data_root(data.clone()));
    assert!(temp.is_dir());

    let checksum = sha256_hex(MAP);
    for name in [format!("_{checksum}.temp"), format!("_{checksum}_2_answer.temp"), "_left.temp".into(), "mine.temp".into(), "mine.txt".into()] {
        std::fs::write(temp.join(name), "left").unwrap();
    }
    drop(Application::with_data_root(data));
    assert_eq!(file_names(&temp), ["_left.temp", "mine.temp", "mine.txt"], "only dawsu!'s own files go");
}

#[test]
fn maps_are_read_in_the_folder_of_the_start() {
    if !is_own_process("maps_are_read_in_the_folder_of_the_start") {
        return;
    }
    let scratch = Scratch::new("temp-folder-in-use");
    let _app = Application::with_data_root(scratch.path("data"));
    assert!(reading_uses(&scratch.path("data/temp")));
}

#[test]
fn without_the_folder_maps_are_read_as_before_and_no_copy_goes_elsewhere() {
    if !is_own_process("without_the_folder_maps_are_read_as_before_and_no_copy_goes_elsewhere") {
        return;
    }
    let scratch = Scratch::new("no-temp-folder");
    std::fs::create_dir_all(scratch.path("data")).unwrap();
    std::fs::create_dir_all(scratch.path("system")).unwrap();
    std::fs::write(scratch.path("data/temp"), "a file with the name of the folder").unwrap();
    for name in ["TMP", "TEMP", "TMPDIR"] {
        // SAFETY: this process runs only this one test, and the app with its threads starts after this.
        unsafe { std::env::set_var(name, scratch.path("system")) };
    }
    let app = Application::with_data_root(scratch.path("data"));
    assert!(app.error().is_none_or(|error| !error.contains("temp")));
    assert!(!reading_uses(&scratch.path("system")));
    assert_eq!(std::fs::read(scratch.path("data/temp")).unwrap(), b"a file with the name of the folder");
}
