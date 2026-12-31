use super::*;
use crate::Application;
use crate::drum_view::{DrumMapAction, DrumView};
use dawsu_test_support::Scratch;

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Drums\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,3:0:0:0:\n256,192,1500,1,8,1:1:0:0:\n";

/// A fresh data root under `%TEMP%/dawsu-headless/<pid>/<name>`.
fn data_root(name: &str) -> PathBuf {
    // `headless()` wipes `<pid>/` on its first call in the process: trigger it before seeding.
    drop(Application::headless());
    let root = std::env::temp_dir().join("dawsu-headless").join(std::process::id().to_string()).join(format!("sample-presets-{name}"));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn open_fixture(name: &str) -> (Scratch, PathBuf, Application) {
    let scratch = Scratch::new(name);
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    let map = folder.join("Test - Drums (Me) [Hard].osu");
    fs::write(&map, MAP).unwrap();
    let mut app = Application::headless_with_projects(data_root(name));
    crate::tests::open(&mut app, map);
    let canonical = app.document().unwrap().path.clone();
    (scratch, canonical, app)
}

fn guid(n: u64) -> String {
    format!("d1000000-0000-4000-8000-{n:012x}")
}

fn row(n: u64, name: &str, lane: &str) -> DrumRow {
    DrumRow {
        id: guid(n),
        name: name.into(),
        lane: Some(lane.into()),
        slot: None,
        midi_note: Some(36),
        choke_group: None,
        input_note: None,
        midi_channel: None,
        strength: None,
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        piece: None,
        kind: dawsu_hitsounding::drums::DrumKind::from_name(name),
        color: None,
    }
}

fn two_audio(seed: u8) -> Vec<DrumAudio> {
    vec![
        DrumAudio { lane: "Skin|drum-hitnormal".into(), slot: "Skin|drum-hitnormal".into(), bytes: vec![b'R', b'I', b'F', b'F', seed, 1, 2, 3] },
        DrumAudio { lane: "Skin|normal-hitclap".into(), slot: "Skin|normal-hitclap".into(), bytes: vec![b'O', b'g', b'g', b'S', seed, 9, 8, 7, 6] },
    ]
}

/// Writes a `.dawsudrum` with two rows and `audio` to `path`.
fn write_fixture(path: &Path, name: &str, audio: Vec<DrumAudio>) {
    let map = DrumMap { id: guid(100), name: name.into(), rows: vec![row(1, "Kick", "Skin|drum-hitnormal"), row(2, "Snare", "Skin|normal-hitclap")], audio };
    fs::write(path, write_dawsudrum(&map).unwrap()).unwrap();
}

fn assert_session_has_no_audio(app: &Application) {
    let json = app.saved_drum_map().0.expect("the drum map is saved in the session");
    assert!(!json.contains("\"Bytes\""), "session file holds audio");
    assert!(read_dawsudrum(json).unwrap().audio.is_empty());
}

#[test]
fn a_import_through_load_keeps_samples_as_one_preset_and_none_in_the_session() {
    let (scratch, map, mut app) = open_fixture("load");
    let file = scratch.path("kit.dawsudrum");
    write_fixture(&file, "My kit", two_audio(1));
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.import_and_wait(&mut app, &map, &file, false).unwrap();
    // `load` keeps the map per mapset; an edit writes it into the session file.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::RenameRow { row_index: 0, name: "Kick 2".into() }).unwrap();
    assert_session_has_no_audio(&app);
    let presets = list(app.data_root());
    assert_eq!(presets.len(), 1);
    assert_eq!(presets[0].name, "My kit");
    assert_eq!(presets[0].slots, ["Skin|drum-hitnormal", "Skin|normal-hitclap"]);
}

#[test]
fn b_import_into_library_keeps_samples_as_one_preset_and_none_in_the_session() {
    let (scratch, map, mut app) = open_fixture("library");
    let file = scratch.path("kit.dawsudrum");
    write_fixture(&file, "My kit", two_audio(1));
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.import_and_wait(&mut app, &map, &file, true).unwrap();
    assert_session_has_no_audio(&app);
    assert_eq!(list(app.data_root()).len(), 1);
}

#[test]
fn c_read_preset_returns_the_samples_byte_for_byte() {
    let root = data_root("read");
    let audio = two_audio(7);
    let (id, created) = save_preset(&root, "Kit", &[], audio.clone()).unwrap();
    assert!(created);
    let preset = read_preset(&root, &id).unwrap();
    assert_eq!(preset.audio, audio);
    assert!(preset.rows.iter().all(|r| r.lane.is_none()));
    assert!(read_preset(&root, "../evil").is_err());
    assert!(delete_preset(&root, &id).unwrap());
    assert!(!delete_preset(&root, &id).unwrap());
    assert!(delete_preset(&root, "..\\..\\x").is_err());
}

#[test]
fn d_a_file_without_audio_creates_no_preset() {
    let scratch = Scratch::new("presets-no-audio");
    let root = data_root("no-audio");
    let file = scratch.path("kit.dawsudrum");
    write_fixture(&file, "Plain", Vec::new());
    let map = import_drum_file(&root, &file).unwrap();
    assert_eq!(map.rows.len(), 2);
    assert!(list(&root).is_empty());
    assert!(!presets_dir(&root).exists());
}

#[test]
fn e_a_corrupt_preset_file_is_skipped() {
    let root = data_root("corrupt");
    save_preset(&root, "Good", &[], two_audio(1)).unwrap();
    fs::write(presets_dir(&root).join(format!("{}.dawsudrum", guid(5))), "not json").unwrap();
    fs::write(presets_dir(&root).join(format!("{}.dawsudrum", guid(6))), "{\"Name\":\"\",\"Rows\":[]}").unwrap();
    let presets = list(&root);
    assert_eq!(presets.len(), 1);
    assert_eq!(presets[0].name, "Good");
}

#[test]
fn f_a_128_character_map_name_imports() {
    let scratch = Scratch::new("presets-long-name");
    let root = data_root("long-name");
    let long = "x".repeat(128);
    let first = scratch.path("a.dawsudrum");
    write_fixture(&first, &long, two_audio(1));
    import_drum_file(&root, &first).unwrap();
    let second = scratch.path("b.dawsudrum");
    write_fixture(&second, &long, two_audio(2));
    import_drum_file(&root, &second).unwrap();
    let names: Vec<String> = list(&root).into_iter().map(|p| p.name).collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&long));
    assert!(names.iter().all(|n| n.encode_utf16().count() <= 128));
    assert_ne!(names[0], names[1]);
}

