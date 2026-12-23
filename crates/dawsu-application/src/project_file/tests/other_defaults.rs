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
