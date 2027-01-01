use super::*;

/// `set.join("C:x.osu")` drops the set folder on Windows (a drive-relative name replaces the
/// base), and "a:x.osu" names a stream of file "a": a title must not reach either.
#[cfg(windows)]
#[test]
fn names_from_osu_that_leave_the_songs_folder_are_refused_before_any_file_check() {
    assert!(is_plain_osu_file_name("Artist - Song (Mapper) [Insane].osu"));
    let refused = ["C:x.osu", "ab:x.osu", "../x.osu", "set\\x.osu", "/x.osu", ".osu", "x.txt"];
    for name in refused {
        assert!(!is_plain_osu_file_name(name), "{name}");
    }

    // The pipe's folder and file names were joined onto Songs and checked with is_file() before
    // the containment check, so "C:\x", "\\server\share" or "..\x" probed paths outside Songs.
    for inside in ["1234 Artist - Title", "pack\\1234 Artist - Title", "Artist - Title (Mapper) [Hard].osu"] {
        assert!(is_songs_relative(inside), "{inside}");
    }
    for outside in ["", "C:\\Windows", "C:x", "\\\\server\\share", "/etc", "..\\outside", "set\\..\\..\\x", "a:stream", "."] {
        assert!(!is_songs_relative(outside), "{outside}");
    }
    let songs = std::env::temp_dir().join(format!("dawsu-mtipc-{}", std::process::id()));
    let _ = fs::remove_dir_all(&songs);
    fs::create_dir_all(songs.join("Songs")).unwrap();
    fs::create_dir_all(songs.join("outside")).unwrap();
    fs::write(songs.join("outside").join("x.osu"), "osu file format v14\n").unwrap();
    let refused = resolve_in_songs("..\\outside", "x.osu", Some(&songs.join("Songs")), "osu! (MTIPC)");
    let _ = fs::remove_dir_all(&songs);
    assert!(refused.is_err());
}

/// The osu!stable editor titles its window with the .osu file name, creator included:
/// "osu!  - Ludicin - Echoes of Memoria (Shinjuko) [Eternal Reflections of Memory].osu".
/// The folder ("2217155 Ludicin - Echoes of Memoria") never holds "(Shinjuko)", so matching the
/// title's last " - " part against folder names found nothing and Open from osu! failed.
#[cfg(windows)]
#[test]
fn open_from_osu_finds_the_editor_window_s_exact_osu_file_even_when_the_folder_lacks_the_creator() {
    let songs = std::env::temp_dir().join(format!("dawsu-osu-link-{}", std::process::id()));
    let _ = fs::remove_dir_all(&songs);
    let set = songs.join("2217155 Ludicin - Echoes of Memoria");
    let decoy = songs.join("2585881 Ludicin - Echoes of Memoria");
    fs::create_dir_all(&set).unwrap();
    fs::create_dir_all(&decoy).unwrap();
    let wanted = set.join("Ludicin - Echoes of Memoria (Shinjuko) [Eternal Reflections of Memory].osu");
    fs::write(&wanted, "osu file format v14\n").unwrap();
    fs::write(decoy.join("Ludicin - Echoes of Memoria (Shinjuko) [The Beginning Before The End].osu"), "x").unwrap();

    let found = match_window_title_in_songs(
        "osu!  - Ludicin - Echoes of Memoria (Shinjuko) [Eternal Reflections of Memory].osu",
        &candidate_songs_folders(Some(&songs), None),
    );
    let _ = fs::remove_dir_all(&songs);
    assert_eq!(found, Some(wanted));
}

