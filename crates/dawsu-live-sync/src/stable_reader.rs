//! Built-in 120 Hz read-only `osu!stable` telemetry reader (Windows only; no-op stub elsewhere).
//!
//! Strictly Bancho-safe: opens 32-bit WoW64 `osu!.exe` (never `osu!lazer`, never 64-bit) with
//! `PROCESS_VM_READ | PROCESS_QUERY_INFORMATION` ONLY — zero memory writes, zero DLL injection.
//! Uses the 4 open-source `tosu` / `OsuMemoryDataProvider` AOB patterns (`baseAddr`, `playTimeAddr`,
//! `statusPtr`, optional `settingsClassAddr`) to stream exact `i32` audio time at 120 Hz (`8 ms`)
//! without requiring an external `tosu.exe` daemon.

use crate::editor_mem::LiveEditorDiff;
use crate::protocol::TosuSnapshot;
use crate::ws_client::WakeCallback;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Instant;

/// Events emitted by the built-in direct `osu!stable` reader to [`crate::source::LiveSyncSource`].
#[derive(Debug, Clone)]
pub enum DirectEvent {
    Attached,
    Detached,
    /// `osu!stable` was found, but after retries its core AOB signatures did not resolve
    /// (signals the caller to fall back to `tosu`).
    SignaturesMissing,
    /// 64-bit `osu!lazer` was detected while no `osu!stable` process is running.
    LazerDetected,
    Snapshot {
        snapshot: Box<TosuSnapshot>,
        received_at: Instant,
    },
    PreciseTick {
        current_time_ms: f64,
        received_at: Instant,
    },
    /// Stage 2B live unsaved hitsound edits and/or object selection changes read directly from
    /// `osu!stable`'s editor memory without requiring `Ctrl+S`.
    LiveEditorDiff {
        diff: Box<LiveEditorDiff>,
        received_at: Instant,
    },
}

