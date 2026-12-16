//! Phase 2 outbound `dawsu! -> osu!stable` transport helpers:
//! - Verified `osu://edit/MM:SS:mmm` seek via Windows registry check (`HKCR\osu\shell\open\command`)
//!   + `ShellExecuteW` (never launches `osu!lazer`).
//! - Opt-in foreground-verified `Space` Play/Pause using `osu_link`'s [`OsuWindowSystem`] guards.

use super::{OsuWindowSystem, normalize_title_part, strip_osu_window_prefix};
use std::path::Path;
#[cfg(windows)]
use std::sync::Mutex;

// Foreground focus is shared by all windows. A newer command supersedes any older
// seek watcher, especially while Play or Reload needs osu! in the foreground.
#[cfg(windows)]
static SEEK_FOCUS: Mutex<(usize, Option<isize>)> = Mutex::new((0, None));

#[cfg(windows)]
fn replace_seek_focus(owner: Option<isize>) -> (usize, Option<isize>) {
    let mut watch = SEEK_FOCUS.lock().unwrap_or_else(|e| e.into_inner());
    watch.0 = watch.0.wrapping_add(1);
    (watch.0, std::mem::replace(&mut watch.1, owner))
}

#[cfg(windows)]
pub(super) fn cancel_seek_focus_watch() {
    replace_seek_focus(None);
}

#[cfg_attr(not(windows), allow(dead_code))]
const VK_SPACE: u16 = 0x20;

/// Launches `osu://edit/MM:SS:mmm` (or `osu://edit/MM:SS:mmm%20(c1,c2,...)` when `combos` is
/// non-empty) to seek and optionally highlight objects in an open `osu!stable` editor on Windows.
///
/// Prefers invoking `osu!.exe` directly (resolved from `DirectOsuReader` or `tosu`, verified as
/// `osu!.exe` and non-lazer) so outbound seeks work even when Windows registers `osustable.Uri.osu`
/// instead of `HKCR\osu\shell\open\command` or when `osu!lazer` owns `osu://`. Falls back to
/// checking `HKCR\osustable.Uri.osu\shell\open\command` and `HKCR\osu\shell\open\command`.
pub(crate) fn send_osu_edit_seek(ms: f64, combos: &[u32], osu_exe: Option<&Path>, may_resume: bool, expected_title: &str) -> Result<(), String> {
    let uri = dawsu_live_sync::format_osu_edit_selection_uri(ms, combos);
    #[cfg(windows)]
    {
        responsive_editor(&mut super::Win32Windows, expected_title)?;
        if let Some(exe) = osu_exe
            && is_verified_osu_stable_exe(exe)
        {
            return spawn_osu_edit_uri(exe, &uri, may_resume);
        }
        if let Some(cmd) = read_osu_protocol_command(r"osustable.Uri.osu\shell\open\command")
            && dawsu_live_sync::command_targets_osu_stable(&cmd)
        {
            let exe = dawsu_live_sync::extract_executable_path(&cmd);
            if !exe.is_empty() && is_verified_osu_stable_exe(Path::new(exe)) {
                return spawn_osu_edit_uri(Path::new(exe), &uri, may_resume);
            }
        }
        let cmd = read_osu_protocol_command(r"osu\shell\open\command")
            .ok_or_else(|| "Could not find osu!.exe or Windows osu:// handler to send seek to osu!stable.".to_owned())?;
        if !dawsu_live_sync::command_targets_osu_stable(&cmd) {
            return Err("Windows osu:// protocol handler does not target osu!stable (osu!lazer may own osu://). Outbound seek was not sent.".to_owned());
        }
        shell_execute_open(&uri)
    }
    #[cfg(not(windows))]
    {
        let _ = (uri, osu_exe, may_resume, expected_title);
        Err("osu!stable Live Sync outbound seek is only supported on Windows.".into())
    }
}