/// Finding 94: osu! installed outside %LOCALAPPDATA% (the owner's is F:\osu!). The running
/// osu!'s own Songs folder and the `BeatmapDirectory` of its `osu!.<user>.cfg` were never searched.
#[test]
fn open_from_osu_searches_the_running_osu_folder_and_its_cfg_beatmap_directory() {
    let scratch = dawsu_test_support::Scratch::new("osu-link-running-osu");
    let osu = scratch.path("osu!");
    let elsewhere = osu.join("Maps Elsewhere");
    let set = elsewhere.join("4242 Dawsu Unique - Running Osu Set");
    fs::create_dir_all(osu.join("Songs")).unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(osu.join("osu!.Tester.cfg"), "VolumeMusic = 80\nBeatmapDirectory = Maps Elsewhere\n").unwrap();
    let map = set.join("Dawsu Unique - Running Osu Set (Tester) [Hard].osu");
    fs::write(&map, "osu file format v14\n").unwrap();

    let candidates = candidate_songs_folders(None, Some(&osu));
    assert!(candidates.contains(&osu.join("Songs")), "{candidates:?}");
    assert!(candidates.contains(&elsewhere), "{candidates:?}");
    // A Songs preference equal to the running osu!'s Songs folder is listed once, first.
    let same = candidate_songs_folders(Some(&osu.join("Songs")), Some(&osu));
    assert_eq!(same.iter().filter(|p| **p == osu.join("Songs")).count(), 1, "{same:?}");
    assert_eq!(same.first(), Some(&osu.join("Songs")));
    #[cfg(windows)]
    assert_eq!(match_window_title_in_songs("osu!  - Dawsu Unique - Running Osu Set (Tester) [Hard].osu", &candidates), Some(map));
}

#[test]
fn a_folder_of_osu_lazer_is_recognised_and_its_window_is_left_alone() {
    let temp = Path::new("C:/Temp/dawsu-test");
    let hex64 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let lazer_map = temp.join(hex64).join("Artist - Song (Mapper) [Hard].osu");
    assert!(is_lazer_external_edit_in_temp(&lazer_map, temp));

    let short_hex = temp.join("0123456789abcdef").join("Hard.osu");
    assert!(!is_lazer_external_edit_in_temp(&short_hex, temp));

    let regular = Path::new("E:/osu!/Songs/12345 Song/Artist - Song [Hard].osu");
    assert!(!is_lazer_external_edit_in_temp(regular, temp));

    let hex64 = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
    let path = std::env::temp_dir().join(hex64).join("Artist - Song (Mapper) [Hard].osu");
    let res = reload_osu_editor(&path, &identity("Artist", "Song", "Hard"));
    assert_eq!(res.status, "lazer_external_edit");
    assert!(res.message.contains("Finish"));
}

fn identity(artist: &str, title: &str, version: &str) -> SavedMapIdentity {
    SavedMapIdentity { artist: artist.into(), title: title.into(), version: version.into(), ..SavedMapIdentity::default() }
}

#[test]
fn osu_link_matches_window_title_on_artist_title_and_difficulty() {
    let id = identity("Artist", "Song", "Insane");
    let matches = |t: &str| window_title_matches_identity(t, &id);
    assert!(matches("osu!  - Artist - Song [Insane]"));
    assert!(matches("osu! - Artist - Song [insane]"));
    assert!(matches("osu!  - Artist - Song (Mapper) [Insane].osu"));
    assert!(matches("osu!  - artist  -  song   [ Insane ]"));
    assert!(!matches("osu!  - Artist - Song [Hard]"));
    assert!(!matches("osu!  - Other - Song [Insane]"));
    assert!(!matches("osu!  - Artist - Other [Insane]"));
    assert!(!matches("osu!  - Artist - Song extra [Insane]"));
    assert!(!matches("osu!  - Artist - Song [Insane] - Notepad"));
    // Only one (creator) group may follow: a second group names another song.
    assert!(!matches("osu!  - Artist - Song (TV Size) (Mapper) [Insane].osu"));
    assert!(!matches("osu!  - Artist - Song (a) b (c) [Insane]"));
    assert!(!matches("Notepad"));
}

