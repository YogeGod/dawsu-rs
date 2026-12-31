use super::*;
use dawsu_test_support::Scratch;

fn write(path: &Path, difficulty: &str) {
    let id = path.file_name().unwrap().to_str().unwrap();
    let copy = serde_json::json!({
        "version": VERSION,
        "offer": { "id": id, "mapset": "Set", "difficulty": difficulty, "created_ms": 1 },
        "checkpoint": { "source": "C:/Songs/Set/a.osu" },
    });
    fs::write(path, copy.to_string()).unwrap();
}

#[test]
fn a_copy_is_read_again_only_when_its_file_changed() {
    let scratch = Scratch::new("recovery-offers-known");
    let folder = scratch.path("recovery");
    fs::create_dir_all(&folder).unwrap();
    let (a, b) = (folder.join("a.json"), folder.join("b.json"));
    write(&a, "Hard");
    write(&b, "Easy");
    let mut known = KnownOffers::default();
    let mut names = || -> Vec<String> { offers(scratch.dir(), &mut known).unwrap().into_iter().map(|offer| offer.difficulty).collect() };
    assert_eq!(names(), ["Hard", "Easy"]);

    // Same size and time: the copy is known, so its new text is not read.
    let time = fs::metadata(&a).unwrap().modified().unwrap();
    write(&a, "Soft");
    fs::File::options().write(true).open(&a).unwrap().set_modified(time).unwrap();
    assert_eq!(names(), ["Hard", "Easy"]);

    // A later time: it is read again.
    fs::File::options().write(true).open(&a).unwrap().set_modified(time + std::time::Duration::from_secs(2)).unwrap();
    assert_eq!(names(), ["Soft", "Easy"]);

    fs::remove_file(&b).unwrap();
    assert_eq!(names(), ["Soft"]);
    write(&b, "Insane");
    assert_eq!(names(), ["Soft", "Insane"]);
}
