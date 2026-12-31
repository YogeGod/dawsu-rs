use super::*;

#[test]
fn the_size_is_named_only_when_it_gets_close() {
    let mb = |mb: u64| mb * 1024 * 1024;
    let at = |bytes| warnings(None, Size { bytes, limit: mb(100) });
    assert!(at(None).is_empty() && at(Some(mb(80))).is_empty());
    let near = at(Some(mb(90)));
    assert!(near.len() == 1 && near[0].starts_with("The map will be 90") && near[0].contains("osu!lazer takes 100"), "{near:?}");
    assert_eq!(at(Some(mb(120))).len(), 1);
}

#[test]
fn a_default_copy_warns_only_when_it_is_written() {
    let copy = DefaultCopy { file_name: "soft-hitclap3.wav".into(), sound: String::new(), reason: String::new(), left_out: String::new(), moments: Vec::new() };
    let copies = [copy];
    assert!(stays_out("soft-hitclap3.wav", &copies, &BTreeSet::new()));
    assert!(!stays_out("soft-hitclap3.wav", &copies, &BTreeSet::from(["soft-hitclap3.wav".to_owned()])));
    assert!(!stays_out("soft-hitclap4.wav", &copies, &BTreeSet::new()), "a file that is always written");
}

#[test]
fn files_that_stay_have_a_reason() {
    assert!(kept_lines(0, 0).is_empty());
    assert_eq!(kept_lines(1, 2), ["1 old dawsu! file stays: changed outside dawsu!.", "2 old dawsu! files stay: still played, or needed for Undo."]);
}

#[test]
fn the_hitsound_only_folder_is_in_the_data_folder_named_after_the_mapset() {
    let source = Path::new("Songs").join("1 A - B").join("x.osu");
    assert_eq!(hitsound_only_folder(Path::new("data"), &source, None), Path::new("data").join("exports").join("1 A - B-hitsound-only"));
    assert_eq!(hitsound_only_folder(Path::new("data"), &source, Some(Path::new("mine"))), Path::new("mine"));
}

#[test]
fn a_picked_folder_gets_a_folder_of_its_own_inside() {
    let name = "1 A - B-hitsound-only".as_ref();
    let songs = Path::new("osu!").join("Songs");
    assert_eq!(folder_in(songs.clone(), name), songs.join("1 A - B-hitsound-only"));
    let before = songs.join("1 A - B-hitsound-only");
    assert_eq!(folder_in(before.clone(), name), before, "a second export into the same folder does not nest");
    if cfg!(windows) {
        let other_case = songs.join("1 a - b-hitsound-only");
        assert_eq!(folder_in(other_case.clone(), name), other_case, "different case on Windows does not nest");
    }
    let project = "Journey (0123abcd)-hitsound-only";
    assert_eq!(folder_in(songs.clone(), project.as_ref()), songs.join(project));
}