#[test]
fn osu_link_matches_brackets_unicode_and_forbidden_characters_but_no_empty_names() {
    let id = identity("Artist", "Song [TV Size]", "Insane");
    assert!(window_title_matches_identity("osu!  - Artist - Song [TV Size] [Insane]", &id));
    assert!(window_title_matches_identity("osu!  - Artist - Song [TV Size] (Mapper) [Insane].osu", &id));
    assert!(!window_title_matches_identity("osu!  - Artist - Song [TV Size]", &id));
    let id = identity("Artist", "Song", "Insane [HS]");
    assert!(window_title_matches_identity("osu!  - Artist - Song (Mapper) [Insane [HS]].osu", &id));
    assert!(!window_title_matches_identity("osu!  - Artist - Song (Mapper) [Insane].osu", &id));

    let full = SavedMapIdentity { artist_unicode: "アーティスト".into(), title_unicode: "歌".into(), ..identity("Artist", "Song", "Insane") };
    assert!(window_title_matches_identity("osu!  - アーティスト - 歌 [Insane]", &full));
    assert!(window_title_matches_identity("osu!  - Artist - Song [Insane]", &full));
    // Both Unicode fields are set, so a half-Unicode title names neither pair.
    assert!(!window_title_matches_identity("osu!  - アーティスト - Song [Insane]", &full));

    let title_only = SavedMapIdentity { title_unicode: "歌".into(), ..identity("Artist", "Song", "Insane") };
    assert!(window_title_matches_identity("osu!  - Artist - 歌 [Insane]", &title_only));
    let artist_only = SavedMapIdentity { artist_unicode: "アーティスト".into(), ..identity("Artist", "Song", "Insane") };
    assert!(window_title_matches_identity("osu!  - アーティスト - Song [Insane]", &artist_only));
    assert!(!window_title_matches_identity("osu!  - アーティスト - 歌 [Insane]", &artist_only));

    // Windows forbids some characters in file names.
    let id = identity("Artist", "Re:Zero? *Start*", "Insane");
    assert!(window_title_matches_identity("osu!  - Artist - Re:Zero? *Start* [Insane]", &id));
    assert!(window_title_matches_identity("osu!  - Artist - ReZero Start (Mapper) [Insane].osu", &id));

    let any = "osu!  - Artist - Song [Insane]";
    assert!(!window_title_matches_identity(any, &identity("Artist", "Song", "")));
    assert!(!window_title_matches_identity(any, &identity("Artist", "Song", "???")));
    assert!(!window_title_matches_identity("osu!  -  -  [Insane]", &identity("", "", "Insane")));
    assert!(!window_title_matches_identity(any, &identity("", "", "Insane")));
}

const OSU: isize = 7;
const OTHER: isize = 9;

/// A scripted window system: records every key, and can change the foreground window or
/// osu!'s title at the first sleep (the 300 ms wait after focus) or after a number of keys.
#[derive(Default)]
struct FakeWindows {
    windows: Vec<(isize, String)>,
    foreground: isize,
    refuse_focus: bool,
    at_first_sleep: Option<(isize, Option<String>)>,
    lose_focus_after_keys: Option<usize>,
    panic_on_l: bool,
    /// osu!stable's editor answers Ctrl+L with its own "Revert file to last saved state?" dialog.
    revert_dialog_after_l: bool,
    stalled: bool,
    holding_mouse: bool,
    drag_at_sleep_ms: Option<u64>,
    switching_input: bool,
    other_is_third_app: bool,
    keys: Vec<(u16, bool)>,
    elapsed: u64,
    times: Vec<u64>,
}

const OSU_DIALOG: isize = 13;

impl FakeWindows {
    fn with_osu(title: &str) -> Self {
        Self { windows: vec![(OTHER, "Notepad".into()), (OSU, title.into())], foreground: OTHER, ..Self::default() }
    }
    fn count(&self, vk: u16, up: bool) -> usize {
        self.keys.iter().filter(|k| **k == (vk, up)).count()
    }
}

