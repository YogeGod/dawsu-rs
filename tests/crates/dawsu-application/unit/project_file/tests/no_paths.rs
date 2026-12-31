//! No full path is in a project file, and one that someone planted there is never used.

use super::*;
use crate::vst3::Vst3PluginInfo;

const PLANTED: [&str; 5] = [r"C:\evil\Evil.vst3", r"\\server\share\Evil.vst3", r"\\?\UNC\server\share\Evil.vst3", "/evil/Evil.vst3", r"..\..\Evil.vst3"];

fn plugin(path: &str, uid: &str, name: &str) -> Vst3PluginInfo {
    Vst3PluginInfo { path: path.into(), uid: uid.into(), name: name.into(), vendor: String::new(), is_instrument: true, is_effect: true }
}

const UID: &str = "00112233445566778899AABBCCDDEEFF";

/// A session and keysound project that use every field that holds a path.
pub(super) fn use_every_path(computer: &Computer, map: &Path, soundfont: &Path, stem: &Path) {
    computer.save_session(map, |s| {
        s.drum_vst = Some(serde_json::from_value(json!({"plugin_path": r"C:\Users\Someone\VST3\Kit.vst3", "enabled": true, "state_b64": "S0lU"})).unwrap());
        s.mixer_fx = Some(
            serde_json::from_value(json!({"strips": {"master": [
                {"slot_id": "1", "plugin_path": r"C:\Users\Someone\VST3\Reverb.vst3", "plugin_uid": UID, "name": "Reverb", "state_a_b64": "UkVW"}
            ]}}))
            .unwrap(),
        );
        s.drum_stem_path = Some(stem.to_string_lossy().into_owned());
    });
    let mut keysounds = dawsu_keysounding::KeysoundProject::new(map.canonicalize().unwrap().to_string_lossy(), "Keysounds");
    for (name, path, uid) in
        [("Synth", r"C:\Users\Someone\VST3\Synth.vst3".to_owned(), Some("SYNTH".to_owned())), ("Piano", soundfont.to_string_lossy().into_owned(), None)]
    {
        let id = keysounds.document.add_track(name, 0, false);
        let track = keysounds.document.tracks.iter_mut().find(|t| t.id == id).unwrap();
        track.instrument.soundfont_path = Some(path);
        track.instrument.vst3_plugin_uid = uid;
    }
    let path = stores::keysounds_path(&computer.roots(), &map.canonicalize().unwrap());
    stores::create(&path, keysounds.to_json().unwrap().as_bytes()).unwrap();
}

fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => out.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|v| strings(v, out)),
        Value::Object(map) => map.iter().for_each(|(k, v)| {
            out.push(k.clone());
            strings(v, out);
        }),
        _ => {}
    }
}

/// A drive (`C:\`, `C:/`), a network path or a path from the root, at the start or inside.
fn has_full_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    let drive = bytes.windows(3).any(|w| w[0].is_ascii_alphabetic() && w[1] == b':' && (w[2] == b'\\' || w[2] == b'/'));
    drive || text.contains(r"\\") || text.starts_with('/')
}

fn keysounds_of(computer: &Computer, map: &Path) -> dawsu_keysounding::KeysoundProject {
    let json = std::fs::read_to_string(stores::keysounds_path(&computer.roots(), map)).unwrap();
    dawsu_keysounding::KeysoundProject::from_json(&json).unwrap()
}

