//! The folder for pamuso's temp files in the data folder.

use dawsu_application::Application;
use dawsu_test_support::{Scratch, file_names};

#[test]
fn the_start_makes_the_temp_folder_and_removes_what_a_power_cut_left() {
    let scratch = Scratch::new("temp-folder-at-start");
    let (data, temp) = (scratch.path("data"), scratch.path("data/temp"));
    drop(Application::with_data_root(data.clone()));
    assert!(temp.is_dir());

    std::fs::write(temp.join("_left.temp"), "left").unwrap();
    std::fs::write(temp.join("_left_answer.temp"), "left").unwrap();
    std::fs::write(temp.join("mine.txt"), "not a temp file").unwrap();
    drop(Application::with_data_root(data));
    assert_eq!(file_names(&temp), ["mine.txt"]);
}

#[test]
fn a_start_without_the_folder_goes_on() {
    let scratch = Scratch::new("no-temp-folder-at-start");
    std::fs::create_dir_all(scratch.path("data")).unwrap();
    std::fs::write(scratch.path("data/temp"), "a file with the name of the folder").unwrap();
    let app = Application::with_data_root(scratch.path("data"));
    assert!(app.error().is_none_or(|error| !error.contains("temp")));
    assert!(scratch.path("data/temp").is_file());
}
