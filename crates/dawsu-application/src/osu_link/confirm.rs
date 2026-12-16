//! Answer only the standard, owned stable revert prompt. Never send a global Enter.
use super::{OsuWindowSystem, Win32Windows, running_osu, strip_osu_window_prefix};
use std::{
    path::Path,
    sync::Weak,
    time::{Duration, Instant},
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindow(hwnd: isize, cmd: u32) -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetClassNameW(hwnd: isize, text: *mut u16, len: i32) -> i32;
    fn GetDlgItem(hwnd: isize, id: i32) -> isize;
    fn IsWindowEnabled(hwnd: isize) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn SendMessageTimeoutW(hwnd: isize, msg: u32, wp: usize, lp: isize, flags: u32, timeout: u32, result: *mut usize) -> isize;
}
fn matches_prompt(owner: isize, editor: isize, pid: u32, editor_pid: u32, question: &str) -> bool {
    editor != 0 && owner == editor && pid != 0 && pid == editor_pid && question == "Revert file to last saved state?"
}
fn pid(hwnd: isize) -> u32 {
    let mut id = 0;
    // SAFETY: the OS writes a single DWORD to this local variable.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut id);
    }
    id
}
fn class(hwnd: isize) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: length is the number of writable UTF-16 units.
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..len as usize])
}
fn text(hwnd: isize) -> String {
    let mut buf = [0u16; 128];
    let mut len = 0;
    // SAFETY: WM_GETTEXT is marshalled by user32 to the foreign process.
    if unsafe { SendMessageTimeoutW(hwnd, 0xd, buf.len(), buf.as_mut_ptr() as isize, 34, 80, &mut len) } == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len.min(buf.len())])
}
fn yes_button(dialog: isize, editor: isize) -> Option<isize> {
    if class(dialog) != "#32770" || Win32Windows.title(dialog)?.trim() != "osu!" {
        return None;
    }
    // SAFETY: all handles are borrowed. GW_OWNER, IDYES, IDNO and IDCANCEL.
    let (owner, yes, no, cancel) = unsafe { (GetWindow(dialog, 4), GetDlgItem(dialog, 6), GetDlgItem(dialog, 7), GetDlgItem(dialog, 2)) };
    if owner != editor || yes == 0 || no == 0 || cancel == 0 || class(yes) != "Button" || text(yes).replace('&', "") != "Yes" {
        return None;
    }
    // SAFETY: enumerate only the dialog's direct children via GW_CHILD/GW_HWNDNEXT.
    let mut child = unsafe { GetWindow(dialog, 5) };
    for _ in 0..16 {
        if child == 0 {
            break;
        }
        if class(child) == "Static" && matches_prompt(owner, editor, pid(dialog), pid(editor), &text(child)) {
            return Some(yes);
        }
        child = unsafe { GetWindow(child, 2) };
    }
    None
}

pub(super) fn confirm(editor: isize, path: &Path, hash: &str, token: &Weak<()>) -> Result<(), String> {
    let fail = "Reload not confirmed. Check the stable editor.";
    let start = Instant::now();
    let mut sys = Win32Windows;
    let dialog = loop {
        if start.elapsed() > Duration::from_millis(650) || token.strong_count() == 0 || sys.reload_input_busy() {
            return Err(fail.into());
        }
        let current = sys.foreground();
        if current != editor {
            break current;
        }
        sys.sleep_ms(12);
    };
    let yes = yes_button(dialog, editor).ok_or(fail)?;
    let bytes = std::fs::read(path).map_err(|_| fail)?;
    if dawsu_foundation::digest::sha256_hex(&bytes) != hash
        || running_osu::osu_folder_of_window(editor).is_none()
        || !sys
            .title(editor)
            .and_then(|s| strip_osu_window_prefix(&s).map(str::to_owned))
            .is_some_and(|s| path.file_name().and_then(|f| f.to_str()).is_some_and(|f| s.eq_ignore_ascii_case(f)))
        || yes_button(dialog, editor) != Some(yes)
        || pid(yes) != pid(editor)
        || sys.reload_input_busy()
        || token.strong_count() == 0
        || sys.foreground() != dialog
        || start.elapsed() > Duration::from_secs(1)
    {
        return Err(fail.into());
    }
    // SAFETY: bounded BM_CLICK targets only the verified button. No pointer payload or retry.
    unsafe {
        if IsWindowEnabled(yes) == 0 || IsWindowVisible(yes) == 0 || SendMessageTimeoutW(yes, 0xf5, 0, 0, 34, 500, std::ptr::null_mut()) == 0 {
            return Err(fail.into());
        }
    }
    Ok(())
}

#[test]
fn only_the_matching_stable_revert_can_be_confirmed() {
    let q = "Revert file to last saved state?";
    assert!(matches_prompt(2, 2, 4, 4, q));
    assert!(!matches_prompt(2, 3, 4, 4, q));
    assert!(!matches_prompt(2, 2, 4, 5, q));
    assert!(!matches_prompt(2, 2, 0, 0, q));
    assert!(!matches_prompt(2, 2, 4, 4, "Save changes?"));
}