#[test]
fn a_packed_file_holds_no_full_path() {
    let scratch = Scratch::new("project-file-no-paths");
    let here = Computer::new(&scratch, "here");
    let map = mapset(&scratch);
    fill_records(&here, &map);
    let (soundfont, stem) = (scratch.path("Grand Piano.sf2"), scratch.path("stems/drums.ogg"));
    std::fs::write(&soundfont, b"soundfont").unwrap();
    use_every_path(&here, &map, &soundfont, &stem);
    let scanned = [plugin(r"C:\Users\Someone\VST3\Kit.vst3", "KIT-UID", "The Kit")];
    let file = scratch.path("Song.dawsuhs");
    let request = PackRequest { map: &map, roots: here.roots(), open_keysounds: None, origin: None, plugins: &scanned };
    let packed = pack_project(&request, &file, RUN, &mut |_, _| {}).unwrap();

    let session: Value = serde_json::from_slice(&std::fs::read(&Project::files(here.roots().projects, &map.canonicalize().unwrap())[0]).unwrap()).unwrap();
    assert!(has_full_path(session["map"].as_str().unwrap()), "the session here says which map it is for");
    assert!(entries(&file).iter().filter(|(name, _)| name.starts_with("data/sessions/")).all(|(_, bytes)| {
        let packed: Value = serde_json::from_slice(bytes).unwrap();
        packed.get("map").is_none() && packed.get("settings").is_some()
    }));

    let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default().to_lowercase();
    for (name, bytes) in entries(&file).iter().filter(|(name, _)| !name.starts_with(MAP) && !name.starts_with("data/pending/")) {
        let mut found = Vec::new();
        // The record of the last Export has one line of JSON, then a difficulty like those in the map.
        let json = if name.ends_with(".last") { bytes.split(|b| *b == b'\n').next().unwrap() } else { bytes };
        strings(&serde_json::from_slice(json).unwrap(), &mut found);
        for text in found {
            assert!(!has_full_path(&text), "{name}: {text}");
            assert!(user.is_empty() || !text.to_lowercase().contains(&user), "{name} names the user: {text}");
        }
    }
    let needed = |uid: Option<&str>, name: &str| NeededPlugin { uid: uid.map(str::to_owned), name: name.into() };
    assert_eq!(packed.needed_plugins, [needed(Some(UID), "Reverb"), needed(Some("KIT-UID"), "The Kit"), needed(Some("SYNTH"), "Synth")]);
    assert_eq!(packed.needed_files, [NeededFile { name: "Grand Piano.sf2".into(), size: 9 }, NeededFile { name: "drums.ogg".into(), size: 0 }]);
}

