use super::*;
use dawsu_test_support::Scratch;

#[test]
fn one_key_comes_off_and_a_reset_takes_only_the_commands_own_keys_back() {
    let mut app = Application::headless();
    let before = app.shortcuts().into_iter().map(|(id, _, keys)| (id.to_owned(), keys)).collect::<Vec<_>>();
    let (undo, redo) = (app.shell.keymap.keys_of("undo").to_vec(), app.shell.keymap.keys_of("redo").to_vec());
    app.change_shortcut("undo", Some(KeyCombination::plain(Key::F7))).unwrap();
    app.change_shortcut("undo", Some(redo[0])).unwrap();
    assert!(app.shortcut_is_changed("undo") && app.shortcut_is_changed("redo") && !app.shortcut_is_changed("play"));
    app.remove_shortcut("undo", undo[0]);
    assert_eq!(app.shell.keymap.keys_of("undo")[undo.len() - 1..], [KeyCombination::plain(Key::F7), redo[0]]);

    app.reset_shortcut("redo");
    assert_eq!(app.shell.keymap.keys_of("redo"), redo);
    assert!(!app.shell.keymap.keys_of("undo").contains(&redo[0]), "redo has its key back");
    app.reset_shortcut("undo");
    assert_eq!(app.shortcuts().into_iter().map(|(id, _, keys)| (id.to_owned(), keys)).collect::<Vec<_>>(), before);

    // Every command back to its own keys is the preset again, also where two screens share a key.
    for (id, _) in &before {
        app.reset_shortcut(id);
    }
    assert_eq!(app.shortcuts().into_iter().map(|(id, _, keys)| (id.to_owned(), keys)).collect::<Vec<_>>(), before);
}

#[test]
fn shortcut_v1_uses_aliases_keeps_first_conflict_and_roundtrips_active_preset() {
    let fixture = Scratch::new("key-files");
    let input = fixture.path("copied-csharp.dawsukeys");
    let output = fixture.path("rust.dawsukeys");
    let bytes = br#"{
          "version":1, "preset":"Osu",
          "keys":{"undo":["Control,Shift+D1","None+F5"],"play":["Control,Shift+D1","unknown",4],
                  "moveLeft":["Alt+OemComma"],"future":["None+F8"]}
        }"#;
    std::fs::write(&input, bytes).unwrap();
    let mut app = Application::headless();
    app.import_shortcuts(&input).unwrap();
    let chord = KeyCombination::new(Key::D1, Mods::CTRL | Mods::SHIFT);
    assert_eq!(app.shell.keymap.command_for(chord), Some("undo"));
    assert_eq!(app.shell.keymap.command_for(KeyCombination::new(Key::Comma, Mods::ALT)), Some("nudgeLeft"));
    assert_eq!(app.shell.keymap.command_for(KeyCombination::new(Key::Y, Mods::CTRL)), Some("redo"));
    assert!(app.shell.keymap.keys_of("play").is_empty());
    assert!(app.shell.status.contains("1 unknown command, 1 duplicate key, 2 unreadable keys"));
    assert_eq!(std::fs::read(&input).unwrap(), bytes);
    app.change_shortcut("play", Some(chord)).unwrap();
    assert_eq!(app.shell.keymap.command_for(chord), Some("play"));
    assert_eq!(app.shell.keymap.keys_of("undo"), &[KeyCombination::plain(Key::F5)]);

    app.choose_key_preset("osu!");
    assert_ne!(app.shell.keymap.command_for(chord), Some("play"));
    app.choose_key_preset("DAW");
    assert_eq!(app.shell.keymap.command_for(chord), Some("play"));

    app.export_shortcuts(&output).unwrap();
    let exported = std::fs::read(&output).unwrap();
    let value: Value = serde_json::from_slice(&exported).unwrap();
    assert_eq!(value["version"], 1);
    assert_eq!(value["preset"], "Cubase");
    assert_eq!(value["keys"]["play"][0], "Control,Shift+D1");
    // Exporting over the file (after the save dialog's Replace) replaces it and keeps
    // the old file as a backup, the way map saves do.
    app.shell.data_root = fixture.path("data");
    app.change_shortcut("play", Some(KeyCombination::plain(Key::F8))).unwrap();
    app.export_shortcuts(&output).unwrap();
    let replaced: Value = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
    assert_eq!(replaced["keys"]["play"][1], "None+F8");
    let folder = std::fs::read_dir(fixture.path("data").join("backups")).unwrap().next().unwrap().unwrap().path();
    let backup = std::fs::read_dir(folder).unwrap().next().unwrap().unwrap().path();
    assert_eq!(std::fs::read(backup).unwrap(), exported);
    let mut reopened = Application::headless();
    reopened.import_shortcuts(&output).unwrap();
    assert_eq!(reopened.shortcuts(), app.shortcuts());
    let unsupported = fixture.path("future.dawsukeys");
    std::fs::write(&unsupported, br#"{"version":2,"keys":{}}"#).unwrap();
    assert!(reopened.import_shortcuts(&unsupported).is_err());
    assert_eq!(reopened.shortcuts(), app.shortcuts());
}