/// Background 120 Hz read-only `osu!stable` reader handle.
pub struct DirectOsuReader {
    stop: Arc<AtomicBool>,
    reprime_live_editor: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl DirectOsuReader {
    /// Starts the background read-only reader thread pushing into `tx` and invoking `wake`.
    pub fn start(tx: mpsc::SyncSender<DirectEvent>, wake: Option<WakeCallback>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let reprime_live_editor = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let worker_reprime = Arc::clone(&reprime_live_editor);
        let worker = thread::Builder::new().name("dawsu-osu-direct".into()).spawn(move || {
            #[cfg(windows)]
            win::run_loop(worker_stop, worker_reprime, tx, wake);
            #[cfg(not(windows))]
            {
                let _ = (worker_stop, worker_reprime, tx, wake);
            }
        });
        Self { stop, reprime_live_editor, worker: worker.ok() }
    }

    /// Requests that the Stage 2B live editor tracker silently re-prime on its next poll
    /// (called right after `Ctrl+L` reloads `osu!stable` so the reloaded state becomes the new baseline).
    pub fn request_reprime(&self) {
        self.reprime_live_editor.store(true, Ordering::Release);
    }

    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn shutdown(&mut self) {
        self.request_stop();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DirectOsuReader {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(windows)]
pub(crate) mod win {
    use super::DirectEvent;
    use crate::aob::{AobPattern, MAX_CSHARP_STRING_CHARS, decode_csharp_string, resolve_songs_folder, scan_chunked_region};
    use crate::clock_lock::PAUSE_HYSTERESIS_NS;
    use crate::editor_mem::LiveEditorTracker;
    use crate::editor_mem::win as editor_win;
    use crate::protocol::{TosuClientKind, TosuSnapshot};
    use crate::ws_client::WakeCallback;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    const PROCESS_VM_READ: u32 = 0x0010;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const INVALID_HANDLE_VALUE: isize = -1;
    const STILL_ACTIVE: u32 = 259;

    const MEM_COMMIT: u32 = 0x1000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_EXECUTE: u32 = 0x10;
    const PAGE_EXECUTE_READ: u32 = 0x20;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;
    const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
    const PAGE_GUARD: u32 = 0x100;
    const PAGE_NOCACHE: u32 = 0x200;
    const EXEC_MASK: u32 = PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    const BLOCKED_MASK: u32 = PAGE_NOACCESS | PAGE_GUARD | PAGE_NOCACHE;

    pub(crate) const WOW64_MAX_ADDR: usize = u32::MAX as usize;
    const CHUNK_BYTES: usize = 1024 * 1024;
    const MAX_REGION_BYTES: usize = 64 * 1024 * 1024;
    const MAX_TOTAL_SCAN_BYTES: usize = 512 * 1024 * 1024;

    // ClockLock requires strictly more than the threshold. Use the first
    // eligible poll instead of waiting another 15 ms for the same reading.
    const STATIONARY_HOLD: Duration = Duration::from_nanos(PAUSE_HYSTERESIS_NS as u64 + 1);
    const POLL_PERIOD: Duration = Duration::from_millis(8);
    const SNAPSHOT_REFRESH: Duration = Duration::from_millis(250);
    const LIVE_OBJECTS_REFRESH: Duration = Duration::from_millis(80);
    const EDITOR_SLOT_RETRY_INTERVAL: Duration = Duration::from_millis(1500);
    const MAX_EDITOR_SLOT_RETRIES: u32 = 3;
    const DISCOVER_INTERVAL: Duration = Duration::from_millis(750);
    const JIT_RETRY_INTERVAL: Duration = Duration::from_millis(1500);
    const MAX_JIT_RETRIES_BEFORE_FALLBACK: u32 = 3;

    const OSU_STATE_EDIT: i32 = 1;
    const OSU_STATE_EXIT: i32 = 11;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[repr(C)]
    #[derive(Default)]
    pub(super) struct MemoryBasicInformation {
        base_address: usize,
        allocation_base: usize,
        allocation_protect: u32,
        #[cfg(target_pointer_width = "64")]
        partition_id: u16,
        #[cfg(target_pointer_width = "64")]
        _pad1: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        type_: u32,
        #[cfg(target_pointer_width = "64")]
        _pad2: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> isize;
        fn Process32FirstW(h_snapshot: isize, lppe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(h_snapshot: isize, lppe: *mut ProcessEntry32W) -> i32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> isize;
        fn CloseHandle(h_object: isize) -> i32;
        fn IsWow64Process(h_process: isize, wow64_process: *mut i32) -> i32;
        fn QueryFullProcessImageNameW(h_process: isize, dw_flags: u32, lp_exe_name: *mut u16, lpdw_size: *mut u32) -> i32;
        fn VirtualQueryEx(h_process: isize, lp_address: *const core::ffi::c_void, lp_buffer: *mut MemoryBasicInformation, dw_length: usize) -> usize;
        fn ReadProcessMemory(
            h_process: isize,
            lp_base_address: *const core::ffi::c_void,
            lp_buffer: *mut core::ffi::c_void,
            n_size: usize,
            lp_number_of_bytes_read: *mut usize,
        ) -> i32;
        fn GetExitCodeProcess(h_process: isize, lp_exit_code: *mut u32) -> i32;
    }

    struct OwnedHandle(isize);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: `self.0` is an exclusively owned Win32 handle opened by this struct.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    enum FoundOsu {
        Stable { handle: OwnedHandle, exe_path: PathBuf },
        LazerOnly,
        None,
    }

    #[derive(Clone, Copy)]
    struct ResolvedAddrs {
        base_addr: usize,
        play_time_addr: usize,
        status_ptr: usize,
        settings_class_addr: Option<usize>,
    }

    /// Lossy send for high-rate `PreciseTick` samples: dropping an old tick under UI stalls is safe.
    fn send_tick(tx: &mpsc::SyncSender<DirectEvent>, wake: Option<&WakeCallback>, ev: DirectEvent) {
        if tx.try_send(ev).is_ok()
            && let Some(cb) = wake
        {
            cb();
        }
    }

    /// Lossless send for control/state transitions (`Attached`, `Detached`, `SignaturesMissing`,
    /// `LazerDetected`, state-changing `Snapshot`) so a full tick buffer during a window drag or
    /// modal dialog never drops a detach or fallback signal.
    fn send_control(tx: &mpsc::SyncSender<DirectEvent>, wake: Option<&WakeCallback>, stop: &AtomicBool, mut ev: DirectEvent) {
        loop {
            match tx.try_send(ev) {
                Ok(()) => {
                    if let Some(cb) = wake {
                        cb();
                    }
                    return;
                }
                Err(mpsc::TrySendError::Full(returned)) => {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    ev = returned;
                    thread::sleep(Duration::from_millis(10));
                }
                Err(mpsc::TrySendError::Disconnected(_)) => return,
            }
        }
    }

    fn sleep_interruptible(dur: Duration, stop: &AtomicBool) {
        let mut rem = dur;
        let slice = Duration::from_millis(25);
        while !rem.is_zero() && !stop.load(Ordering::Acquire) {
            let step = rem.min(slice);
            thread::sleep(step);
            rem = rem.saturating_sub(step);
        }
    }

    fn is_process_alive(handle: isize) -> bool {
        let mut code: u32 = 0;
        // SAFETY: `handle` is open with `PROCESS_QUERY_INFORMATION` and `code` is a valid out-pointer.
        let ok = unsafe { GetExitCodeProcess(handle, &mut code) };
        ok != 0 && code == STILL_ACTIVE
    }

    pub(crate) fn query_region(handle: isize, addr: usize) -> Option<(usize, usize, bool)> {
        let mut mbi = MemoryBasicInformation::default();
        let mbi_size = core::mem::size_of::<MemoryBasicInformation>();
        // SAFETY: `handle` has PROCESS_QUERY_INFORMATION and `mbi` is a writable buffer of `mbi_size` bytes.
        let ret = unsafe { VirtualQueryEx(handle, addr as *const core::ffi::c_void, &mut mbi, mbi_size) };
        if ret == 0 || mbi.region_size == 0 {
            return None;
        }
        let readable_exec = mbi.state == MEM_COMMIT && (mbi.protect & EXEC_MASK) != 0 && (mbi.protect & BLOCKED_MASK) == 0;
        Some((mbi.base_address, mbi.region_size, readable_exec))
    }

    pub(crate) fn read_bytes(handle: isize, addr: usize, dst: &mut [u8]) -> usize {
        if addr < 0x10000 || dst.is_empty() || addr > WOW64_MAX_ADDR {
            return 0;
        }
        if addr.checked_add(dst.len()).is_none_or(|end| end.saturating_sub(1) > WOW64_MAX_ADDR) {
            return 0;
        }
        let mut got: usize = 0;
        // SAFETY: `handle` has `PROCESS_VM_READ`; `dst` is valid writable memory of `dst.len()` bytes.
        let ok = unsafe { ReadProcessMemory(handle, addr as *const core::ffi::c_void, dst.as_mut_ptr().cast(), dst.len(), &mut got) };
        if ok != 0 { got } else { 0 }
    }

    pub(crate) fn read_u32(handle: isize, addr: usize) -> Option<u32> {
        let mut buf = [0u8; 4];
        (read_bytes(handle, addr, &mut buf) == 4).then(|| u32::from_le_bytes(buf))
    }

    pub(crate) fn read_i32(handle: isize, addr: usize) -> Option<i32> {
        read_u32(handle, addr).map(|v| v as i32)
    }

    /// Reads a 32-bit `.NET` `System.String` starting at object pointer `str_ptr`.
    fn read_csharp_string(handle: isize, str_ptr: u32) -> Option<String> {
        let base = str_ptr as usize;
        if base < 0x10000 {
            return None;
        }
        let mut hdr = [0u8; 8];
        if read_bytes(handle, base, &mut hdr) != 8 {
            return None;
        }
        let char_len = i32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
        if char_len < 0 || (char_len as usize) > MAX_CSHARP_STRING_CHARS {
            return None;
        }
        let total = 8 + (char_len as usize) * 2;
        let mut raw = vec![0u8; total];
        raw[..8].copy_from_slice(&hdr);
        if total > 8 && read_bytes(handle, base + 8, &mut raw[8..]) != total - 8 {
            return None;
        }
        decode_csharp_string(&raw)
    }

    fn find_osu_process() -> FoundOsu {
        // SAFETY: `CreateToolhelp32Snapshot` returns `INVALID_HANDLE_VALUE` on failure.
        let snap_raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap_raw == INVALID_HANDLE_VALUE || snap_raw == 0 {
            return FoundOsu::None;
        }
        let snap = OwnedHandle(snap_raw);
        let mut entry = ProcessEntry32W {
            dw_size: core::mem::size_of::<ProcessEntry32W>() as u32,
            cnt_usage: 0,
            th32_process_id: 0,
            th32_default_heap_id: 0,
            th32_module_id: 0,
            cnt_threads: 0,
            th32_parent_process_id: 0,
            pc_pri_class_base: 0,
            dw_flags: 0,
            sz_exe_file: [0; 260],
        };
        let mut saw_lazer = false;
        // SAFETY: `snap.0` is a valid snapshot handle and `entry.dw_size` is initialized.
        let mut more = unsafe { Process32FirstW(snap.0, &mut entry) } != 0;
        while more {
            let nul = entry.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(entry.sz_exe_file.len());
            let name = OsString::from_wide(&entry.sz_exe_file[..nul]).to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case("osu!.exe") {
                // SAFETY: Read-only rights ONLY (`PROCESS_VM_READ | PROCESS_QUERY_INFORMATION`).
                let raw = unsafe { OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, 0, entry.th32_process_id) };
                if raw != 0 {
                    let handle = OwnedHandle(raw);
                    let mut path_buf = [0u16; 1024];
                    let mut len = path_buf.len() as u32;
                    // SAFETY: `handle.0` has `PROCESS_QUERY_INFORMATION`; `path_buf` has `len` elements.
                    let path_ok = unsafe { QueryFullProcessImageNameW(handle.0, 0, path_buf.as_mut_ptr(), &mut len) } != 0;
                    let exe_path = if path_ok { PathBuf::from(OsString::from_wide(&path_buf[..len as usize])) } else { PathBuf::new() };
                    let lower = exe_path.to_string_lossy().to_ascii_lowercase();
                    let mut is_wow64: i32 = 0;
                    // SAFETY: `handle.0` has `PROCESS_QUERY_INFORMATION`.
                    let wow_ok = unsafe { IsWow64Process(handle.0, &mut is_wow64) } != 0;
                    if lower.contains("lazer") || (wow_ok && is_wow64 == 0 && cfg!(target_pointer_width = "64")) {
                        saw_lazer = true;
                    } else if !exe_path.as_os_str().is_empty() && (!cfg!(target_pointer_width = "64") || (wow_ok && is_wow64 != 0)) {
                        return FoundOsu::Stable { handle, exe_path };
                    }
                }
            }
            // SAFETY: `snap.0` is valid and `entry.dw_size` remains initialized.
            more = unsafe { Process32NextW(snap.0, &mut entry) } != 0;
        }
        if saw_lazer { FoundOsu::LazerOnly } else { FoundOsu::None }
    }

    fn scan_signatures(handle: isize, stop: &AtomicBool) -> Option<ResolvedAddrs> {
        let p_base = AobPattern::parse("F8 01 74 04 83 65")?;
        let p_time = AobPattern::parse("5E 5F 5D C3 A1 ?? ?? ?? ?? 89 ?? 04")?;
        let p_status = AobPattern::parse("48 83 F8 04 73 1E")?;
        let p_settings = AobPattern::parse("83 E0 20 85 C0 7E 2F")?;
        let max_pat = [p_base.len(), p_time.len(), p_status.len(), p_settings.len()].into_iter().max().unwrap_or(16);

        let mut base_addr = None;
        let mut play_time_addr = None;
        let mut status_ptr = None;
        let mut settings_class_addr = None;

        let mut addr = 0usize;
        let mut total_scanned = 0usize;
        let mut scratch = Vec::new();
        while addr < WOW64_MAX_ADDR && total_scanned < MAX_TOTAL_SCAN_BYTES && !stop.load(Ordering::Acquire) {
            let Some((base_address, region_size, readable_exec)) = query_region(handle, addr) else {
                break;
            };
            let Some(next) = base_address.checked_add(region_size) else {
                break;
            };
            if next <= addr {
                break;
            }

            if readable_exec && region_size <= MAX_REGION_BYTES {
                let remaining = MAX_TOTAL_SCAN_BYTES.saturating_sub(total_scanned);
                let scan_len = region_size.min(remaining);
                total_scanned = total_scanned.saturating_add(scan_len);
                scan_chunked_region(
                    base_address,
                    scan_len,
                    CHUNK_BYTES,
                    max_pat.saturating_sub(1),
                    &mut scratch,
                    |a, dst| read_bytes(handle, a, dst),
                    |chunk_addr, chunk| {
                        if base_addr.is_none() {
                            p_base.find_all(chunk, |rel| {
                                let cand = chunk_addr + rel;
                                if cand >= 0x1000c && read_u32(handle, cand - 0xc).is_some_and(|p| p >= 0x10000) {
                                    base_addr = Some(cand);
                                    return true;
                                }
                                false
                            });
                        }
                        if play_time_addr.is_none() {
                            p_time.find_all(chunk, |rel| {
                                let cand = chunk_addr + rel;
                                if read_u32(handle, cand + 0x5).is_some_and(|p| p >= 0x10000) {
                                    play_time_addr = Some(cand);
                                    return true;
                                }
                                false
                            });
                        }
                        if status_ptr.is_none() {
                            p_status.find_all(chunk, |rel| {
                                let cand = chunk_addr + rel;
                                if cand >= 0x10004
                                    && let Some(ptr) = read_u32(handle, cand - 0x4).filter(|&p| p >= 0x10000)
                                    && read_i32(handle, ptr as usize).is_some_and(|s| (0..=25).contains(&s))
                                {
                                    status_ptr = Some(cand - 0x4);
                                    return true;
                                }
                                false
                            });
                        }
                        if settings_class_addr.is_none() {
                            p_settings.find_all(chunk, |rel| {
                                let cand = chunk_addr + rel;
                                if read_u32(handle, cand + 0x8).is_some_and(|p| p >= 0x10000) {
                                    settings_class_addr = Some(cand);
                                    return true;
                                }
                                false
                            });
                        }
                        base_addr.is_some() && play_time_addr.is_some() && status_ptr.is_some() && settings_class_addr.is_some()
                    },
                );
                if base_addr.is_some() && play_time_addr.is_some() && status_ptr.is_some() && settings_class_addr.is_some() {
                    break;
                }
            }
            addr = next;
        }

        Some(ResolvedAddrs { base_addr: base_addr?, play_time_addr: play_time_addr?, status_ptr: status_ptr?, settings_class_addr })
    }

    fn read_status(handle: isize, addrs: &ResolvedAddrs) -> Option<i32> {
        let ptr = read_u32(handle, addrs.status_ptr)? as usize;
        read_i32(handle, ptr)
    }

    fn read_play_time_ms(handle: isize, addrs: &ResolvedAddrs) -> Option<i32> {
        let ptr = read_u32(handle, addrs.play_time_addr + 0x5)? as usize;
        read_i32(handle, ptr)
    }

    fn read_memory_songs_folder(handle: isize, settings_addr: usize) -> Option<String> {
        let p1 = read_u32(handle, settings_addr + 0x8)? as usize;
        let p2 = read_u32(handle, p1.checked_add(0xb8)?)? as usize;
        let str_ptr = read_u32(handle, p2.checked_add(0x4)?)?;
        read_csharp_string(handle, str_ptr)
    }

    type ResolvedPathCache = Option<(Option<String>, Option<String>, Option<PathBuf>)>;

    fn read_beatmap_ptr(handle: isize, addrs: &ResolvedAddrs) -> usize {
        read_u32(handle, addrs.base_addr - 0xc).and_then(|p| read_u32(handle, p as usize)).unwrap_or(0) as usize
    }

    fn read_snapshot(
        handle: isize,
        addrs: &ResolvedAddrs,
        editor_slots: &editor_win::EditorMemSlots,
        exe_path: &Path,
        cached_songs: &mut Option<PathBuf>,
        cached_path: &mut ResolvedPathCache,
    ) -> Option<TosuSnapshot> {
        let status = read_status(handle, addrs)?;
        let live_ms = read_play_time_ms(handle, addrs).map(f64::from);
        let game_dir = exe_path.parent()?;
        if cached_songs.is_none() {
            let mem_songs = addrs.settings_class_addr.and_then(|s| read_memory_songs_folder(handle, s));
            *cached_songs = resolve_songs_folder(game_dir, mem_songs.as_deref());
        }

        let beatmap_ptr = read_beatmap_ptr(handle, addrs);
        let live_beat_divisor = if status == OSU_STATE_EDIT { editor_win::read_live_beat_divisor(handle, editor_slots, beatmap_ptr) } else { None };
        let (artist, title, version, beatmap_file) = if beatmap_ptr >= 0x10000 {
            let artist = read_u32(handle, beatmap_ptr + 0x18).and_then(|p| read_csharp_string(handle, p));
            let title = read_u32(handle, beatmap_ptr + 0x24).and_then(|p| read_csharp_string(handle, p));
            let folder = read_u32(handle, beatmap_ptr + 0x78).and_then(|p| read_csharp_string(handle, p));
            let filename = read_u32(handle, beatmap_ptr + 0x90).and_then(|p| read_csharp_string(handle, p));
            let version = read_u32(handle, beatmap_ptr + 0xac).and_then(|p| read_csharp_string(handle, p));
            let rel = match (folder, filename) {
                (Some(f), Some(n)) if !f.trim().is_empty() && !n.trim().is_empty() => Some(format!("{}\\{}", f.trim(), n.trim())),
                (_, Some(n)) if !n.trim().is_empty() => Some(n.trim().to_owned()),
                _ => None,
            };
            (artist, title, version, rel)
        } else {
            (None, None, None, None)
        };

        let songs_str = cached_songs.as_ref().map(|p| p.to_string_lossy().into_owned());
        let mut snap = TosuSnapshot {
            client: TosuClientKind::Stable,
            in_editor: status == OSU_STATE_EDIT,
            state_number: Some(status),
            state_name: Some(if status == OSU_STATE_EDIT { "edit".into() } else { format!("state_{status}") }),
            game_folder: Some(game_dir.to_string_lossy().into_owned()),
            songs_folder: songs_str.clone(),
            beatmap_file: beatmap_file.clone(),
            live_time_ms: live_ms,
            artist,
            title,
            version,
            resolved_path: None,
            resolved_osu_exe: Some(exe_path.to_path_buf()),
            live_beat_divisor,
        };
        if let Some((cs, cb, cp)) = cached_path.as_ref()
            && *cs == songs_str
            && *cb == beatmap_file
        {
            snap.resolved_path = cp.clone();
        } else {
            let resolved = snap.resolved_beatmap_path();
            *cached_path = Some((songs_str, beatmap_file, resolved.clone()));
            snap.resolved_path = resolved;
        }
        Some(snap)
    }

    pub(super) fn run_loop(stop: Arc<AtomicBool>, reprime_live_editor: Arc<AtomicBool>, tx: mpsc::SyncSender<DirectEvent>, wake: Option<WakeCallback>) {
        const MAX_TOTAL_SCAN_ATTEMPTS: u32 = 6;
        let mut reported_lazer = false;
        while !stop.load(Ordering::Acquire) {
            match find_osu_process() {
                FoundOsu::None => {
                    if reported_lazer {
                        reported_lazer = false;
                        send_control(&tx, wake.as_ref(), &stop, DirectEvent::Detached);
                    }
                    sleep_interruptible(DISCOVER_INTERVAL, &stop);
                }
                FoundOsu::LazerOnly => {
                    if !reported_lazer {
                        reported_lazer = true;
                        send_control(&tx, wake.as_ref(), &stop, DirectEvent::LazerDetected);
                    }
                    sleep_interruptible(DISCOVER_INTERVAL, &stop);
                }
                FoundOsu::Stable { handle, exe_path } => {
                    reported_lazer = false;
                    let mut attempts = 0u32;
                    let mut resolved = None;
                    while !stop.load(Ordering::Acquire) && is_process_alive(handle.0) && attempts < MAX_TOTAL_SCAN_ATTEMPTS {
                        if let Some(addrs) = scan_signatures(handle.0, &stop) {
                            resolved = Some(addrs);
                            break;
                        }
                        attempts = attempts.saturating_add(1);
                        if attempts == MAX_JIT_RETRIES_BEFORE_FALLBACK {
                            send_control(&tx, wake.as_ref(), &stop, DirectEvent::SignaturesMissing);
                        }
                        let backoff = match attempts {
                            1..=3 => JIT_RETRY_INTERVAL,
                            4 => Duration::from_secs(3),
                            5 => Duration::from_secs(6),
                            _ => Duration::from_secs(15),
                        };
                        sleep_interruptible(backoff, &stop);
                    }
                    let Some(addrs) = resolved else {
                        // Signatures did not match after backoff; park quietly until osu!.exe exits
                        // so `tosu` fallback runs with zero continuous memory-scan churn.
                        while !stop.load(Ordering::Acquire) && is_process_alive(handle.0) {
                            sleep_interruptible(Duration::from_secs(2), &stop);
                        }
                        continue;
                    };

                    send_control(&tx, wake.as_ref(), &stop, DirectEvent::Attached);
                    let mut cached_songs = None;
                    let mut cached_path: ResolvedPathCache = None;
                    let mut last_snap_at: Option<Instant> = None;
                    let mut last_snap_key: Option<(Option<i32>, Option<String>, Option<u32>)> = None;
                    let mut last_time_ms: Option<i32> = None;
                    let mut last_change_at: Option<Instant> = None;
                    let mut sent_stationary_pause_tick = false;
                    let mut consecutive_errors = 0u32;
                    let mut editor_slots = editor_win::EditorMemSlots::default();
                    let mut editor_slot_attempts = 0u32;
                    let mut last_editor_slot_scan: Option<Instant> = None;
                    let mut last_live_objects_at: Option<Instant> = None;
                    let mut adaptive_live_objects_interval = LIVE_OBJECTS_REFRESH;
                    let mut last_beatmap_ptr: usize = 0;
                    let mut last_beatmap_key: Option<String> = None;
                    let mut live_tracker = LiveEditorTracker::new();
                    // Keep the existing quiet period for expensive editor scans.
                    let scan_hold = Duration::from_nanos(PAUSE_HYSTERESIS_NS as u64 + 15_000_000);

                    while !stop.load(Ordering::Acquire) && is_process_alive(handle.0) {
                        let now = Instant::now();
                        let Some(status) = read_status(handle.0, &addrs) else {
                            consecutive_errors += 1;
                            if consecutive_errors >= 12 {
                                break;
                            }
                            thread::sleep(POLL_PERIOD);
                            continue;
                        };
                        if status == OSU_STATE_EXIT {
                            break;
                        }
                        if let Some(time_ms) = read_play_time_ms(handle.0, &addrs) {
                            consecutive_errors = 0;
                            if last_time_ms != Some(time_ms) {
                                last_time_ms = Some(time_ms);
                                last_change_at = Some(now);
                                sent_stationary_pause_tick = false;
                                if status == OSU_STATE_EDIT {
                                    send_tick(&tx, wake.as_ref(), DirectEvent::PreciseTick { current_time_ms: f64::from(time_ms), received_at: now });
                                }
                            } else if status == OSU_STATE_EDIT
                                && !sent_stationary_pause_tick
                                && last_change_at.is_some_and(|t| now.duration_since(t) >= STATIONARY_HOLD)
                            {
                                // Emit one stationary confirmation tick after PAUSE_HYSTERESIS_NS,
                                // then stay silent while paused so idle CPU/GPU stays calm.
                                sent_stationary_pause_tick = true;
                                send_tick(&tx, wake.as_ref(), DirectEvent::PreciseTick { current_time_ms: f64::from(time_ms), received_at: now });
                            }
                        } else {
                            consecutive_errors += 1;
                            if consecutive_errors >= 12 {
                                break;
                            }
                        }

                        let is_actively_playing = status == OSU_STATE_EDIT && last_change_at.is_some_and(|t| now.duration_since(t) < scan_hold);
                        let bm_ptr_now = if status == OSU_STATE_EDIT { read_beatmap_ptr(handle.0, &addrs) } else { 0 };
                        let bm_ptr_changed = bm_ptr_now >= 0x10000 && bm_ptr_now != last_beatmap_ptr;
                        if bm_ptr_changed {
                            live_tracker.reset();
                            last_live_objects_at = None;
                        }
                        if reprime_live_editor.swap(false, Ordering::AcqRel) {
                            live_tracker.reset();
                            last_live_objects_at = None;
                        }

                        let snap_due = last_snap_at.is_none_or(|t| t.elapsed() >= SNAPSHOT_REFRESH);
                        let status_changed = last_snap_key.as_ref().is_none_or(|(s, _, _)| *s != Some(status));
                        if status != OSU_STATE_EDIT {
                            live_tracker.reset();
                            last_live_objects_at = None;
                            last_beatmap_ptr = 0;
                        } else if !editor_slots.is_complete()
                            && !is_actively_playing
                            && bm_ptr_now >= 0x10000
                            && editor_slot_attempts < MAX_EDITOR_SLOT_RETRIES
                            && last_editor_slot_scan.is_none_or(|t| t.elapsed() >= EDITOR_SLOT_RETRY_INTERVAL)
                        {
                            editor_slots = editor_win::scan_editor_slots(handle.0, bm_ptr_now, editor_slots, &stop);
                            editor_slot_attempts = editor_slot_attempts.saturating_add(1);
                            last_editor_slot_scan = Some(now);
                        }

                        let effective_objects_interval =
                            if is_actively_playing { adaptive_live_objects_interval.max(Duration::from_millis(250)) } else { adaptive_live_objects_interval };
                        let live_objects_due = status == OSU_STATE_EDIT
                            && bm_ptr_now >= 0x10000
                            && editor_slots.hom_static_slot.is_some()
                            && last_live_objects_at.is_none_or(|t| t.elapsed() >= effective_objects_interval);
                        let divisor_changed = live_objects_due && editor_slots.editor_static_slot.is_some() && {
                            let div = editor_win::read_live_beat_divisor(handle.0, &editor_slots, bm_ptr_now);
                            div.is_some() && last_snap_key.as_ref().is_none_or(|(_, _, d)| *d != div)
                        };

                        if snap_due || status_changed || bm_ptr_changed || divisor_changed {
                            last_snap_at = Some(now);
                            if let Some(snap) = read_snapshot(handle.0, &addrs, &editor_slots, &exe_path, &mut cached_songs, &mut cached_path) {
                                if bm_ptr_now >= 0x10000 && read_beatmap_ptr(handle.0, &addrs) == bm_ptr_now {
                                    last_beatmap_ptr = bm_ptr_now;
                                    last_beatmap_key = snap.beatmap_file.clone();
                                } else if status != OSU_STATE_EDIT {
                                    last_beatmap_ptr = 0;
                                    last_beatmap_key = snap.beatmap_file.clone();
                                }
                                let key = (snap.state_number, snap.beatmap_file.clone(), snap.live_beat_divisor);
                                let key_changed = last_snap_key.as_ref() != Some(&key);
                                if key_changed || status == OSU_STATE_EDIT {
                                    last_snap_key = Some(key);
                                    let ev = DirectEvent::Snapshot { snapshot: Box::new(snap), received_at: now };
                                    if key_changed {
                                        send_control(&tx, wake.as_ref(), &stop, ev);
                                    } else {
                                        send_tick(&tx, wake.as_ref(), ev);
                                    }
                                }
                            }
                        }

                        if live_objects_due
                            && bm_ptr_now == last_beatmap_ptr
                            && let Some(bm_key) = last_beatmap_key.as_deref()
                        {
                            last_live_objects_at = Some(now);
                            let scan_started = Instant::now();
                            let objects = editor_win::read_live_hit_objects(handle.0, &editor_slots, bm_ptr_now);
                            let scan_elapsed = scan_started.elapsed();
                            adaptive_live_objects_interval = if scan_elapsed > Duration::from_millis(15) {
                                scan_elapsed.saturating_mul(6).clamp(LIVE_OBJECTS_REFRESH, Duration::from_millis(400))
                            } else {
                                LIVE_OBJECTS_REFRESH
                            };
                            if let Some(objects) = objects
                                && read_beatmap_ptr(handle.0, &addrs) == bm_ptr_now
                                && !reprime_live_editor.load(Ordering::Acquire)
                            {
                                let diff = live_tracker.ingest(bm_key, objects);
                                if !diff.is_empty() {
                                    send_control(&tx, wake.as_ref(), &stop, DirectEvent::LiveEditorDiff { diff: Box::new(diff), received_at: now });
                                }
                            }
                        }
                        thread::sleep(POLL_PERIOD);
                    }
                    send_control(&tx, wake.as_ref(), &stop, DirectEvent::Detached);
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn restart_latency_confirms_at_first_poll_after_pause_threshold() {
            let threshold = Duration::from_nanos(PAUSE_HYSTERESIS_NS as u64);
            for ms in [5, 6, 8, 9, 10, 12, 16, 20, 33] {
                let step = Duration::from_millis(ms);
                let mut at = Duration::ZERO;
                while at < STATIONARY_HOLD {
                    at += step;
                }
                assert!(at > threshold && at - step <= threshold, "poll={step:?}, confirmation={at:?}");
            }
        }

        #[test]
        fn read_bytes_rejects_addresses_outside_wow64() {
            // The current-process pseudo-handle lets a missing guard read real local data.
            let mut dst = [0; 4];
            assert_eq!(read_bytes(-1, 0xffff, &mut dst), 0);
            assert_eq!(read_bytes(-1, WOW64_MAX_ADDR - 1, &mut dst), 0);
            #[cfg(target_pointer_width = "64")]
            {
                static SOURCE: [u8; 4] = *b"test";
                let addr = SOURCE.as_ptr() as usize;
                let addr = addr.max(WOW64_MAX_ADDR + 1);
                assert_eq!(read_bytes(-1, addr, &mut dst), 0);
            }
            assert_eq!(dst, [0; 4]);
        }

        #[test]
        fn memory_basic_information_matches_win32_abi_size() {
            let expected = if cfg!(target_pointer_width = "64") { 48 } else { 28 };
            assert_eq!(core::mem::size_of::<MemoryBasicInformation>(), expected);
        }

        #[test]
        fn process_entry_32w_matches_win32_abi_size() {
            let expected = if cfg!(target_pointer_width = "64") { 568 } else { 556 };
            assert_eq!(core::mem::size_of::<ProcessEntry32W>(), expected);
        }

        /// Live read-only diagnostic against a currently running 32-bit `osu!stable` Editor.
        /// Run manually via `cargo test -p dawsu-live-sync live_probe_running_osu_stable_readonly -- --ignored --nocapture`.
        #[test]
        #[ignore]
        fn live_probe_running_osu_stable_readonly() {
            use crate::editor_mem::LiveEditorTracker;
            use crate::editor_mem::win as editor_win;

            let FoundOsu::Stable { handle, exe_path } = find_osu_process() else {
                panic!("osu!stable is not currently running");
            };
            let stop = AtomicBool::new(false);
            let t0 = Instant::now();
            let addrs = scan_signatures(handle.0, &stop).expect("Stage 2A AOB signatures must resolve on live osu!stable");
            let stage2a_ms = t0.elapsed().as_secs_f64() * 1000.0;

            let status = read_status(handle.0, &addrs).expect("status");
            let time_ms = read_play_time_ms(handle.0, &addrs).expect("playTime");
            let bm_ptr = read_beatmap_ptr(handle.0, &addrs);
            let t1 = Instant::now();
            let slots = editor_win::scan_editor_slots(handle.0, bm_ptr, editor_win::EditorMemSlots::default(), &stop);
            let stage2b_scan_ms = t1.elapsed().as_secs_f64() * 1000.0;

            let mut cached_songs = None;
            let mut cached_path = None;
            let snap = read_snapshot(handle.0, &addrs, &slots, &exe_path, &mut cached_songs, &mut cached_path).expect("snapshot");
            println!(
                "LIVE_PROBE_ATTACH: stage2a_scan_ms={stage2a_ms:.2} stage2b_scan_ms={stage2b_scan_ms:.2} status={status} time_ms={time_ms} bm_ptr=0x{bm_ptr:X} hom_slot={:?} ed_slot={:?} beat_divisor={:?} map={:?}",
                slots.hom_static_slot.map(|a| format!("0x{a:X}")),
                slots.editor_static_slot.map(|a| format!("0x{a:X}")),
                snap.live_beat_divisor,
                snap.beatmap_file,
            );
            assert_eq!(status, OSU_STATE_EDIT, "osu!stable must be in Editor (status=1)");
            assert!(slots.hom_static_slot.is_some(), "HitObjectManager static slot must resolve");
            assert!(slots.editor_static_slot.is_some(), "Editor.Instance static slot must resolve");
            assert!(snap.live_beat_divisor.is_some(), "live BeatDivisor must resolve");

            // Measure 30 consecutive read_live_hit_objects scans (~2.4s) + 120 Hz tick cadence.
            let mut tracker = LiveEditorTracker::new();
            let bm_key = snap.beatmap_file.as_deref().unwrap_or("unknown");
            let mut scan_times_ms = Vec::with_capacity(30);
            let mut obj_count = 0usize;
            let mut torn_reads = 0usize;
            let mut spurious_diffs = 0usize;
            let mut selected_count = 0usize;
            for i in 0..30 {
                let s0 = Instant::now();
                match editor_win::read_live_hit_objects(handle.0, &slots, bm_ptr) {
                    Some(objs) => {
                        let dt = s0.elapsed().as_secs_f64() * 1000.0;
                        scan_times_ms.push(dt);
                        obj_count = objs.len();
                        selected_count = objs.iter().filter(|o| o.selected).count();
                        let diff = tracker.ingest(bm_key, objs);
                        if i > 0 && !diff.is_empty() {
                            spurious_diffs += 1;
                        }
                    }
                    None => torn_reads += 1,
                }
                thread::sleep(Duration::from_millis(80));
            }
            assert!(!scan_times_ms.is_empty(), "expected successful object scans, torn_reads={torn_reads}/30");
            scan_times_ms.sort_by(f64::total_cmp);
            let p50 = scan_times_ms[scan_times_ms.len() / 2];
            let p95 = scan_times_ms[(scan_times_ms.len() * 95) / 100];
            let max = *scan_times_ms.last().unwrap_or(&0.0);

            // Also measure 100 fast playTime polls (~800ms @ 8ms).
            let mut tick_read_us = Vec::with_capacity(100);
            for _ in 0..100 {
                let r0 = Instant::now();
                let _ = read_play_time_ms(handle.0, &addrs).expect("playTime");
                tick_read_us.push(r0.elapsed().as_secs_f64() * 1_000_000.0);
                thread::sleep(POLL_PERIOD);
            }
            tick_read_us.sort_by(f64::total_cmp);
            let tick_p50_us = tick_read_us[tick_read_us.len() / 2];
            let tick_p95_us = tick_read_us[(tick_read_us.len() * 95) / 100];

            println!(
                "LIVE_PROBE_PERF: objects={obj_count} selected={selected_count} torn_reads={torn_reads}/30 spurious_diffs={spurious_diffs}/29 obj_scan_ms(p50={p50:.2}, p95={p95:.2}, max={max:.2}) playTime_read_us(p50={tick_p50_us:.1}, p95={tick_p95_us:.1})"
            );
            assert!(obj_count > 0);
            assert_eq!(torn_reads, 0, "expected zero torn reads during idle scans");
            assert_eq!(spurious_diffs, 0, "expected zero spurious diffs during idle scans");
        }
    }
}
