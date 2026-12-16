//! Phase 2 outbound `dawsu! -> osu!stable` transport helpers:
//! - Verified `osu://edit/MM:SS:mmm` seek via Windows registry check (`HKCR\osu\shell\open\command`)
//!   + `ShellExecuteW` (never launches `osu!lazer`).
//! - Opt-in foreground-verified `Space` Play/Pause using `osu_link`'s [`OsuWindowSystem`] guards.

use super::{OsuWindowSystem, normalize_title_part, strip_osu_window_prefix};
use std::path::Path;
#[cfg(windows)]
use std::sync::atomic::{AtomicUsize, Ordering};

// Foreground focus is shared by all windows. A newer command supersedes any older
// seek watcher, especially while Play or Reload needs osu! in the foreground.
#[cfg(windows)]
static FOCUS_GENERATION: AtomicUsize = AtomicUsize::new(0);

#[cfg(windows)]
pub(super) fn cancel_seek_focus_watch() {
    FOCUS_GENERATION.fetch_add(1, Ordering::Relaxed);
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
pub(crate) fn send_osu_edit_seek(ms: f64, combos: &[u32], osu_exe: Option<&Path>) -> Result<(), String> {
    send_osu_edit_seek_inner(ms, combos, osu_exe, true)
}

fn send_osu_edit_seek_inner(ms: f64, combos: &[u32], osu_exe: Option<&Path>, restore_focus: bool) -> Result<(), String> {
    let uri = dawsu_live_sync::format_osu_edit_selection_uri(ms, combos);
    #[cfg(windows)]
    {
        if let Some(exe) = osu_exe
            && is_verified_osu_stable_exe(exe)
        {
            return spawn_osu_edit_uri(exe, &uri, restore_focus);
        }
        if let Some(cmd) = read_osu_protocol_command(r"osustable.Uri.osu\shell\open\command")
            && dawsu_live_sync::command_targets_osu_stable(&cmd)
        {
            let exe = dawsu_live_sync::extract_executable_path(&cmd);
            if !exe.is_empty() && is_verified_osu_stable_exe(Path::new(exe)) {
                return spawn_osu_edit_uri(Path::new(exe), &uri, restore_focus);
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
        let _ = (uri, osu_exe, restore_focus);
        Err("osu!stable Live Sync outbound seek is only supported on Windows.".into())
    }
}

/// Focuses the unique visible `osu!stable` editor window matching `expected_map_title`, optionally
/// seeks it first via `osu://edit/MM:SS:mmm`, sends `Space` via Win32 `SendInput`, and then
/// restores focus to the previous foreground window (dawsu!) while `osu!stable` keeps playing.
pub(crate) fn send_osu_play_pause_at(expected_map_title: &str, seek_ms: Option<f64>, osu_exe: Option<&Path>) -> Result<(), String> {
    #[cfg(windows)]
    {
        cancel_seek_focus_watch();
        if let Some(ms) = seek_ms {
            let _ = send_osu_edit_seek_inner(ms, &[], osu_exe, false);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        play_pause_stable_with(&mut super::Win32Windows, expected_map_title)
    }
    #[cfg(not(windows))]
    {
        let _ = (expected_map_title, seek_ms, osu_exe);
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
fn spawn_osu_edit_uri(exe: &Path, uri: &str, restore_focus: bool) -> Result<(), String> {
    let mut win = super::Win32Windows;
    let prev_fg = if restore_focus { win.foreground() } else { 0 };
    let prev_is_osu = prev_fg != 0 && win.title(prev_fg).is_some_and(|t| strip_osu_window_prefix(&t).is_some());
    let child = std::process::Command::new(exe).arg(uri).spawn().map_err(|err| format!("Sending seek to osu!stable failed ({err})."))?;
    if restore_focus && prev_fg != 0 && !prev_is_osu && win.is_own_window(prev_fg) && !win.is_window_minimized(prev_fg) {
        // The command is already sent. Do not hold up the next Cycle or Space for this watch.
        let generation = FOCUS_GENERATION.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        let _ = std::thread::Builder::new().name("osu-seek-focus".into()).spawn(move || watch_seek_focus(child, prev_fg, generation));
    }
    Ok(())
}

#[cfg(windows)]
fn watch_seek_focus(mut child: std::process::Child, prev_fg: isize, generation: usize) {
    let mut win = super::Win32Windows;
    // Watch up to 450 ms (ending 60 ms after the helper `osu!.exe` exits) so slow IPC pops
    // never steal focus from `dawsu!`, while aborting immediately if the user switches apps,
    // minimizes `dawsu!`, clicks/Alt-Tabs, or if a single restore attempt fails.
    let started = std::time::Instant::now();
    let mut child_exited_at: Option<std::time::Instant> = None;
    while started.elapsed() < std::time::Duration::from_millis(450) {
        std::thread::sleep(std::time::Duration::from_millis(10));
        if FOCUS_GENERATION.load(Ordering::Relaxed) != generation {
            break;
        }
        if child_exited_at.is_none() && matches!(child.try_wait(), Ok(Some(_))) {
            child_exited_at = Some(std::time::Instant::now());
        }
        let cur_fg = win.foreground();
        if cur_fg != prev_fg {
            let cur_is_osu = cur_fg != 0 && win.title(cur_fg).is_some_and(|t| strip_osu_window_prefix(&t).is_some());
            if !cur_is_osu || win.user_switching_input() || win.is_window_minimized(prev_fg) {
                break;
            }
            let _ = win.bring_forward(prev_fg);
            break;
        }
        if child_exited_at.is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(60)) {
            break;
        }
    }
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
fn play_pause_stable_with<S: OsuWindowSystem>(sys: &mut S, expected_map_title: &str) -> Result<(), String> {
    if expected_map_title.trim().is_empty() {
        return Err("Open a beatmap before forwarding Play/Pause to osu!stable.".into());
    }
    let matching: Vec<isize> = sys
        .windows()
        .into_iter()
        .filter(|(hwnd, title)| *hwnd != 0 && window_title_matches_expected(title, expected_map_title))
        .map(|(hwnd, _)| hwnd)
        .collect();
    let hwnd = match matching.as_slice() {
        [] => return Err("No matching osu!stable editor window found. Play/Pause was not sent.".into()),
        [one] => *one,
        _ => return Err("More than one osu!stable window matches this map. Play/Pause was not sent.".into()),
    };
    let prev_fg = sys.foreground();
    if prev_fg != hwnd {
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
    sys.key(VK_SPACE, false);
    sys.key(VK_SPACE, true);
    if prev_fg != 0 && prev_fg != hwnd && !sys.user_switching_input() && !sys.is_window_minimized(prev_fg) {
        sys.sleep_ms(20);
        let fg = sys.foreground();
        if (fg == 0 || fg == hwnd) && !sys.user_switching_input() && !sys.is_window_minimized(prev_fg) {
            let _ = sys.bring_forward(prev_fg);
        }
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
    }

    impl OsuWindowSystem for FakeWindowSys {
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
        fn sleep_ms(&mut self, _ms: u64) {}
        fn key(&mut self, vk: u16, up: bool) {
            self.keys.push((vk, up));
        }
    }

    #[test]
    fn play_pause_verifies_window_title_and_focus_before_sending_space() {
        assert!(window_title_matches_expected("osu!  - Camellia - Song (Mapper) [Insane].osu", "Song [Insane]"));
        assert!(!window_title_matches_expected("osu!  - Camellia - Song (Mapper) [Hard].osu", "Song [Insane]"));
        assert!(!window_title_matches_expected("Notepad - Song [Insane]", "Song [Insane]"));

        let mut sys =
            FakeWindowSys { windows: vec![(42, "osu!  - Camellia - Song (Mapper) [Insane].osu".into())], foreground: 1, allow_focus: true, keys: Vec::new() };
        play_pause_stable_with(&mut sys, "Song [Insane]").unwrap();
        assert_eq!(sys.foreground, 1);
        assert_eq!(sys.keys, vec![(VK_SPACE, false), (VK_SPACE, true)]);

        let mut blocked =
            FakeWindowSys { windows: vec![(42, "osu!  - Camellia - Song (Mapper) [Insane].osu".into())], foreground: 1, allow_focus: false, keys: Vec::new() };
        assert!(play_pause_stable_with(&mut blocked, "Song [Insane]").is_err());
        assert!(blocked.keys.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn extract_exe_from_command_handles_quoted_and_unquoted_paths() {
        assert_eq!(dawsu_live_sync::extract_executable_path(r#""F:\osu!\osu!.exe" "%1""#), r"F:\osu!\osu!.exe");
        assert_eq!(dawsu_live_sync::extract_executable_path(r"C:\Program Files\osu!\osu!.exe %1"), r"C:\Program Files\osu!\osu!.exe");
        assert_eq!(dawsu_live_sync::extract_executable_path("   "), "");
    }
}
