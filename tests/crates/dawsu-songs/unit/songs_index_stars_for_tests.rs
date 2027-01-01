use super::*;
use dawsu_test_support::Scratch;

fn stars(osu: f64, taiko: f64) -> DiffStats {
    DiffStats { stars: [osu, taiko, 0.0, 0.0], ..DiffStats::default() }
}

/// A Songs folder holding the files on disk, and an index of it.
fn songs(scratch: &Scratch) -> (PathBuf, SongsIndex) {
    let songs_dir = scratch.path("Songs");
    for (folder, files) in [("1 Artist - Song", ["Hard", "Easy", "Taiko"]), ("2 Other - Song", ["Hard", "x", "y"])] {
        fs::create_dir_all(songs_dir.join(folder)).unwrap();
        for f in files {
            fs::write(songs_dir.join(folder).join(format!("{f}.osu")), b"osu file format v14\n").unwrap();
        }
    }
    let mut index = test_index(
        vec![
            TestSet {
                folder: "1 Artist - Song",
                diffs: vec![("Hard", 0, stars(4.5, 0.0)), ("Easy", 0, stars(0.0, 0.0)), ("Taiko", 1, stars(2.0, 3.1))],
                ..TestSet::default()
            },
            TestSet { folder: "2 Other - Song", diffs: vec![("Hard", 0, stars(6.2, 0.0))], ..TestSet::default() },
        ],
        "",
    );
    index.songs_dir = songs_dir.clone();
    (songs_dir, index)
}

#[test]
fn stars_are_found_only_for_maps_of_the_songs_folder_however_the_path_is_written() {
    let scratch = Scratch::new("stars-for-match");
    let (songs_dir, index) = songs(&scratch);
    let set = songs_dir.join("1 Artist - Song");
    assert_eq!(index.stars_for(&set.join("Hard.osu")), Some(4.5));
    assert_eq!(index.stars_for(&songs_dir.join("2 Other - Song").join("Hard.osu")), Some(6.2));
    assert_eq!(index.stars_for(&set.join("Taiko.osu")), Some(3.1), "own-mode stars");
    assert_eq!(index.stars_for(&set.join("Easy.osu")), None, "0 is unrated");
    assert_eq!(index.stars_for(&set.join("Missing.osu")), None);
    assert_eq!(index.stars_for(&songs_dir.join("3 Unknown").join("Hard.osu")), None);
    // A copy of the set outside the Songs folder is not the indexed map.
    let copy = scratch.path("Copies").join("1 Artist - Song");
    fs::create_dir_all(&copy).unwrap();
    fs::write(copy.join("Hard.osu"), b"osu file format v14\n").unwrap();
    assert_eq!(index.stars_for(&copy.join("Hard.osu")), None);

    // Other capitals and the long form of a Windows path.
    let scratch = Scratch::new("stars-for-unc");
    let (songs_dir, mut index) = songs(&scratch);
    let canonical = fs::canonicalize(&songs_dir).unwrap();
    // Index side canonical (with `\\?\` on Windows), lookup side plain, and the reverse.
    index.songs_dir = canonical.clone();
    assert_eq!(index.stars_for(&songs_dir.join("1 artist - song").join("HARD.OSU")), Some(4.5));
    index.songs_dir = songs_dir.clone();
    assert_eq!(index.stars_for(&canonical.join("1 ARTIST - SONG").join("hard.osu")), Some(4.5));
    #[cfg(windows)]
    {
        let plain = dawsu_foundation::path::display_path(&canonical);
        let verbatim = PathBuf::from(format!(r"\\?\{plain}"));
        assert_eq!(index.stars_for(&verbatim.join("1 Artist - Song").join("Hard.osu")), Some(4.5));
        index.songs_dir = verbatim;
        assert_eq!(index.stars_for(&PathBuf::from(&plain).join("1 Artist - Song").join("Hard.osu")), Some(4.5));
    }
}
