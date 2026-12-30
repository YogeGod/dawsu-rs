//! A file that is unsafe, damaged or from a newer dawsu! gives one clear message and leaves
//! nothing behind.

use super::*;

const NEWER: &str = "This project was saved by a newer dawsu!. Update dawsu! to open it.";

/// A good project with one of every record, and the computer that will refuse its bad copies.
struct Case {
    scratch: Scratch,
    there: Computer,
    good: BTreeMap<String, Vec<u8>>,
    sha256: String,
}

impl Case {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let here = Computer::new(&scratch, "here");
        let map = mapset(&scratch);
        let sha256 = fill_records(&here, &map);
        here.save_session(&map, |s| {
            s.pending_samples = Some(vec![crate::pending::PendingSample { name: "soft-hitclap5.wav".into(), sha256: sha256.clone() }]);
        });
        let path = map.canonicalize().unwrap();
        let keysounds = dawsu_keysounding::KeysoundProject::new("", "Keysounds");
        stores::create(&stores::keysounds_path(&here.roots(), &path), keysounds.to_json().unwrap().as_bytes()).unwrap();
        here.pack(&map, &scratch.path("good.dawsuhs")).unwrap();
        let good = entries(&scratch.path("good.dawsuhs"));
        let there = Computer::new(&scratch, "there");
        std::fs::create_dir_all(&there.data).unwrap();
        Self { scratch, there, good, sha256 }
    }

    /// Opens a changed copy and returns why it was refused.
    fn refused(&self, what: &str, change: impl FnOnce(&mut BTreeMap<String, Vec<u8>>)) -> String {
        let mut entries = self.good.clone();
        change(&mut entries);
        let file = self.scratch.path("bad.dawsuhs");
        let _ = std::fs::remove_file(&file);
        write_file(&file, &entries);
        let error = self.there.open(&file, &self.scratch.path("there/open-projects/bad")).expect_err(what);
        self.nothing_left(what);
        error
    }

    fn nothing_left(&self, what: &str) {
        assert_eq!(tree(&self.there.data), BTreeMap::new(), "{what}: nothing stays behind");
        assert!(!self.scratch.path("there/open-projects/bad").exists(), "{what}: no folder stays behind");
    }
}

#[test]
fn the_good_file_opens_so_each_refusal_has_one_cause() {
    let case = Case::new("project-file-good");
    assert_eq!(
        case.good.keys().filter(|name| !name.starts_with(MAP)).cloned().collect::<Vec<_>>(),
        [
            "data/base.json".to_owned(),
            "data/created-samples.json".into(),
            "data/export-manifest.json".into(),
            "data/generated/1.json".into(),
            "data/keysounds/1.dawsuks".into(),
            "data/last-exports/1.last".into(),
            format!("data/pending/{}.wav", case.sha256),
            "data/saved-hits.json".into(),
            "data/sessions/1.json".into(),
            "data/volume-curves.json".into(),
            MANIFEST.into(),
        ]
    );
    write_file(&case.scratch.path("same.dawsuhs"), &case.good);
    case.there.open(&case.scratch.path("same.dawsuhs"), &case.scratch.path("there/open-projects/good")).unwrap();
}