#[test]
fn g_reimporting_the_same_file_creates_no_second_preset() {
    let (scratch, map, mut app) = open_fixture("reimport");
    let file = scratch.path("kit.dawsudrum");
    write_fixture(&file, "My kit", two_audio(1));
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.import_and_wait(&mut app, &map, &file, true).unwrap();
    drums.import_and_wait(&mut app, &map, &file, true).unwrap();
    drums.import_and_wait(&mut app, &map, &file, false).unwrap();
    // Same samples in another order and under another name are still the same preset.
    let mut reversed = two_audio(1);
    reversed.reverse();
    let other = scratch.path("other.dawsudrum");
    write_fixture(&other, "Renamed kit", reversed);
    drums.import_and_wait(&mut app, &map, &other, false).unwrap();
    assert_eq!(list(app.data_root()).len(), 1);
}

#[test]
fn h_list_over_20_large_presets_decodes_no_audio() {
    let root = data_root("light-list");
    let dir = presets_dir(&root);
    fs::create_dir_all(&dir).unwrap();
    // Bytes that are not base64: decoding any of them would refuse the file.
    let junk = "!".repeat(5 * 1024 * 1024);
    for n in 0..20u64 {
        let text = format!(
            "{{\"Id\":\"{id}\",\"Name\":\"P{n}\",\"Rows\":[{{\"Id\":\"{row}\",\"Name\":\"Kick\",\"LaneKey\":null,\"SlotKey\":\"Skin|drum-hitnormal\"}}],\"Audio\":[{{\"LaneKey\":\"Skin|drum-hitnormal\",\"SlotKey\":\"Skin|drum-hitnormal\",\"Bytes\":\"{junk}\"}}]}}",
            id = guid(n + 1),
            row = guid(n + 1000),
        );
        fs::write(dir.join(format!("{}.dawsudrum", guid(n + 1))), text).unwrap();
    }
    let presets = list(&root);
    assert_eq!(presets.len(), 20);
    assert!(presets.iter().all(|p| p.slots == ["Skin|drum-hitnormal"] && p.size_bytes > 5_000_000));
    assert!(read_preset(&root, &guid(1)).is_err(), "a full read decodes, and refuses");
}

