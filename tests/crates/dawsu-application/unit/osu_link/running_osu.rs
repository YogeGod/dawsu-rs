use super::*;

#[test]
fn the_not_found_error_names_every_folder_searched_and_the_preference() {
    let searched = [PathBuf::from(r"\\?\F:\osu!\Songs"), PathBuf::from(r"D:\Maps")];
    let text = window_map_not_found("osu!  - Artist - Song (Mapper) [Hard].osu", &searched);
    assert!(text.contains("\"Artist - Song (Mapper) [Hard].osu\""), "{text}");
    assert!(text.contains(r"F:\osu!\Songs; D:\Maps"), "{text}");
    assert!(!text.contains(r"\\?\"), "{text}");
    assert!(text.contains("Preferences → Folders"), "{text}");
    assert!(window_map_not_found("osu! - X [Y]", &[]).contains("no Songs folder was found"));
}

/// Only osu!stable's own image names the osu! folder; any program may title a window "osu! - ".
#[cfg(windows)]
#[test]
fn osu_folder_of_exe_takes_only_osu_exe_and_strips_the_verbatim_prefix() {
    assert_eq!(osu_folder_of_exe(Path::new(r"\\?\F:\osu!\osu!.exe")), Some(PathBuf::from(r"F:\osu!")));
    assert_eq!(osu_folder_of_exe(Path::new(r"F:\osu!\OSU!.EXE")), Some(PathBuf::from(r"F:\osu!")));
    assert_eq!(osu_folder_of_exe(Path::new(r"C:\x\chrome.exe")), None);
}

#[test]
fn songs_folders_of_osu_folder_skip_missing_folders() {
    let scratch = dawsu_test_support::Scratch::new("osu-link-missing-songs");
    let osu = scratch.path("osu!");
    std::fs::create_dir_all(&osu).unwrap();
    std::fs::write(osu.join("osu!.Tester.cfg"), "BeatmapDirectory = Nowhere\n").unwrap();
    assert!(songs_folders_of_osu_folder(&osu).is_empty());
}