impl OsuWindowSystem for FakeWindows {
    fn responsive(&mut self, _: isize) -> bool {
        !self.stalled
    }
    fn windows(&mut self) -> Vec<(isize, String)> {
        self.windows.clone()
    }
    fn foreground(&mut self) -> isize {
        self.foreground
    }
    fn title(&mut self, hwnd: isize) -> Option<String> {
        self.windows.iter().find(|w| w.0 == hwnd).map(|w| w.1.clone())
    }
    fn bring_forward(&mut self, hwnd: isize) -> bool {
        if self.refuse_focus {
            return false;
        }
        self.foreground = hwnd;
        true
    }
    fn sleep_ms(&mut self, ms: u64) {
        self.elapsed += ms;
        if self.drag_at_sleep_ms == Some(ms) {
            self.holding_mouse = true;
        }
        if let Some((foreground, title)) = self.at_first_sleep.take() {
            self.foreground = foreground;
            if let Some(title) = title {
                self.windows.retain(|w| w.0 != OSU);
                self.windows.push((OSU, title));
            }
        }
    }
    fn key(&mut self, vk: u16, up: bool) {
        if self.panic_on_l && vk == VK_L {
            panic!("SendInput failed");
        }
        self.times.push(self.elapsed);
        self.keys.push((vk, up));
        if self.lose_focus_after_keys.is_some_and(|n| self.keys.len() >= n) {
            self.foreground = OTHER;
        }
        if self.revert_dialog_after_l && vk == VK_L && up {
            self.foreground = OSU_DIALOG;
        }
    }
    fn is_own_window(&mut self, hwnd: isize) -> bool {
        !(self.other_is_third_app && hwnd == OTHER)
    }
    fn user_holding_mouse(&mut self) -> bool {
        self.holding_mouse
    }
    fn user_switching_input(&mut self) -> bool {
        self.holding_mouse || self.switching_input
    }
}