#[test]
fn a_plugin_or_soundfont_is_found_again_only_through_this_computer_s_own_lists() {
    let scratch = Scratch::new("project-file-resolve");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    let soundfont = scratch.path("Grand Piano.sf2");
    std::fs::write(&soundfont, b"soundfont").unwrap();
    use_every_path(&here, &map, &soundfont, &scratch.path("drums.ogg"));
    let file = scratch.path("Song.dawsuhs");
    here.pack(&map, &file).unwrap();

    // Nothing is known here: every name stays, settings included, and is listed.
    let opened = there.open(&file, &scratch.path("there/one")).unwrap();
    assert_eq!(opened.missing_plugins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Kit", "Reverb", "Synth"]);
    assert_eq!(opened.missing_files.len(), 2);
    let session = there.session(&opened.map);
    let kit = session.drum_vst.clone().unwrap();
    assert_eq!((kit.plugin_path.as_str(), kit.state_b64.as_deref()), ("Kit.vst3", Some("S0lU")));
    assert_eq!(session.drum_stem_path.as_deref(), Some("dawsuhs:0/drums.ogg"));

    // Packed again on that computer, nothing about the missing ones is lost.
    let request = PackRequest { map: &opened.map, roots: there.roots(), open_keysounds: None, origin: Some(&opened.origin), plugins: &[] };
    let again = scratch.path("Again.dawsuhs");
    let packed = pack_project(&request, &again, RUN, &mut |_, _| {}).unwrap();
    assert_eq!(packed.needed_files, opened.missing_files);
    let root = if cfg!(windows) { r"D:\VST3\" } else { "/vst3/" };
    let scanned = [
        plugin(&format!("{root}Other.vst3"), "OTHER", "Other"),
        plugin(&format!("{root}Kit.vst3"), "KIT-UID", "The Kit"),
        plugin(&format!("{root}Renamed.vst3"), UID, "Reverb"),
        plugin(&format!("{root}Synth.vst3"), "NOT-THE-SAME", "Another Synth"),
    ];
    let files = BTreeMap::from([(NeededFile { name: "Grand Piano.sf2".into(), size: 9 }, soundfont.clone())]);
    let places = LocalPlaces { plugins: &scanned, files: Some(&files) };
    let opened = there.open_with(&again, &scratch.path("there/two"), places).unwrap();
    let session = there.session(&opened.map);
    assert_eq!(session.drum_vst.unwrap().plugin_path, format!("{root}Kit.vst3"), "by file name, as it has no ID");
    assert_eq!(session.mixer_fx.unwrap().strips["master"][0].plugin_path, format!("{root}Renamed.vst3"), "by ID");
    let tracks = keysounds_of(&there, &opened.map).document.tracks;
    assert_eq!(tracks[0].instrument.soundfont_path.as_deref(), Some("Synth.vst3"), "another plug-in with the same file name is not it");
    assert_eq!(tracks[1].instrument.soundfont_path.as_deref(), Some(&*soundfont.to_string_lossy()));
    assert_eq!(opened.missing_plugins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Synth"]);
}

#[test]
fn a_planted_path_is_cut_down_to_a_name_on_every_route() {
    let scratch = Scratch::new("project-file-planted");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    use_every_path(&here, &map, &scratch.path("Piano.sf2"), &scratch.path("drums.ogg"));
    here.pack(&map, &scratch.path("good.dawsuhs")).unwrap();
    let good = entries(&scratch.path("good.dawsuhs"));
    for (n, planted) in PLANTED.into_iter().enumerate() {
        let file_path = planted.replace(".vst3", ".sf2");
        let mut bad = good.clone();
        edit(&mut bad, "data/sessions/1.json", |v| {
            v["settings"]["drum_vst"]["plugin_path"] = json!(planted);
            v["settings"]["mixer_fx"]["strips"]["master"][0]["plugin_path"] = json!(planted);
            v["settings"]["drum_stem_path"] = json!(planted.replace(".vst3", ".ogg"));
            v["settings"]["export_folder"] = json!(planted);
        });
        edit(&mut bad, "data/keysounds/1.dawsuks", |v| {
            v["song_path"] = json!(planted);
            v["tracks"][0]["instrument"]["soundfont_path"] = json!(planted);
            v["tracks"][1]["instrument"]["soundfont_path"] = json!(file_path);
        });
        // The osu! folder is not part of the format; one in the contents is not read.
        edit(&mut bad, MANIFEST, |v| v["osu_folder"] = json!(planted));
        let file = scratch.path(&format!("bad{n}.dawsuhs"));
        write_file(&file, &bad);
        let opened = there.open(&file, &scratch.path(&format!("there/{n}"))).unwrap();

        let session = there.session(&opened.map);
        assert_eq!(session.drum_vst.unwrap().plugin_path, "Evil.vst3", "{planted}");
        assert_eq!(session.mixer_fx.unwrap().strips["master"][0].plugin_path, "Evil.vst3", "{planted}");
        assert_eq!(session.drum_stem_path.as_deref(), Some("dawsuhs:0/Evil.ogg"), "{planted}");
        let keysounds = keysounds_of(&there, &opened.map);
        assert_eq!(keysounds.song_path, "", "{planted}");
        assert_eq!(keysounds.document.tracks[0].instrument.soundfont_path.as_deref(), Some("Evil.vst3"), "{planted}");
        assert_eq!(keysounds.document.tracks[1].instrument.soundfont_path.as_deref(), Some("dawsuhs:0/Evil.sf2"), "{planted}");
    }
    let stored = tree(&there.data);
    for (name, bytes) in stored.iter().filter(|(name, _)| name.starts_with("projects/") || name.starts_with("keysounds-projects/")) {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains("server") && !text.contains("evil"), "{name} still holds a planted path");
    }
}

/// The names that stay for what is missing load nothing: every loader refuses a path that does
/// not start at a drive or root, so a file beside the program or in the current folder is safe.
#[test]
fn a_name_without_a_folder_loads_nothing() {
    let refusal = dawsu_audio_instruments::SampleInstrument::load(Path::new("dawsuhs:9/Grand Piano.sf2")).err().unwrap();
    assert!(refusal.contains("not found on this computer"), "{refusal}");
    let refusal = dawsu_audio_instruments::SampleInstrument::load(Path::new("Piano.sfz")).err().unwrap();
    assert!(refusal.contains("not found on this computer"), "{refusal}");
}
