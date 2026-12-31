use super::{difficulty_range, display_path, plain_os_path};
use std::path::{Path, PathBuf};

#[test]
fn plain_os_path_strips_only_drive_and_unc_verbatim_prefixes() {
    for (raw, expected) in [
        (r"\\?\E:\Map Set", r"E:\Map Set"),
        (r"\\?\UNC\server\share\Map Set", r"\\server\share\Map Set"),
        (r"\\?\unc\server\share\Map Set", r"\\server\share\Map Set"),
        (r"E:\Map Set", r"E:\Map Set"),
        (r"\\server\share\Map Set", r"\\server\share\Map Set"),
        (r"\\?\Volume{1234}\Map Set", r"\\?\Volume{1234}\Map Set"),
        (r"\\?\GLOBALROOT\Device\X", r"\\?\GLOBALROOT\Device\X"),
        ("/tmp/dawsu-practice", "/tmp/dawsu-practice"),
        ("", ""),
    ] {
        assert_eq!(plain_os_path(Path::new(raw)), PathBuf::from(expected), "{raw}");
    }
}

#[test]
fn a_difficulty_name_keeps_its_own_brackets() {
    for (name, difficulty) in [
        ("Artist - Title (Mapper) [Hard].osu", Some("Hard")),
        ("Artist - Title (Mapper) [[4K] Hard].osu", Some("[4K] Hard")),
        ("Artist - Title (Mapper) [Hard [v2]].osu", Some("Hard [v2]")),
        ("map.osu", None),
    ] {
        assert_eq!(difficulty_range(name).map(|range| &name[range]), difficulty, "{name}");
    }
}

#[test]
fn strips_windows_verbatim_and_unc_prefixes() {
    assert_eq!(display_path(r"\\?\E:\Maps\Song\diff.osu"), r"E:\Maps\Song\diff.osu");
    assert_eq!(display_path(r"\\?\UNC\server\share\Songs\diff.osu"), r"\\server\share\Songs\diff.osu");
    assert_eq!(display_path(r"\\?\unc\server\share\diff.osu"), r"\\server\share\diff.osu");
    assert_eq!(display_path(r"\\?\音楽\song.osu"), r"音楽\song.osu");
    assert_eq!(display_path(Path::new(r"\\?\C:\Tools\dawsu.exe")), r"C:\Tools\dawsu.exe");
    assert_eq!(display_path(r"E:\Maps\Song\diff.osu"), r"E:\Maps\Song\diff.osu");
    assert_eq!(display_path("/home/user/Songs/diff.osu"), "/home/user/Songs/diff.osu");
    assert_eq!(display_path(""), "");
}
