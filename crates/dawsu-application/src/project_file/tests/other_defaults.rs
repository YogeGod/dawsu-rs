//! Task 4: another computer has other default sounds. The project opens there with the hits that
//! were drawn, saves, and keeps its finished mixes as they are.

use super::round_trip::{edited, open_app, settle, wave};
use super::*;

/// The mapset files that are sounds dawsu! rendered or the mapper made, with their bytes.
fn sounds(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    tree(folder).into_iter().filter(|(name, _)| name.ends_with(".wav")).collect()
}

#[test]
fn a_project_opens_and_saves_where_the_default_sounds_differ() {
    let scratch = Scratch::new("project-file-defaults");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let defaults = scratch.path("defaults");
    let map = edited(&scratch, &here, &defaults);
    let drawn = open_app(&here, &defaults, &map).document().unwrap().composer.hitsounds().clone();
    let recorded = serde_json::to_string(&here.session(&map).gain_recovery).unwrap();
    let default_sound = dawsu_foundation::digest::sha256_hex(&wave(3000));
    assert!(recorded.contains(&default_sound), "the saved mix has a default sound in it, or this test proves nothing");
    here.pack(&map, &scratch.path("Song.dawsuhs")).unwrap();

    let others = scratch.path("other-defaults");
    std::fs::create_dir_all(&others).unwrap();
    std::fs::write(others.join("normal-hitnormal.wav"), wave(-5000)).unwrap();
    std::fs::write(others.join("drum-hitclap.wav"), wave(-6000)).unwrap();
    let opened = there.open(&scratch.path("Song.dawsuhs"), &scratch.path("there/one")).unwrap();
    let folder = opened.map.parent().unwrap().to_path_buf();
    let before = sounds(&folder);

    let mut app = open_app(&there, &others, &opened.map);
    let document = app.document().unwrap();
    assert_eq!(document.project_save_block, None);
    assert_eq!(document.composer.hitsounds(), &drawn, "the drawn hits, not the mix they were rendered to");

    // A change elsewhere saves, and the finished mix is not rendered again with other sounds.
    app.doc_session.document.as_mut().unwrap().composer.apply("Another", |hits| {
        let loose = hits.moments().iter().position(|m| m.place() == dawsu_hitsounding::Place::NoObject).unwrap();
        hits.set_volume(dawsu_hitsounding::MomentId(loose), 55);
    });
    app.save();
    settle(&mut app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        settle(&mut app);
    }
    assert!(!app.is_dirty(), "saved");
    assert_eq!(sounds(&folder), before, "every sound in the map is as it was");
    let edited = app.document().unwrap().composer.hitsounds().clone();
    drop(app);
    let again = open_app(&there, &others, &opened.map);
    assert_eq!(again.document().unwrap().project_save_block, None);
    assert_eq!(again.document().unwrap().composer.hitsounds(), &edited);
}

/// Takes the `skin` mark off the recorded sounds whose lane `which` picks, as a build from before
/// the mark wrote them. Returns how many had it.
fn unmark(value: &mut Value, which: &dyn Fn(&str) -> bool) -> usize {
    match value {
        Value::Object(map) => {
            let picked = map.get("lane").and_then(Value::as_str).is_some_and(which);
            usize::from(picked && map.remove("skin").is_some()) + map.values_mut().map(|v| unmark(v, which)).sum::<usize>()
        }
        Value::Array(items) => items.iter_mut().map(|v| unmark(v, which)).sum(),
        _ => 0,
    }
}

/// An older build's record still opens on its own computer, and the next Save marks its default
/// sounds, also when nothing was changed.
#[test]
fn the_next_save_marks_the_default_sounds_of_an_older_record() {
    let scratch = Scratch::new("project-file-mark");
    let here = Computer::new(&scratch, "here");
    let defaults = scratch.path("defaults");
    let map = edited(&scratch, &here, &defaults);
    let session = Project::load(&here.projects, None, &map.canonicalize().unwrap()).unwrap().path().to_path_buf();
    let read = || serde_json::from_slice::<Value>(&std::fs::read(&session).unwrap()).unwrap();
    let mut older = read();
    let marked = unmark(&mut older, &|_| true);
    assert!(marked > 0);
    std::fs::write(&session, serde_json::to_vec_pretty(&older).unwrap()).unwrap();

    let mut app = open_app(&here, &defaults, &map);
    assert_eq!(app.document().unwrap().project_save_block, None);
    assert!(!app.is_dirty());
    app.save();
    settle(&mut app);
    drop(app);
    assert_eq!(unmark(&mut read(), &|_| true), marked);
}

/// At index 0 the lane itself says that it plays the default sound, `Skin|…`, also without the mark.
#[test]
fn a_record_from_an_older_build_opens_where_the_default_sounds_differ() {
    let scratch = Scratch::new("project-file-older-record");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let defaults = scratch.path("defaults");
    let map = edited(&scratch, &here, &defaults);
    let drawn = open_app(&here, &defaults, &map).document().unwrap().composer.hitsounds().clone();
    here.pack(&map, &scratch.path("Song.dawsuhs")).unwrap();
    let mut older = entries(&scratch.path("Song.dawsuhs"));
    let mut unmarked = 0;
    edit(&mut older, "data/sessions/1.json", |v| unmarked = unmark(v, &|lane| lane.starts_with("Skin|")));
    assert!(unmarked > 0, "the record marks its default sounds, or this test proves nothing");
    write_file(&scratch.path("Older.dawsuhs"), &older);

    let others = scratch.path("other-defaults");
    std::fs::create_dir_all(&others).unwrap();
    std::fs::write(others.join("normal-hitnormal.wav"), wave(-5000)).unwrap();
    let opened = there.open(&scratch.path("Older.dawsuhs"), &scratch.path("there/one")).unwrap();
    let app = open_app(&there, &others, &opened.map);
    assert_eq!(app.document().unwrap().project_save_block, None);
    assert_eq!(app.document().unwrap().composer.hitsounds(), &drawn);
}

/// Without its file a map sound plays the default one. That is not another default sound.
#[test]
fn a_map_sound_that_is_gone_from_a_mix_still_pauses_save() {
    let scratch = Scratch::new("project-file-gone-source");
    let here = Computer::new(&scratch, "here");
    let defaults = scratch.path("defaults");
    let map = edited(&scratch, &here, &defaults);
    std::fs::write(defaults.join("soft-hitclap.wav"), wave(777)).unwrap();
    std::fs::remove_file(map.with_file_name("soft-hitclap2.wav")).unwrap();
    let app = open_app(&here, &defaults, &map);
    assert!(app.document().unwrap().project_save_block.as_ref().is_some_and(|block| block.contains("An original sample changed")));
}

/// A sound of the map itself is another matter: when it is not the one that was mixed, the mix
/// and the hits no longer belong together, and Save stays paused as before.
#[test]
fn a_changed_map_sound_in_a_mix_still_pauses_save() {
    let scratch = Scratch::new("project-file-changed-source");
    let here = Computer::new(&scratch, "here");
    let defaults = scratch.path("defaults");
    let map = edited(&scratch, &here, &defaults);
    std::fs::write(map.with_file_name("soft-hitclap2.wav"), wave(-1234)).unwrap();
    let app = open_app(&here, &defaults, &map);
    assert!(app.document().unwrap().project_save_block.as_ref().is_some_and(|block| block.contains("An original sample changed")));
}
