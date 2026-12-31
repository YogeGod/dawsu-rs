use super::*;
use dawsu_hitsounding::choke::{Rule, Rules};

fn rules() -> Rules {
    let triggers = ["File|pedal.wav", "Standard|normal-hitclap2.wav"].into_iter().map(|key| crate::project::lane_identity(key).unwrap()).collect();
    Rules::from([("open.wav".into(), Rule { digest: "a".repeat(64), triggers })])
}

#[test]
fn choke_sessions_validate_the_binding_and_keep_old_files_unchanged() {
    let mut settings = SessionSettings::default();
    let plain = crate::project::encode(&settings).unwrap();
    settings.choke_rules = rules();
    let bytes = crate::project::encode(&settings).unwrap();
    assert_eq!(crate::project::parse(&bytes).unwrap().choke_rules, rules());
    let data: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(data["version"], 4);
    for (field, bad) in [("sample", json!("../x.wav")), ("digest", json!("bad")), ("triggers", json!([])), ("triggers", json!(["File|../bad.wav"]))] {
        let mut damaged = data.clone();
        damaged["settings"]["choke_rules"][0][field] = bad;
        assert!(crate::project::parse(&serde_json::to_vec(&damaged).unwrap()).is_err());
    }
    settings.choke_rules.get_mut("open.wav").unwrap().triggers.clear();
    assert!(crate::project::encode(&settings).is_err());
    settings.choke_rules.clear();
    assert_eq!(crate::project::encode(&settings).unwrap(), plain);
    assert!(crate::project::parse(br#"{"version":99,"settings":false}"#).unwrap_err().contains("version 99"));
}

#[test]
fn choke_sessions_travel_with_one_difficulty_and_protect_save_as() {
    let scratch = Scratch::new("choke-sessions");
    let here = Computer::new(&scratch, "here");
    let there = Computer::new(&scratch, "there");
    let map = mapset(&scratch);
    here.save_session(&map, |s| s.choke_rules = rules());
    let folder = map.parent().unwrap().canonicalize().unwrap();
    let sibling = folder.join("easy.osu");
    let needs = crate::pending::shared::Mapset { root: &folder, data_root: &here.data, projects: Some(&here.projects), written: &[&sibling] }
        .needs(&["hard.osu".into(), "easy.osu".into()], &[]);
    for name in ["open.ogg", "pedal.wav", "normal-hitclap2.wav"] {
        assert_eq!(needs.user_of(name).unwrap(), Some("hard.osu"));
    }
    assert_eq!(needs.user_of("unrelated.wav").unwrap(), None);
    let file = scratch.path("song.dawsuhs");
    here.pack(&map, &file).unwrap();
    let good = entries(&file);
    assert_eq!(serde_json::from_slice::<Value>(&good[MANIFEST]).unwrap()["format"], 4);
    let opened = there.open(&file, &scratch.path("there/opened")).unwrap();
    assert_eq!(there.session(&opened.map).choke_rules, rules());
    assert!(there.session(&opened.map.with_file_name("easy.osu")).choke_rules.is_empty());
    let request = PackRequest { map: &map, roots: here.roots(), open_keysounds: None, origin: None, plugins: &[] };
    for (i, (entry, field, value)) in [
        (MANIFEST, "format", json!(3)),
        ("data/sessions/1.json", "version", json!(99)),
        ("data/sessions/1.json", "version", json!(1)),
        ("data/sessions/1.json", "settings", json!(false)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut bad = good.clone();
        edit(&mut bad, entry, |obj| obj[field] = value);
        let target = scratch.path(&format!("bad{i}.dawsuhs"));
        write_file(&target, &bad);
        let before = std::fs::read(&target).unwrap();
        assert!(there.open(&target, &scratch.path("there/refused")).is_err());
        assert!(save_project(&request, &target, &Expected::Anything, &scratch.path("backups"), RUN, &mut |_, _| {}).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), before);
    }
    here.save_session(&map, |s| s.choke_rules.clear());
    let cleared = scratch.path("cleared.dawsuhs");
    here.pack(&map, &cleared).unwrap();
    let mut entries_without_rules = entries(&cleared);
    assert_eq!(serde_json::from_slice::<Value>(&entries_without_rules[MANIFEST]).unwrap()["format"], 1);
    edit(&mut entries_without_rules, MANIFEST, |m| m["format"] = json!(4));
    let mismatched = scratch.path("missing-rules.dawsuhs");
    write_file(&mismatched, &entries_without_rules);
    assert!(there.open(&mismatched, &scratch.path("there/missing-rules")).is_err());
    here.save_session(&map, |s| s.choke_rules = rules());
    let mut project = dawsu_keysounding::KeysoundProject::new("", "Keysounds");
    let track_id = project.document.add_track("Strings", 0, false);
    project.document.styles.push(dawsu_keysounding::performance::StyleSpan { track_id, start_ms: 100., end_ms: 500. });
    let path = stores::keysounds_path(&here.roots(), &map.canonicalize().unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    stores::create(&path, project.to_json().unwrap().as_bytes()).unwrap();
    let combined = scratch.path("both.dawsuhs");
    here.pack(&map, &combined).unwrap();
    let opened = there.open(&combined, &scratch.path("there/both")).unwrap();
    assert_eq!(there.session(&opened.map).choke_rules, rules());
}
