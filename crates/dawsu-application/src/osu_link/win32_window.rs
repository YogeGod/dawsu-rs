//! Win32 implementation of [`super::OsuWindowSystem`] for `osu!stable` window discovery,
//! foreground-verified key dispatch, and safe focus restoration.

use super::OsuWindowSystem;

#[repr(C)]
struct WinKeybdInput {
    w_vk: u16,
    w_scan: u16,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
struct WinMouseInputPadding {
    dx: i32,
    dy: i32,
    mouse_data: u32,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
union WinInputUnion {
    ki: std::mem::ManuallyDrop<WinKeybdInput>,
    _mi: std::mem::ManuallyDrop<WinMouseInputPadding>,
}

#[repr(C)]
pub(super) struct WinInput {
    r#type: u32,
    u: WinInputUnion,
}

mod win32 {
    use super::WinInput;

    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn SendMessageTimeoutW(hwnd: isize, msg: u32, wp: usize, lp: isize, flags: u32, timeout: u32, result: *mut usize) -> isize;
        pub fn EnumWindows(cb: unsafe extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
        pub fn GetWindowTextW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
        pub fn IsWindowVisible(hwnd: isize) -> i32;
        pub fn GetForegroundWindow() -> isize;
        pub fn SetForegroundWindow(hwnd: isize) -> i32;
        pub fn BringWindowToTop(hwnd: isize) -> i32;
        pub fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        pub fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
        pub fn GetAsyncKeyState(vkey: i32) -> i16;
        pub fn IsIconic(hwnd: isize) -> i32;
        pub fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        pub fn MapVirtualKeyW(code: u32, map_type: u32) -> u32;
        pub fn SendInput(count: u32, inputs: *const WinInput, size: i32) -> u32;

    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetCurrentThreadId() -> u32;
        pub fn GetCurrentProcessId() -> u32;
    }

    pub fn window_text(hwnd: isize) -> Option<String> {
        if hwnd == 0 {
            return None;
        }
        let mut buf = [0u16; 512];
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        (len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

pub(super) struct Win32Windows;

impl OsuWindowSystem for Win32Windows {
    fn windows(&mut self) -> Vec<(isize, String)> {
        // Only collects; matching runs in safe Rust after EnumWindows returns.
        unsafe extern "system" fn collect(hwnd: isize, lparam: isize) -> i32 {
            unsafe {
                if win32::IsWindowVisible(hwnd) != 0
                    && let Some(title) = win32::window_text(hwnd)
                {
                    (*(lparam as *mut Vec<(isize, String)>)).push((hwnd, title));
                }
            }
            1
        }
        let mut found: Vec<(isize, String)> = Vec::new();
        unsafe {
            win32::EnumWindows(collect, (&mut found as *mut Vec<(isize, String)>) as isize);
        }
        found
    }

    fn responsive(&mut self, hwnd: isize) -> bool {
        const WM_NULL: u32 = 0;
        const SMTO_ABORTIFHUNG: u32 = 2;
        const SMTO_ERRORONEXIT: u32 = 32;
        // A crashed process can still expose a title and frozen clock. Probe its
        // message loop on the outbound worker before changing focus or sending input.
        // SAFETY: WM_NULL has no payload and the optional result pointer is unused.
        unsafe { win32::SendMessageTimeoutW(hwnd, WM_NULL, 0, 0, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, 100, std::ptr::null_mut()) != 0 }
    }

    fn foreground(&mut self) -> isize {
        unsafe { win32::GetForegroundWindow() }
    }

    fn title(&mut self, hwnd: isize) -> Option<String> {
        win32::window_text(hwnd)
    }

    fn bring_forward(&mut self, hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        const SW_RESTORE: i32 = 9;
        struct ThreadInputGuard(u32, u32);
        impl Drop for ThreadInputGuard {
            fn drop(&mut self) {
                if self.1 != 0 && self.0 != self.1 {
                    unsafe {
                        win32::AttachThreadInput(self.0, self.1, 0);
                    }
                }
            }
        }
        unsafe {
            if win32::IsIconic(hwnd) != 0 {
                win32::ShowWindow(hwnd, SW_RESTORE);
            }
            if win32::SetForegroundWindow(hwnd) != 0 {
                return true;
            }
            if win32::GetForegroundWindow() == hwnd {
                return true;
            }
            // Fallback when Windows' foreground lock refuses restoring our window after
            // `osu!.exe` briefly took foreground via IPC or `Ctrl+L`. Lazy `.then(|| ...)`
            // guarantees `ThreadInputGuard` is only created when `AttachThreadInput` succeeds.
            let cur_tid = win32::GetCurrentThreadId();
            let fg = win32::GetForegroundWindow();
            let fg_tid = if fg != 0 { win32::GetWindowThreadProcessId(fg, core::ptr::null_mut()) } else { 0 };
            let tgt_tid = win32::GetWindowThreadProcessId(hwnd, core::ptr::null_mut());
            let _g1 = (fg_tid != 0 && fg_tid != cur_tid && win32::AttachThreadInput(cur_tid, fg_tid, 1) != 0).then(|| ThreadInputGuard(cur_tid, fg_tid));
            let _g2 = (tgt_tid != 0 && tgt_tid != cur_tid && tgt_tid != fg_tid && win32::AttachThreadInput(cur_tid, tgt_tid, 1) != 0)
                .then(|| ThreadInputGuard(cur_tid, tgt_tid));
            win32::BringWindowToTop(hwnd);
            win32::SetForegroundWindow(hwnd) != 0 || win32::GetForegroundWindow() == hwnd
        }
    }

    fn is_window_minimized(&mut self, hwnd: isize) -> bool {
        hwnd != 0 && unsafe { win32::IsIconic(hwnd) != 0 }
    }

    fn is_own_window(&mut self, hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        let mut pid: u32 = 0;
        unsafe {
            win32::GetWindowThreadProcessId(hwnd, &mut pid);
            pid != 0 && pid == win32::GetCurrentProcessId()
        }
    }

    fn user_holding_mouse(&mut self) -> bool {
        unsafe { win32::GetAsyncKeyState(0x01) < 0 || win32::GetAsyncKeyState(0x02) < 0 }
    }

    fn reload_input_busy(&mut self) -> bool {
        // Never combine an automatic shortcut with the user's own modifier or confirm key.
        self.user_switching_input() || [0x10, 0x11, 0x0d, 0x20, 0x5b, 0x5c, 0x4c].iter().any(|&vk| unsafe { win32::GetAsyncKeyState(vk) < 0 })
    }
    fn user_switching_input(&mut self) -> bool {
        self.user_holding_mouse() || unsafe { win32::GetAsyncKeyState(0x12) < 0 }
    }

    fn sleep_ms(&mut self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }

    fn key(&mut self, vk: u16, up: bool) {
        self.key_accepted(vk, up);
    }

    fn key_accepted(&mut self, vk: u16, up: bool) -> bool {
        use std::mem::{ManuallyDrop, size_of};
        const KEYEVENTF_KEYUP: u32 = 0x0002;
        const INPUT_KEYBOARD: u32 = 1;
        let accepted = unsafe {
            let scan = win32::MapVirtualKeyW(u32::from(vk), 0) as u16;
            let input = WinInput {
                r#type: INPUT_KEYBOARD,
                u: WinInputUnion {
                    ki: ManuallyDrop::new(WinKeybdInput { w_vk: vk, w_scan: scan, dw_flags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dw_extra_info: 0 }),
                },
            };
            win32::SendInput(1, &input, size_of::<WinInput>() as i32) == 1
        };
        std::thread::sleep(std::time::Duration::from_millis(1));
        accepted
    }
}
