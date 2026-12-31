use super::*;

struct FakeWindowSys {
    windows: Vec<(isize, String)>,
    foreground: isize,
    allow_focus: bool,
    keys: Vec<(u16, bool)>,
    space_held_ms: u64,
    stalled: bool,
    reject_up: Option<bool>,
}

impl FakeWindowSys {
    /// osu!'s editor is window 42 and has [Insane] open. dawsu!, window 1, is in front.
    fn with_editor() -> Self {
        Self {
            windows: vec![(42, "osu!  - Camellia - Song (Mapper) [Insane].osu".into())],
            foreground: 1,
            allow_focus: true,
            keys: Vec::new(),
            space_held_ms: 0,
            stalled: false,
            reject_up: None,
        }
    }
}

impl OsuWindowSystem for FakeWindowSys {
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
        self.windows.iter().find(|(h, _)| *h == hwnd).map(|(_, t)| t.clone())
    }
    fn bring_forward(&mut self, hwnd: isize) -> bool {
        if self.allow_focus {
            self.foreground = hwnd;
            true
        } else {
            false
        }
    }
    fn is_own_window(&mut self, hwnd: isize) -> bool {
        hwnd == 1
    }
    fn sleep_ms(&mut self, ms: u64) {
        if self.keys.last() == Some(&(VK_SPACE, false)) {
            self.space_held_ms += ms;
        }
    }
    fn key(&mut self, vk: u16, up: bool) {
        self.keys.push((vk, up));
    }
    fn key_accepted(&mut self, vk: u16, up: bool) -> bool {
        self.key(vk, up);
        self.reject_up != Some(up)
    }
}

#[test]
fn restart_latency_keeps_the_raised_editor_until_the_confirmed_toggle() {
    use std::time::Duration;
    let mut sys = FakeWindowSys { foreground: 42, ..FakeWindowSys::with_editor() };
    for ms in [0, 40, 84] {
        assert!(!finish_seek_focus(&mut sys, 1, 42, Some(Duration::from_millis(ms))));
        assert_eq!(sys.foreground, 42);
        assert!(sys.keys.is_empty());
    }
    play_pause_stable_with(&mut sys, "Song [Insane]", Some(1)).unwrap();
    assert_eq!(sys.foreground, 1);
    assert_eq!(sys.keys, [(VK_SPACE, false), (VK_SPACE, true)]);
    assert_eq!(sys.space_held_ms, 60);
    for age in [None, Some(Duration::from_millis(120))] {
        sys.foreground = 42;
        assert!(finish_seek_focus(&mut sys, 1, 42, age));
        assert_eq!(sys.foreground, 1);
    }
    sys.foreground = 77;
    assert!(finish_seek_focus(&mut sys, 1, 77, Some(Duration::ZERO)));
    assert_eq!(sys.foreground, 77);
}

#[test]
fn stalled_editor_with_stale_title_never_receives_space() {
    let mut sys = FakeWindowSys { stalled: true, ..FakeWindowSys::with_editor() };
    assert!(responsive_editor(&mut sys, "Song [Insane]").is_err());
    let result = play_pause_stable_with(&mut sys, "Song [Insane]", None);
    assert!(sys.keys.is_empty(), "sent keys to stalled editor");
    assert!(result.is_err());
    assert_eq!(sys.foreground, 1);
}

#[test]
fn refused_press_or_release_is_reported_without_repeating_the_toggle() {
    for up in [false, true] {
        let mut sys = FakeWindowSys { reject_up: Some(up), ..FakeWindowSys::with_editor() };
        let result = play_pause_stable_with(&mut sys, "Song [Insane]", None);
        assert!(result.is_err());
        assert_eq!(sys.keys.iter().filter(|(_, released)| !released).count(), 1);
        assert_eq!(sys.keys.len(), if up { 2 } else { 1 });
        assert_eq!(sys.foreground, 1);
    }
}

#[test]
fn play_pause_verifies_window_title_and_focus_before_sending_space() {
    assert!(window_title_matches_expected("osu!  - Camellia - Song (Mapper) [Insane].osu", "Song [Insane]"));
    assert!(!window_title_matches_expected("osu!  - Camellia - Song (Mapper) [Hard].osu", "Song [Insane]"));
    assert!(!window_title_matches_expected("Notepad - Song [Insane]", "Song [Insane]"));

    let mut sys = FakeWindowSys::with_editor();
    play_pause_stable_with(&mut sys, "Song [Insane]", None).unwrap();
    assert_eq!(sys.foreground, 1);
    assert_eq!(sys.keys, vec![(VK_SPACE, false), (VK_SPACE, true)]);

    assert!((60..=80).contains(&sys.space_held_ms), "stable missed short presses during focus handoff: {} ms", sys.space_held_ms);
    let mut blocked = FakeWindowSys { allow_focus: false, ..FakeWindowSys::with_editor() };
    assert!(play_pause_stable_with(&mut blocked, "Song [Insane]", None).is_err());
    assert!(blocked.keys.is_empty());
    sys.foreground = 42;
    play_pause_stable_with(&mut sys, "Song [Insane]", Some(1)).unwrap();
    assert_eq!(sys.foreground, 1, "restore dawsu! even when the seek already raised osu!");
    sys.foreground = 77;
    sys.keys.clear();
    assert!(play_pause_stable_with(&mut sys, "Song [Insane]", None).is_err());
    assert_eq!(sys.foreground, 77);
    assert!(sys.keys.is_empty());
}

#[cfg(windows)]
#[test]
fn extract_exe_from_command_handles_quoted_and_unquoted_paths() {
    assert_eq!(dawsu_live_sync::extract_executable_path(r#""F:\osu!\osu!.exe" "%1""#), r"F:\osu!\osu!.exe");
    assert_eq!(dawsu_live_sync::extract_executable_path(r"C:\Program Files\osu!\osu!.exe %1"), r"C:\Program Files\osu!\osu!.exe");
    assert_eq!(dawsu_live_sync::extract_executable_path("   "), "");
}
