//! Where the running osu!stable lives, for Open from osu! (finding 94): osu! may be installed
//! anywhere (`F:\osu!`), not only in `%LOCALAPPDATA%\osu!`. Reads only; never writes there.

use std::path::{Path, PathBuf};

/// The Songs folders an osu! folder points at: `<osu>\Songs`, then the `BeatmapDirectory` of each
/// `osu!.<user>.cfg` in it. Only existing folders.
pub(super) fn songs_folders_of_osu_folder(osu_folder: &Path) -> Vec<PathBuf> {
    let mut out = vec![osu_folder.join("Songs")];
    out.extend(dawsu_songs::songs_index::beatmap_directories_in_osu_folder(osu_folder));
    out.retain(|p| p.is_dir());
    out
}

/// The error when osu!'s window names a map that no searched folder holds: it lists the folders
/// searched and points to the Songs folder preference.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn window_map_not_found(title: &str, searched: &[PathBuf]) -> String {
    let shown = title.strip_prefix("osu!  - ").or_else(|| title.strip_prefix("osu! - ")).unwrap_or(title).trim();
    let folders = if searched.is_empty() {
        "no Songs folder was found".to_string()
    } else {
        searched.iter().map(dawsu_foundation::display_path).collect::<Vec<_>>().join("; ")
    };
    format!("osu! has \"{shown}\" open, but dawsu! did not find that file. Folders searched: {folders}. Set your Songs folder in Preferences → Folders.")
}

/// The folder of the osu!.exe that owns window `hwnd`, or `None` when the window is not osu!stable's
/// (any program can put "osu! - " in its title) or the process cannot be read.
#[cfg(windows)]
pub(super) fn osu_folder_of_window(hwnd: isize) -> Option<PathBuf> {
    osu_folder_of_exe(&process_image_of_window(hwnd)?)
}

/// The folder of an `osu!.exe` image path (`\\?\` stripped); `None` for any other program.
#[cfg_attr(not(windows), allow(dead_code))]
fn osu_folder_of_exe(exe: &Path) -> Option<PathBuf> {
    let exe = dawsu_foundation::path::plain_os_path(exe);
    let is_osu = exe.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("osu!.exe"));
    if is_osu { exe.parent().map(Path::to_path_buf) } else { None }
}

#[cfg(windows)]
fn process_image_of_window(hwnd: isize) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn QueryFullProcessImageNameW(process: isize, flags: u32, name: *mut u16, size: *mut u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    /// Closes the process handle on every path out.
    struct Handle(isize);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 {
        return None;
    }
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw == 0 {
        return None;
    }
    let process = Handle(raw);
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process.0, 0, buf.as_mut_ptr(), &mut len) };
    if ok == 0 || len == 0 {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(&buf[..len as usize])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_not_found_error_names_every_folder_searched_and_the_preference() {
        let searched = [PathBuf::from(r"\\?\F:\osu!\Songs"), PathBuf::from(r"D:\Maps")];
        let text = window_map_not_found("osu!  - Artist - Song (Mapper) [Hard].osu", &searched);
        assert!(text.contains("\"Artist - Song (Mapper) [Hard].osu\""), "{text}");
        assert!(text.contains(r"F:\osu!\Songs; D:\Maps"), "{text}");
        assert!(!text.contains(r"\\?\"), "{text}");
        assert!(text.contains("Preferences → Folders"), "{text}");
        assert!(window_map_not_found("osu! - X [Y]", &[]).contains("no Songs folder was found"));
    }

    /// Only osu!stable's own image names the osu! folder; any program may title a window "osu! - ".
    #[cfg(windows)]
    #[test]
    fn osu_folder_of_exe_takes_only_osu_exe_and_strips_the_verbatim_prefix() {
        assert_eq!(osu_folder_of_exe(Path::new(r"\\?\F:\osu!\osu!.exe")), Some(PathBuf::from(r"F:\osu!")));
        assert_eq!(osu_folder_of_exe(Path::new(r"F:\osu!\OSU!.EXE")), Some(PathBuf::from(r"F:\osu!")));
        assert_eq!(osu_folder_of_exe(Path::new(r"C:\x\chrome.exe")), None);
    }

    #[test]
    fn songs_folders_of_osu_folder_skip_missing_folders() {
        let scratch = dawsu_test_support::Scratch::new("osu-link-missing-songs");
        let osu = scratch.path("osu!");
        std::fs::create_dir_all(&osu).unwrap();
        std::fs::write(osu.join("osu!.Tester.cfg"), "BeatmapDirectory = Nowhere\n").unwrap();
        assert!(songs_folders_of_osu_folder(&osu).is_empty());
    }
}
