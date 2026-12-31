use super::*;

#[test]
fn folder_targets_are_derived_from_editor_state() {
    let map = Path::new("Songs/Mapset/Hard.osu");
    let data = Path::new("EditorData");
    assert_eq!(Folder::Map.resolve(Some(map), None, data).unwrap(), Path::new("Songs/Mapset"));
    assert!(Folder::Map.resolve(None, None, data).is_err());
    assert!(Folder::Library.resolve(None, None, data).is_err());
    let library = Path::new("SampleLibrary");
    assert_eq!(Folder::Library.resolve(None, Some(library), data).unwrap(), library);
    assert_eq!(Folder::Project.resolve(Some(map), None, data).unwrap(), Path::new("EditorData/projects"));
    assert_eq!(Folder::CrashLogs.resolve(None, None, data).unwrap(), data);
}

#[test]
fn a_missing_map_or_library_folder_is_an_error_and_is_never_created() {
    let gone = std::env::temp_dir().join(format!("dawsu-folders-gone-{}", std::process::id()));
    for folder in [Folder::Map, Folder::Library] {
        assert!(folder.open(&gone).is_err());
        assert!(!gone.exists(), "a moved or deleted folder is not made again");
    }
}

#[test]
fn help_links_are_allowlisted_and_non_https_urls_are_rejected() {
    for link in [HelpLink::Wiki, HelpLink::Faq, HelpLink::BugReport] {
        assert!(validate_external_url(link.url()).is_ok());
    }
    for rejected in [
        "http://github.com/YogeGod/dawsu-rs/wiki",
        "file:///C:/Windows/System32/cmd.exe",
        "javascript:alert(1)",
        "https://",
        "https://github.com/YogeGod/dawsu-rs/wiki with space",
        "https://github.com/YogeGod/dawsu-rs/wiki\r\n",
    ] {
        assert!(open_external_url(rejected).is_err(), "expected rejection for {rejected}");
    }
}
