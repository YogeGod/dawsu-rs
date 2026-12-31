use super::*;

#[test]
fn an_override_replaces_the_data_folder() {
    let profile = Path::new("C:/Users/x/AppData/Local/dawsu-rs-test/profile");
    assert_eq!(resolve(Some(profile), || PathBuf::from("C:/real/dawsu-rs")), profile);
}

#[test]
fn a_test_profile_reads_no_legacy_editor_data() {
    let local = OsString::from("C:/Users/x/AppData/Local");
    assert_eq!(legacy_from(None, Some(local.clone())), Some(PathBuf::from("C:/Users/x/AppData/Local").join("OsuHitsoundEditor")));
    assert_eq!(legacy_from(Some(Path::new("C:/p/dawsu-rs-test/profile")), Some(local)), None);
    assert_eq!(legacy_from(None, None), None);
}