#[test]
fn osu_link_reload_sends_nothing_unless_the_one_window_with_this_map_is_in_front() {
    type Case = (&'static str, fn(&mut FakeWindows));
    let blocked: [Case; 6] = [
        ("osu! does not answer", |sys| sys.stalled = true),
        ("the mouse is held", |sys| sys.holding_mouse = true),
        ("a drag starts while osu! comes to the front", |sys| sys.drag_at_sleep_ms = Some(300)),
        ("another program is in front", |sys| sys.other_is_third_app = true),
        ("another window comes to the front", |sys| sys.at_first_sleep = Some((OTHER, None))),
        ("Windows keeps osu! in the back", |sys| sys.refuse_focus = true),
    ];
    for (what, change) in blocked {
        let mut sys = FakeWindows::with_osu("osu!  - Artist - Song (Mapper) [Insane].osu");
        change(&mut sys);
        let res = reload_stable_with(&mut sys, &identity("Artist", "Song", "Insane"));
        assert_eq!(res.status, "focus_blocked", "{what}");
        assert!(sys.keys.is_empty(), "{what}: {:?}", sys.keys);
        if sys.stalled || sys.other_is_third_app {
            assert_eq!(sys.foreground, OTHER, "{what}");
        }
    }

    let mut sys = FakeWindows::with_osu("osu!  - Artist - Song [Insane]");
    sys.at_first_sleep = Some((OSU, Some("osu!  - Someone - Else [Insane]".into())));
    let res = reload_stable_with(&mut sys, &identity("Artist", "Song", "Insane"));
    assert_eq!(res.status, "title_mismatch");
    assert_eq!(res.message, "osu! has another map open: Someone - Else [Insane]. Nothing was sent.");
    assert!(sys.keys.is_empty(), "keys: {:?}", sys.keys);

    let mut sys = FakeWindows::with_osu("osu!  - Artist - Song [Insane]");
    sys.windows.push((11, "osu! - Artist - Song (Mapper) [Insane].osu".into()));
    let res = reload_stable_with(&mut sys, &identity("Artist", "Song", "Insane"));
    assert_eq!(res.status, "ambiguous");
    assert!(sys.keys.is_empty());

    let mut sys = FakeWindows::with_osu("osu!  - Artist - Song [Hard]");
    let res = reload_stable_with(&mut sys, &identity("Artist", "Song", "Insane"));
    assert_eq!(res.status, "no_matching_window");
    assert!(sys.keys.is_empty());
}

#[test]
fn automatic_reload_never_focuses_or_confirms() {
    let id = identity("Artist", "Song", "Insane");
    let token = std::sync::Arc::new(());
    let weak = std::sync::Arc::downgrade(&token);
    let mut sys = FakeWindows::with_osu("osu!  - Artist - Song (Mapper) [Insane].osu");
    request_reload(&mut sys, &id, Some((OSU, &weak)));
    assert_eq!(sys.foreground, OTHER);
    assert!(sys.keys.is_empty());
    sys.foreground = OSU;
    sys.switching_input = true;
    request_reload(&mut sys, &id, Some((OSU, &weak)));
    assert!(sys.keys.is_empty());
    sys.switching_input = false;
    sys.at_first_sleep = Some((OTHER, None));
    request_reload(&mut sys, &id, Some((OSU, &weak)));
    assert!(sys.keys.is_empty());
    sys.foreground = OSU;
    request_reload(&mut sys, &id, Some((OSU, &weak)));
    assert_eq!(sys.count(VK_L, false), 1);
    assert_eq!(sys.count(VK_RETURN, false), 0);
    drop(token);
    request_reload(&mut sys, &id, Some((OSU, &weak)));
    assert_eq!(sys.count(VK_L, false), 1);

    // The keys are held long enough for osu! to see them.
    {
        let mut sys = FakeWindows::with_osu("osu!  - Artist - Song (Mapper) [Insane].osu");
        sys.foreground = OSU;
        let token = std::sync::Arc::new(());
        request_reload(&mut sys, &identity("Artist", "Song", "Insane"), Some((OSU, &std::sync::Arc::downgrade(&token))));
        assert_eq!(sys.keys, [(VK_CONTROL, false), (VK_L, false), (VK_L, true), (VK_CONTROL, true)]);
        assert!(sys.times[0] >= 100 && sys.times[1] - sys.times[0] >= 16 && sys.times[2] - sys.times[1] >= 40, "{:?}", sys.times);
    }
}

#[test]
fn osu_link_reload_asks_once_leaves_the_answer_to_the_mapper_and_always_lets_go_of_ctrl() {
    for dialog in [true, false] {
        let mut sys = FakeWindows::with_osu("osu!  - Artist - Song (Mapper) [Insane].osu");
        sys.revert_dialog_after_l = dialog;
        let res = reload_stable_with(&mut sys, &identity("Artist", "Song", "Insane"));
        assert_eq!(res.status, "reloaded_stable");
        assert_eq!(sys.keys, vec![(VK_CONTROL, false), (VK_L, false), (VK_L, true), (VK_CONTROL, true)]);
        assert_eq!(sys.foreground, if dialog { OSU_DIALOG } else { OSU });
    }

    let mut sys = FakeWindows::with_osu("osu!  - Artist - Song [Insane]");
    sys.lose_focus_after_keys = Some(1);
    let res = reload_stable_with(&mut sys, &identity("Artist", "Song", "Insane"));
    assert_eq!(res.status, "focus_blocked");
    assert_eq!(sys.count(VK_CONTROL, false), 1);
    assert_eq!(sys.count(VK_CONTROL, true), 1);
    assert_eq!(sys.keys.last(), Some(&(VK_CONTROL, true)));
    assert_eq!(sys.count(VK_RETURN, false), 0);

    let mut sys = FakeWindows::with_osu("osu!  - Artist - Song [Insane]");
    sys.panic_on_l = true;
    let id = identity("Artist", "Song", "Insane");
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reload_stable_with(&mut sys, &id)));
    assert!(outcome.is_err());
    assert_eq!(sys.keys, vec![(VK_CONTROL, false), (VK_CONTROL, true)]);

    // Windows takes no key in a struct of another size.
    #[cfg(windows)]
    {
        let expected = if cfg!(target_pointer_width = "64") { 40 } else { 28 };
        assert_eq!(std::mem::size_of::<WinInput>(), expected);
    }
}