#[test]
fn i_the_257th_preset_is_refused_and_an_import_with_samples_fails_plainly() {
    let scratch = Scratch::new("presets-cap");
    let root = data_root("cap");
    let dir = presets_dir(&root);
    fs::create_dir_all(&dir).unwrap();
    for n in 0..MAX_PRESETS as u64 {
        let text = format!("{{\"Id\":\"{id}\",\"Name\":\"P{n}\",\"Rows\":[],\"Audio\":[]}}", id = guid(n + 1),);
        fs::write(dir.join(format!("{}.dawsudrum", guid(n + 1))), text).unwrap();
    }
    assert_eq!(list(&root).len(), MAX_PRESETS);
    let err = save_preset(&root, "One more", &[], two_audio(1)).unwrap_err();
    assert_eq!(err, "There are 256 sample presets already. Delete one first.");
    // An import whose samples cannot be kept fails whole, naming why; nothing is written.
    let file = scratch.path("kit.dawsudrum");
    write_fixture(&file, "My kit", two_audio(2));
    let err = import_drum_file(&root, &file).unwrap_err();
    assert_eq!(err, "Keeping the drum map's samples: There are 256 sample presets already. Delete one first.");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), MAX_PRESETS);
    // A map without samples still imports.
    let plain = scratch.path("plain.dawsudrum");
    write_fixture(&plain, "Plain", Vec::new());
    assert_eq!(import_drum_file(&root, &plain).unwrap().rows.len(), 2);
    // Samples that already are a preset are not refused by the cap.
    fs::remove_file(dir.join(format!("{}.dawsudrum", guid(1)))).unwrap();
    let (id, created) = save_preset(&root, "Last", &[], two_audio(3)).unwrap();
    assert!(created);
    assert_eq!(save_preset(&root, "Again", &[], two_audio(3)).unwrap(), (id, false));
}

#[test]
fn j_a_sample_matching_a_file_in_the_default_samples_folder_is_skipped() {
    let scratch = Scratch::new("presets-defaults-folder");
    let root = data_root("defaults-folder");
    let (defaults, mapset) = (scratch.path("defaults"), scratch.path("mapset"));
    fs::create_dir_all(&defaults).unwrap();
    fs::create_dir_all(&mapset).unwrap();
    let skin_kick = vec![b'R', b'I', b'F', b'F', 42, 0, 1, 2, 3, 4];
    let own_clap = vec![b'R', b'I', b'F', b'F', 43, 9, 8, 7];
    fs::write(defaults.join("drum-hitnormal.wav"), &skin_kick).unwrap();
    fs::write(mapset.join("drum-hitnormal.wav"), &skin_kick).unwrap();
    fs::write(mapset.join("normal-hitclap.wav"), &own_clap).unwrap();
    let source = |name: &str, file: &str| SaveSource {
        name: name.into(),
        key: format!("BeatmapFile|{file}"),
        file: SourceFile::Mapset { folder: mapset.clone(), name: file.into() },
    };
    let sources = vec![source("Kick", "drum-hitnormal.wav"), source("Clap", "normal-hitclap.wav")];
    let status = save_kit_as_preset(&root, &defaults, "Mine", sources.clone(), Vec::new()).unwrap();
    assert!(status.ends_with("Skipped (osu! default or skin sounds): Kick."), "{status}");
    let presets = list(&root);
    assert_eq!(presets.len(), 1);
    let preset = read_preset(&root, &presets[0].id).unwrap();
    assert_eq!(preset.audio.len(), 1);
    assert_eq!(preset.audio[0].bytes, own_clap);
    // Without the folder configured, the same kick is kept.
    let other = data_root("defaults-folder-off");
    save_kit_as_preset(&other, Path::new(""), "Mine", sources, Vec::new()).unwrap();
    assert_eq!(read_preset(&other, &list(&other)[0].id).unwrap().audio.len(), 2);
}

#[test]
fn k_a_kit_is_found_again_after_the_one_with_the_same_sounds_was_deleted() {
    let scratch = Scratch::new("presets-same-sounds");
    let root = data_root("same-sounds");
    let import = |name: &str, note: u8| {
        let mut kick = row(1, "Kick", "Skin|drum-hitnormal");
        kick.midi_note = Some(note);
        let map = DrumMap { id: guid(100), name: name.into(), rows: vec![kick, row(2, "Snare", "Skin|normal-hitclap")], audio: two_audio(1) };
        let file = scratch.path(&format!("{name}.dawsudrum"));
        fs::write(&file, write_dawsudrum(&map).unwrap()).unwrap();
        import_drum_file(&root, &file).unwrap();
    };
    import("Kit A", 36);
    import("Kit B", 38);
    let presets = list(&root);
    assert_eq!(presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Kit A", "Kit B"]);
    assert!(delete_preset(&root, &presets[0].id).unwrap());
    import("Kit B", 38);
    assert_eq!(list(&root).iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Kit B"], "Kit B is there once");
}
