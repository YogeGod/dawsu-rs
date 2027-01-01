use super::*;

/// Only osu!stable's own image names the osu! folder; any program may title a window "osu! - ".
#[test]
fn only_the_folder_of_osu_itself_and_songs_folders_that_exist_are_searched() {
    #[cfg(windows)]
    {
        assert_eq!(osu_folder_of_exe(Path::new(r"\\?\F:\osu!\osu!.exe")), Some(PathBuf::from(r"F:\osu!")));
        assert_eq!(osu_folder_of_exe(Path::new(r"F:\osu!\OSU!.EXE")), Some(PathBuf::from(r"F:\osu!")));
        assert_eq!(osu_folder_of_exe(Path::new(r"C:\x\chrome.exe")), None);
    }

    let scratch = dawsu_test_support::Scratch::new("osu-link-missing-songs");
    let osu = scratch.path("osu!");
    std::fs::create_dir_all(&osu).unwrap();
    std::fs::write(osu.join("osu!.Tester.cfg"), "BeatmapDirectory = Nowhere\n").unwrap();
    assert!(songs_folders_of_osu_folder(&osu).is_empty());
}
