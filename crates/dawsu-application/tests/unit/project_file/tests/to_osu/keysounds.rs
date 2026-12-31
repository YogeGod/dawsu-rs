//! Export to osu! and the keysounds that the map there has already.

use super::*;

#[test]
fn an_export_stops_at_keysounds_of_a_newer_dawsu_and_changes_nothing() {
    const FUTURE: &[u8] = br#"{"version": 99, "tracks": "somewhere else"}"#;
    let mut desk = Desk::new("to-osu-newer-keysounds");
    desk.keysounds = Some(keysounds_elsewhere(&desk.scratch));
    let theirs = stores::keysounds_path(&desk.computer.roots(), &desk.folder().join("hard.osu"));
    std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    std::fs::write(&theirs, FUTURE).unwrap();
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    let before = tree(&desk.scratch.path("osu"));
    let error = desk.write(&desk.plan(&Choices::default()), RUN).unwrap_err();
    assert!(error.contains("newer dawsu!"), "{error}");
    assert_eq!(std::fs::read(&theirs).unwrap(), FUTURE);
    assert_eq!(tree(&desk.scratch.path("osu")), before);
}