#[test]
fn a_newer_format_or_a_newer_record_asks_for_an_update() {
    let case = Case::new("project-file-newer");
    let newer = case.refused("format", |e| {
        e.insert(MANIFEST.into(), br#"{"format":5,"something":"else"}"#.to_vec());
    });
    assert_eq!(newer, NEWER);
    let versioned =
        ["data/sessions/1.json", "data/keysounds/1.dawsuks", "data/generated/1.json", "data/base.json", "data/volume-curves.json", "data/export-manifest.json"];
    for name in versioned {
        assert_eq!(case.refused(name, |e| edit(e, name, |v| v["version"] = json!(99))), NEWER, "{name}");
    }
    // One line of JSON, then the difficulty.
    let name = "data/last-exports/1.last";
    let newer = case.refused(name, |e| {
        let text = String::from_utf8(e[name].clone()).unwrap();
        e.insert(name.into(), text.replacen("\"version\":1", "\"version\":99", 1).into_bytes());
    });
    assert_eq!(newer, NEWER, "{name}");
}

#[test]
fn a_damaged_or_missing_entry_is_named() {
    let case = Case::new("project-file-damaged");
    let data: Vec<String> = case.good.keys().filter(|name| name.starts_with("data/")).cloned().collect();
    for name in &data {
        let error = case.refused(name, |e| {
            e.insert(name.clone(), b"{ not json".to_vec());
        });
        assert_eq!(error, format!("The project file is damaged ({name})."));
    }
    for name in ["data/sessions/1.json", "data/keysounds/1.dawsuks", "data/generated/1.json", "data/last-exports/1.last"] {
        let error = case.refused(name, |e| {
            e.remove(name);
        });
        assert_eq!(error, format!("The project file is damaged ({name})."), "missing");
    }
    let error = case.refused("no contents", |e| {
        e.remove(MANIFEST);
    });
    assert_eq!(error, "This is not a dawsu! project file, or it is damaged.");
    for bytes in [&b"{}"[..], b"", br#"{"format":1}"#, br#"{"format":0}"#] {
        let error = case.refused("contents", |e| {
            e.insert(MANIFEST.into(), bytes.to_vec());
        });
        assert_eq!(error, format!("The project file is damaged ({MANIFEST})."));
    }
}

#[test]
fn contents_that_do_not_fit_the_file_are_refused() {
    let case = Case::new("project-file-contents");
    let refused = |what: &str, change: &dyn Fn(&mut Value)| {
        let error = case.refused(what, |e| edit(e, MANIFEST, change));
        assert!(error.starts_with("The project file is damaged ("), "{what}: {error}");
    };
    refused("an ID that leaves the folder", &|m| m["project_id"] = json!("../../../../../../../../../../x/evil-1"));
    refused("a save ID that is none", &|m| m["save_id"] = json!(""));
    refused("an open difficulty that is not there", &|m| m["open_difficulty"] = json!("../hard.osu"));
    refused("a difficulty that is not there", &|m| m["difficulties"][0]["file"] = json!("gone.osu"));
    refused("a difficulty that is not one", &|m| m["difficulties"][0]["file"] = json!("audio.mp3"));
    refused("one difficulty twice", &|m| m["difficulties"][0]["file"] = json!("hard.osu"));
    refused("one session twice", &|m| m["difficulties"][0]["session"] = json!("data/sessions/1.json"));
    refused("a map file as a session", &|m| m["difficulties"][0]["session"] = json!("map/audio.mp3"));
    for outside in ["../../evil.osu", "C:/evil.osu", r"\\server\share\evil.osu"] {
        refused("an imported file outside the map", &|m| m["imported"][outside] = json!("0"));
    }
    let error = case.refused("an entry nothing names", |e| {
        e.insert("data/other.json".into(), b"{}".to_vec());
    });
    assert_eq!(error, "The project file is damaged (data/other.json).");
}

#[test]
fn a_list_of_empty_folders_or_made_difficulties_that_can_not_be_is_refused() {
    let case = Case::new("project-file-bad-folders");
    let refused = |what: &str, change: &dyn Fn(&mut Value)| {
        case.refused(what, |e| {
            edit(e, MANIFEST, |m| {
                m["format"] = json!(2);
                change(m);
            })
        })
    };
    let bad_lists = [
        json!([""]),
        json!(["../out"]),
        json!(["C:/out"]),
        json!([r"\\server\share"]),
        json!(["a", "A"]),
        json!(["a", "a/b"]),
        json!(["hard.osu"]),
        json!(["audio.mp3/x"]),
        json!(["sb"]),
        json!(["SB/x"]),
        json!(["NUL"]),
    ];
    for list in bad_lists {
        let error = refused("folders", &|m| m["empty_folders"] = list.clone());
        assert!(error.starts_with("The project has a file name that cannot be used"), "{list}: {error}");
    }
    let many: Vec<String> = (0..OszLimits::default().max_entries).map(|n| format!("f{n}")).collect();
    assert_eq!(refused("too many", &|m| m["empty_folders"] = json!(many)), "The project has too many files.");
    let deep = vec!["f"; 2000].join("/");
    let many: Vec<String> = (0..20).map(|n| format!("{n}/{deep}")).collect();
    assert_eq!(refused("too deep", &|m| m["empty_folders"] = json!(many)), "The project has too many files.");

    let damaged = format!("The project file is damaged ({MANIFEST}).");
    for list in [json!("a"), json!([1]), json!({"a": 1}), Value::Null] {
        assert_eq!(refused("no list", &|m| m["empty_folders"] = list.clone()), damaged, "{list}");
    }
    for hash in [json!(""), json!("0"), json!("z".repeat(64)), json!("../../x"), json!(1), json!(true)] {
        assert_eq!(refused("no checksum", &|m| m["difficulties"][0]["created"] = hash.clone()), damaged, "{hash}");
    }
    // No dawsu! wrote these into the first format.
    assert_eq!(case.refused("folders in format 1", |e| edit(e, MANIFEST, |m| m["empty_folders"] = json!(["a"]))), damaged);
    assert_eq!(case.refused("a claim in format 1", |e| edit(e, MANIFEST, |m| m["difficulties"][0]["created"] = json!("0".repeat(64)))), damaged);
}

#[test]
fn a_sound_must_have_the_content_its_name_says_and_be_named_by_a_session() {
    let case = Case::new("project-file-bad-sound");
    let good = format!("data/pending/{}.wav", case.sha256);
    let error = case.refused("other content", |e| {
        e.insert(good.clone(), b"other content".to_vec());
    });
    assert_eq!(error, format!("The project file is damaged ({good})."));
    let stray = format!("data/pending/{}.wav", dawsu_foundation::digest::sha256_hex(b"stray"));
    let error = case.refused("not named", |e| {
        e.insert(stray.clone(), b"stray".to_vec());
    });
    assert_eq!(error, format!("The project file is damaged ({stray})."));
}

#[test]
fn a_file_name_in_a_record_cannot_leave_the_map_folder() {
    let case = Case::new("project-file-record-names");
    let sha256 = json!(case.sha256);
    for bad in ["../../evil.wav", r"..\evil.wav", "C:/evil.wav", r"\\server\share\evil.wav"] {
        let bad = json!(bad);
        case.refused("Generate's difficulty", |e| edit(e, "data/generated/1.json", |v| v["file_name"] = bad.clone()));
        case.refused("Generate's mixes", |e| edit(e, "data/generated/1.json", |v| v["mixes"][0] = bad.clone()));
        case.refused("made samples", |e| edit(e, "data/created-samples.json", |v| v["files"][0]["name"] = bad.clone()));
        case.refused("saved hits", |e| edit(e, "data/saved-hits.json", |v| v["entries"][0]["files"][0]["name"] = bad.clone()));
        case.refused("kept sounds", |e| edit(e, "data/sessions/1.json", |v| v["settings"]["pending_samples"][0]["name"] = bad.clone()));
        case.refused("exported samples", |e| {
            edit(e, "data/export-manifest.json", |v| {
                v["ownedSamples"] = Value::Object([(bad.as_str().unwrap().to_owned(), sha256.clone())].into_iter().collect())
            })
        });
    }
    case.refused("a checksum that is a path", |e| edit(e, "data/sessions/1.json", |v| v["settings"]["pending_samples"][0]["sha256"] = json!("../../evil")));
}

#[test]
fn a_text_file_and_a_file_over_the_limits_are_refused() {
    let case = Case::new("project-file-limits");
    let folder = case.scratch.path("there/open-projects/bad");
    std::fs::write(case.scratch.path("text.dawsuhs"), b"hello").unwrap();
    assert_eq!(case.there.open(&case.scratch.path("text.dawsuhs"), &folder).unwrap_err(), "This is not a dawsu! project file, or it is damaged.");
    case.nothing_left("text");
    let good = case.scratch.path("good.dawsuhs");
    for (limits, message) in [
        (OszLimits { max_bytes: 100, max_entries: 1000 }, "The project is too large."),
        (OszLimits { max_bytes: u64::MAX, max_entries: 3 }, "The project has too many files."),
    ] {
        let request = OpenRequest { file: &good, folder: &folder, roots: case.there.roots(), places: LocalPlaces::default(), limits };
        assert_eq!(open_project(&request, RUN, &mut |_, _| {}).unwrap_err(), message);
        case.nothing_left(message);
    }
}

#[test]
fn a_stop_or_a_failure_half_way_removes_what_was_made() {
    let case = Case::new("project-file-half-way");
    let good = case.scratch.path("good.dawsuhs");
    let folder = case.scratch.path("there/open-projects/bad");
    let request = OpenRequest { file: &good, folder: &folder, roots: case.there.roots(), places: LocalPlaces::default(), limits: OszLimits::default() };
    let unpacked = std::cell::Cell::new(0);
    let stopped = open_project(&request, &|| unpacked.get() == 3, &mut |done, _| unpacked.set(done));
    assert_eq!(stopped.unwrap_err(), "Cancelled.");
    case.nothing_left("a stop after three files");

    // The shared sound store cannot be made: a file is in its place. The records are made by then.
    std::fs::write(case.there.data.join("pending-samples"), b"in the way").unwrap();
    assert!(open_project(&request, RUN, &mut |_, _| {}).is_err());
    assert_eq!(tree(&case.there.data).keys().collect::<Vec<_>>(), ["pending-samples"], "every record is gone again");
    assert!(!folder.exists());

    // A marker an earlier session left under the same name is not this open's to remove.
    let map = folder.parent().unwrap().canonicalize().unwrap().join("bad").join("map").join("hard.osu");
    let marker = Project::files(&case.there.projects, &map).pop().unwrap();
    stores::create(&marker, b"").unwrap();
    assert!(open_project(&request, RUN, &mut |_, _| {}).is_err());
    assert!(marker.exists(), "what was there before stays");
    assert_eq!(tree(&case.there.data).len(), 2, "and everything this open made is gone");
}

#[test]
fn a_sound_or_folder_that_is_there_already_is_never_replaced() {
    let case = Case::new("project-file-existing");
    let good = case.scratch.path("good.dawsuhs");
    let kept = case.there.data.join("pending-samples").join(format!("{}.wav", case.sha256));
    stores::create(&kept, b"a damaged copy another map lists").unwrap();
    let folder = case.scratch.path("there/open-projects/one");
    assert!(case.there.open(&good, &folder).unwrap_err().contains("Could not keep a sound"));
    assert_eq!(std::fs::read(&kept).unwrap(), b"a damaged copy another map lists");
    std::fs::remove_file(&kept).unwrap();

    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mine.txt"), b"mine").unwrap();
    assert!(case.there.open(&good, &folder).is_err());
    assert_eq!(tree(&folder), BTreeMap::from([("mine.txt".to_owned(), b"mine".to_vec())]));
}