/// Toggle only after the application's editor clock has confirmed any pending seek.
pub(crate) fn send_osu_play_pause_at(expected_map_title: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        // The seek may have just raised osu! ahead of its focus watcher.
        let (_, owner) = replace_seek_focus(None);
        play_pause_stable_with(&mut super::Win32Windows, expected_map_title, owner)
    }
    #[cfg(not(windows))]
    {
        let _ = expected_map_title;
        Err("osu!stable Live Sync Play/Pause control is only supported on Windows.".into())
    }
}

#[cfg(windows)]
fn is_verified_osu_stable_exe(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.contains("lazer") {
        return false;
    }
    let name_ok = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("osu!.exe"));
    name_ok && std::fs::metadata(path).ok().is_some_and(|m| m.is_file())
}

#[cfg(windows)]
fn spawn_osu_edit_uri(exe: &Path, uri: &str, may_resume: bool) -> Result<(), String> {
    let mut win = super::Win32Windows;
    let prev_fg = win.foreground();
    let prev_is_osu = prev_fg != 0 && win.title(prev_fg).is_some_and(|t| strip_osu_window_prefix(&t).is_some());
    #[cfg(feature = "sync-diagnostics")]
    crate::live_sync::diagnostics::worker_event("spawn_begin");
    let child = std::process::Command::new(exe).arg(uri).spawn();
    #[cfg(feature = "sync-diagnostics")]
    crate::live_sync::diagnostics::worker_event(if child.is_ok() { "spawn_returned" } else { "spawn_failed" });
    let child = child.map_err(|err| format!("Sending seek to osu!stable failed ({err})."))?;
    if prev_fg != 0 && !prev_is_osu && win.is_own_window(prev_fg) && !win.is_window_minimized(prev_fg) {
        // The command is already sent. Do not hold up the next Cycle or Space for this watch.
        let (generation, _) = replace_seek_focus(Some(prev_fg));
        #[cfg(feature = "sync-diagnostics")]
        let trace = crate::live_sync::diagnostics::current_worker();
        let _ = std::thread::Builder::new().name("osu-seek-focus".into()).spawn(move || {
            #[cfg(feature = "sync-diagnostics")]
            let _span = trace.enter();
            watch_seek_focus(child, prev_fg, generation, may_resume);
        });
    }
    Ok(())
}

#[cfg(windows)]
fn watch_seek_focus(mut child: std::process::Child, prev_fg: isize, generation: usize, may_resume: bool) {
    let mut win = super::Win32Windows;
    // Watch up to 450 ms (ending 60 ms after the helper `osu!.exe` exits) so slow IPC pops
    // never steal focus from `dawsu!`, while aborting immediately if the user switches apps,
    // minimizes `dawsu!`, clicks/Alt-Tabs, or if a single restore attempt fails.
    let started = std::time::Instant::now();
    let mut child_exited_at: Option<std::time::Instant> = None;
    let mut raised_at = None;
    while raised_at.is_some() || started.elapsed() < std::time::Duration::from_millis(450) {
        std::thread::sleep(std::time::Duration::from_millis(10));
        if SEEK_FOCUS.lock().unwrap_or_else(|e| e.into_inner()).0 != generation {
            break;
        }
        if child_exited_at.is_none() && matches!(child.try_wait(), Ok(Some(_))) {
            child_exited_at = Some(std::time::Instant::now());
            #[cfg(feature = "sync-diagnostics")]
            crate::live_sync::diagnostics::worker_event("child_exit_observed");
        }
        let cur_fg = win.foreground();
        if cur_fg != prev_fg {
            let age = may_resume.then(|| raised_at.get_or_insert_with(std::time::Instant::now).elapsed());
            if finish_seek_focus(&mut win, prev_fg, cur_fg, age) {
                break;
            }
            continue;
        }
        if raised_at.is_some() || child_exited_at.is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(60)) {
            break;
        }
    }
    let mut watch = SEEK_FOCUS.lock().unwrap_or_else(|e| e.into_inner());
    if watch.0 == generation {
        watch.1 = None;
    }
}

