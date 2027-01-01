//! Which format a project file gets for its keysounds, and newer files that are never replaced.

use super::*;
use dawsu_foundation::safe_write::WriteOutcome;

const FUTURE: &[u8] = br#"{"version": 99, "tracks": "somewhere else"}"#;

struct Case {
    scratch: Scratch,
    here: Computer,
    map: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let (here, map) = (Computer::new(&scratch, "here"), mapset(&scratch));
        std::fs::create_dir_all(scratch.path("Projects")).unwrap();
        Self { scratch, here, map }
    }

    fn keysounds(&self, bytes: &[u8]) {
        let path = stores::keysounds_path(&self.here.roots(), &self.map.canonicalize().unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn save(&self, target: &Path, expected: &Expected) -> Result<(Packed, WriteOutcome), String> {
        let request = PackRequest { map: &self.map, roots: self.here.roots(), open_keysounds: None, origin: None, plugins: &[] };
        save_project(&request, target, expected, &self.scratch.path("backups"), RUN, &mut |_, _| {})
    }

    /// Changes the contents list of the file.
    fn edit(&self, file: &Path, change: impl FnOnce(&mut Value)) {
        let mut all = entries(file);
        edit(&mut all, MANIFEST, change);
        std::fs::remove_file(file).unwrap();
        write_file(file, &all);
    }
}

fn format(file: &Path) -> Value {
    serde_json::from_slice::<Value>(&entries(file)[MANIFEST]).unwrap()["format"].clone()
}

#[test]
fn nothing_that_a_newer_dawsu_saved_is_replaced() {
    let case = Case::new("project-newer-target");
    let target = case.scratch.path("Projects/Song.dawsuhs");
    let (packed, _) = case.save(&target, &Expected::Anything).unwrap();
    case.edit(&target, |m| m["format"] = json!(FORMAT + 1));
    let newer = std::fs::read(&target).unwrap();
    let error = case.save(&target, &Expected::Anything).unwrap_err();
    assert!(error.contains("Song.dawsuhs was saved by a newer dawsu!."), "{error}");
    assert_eq!(case.save(&target, &Expected::Save(packed.save_id)).unwrap().1, WriteOutcome::ChangedOnDisk);
    assert_eq!(tree(&case.scratch.path("Projects")), BTreeMap::from([("Song.dawsuhs".to_owned(), newer)]));

    // The keysounds of the map are newer.
    {
        let case = Case::new("project-newer-keysounds");
        let target = case.scratch.path("Projects/Song.dawsuhs");
        case.save(&target, &Expected::Anything).unwrap();
        let old = std::fs::read(&target).unwrap();
        case.keysounds(FUTURE);
        let error = case.save(&target, &Expected::Anything).unwrap_err();
        assert!(error.contains("hard.osu") && error.contains("nothing was saved"), "{error}");
        assert_eq!(tree(&case.scratch.path("Projects")), BTreeMap::from([("Song.dawsuhs".to_owned(), old)]));
    }

    // Only the keysounds inside the project file are newer.
    {
        let case = Case::new("project-newer-inside");
        case.keysounds(dawsu_keysounding::KeysoundProject::new("", "Keysounds").to_json().unwrap().as_bytes());
        let target = case.scratch.path("Projects/Song.dawsuhs");
        let (packed, _) = case.save(&target, &Expected::Anything).unwrap();
        let mut all = entries(&target);
        all.insert("data/keysounds/1.dawsuks".into(), FUTURE.to_vec());
        std::fs::remove_file(&target).unwrap();
        write_file(&target, &all);
        let before = std::fs::read(&target).unwrap();
        assert!(case.save(&target, &Expected::Anything).unwrap_err().contains("newer dawsu!"));
        assert_eq!(case.save(&target, &Expected::Save(packed.save_id)).unwrap().1, WriteOutcome::ChangedOnDisk);
        assert_eq!(std::fs::read(&target).unwrap(), before);
    }
}

#[test]
fn only_keysounds_with_performance_need_the_third_format_and_every_format_opens() {
    let case = Case::new("project-keysound-formats");
    let mut keysounds = dawsu_keysounding::KeysoundProject::new("", "Keysounds");
    keysounds.document.add_track("Lead", 0, false);
    let json = keysounds.to_json().unwrap();
    case.keysounds(json.as_bytes());
    let first = case.scratch.path("first.dawsuhs");
    case.here.pack(&case.map, &first).unwrap();
    assert_eq!(format(&first), json!(1));
    assert_eq!(entries(&first)["data/keysounds/1.dawsuks"], json.as_bytes());

    std::fs::create_dir(case.map.with_file_name("empty")).unwrap();
    let second = case.scratch.path("second.dawsuhs");
    case.here.pack(&case.map, &second).unwrap();
    assert_eq!(format(&second), json!(2), "an empty folder needs the second format and no newer one");
    let there = Computer::new(&case.scratch, "there");
    for file in [first, second] {
        let folder = case.scratch.path("there/opened").join(file.file_stem().unwrap());
        there.open(&file, &folder).unwrap();
    }

    // With performance, also after a second save.
    {
        let case = Case::new("project-performance");
        let mut project = dawsu_keysounding::KeysoundProject::new("", "Keysounds");
        let track_id = project.document.add_track("Strings", 0, false);
        project.document.styles.push(dawsu_keysounding::performance::StyleSpan { track_id, start_ms: 100., end_ms: 500. });
        let json = project.to_json().unwrap();
        case.keysounds(json.as_bytes());
        let first = case.scratch.path("first.dawsuhs");
        case.here.pack(&case.map, &first).unwrap();
        assert_eq!(format(&first), json!(3));
        let there = Computer::new(&case.scratch, "there");
        let opened = there.open(&first, &case.scratch.path("there/opened/first")).unwrap();
        let second = case.scratch.path("second.dawsuhs");
        there.pack(&opened.map, &second).unwrap();
        assert_eq!(format(&second), json!(3));
        assert_eq!(entries(&second)["data/keysounds/1.dawsuks"], json.as_bytes());
    }
}

#[test]
fn the_archive_and_embedded_versions_must_agree_before_open_or_overwrite() {
    let case = Case::new("project-versions-mismatch");
    let mut keys = dawsu_keysounding::KeysoundProject::new("", "Keysounds");
    let track_id = keys.document.add_track("Strings", 0, false);
    let ordinary = keys.to_json().unwrap();
    keys.document.styles.push(dawsu_keysounding::performance::StyleSpan { track_id, start_ms: 100., end_ms: 500. });
    let performance = keys.to_json().unwrap();
    for (number, json) in [(1, &performance), (2, &performance), (3, &ordinary)] {
        case.keysounds(json.as_bytes());
        let target = case.scratch.path(&format!("Projects/bad{number}.dawsuhs"));
        case.here.pack(&case.map, &target).unwrap();
        case.edit(&target, |m| m["format"] = json!(number));
        let before = std::fs::read(&target).unwrap();
        let folder = case.scratch.path(&format!("there/opened/bad{number}"));
        let error = case.here.open(&target, &folder).unwrap_err();
        assert!(error.contains("damaged"), "{error}");
        assert!(!folder.exists());
        assert!(case.save(&target, &Expected::Anything).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), before);
    }
}
