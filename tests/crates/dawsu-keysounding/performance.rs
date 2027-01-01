use dawsu_keysounding::{ExportSettings, KeysoundDocument, KeysoundNote, generate::plan_generate_keysounds};
use dawsu_osu_format::OsuFile;
#[test]
fn assigned_voices_survive_sorting_and_preserve_strum() {
    let map = OsuFile::read(
        b"osu file format v14\n[General]\nMode:3\n[Difficulty]\nCircleSize:4\n[HitObjects]\n64,192,1000,1,0,0:0:0:0:\n192,192,1000,1,0,0:0:0:0:\n".to_vec(),
    )
    .file;
    let mut d = KeysoundDocument::default();
    let id = d.add_track("Strings", 0, false);
    for (i, (p, v, l)) in [(60, 78, 71.), (64, 64, 82.), (64, 53, 106.), (72, 88, 135.)].into_iter().enumerate() {
        let t = 1000. + 12. * i as f64;
        d.tracks[0].notes.push(KeysoundNote::new(t, t + l, p, v));
    }
    d.assign(&map, id, &[0, 1, 2, 3], &[0, 0, 1, 1], true).unwrap();
    assert!(d.has_performance_edits());
    d.tracks[0].notes.reverse();
    let plan = plan_generate_keysounds(&d, &map, "map.osu", &ExportSettings::default());
    assert_eq!(plan.manifest.len(), 2);
    assert!(plan.manifest.iter().all(|e| e.voices.len() == 2));
    d.clear_assignments(id);
    d.assign(&map, id, &[3, 2, 1, 0], &[0; 4], true).unwrap();
    let plan = plan_generate_keysounds(&d, &map, "map.osu", &ExportSettings::default());
    let v = &plan.manifest[0].voices;
    assert_eq!(v.iter().map(|n| (n.pitch, n.velocity, n.offset_ms)).collect::<Vec<_>>(), [(60, 78, 0.), (64, 64, 12.), (64, 53, 24.), (72, 88, 36.)]);
    assert_eq!(v[3].offset_ms + v[3].duration_ms, 171.);
}

#[test]
fn notes_given_to_a_circle_go_before_automatic_ones_and_stay_with_their_difficulty() {
    let source = "osu file format v14\n[General]\nMode:3\n[Metadata]\nVersion:Hard\n[Difficulty]\nCircleSize:4\n[HitObjects]\n64,192,1000,1,0,0:0:0:0:\n192,192,1000,128,0,1300:0:0:0:0:\n64,192,2000,1,0,0:0:0:0:\n";
    let map = OsuFile::read(source.as_bytes().to_vec()).file;
    let mut project = dawsu_keysounding::KeysoundProject::new("audio.mp3", "Hard");
    let d = &mut project.document;
    let id = d.add_track("Strings", 0, false);
    for p in [60, 64, 67, 72] {
        d.tracks[0].notes.push(KeysoundNote::new(1000., 1100., p, 92));
    }
    d.tracks[0].notes.push(KeysoundNote::new(2000., 2100., 72, 92));
    let plan = |d: &KeysoundDocument| plan_generate_keysounds(d, &map, "Hard.osu", &ExportSettings::default());
    let groups = |d: &KeysoundDocument| plan(d).manifest.into_iter().map(|m| m.chord_pitches).collect::<Vec<_>>();
    assert!(groups(d).contains(&vec![64, 67, 72]));
    d.assign(&map, id, &[2, 3], &[0, 0], false).unwrap();
    assert!(groups(d).contains(&vec![60, 64]));
    d.assign(&map, id, &[0, 1, 2, 3], &[0, 0, 1, 1], false).unwrap();
    d.assign(&map, id, &[4], &[2], false).unwrap();
    assert!(groups(d).contains(&vec![60, 64]) && groups(d).contains(&vec![67, 72]));
    assert_eq!(plan(d).file.hit_objects().len(), 3);
    let loaded = dawsu_keysounding::KeysoundProject::from_json(&project.to_json().unwrap()).unwrap();
    let mut after = loaded.document;
    assert_eq!(plan(&after).manifest, plan(&project.document).manifest);
    let swapped = OsuFile::read(source.replace("Version:Hard", "Version:Normal").into_bytes()).file;
    assert!(after.validate_performance(&swapped).is_err());
    let ambiguous = OsuFile::read(format!("{source}64,192,1000,1,0,0:0:0:0:\n").into_bytes()).file;
    assert!(after.validate_performance(&ambiguous).is_err());
    after.reset_chord(id, 1000.);
    assert_eq!(after.assignments.len(), 1);
    assert!(groups(&after).contains(&vec![64, 67, 72]));
    after.tracks[0].notes.pop();
    assert!(after.validate_performance(&map).is_err());

    // Two circles are told apart, and so are two difficulties, also with a very long title.
    let source = format!(
        "osu file format v14\n[Metadata]\nTitle:{}\nVersion:Hard\n[HitObjects]\n64,192,1000,1,0,0:0:0:0:\n192,192,1000,1,0,0:0:0:0:\n",
        "T".repeat(8192)
    );
    let targets = |text: &str| dawsu_keysounding::performance::targets(&OsuFile::read(text.as_bytes().to_vec()).file);
    let list = targets(&source);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].difficulty.len(), 64);
    assert_eq!(list[1].difficulty, list[0].difficulty);
    assert_ne!(list[0].identity(), list[1].identity());
    assert_ne!(list[0].difficulty, targets(&source.replace("Version:Hard", "Version:Extra"))[0].difficulty);
}

#[test]
fn sustain_and_offset_change_the_performance_filename() {
    let map = OsuFile::read(b"osu file format v14\n[HitObjects]\n64,192,1000,1,0,0:0:0:0:\n".to_vec()).file;
    let mut d = KeysoundDocument::default();
    let id = d.add_track("Strings", 0, false);
    d.tracks[0].notes = vec![KeysoundNote::new(1000., 1100., 60, 92), KeysoundNote::new(1150., 1200., 60, 71)];
    d.assign(&map, id, &[0, 1], &[0, 0], true).unwrap();
    let entry = |d: &KeysoundDocument| plan_generate_keysounds(d, &map, "m.osu", &ExportSettings::default()).manifest.remove(0);
    let original = entry(&d);
    d.tracks[0].sustain_spans.push(dawsu_keysounding::SustainSpan { start_ms: 1010., end_ms: 1400. });
    let held = entry(&d);
    assert_eq!(held.voices[0].duration_ms, 150.);
    assert_eq!(held.voices[1].duration_ms, 250.);
    assert_ne!(original.filename, held.filename);
    d.tracks[0].notes[1].start_ms += 1.;
    assert_ne!(held.filename, entry(&d).filename);
}