#[cfg(any(windows, test))]
fn finish_seek_focus(win: &mut impl OsuWindowSystem, prev_fg: isize, cur_fg: isize, resume_age: Option<std::time::Duration>) -> bool {
    let cur_is_osu = cur_fg != 0 && win.title(cur_fg).is_some_and(|t| strip_osu_window_prefix(&t).is_some());
    if !cur_is_osu || win.user_switching_input() || win.is_window_minimized(prev_fg) {
        return true;
    }
    // If the URI already raised stable, let the confirmed Play worker
    // take over restoration. It invalidates this watch before sending Space.
    // Paused seeks restore immediately. A missing resume still returns focus.
    if resume_age.is_some_and(|age| age < std::time::Duration::from_millis(100)) {
        return false;
    }
    let _restored = win.bring_forward(prev_fg);
    #[cfg(feature = "sync-diagnostics")]
    crate::live_sync::diagnostics::worker_event(if _restored { "focus_restore_sent" } else { "focus_restore_failed" });
    true
}

/// Matches an `osu!stable` window title against `expected_map_title` (either `"Title [Diff]"` or
/// plain `"Title"` / `"Artist - Title"`).
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn window_title_matches_expected(window_title: &str, expected_map_title: &str) -> bool {
    let Some(rest) = strip_osu_window_prefix(window_title) else {
        return false;
    };
    let rest = rest.trim_end();
    let rest = match rest.len().checked_sub(4) {
        Some(cut) if rest.is_char_boundary(cut) && rest[cut..].eq_ignore_ascii_case(".osu") => &rest[..cut],
        _ => rest,
    };
    let expected = expected_map_title.trim();
    if expected.is_empty() {
        return false;
    }

    if let (Some(eo), Some(ec)) = (expected.rfind('['), expected.rfind(']'))
        && ec > eo + 1
        && expected[ec + 1..].trim().is_empty()
    {
        let exp_version = normalize_title_part(&expected[eo + 1..ec]);
        let exp_song = normalize_title_part(&expected[..eo]);
        if exp_version.is_empty() {
            return false;
        }
        let (Some(wo), Some(wc)) = (rest.rfind('['), rest.rfind(']')) else {
            return false;
        };
        if wc <= wo + 1 || !rest[wc + 1..].trim().is_empty() {
            return false;
        }
        if normalize_title_part(&rest[wo + 1..wc]) != exp_version {
            return false;
        }
        let win_song = normalize_title_part(&rest[..wo]);
        return exp_song.is_empty() || win_song.contains(&exp_song);
    }

    let norm_expected = normalize_title_part(expected);
    !norm_expected.is_empty() && normalize_title_part(rest).contains(&norm_expected)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn responsive_editor(sys: &mut impl OsuWindowSystem, expected_map_title: &str) -> Result<isize, String> {
    #[cfg(feature = "sync-diagnostics")]
    crate::live_sync::diagnostics::worker_event("validation_begin");
    if expected_map_title.trim().is_empty() {
        return Err("Open a beatmap before forwarding Live Sync command to osu!stable.".into());
    }
    let matching: Vec<isize> = sys
        .windows()
        .into_iter()
        .filter(|(hwnd, title)| *hwnd != 0 && window_title_matches_expected(title, expected_map_title))
        .map(|(hwnd, _)| hwnd)
        .collect();
    let hwnd = match matching.as_slice() {
        [] => return Err("No matching osu!stable editor window found. Live Sync command was not sent.".into()),
        [one] => *one,
        _ => return Err("More than one osu!stable window matches this map. Live Sync command was not sent.".into()),
    };
    if !sys.responsive(hwnd) {
        return Err("osu!stable did not respond. Live Sync command skipped.".into());
    }
    #[cfg(feature = "sync-diagnostics")]
    crate::live_sync::diagnostics::worker_event("validation_passed");
    Ok(hwnd)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn play_pause_stable_with<S: OsuWindowSystem>(sys: &mut S, expected_map_title: &str, seek_owner: Option<isize>) -> Result<(), String> {
    let hwnd = responsive_editor(sys, expected_map_title)?;
    let prev_fg = sys.foreground();
    if prev_fg != hwnd {
        if prev_fg == 0 || !sys.is_own_window(prev_fg) {
            return Err("Focus left dawsu! before playback. Play/Pause was not sent.".into());
        }
        if !sys.bring_forward(hwnd) {
            return Err("Could not bring osu!stable forward to toggle Play/Pause.".into());
        }
        for _ in 0..10 {
            if sys.foreground() == hwnd {
                break;
            }
            sys.sleep_ms(10);
        }
    }
    if sys.foreground() != hwnd {
        return Err("osu!stable did not stay in the foreground. Play/Pause was not sent.".into());
    }
    let live_title = sys.title(hwnd).unwrap_or_default();
    if !window_title_matches_expected(&live_title, expected_map_title) {
        return Err("osu!stable switched to a different beatmap. Play/Pause was not sent.".into());
    }
    let pressed = sys.key_accepted(VK_SPACE, false);
    #[cfg(feature = "sync-diagnostics")]
    crate::live_sync::diagnostics::worker_event(if pressed { "press_accepted" } else { "press_rejected" });
    // Stable can miss a down/up pair in one input poll, especially as
    // focus changes. Hold one press across frames on the outbound worker.
    let released = if pressed {
        sys.sleep_ms(60);
        let accepted = sys.key_accepted(VK_SPACE, true);
        #[cfg(feature = "sync-diagnostics")]
        crate::live_sync::diagnostics::worker_event(if accepted { "release_accepted" } else { "release_rejected" });
        accepted
    } else {
        false
    };
    let prev_fg = if prev_fg == hwnd { seek_owner.filter(|&h| sys.is_own_window(h)).unwrap_or(hwnd) } else { prev_fg };
    if prev_fg != 0 && prev_fg != hwnd && !sys.user_switching_input() && !sys.is_window_minimized(prev_fg) {
        sys.sleep_ms(20);
        let fg = sys.foreground();
        if (fg == 0 || fg == hwnd) && !sys.user_switching_input() && !sys.is_window_minimized(prev_fg) {
            let _restored = sys.bring_forward(prev_fg);
            #[cfg(feature = "sync-diagnostics")]
            crate::live_sync::diagnostics::worker_event(if _restored { "focus_restore_sent" } else { "focus_restore_failed" });
        }
    }
    if !pressed {
        return Err("Windows rejected Play/Pause. Nothing was sent.".into());
    }
    if !released {
        return Err("Windows rejected the Play/Pause release. Check playback in osu!stable.".into());
    }
    Ok(())
}

#[cfg(windows)]
fn to_wide_null(value: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(value).encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn read_osu_protocol_command(subkey_name: &str) -> Option<String> {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(hkey: isize, lp_sub_key: *const u16, ul_options: u32, sam_desired: u32, phk_result: *mut isize) -> i32;
        fn RegQueryValueExW(hkey: isize, lp_value_name: *const u16, lp_reserved: *mut u32, lp_type: *mut u32, lp_data: *mut u8, lpcb_data: *mut u32) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    // Win32 `HKEY_CLASSES_ROOT = ((HKEY)(ULONG_PTR)((LONG)0x80000000))`.
    const HKEY_CLASSES_ROOT: isize = (0x8000_0000_u32 as i32) as isize;
    const KEY_QUERY_VALUE: u32 = 0x0001;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;
    const MAX_VALUE_BYTES: u32 = 64 * 1024;

    struct RegKey(isize);
    impl Drop for RegKey {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    let subkey = to_wide_null(subkey_name);
    let mut raw_key: isize = 0;
    let status = unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, subkey.as_ptr(), 0, KEY_QUERY_VALUE, &mut raw_key) };
    if status != 0 || raw_key == 0 {
        return None;
    }
    let key = RegKey(raw_key);

    let mut reg_type: u32 = 0;
    let mut byte_len: u32 = 0;
    let status = unsafe { RegQueryValueExW(key.0, core::ptr::null(), core::ptr::null_mut(), &mut reg_type, core::ptr::null_mut(), &mut byte_len) };
    if status != 0 || byte_len == 0 || byte_len > MAX_VALUE_BYTES || !matches!(reg_type, REG_SZ | REG_EXPAND_SZ) {
        return None;
    }

    let mut wide = vec![0u16; (byte_len as usize).div_ceil(2)];
    let mut actual_bytes = (wide.len() * 2) as u32;
    let status = unsafe { RegQueryValueExW(key.0, core::ptr::null(), core::ptr::null_mut(), &mut reg_type, wide.as_mut_ptr().cast::<u8>(), &mut actual_bytes) };
    if status != 0 || !matches!(reg_type, REG_SZ | REG_EXPAND_SZ) {
        return None;
    }
    let mut units = (actual_bytes as usize / 2).min(wide.len());
    while units > 0 && wide[units - 1] == 0 {
        units -= 1;
    }
    Some(String::from_utf16_lossy(&wide[..units]))
}

#[cfg(windows)]
fn shell_execute_open(uri: &str) -> Result<(), String> {
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut core::ffi::c_void, dw_co_init: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const SW_SHOWNORMAL: i32 = 1;

    struct ComStaGuard(bool);
    impl Drop for ComStaGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    let hr = unsafe { CoInitializeEx(core::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
    // S_OK (0) and S_FALSE (1) require matching CoUninitialize; RPC_E_CHANGED_MODE (< 0) does not.
    let _com = ComStaGuard(hr >= 0);

    let verb = to_wide_null("open");
    let target = to_wide_null(uri);
    let result = unsafe { ShellExecuteW(core::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), core::ptr::null(), core::ptr::null(), SW_SHOWNORMAL) };
    if result <= 32 {
        return Err(format!("Sending seek to osu!stable failed (ShellExecuteW code {result})."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
        let mut sys = FakeWindowSys {
            windows: vec![(42, "osu!  - Camellia - Song (Mapper) [Insane].osu".into())],
            foreground: 42,
            allow_focus: true,
            keys: Vec::new(),
            space_held_ms: 0,
            stalled: false,
            reject_up: None,
        };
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
        let mut sys = FakeWindowSys {
            windows: vec![(42, "osu!  - Camellia - Song (Mapper) [Insane].osu".into())],
            foreground: 1,
            allow_focus: true,
            keys: Vec::new(),
            space_held_ms: 0,
            stalled: true,
            reject_up: None,
        };
        assert!(responsive_editor(&mut sys, "Song [Insane]").is_err());
        let result = play_pause_stable_with(&mut sys, "Song [Insane]", None);
        assert!(sys.keys.is_empty(), "sent keys to stalled editor");
        assert!(result.is_err());
        assert_eq!(sys.foreground, 1);
    }

    #[test]
    fn refused_press_or_release_is_reported_without_repeating_the_toggle() {
        for up in [false, true] {
            let mut sys = FakeWindowSys {
                windows: vec![(42, "osu!  - Camellia - Song (Mapper) [Insane].osu".into())],
                foreground: 1,
                allow_focus: true,
                keys: Vec::new(),
                space_held_ms: 0,
                stalled: false,
                reject_up: Some(up),
            };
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

        let mut sys = FakeWindowSys {
            windows: vec![(42, "osu!  - Camellia - Song (Mapper) [Insane].osu".into())],
            foreground: 1,
            allow_focus: true,
            keys: Vec::new(),
            space_held_ms: 0,
            stalled: false,
            reject_up: None,
        };
        play_pause_stable_with(&mut sys, "Song [Insane]", None).unwrap();
        assert_eq!(sys.foreground, 1);
        assert_eq!(sys.keys, vec![(VK_SPACE, false), (VK_SPACE, true)]);

        assert!((60..=80).contains(&sys.space_held_ms), "stable missed short presses during focus handoff: {} ms", sys.space_held_ms);
        let mut blocked = FakeWindowSys {
            windows: vec![(42, "osu!  - Camellia - Song (Mapper) [Insane].osu".into())],
            foreground: 1,
            allow_focus: false,
            keys: Vec::new(),
            space_held_ms: 0,
            stalled: false,
            reject_up: None,
        };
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
}
