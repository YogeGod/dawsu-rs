//! Stage 2B read-only `osu!stable` editor object, selection, and Beat Snap Divisor reader.
//!
//! Strictly Bancho-safe: uses only `ReadProcessMemory` on an already-opened read-only
//! (`PROCESS_VM_READ | PROCESS_QUERY_INFORMATION`) 32-bit `osu!.exe` handle, gated on live
//! runtime pointer invariants (`*(HOM + 0x30) == Beatmap`, `*(Editor + 0x1C) == HOM`, and
//! per-object `*(HitObject + 0x48) == HOM`) so GC compaction or future `osu!stable` updates
//! degrade safely without emitting corrupt data.

use std::collections::HashMap;

/// Supported `osu!stable` editor Beat Snap Divisor values.
pub const OSU_BEAT_DIVISORS: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];

/// Structural hit-object kind decoded from `osu!stable`'s `HitObject.Type` bitmask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiveObjectKind {
    Circle,
    Slider,
    Spinner,
}

/// Per-edge hitsound state on a slider (`head`, `repeats`, `tail`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveEdgeSound {
    /// Bitmask: bit 1 (2) = Whistle, bit 2 (4) = Finish, bit 3 (8) = Clap.
    pub sound_type: i32,
    /// `0` = Auto, `1` = Normal, `2` = Soft, `3` = Drum.
    pub sample_set: i32,
    /// `0` = Auto, `1` = Normal, `2` = Soft, `3` = Drum.
    pub addition_set: i32,
}

/// Read-only snapshot of one in-memory `HitObject` inside `osu!stable`'s editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveHitObject {
    pub start_time_ms: i32,
    pub end_time_ms: i32,
    pub kind: LiveObjectKind,
    /// Bitmask: bit 1 (2) = Whistle, bit 2 (4) = Finish, bit 3 (8) = Clap.
    pub sound_type: i32,
    /// `0` = Auto, `1` = Normal, `2` = Soft, `3` = Drum.
    pub sample_set: i32,
    /// `0` = Auto, `1` = Normal, `2` = Soft, `3` = Drum.
    pub addition_set: i32,
    pub selected: bool,
    /// Per-edge sounds (`segment_count + 1` entries) for sliders; empty for circles and spinners.
    pub edge_sounds: Vec<LiveEdgeSound>,
}

/// Compact delta emitted when one `HitObject`'s live unsaved hitsounds change in `osu!stable`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveObjectHitsoundDelta {
    pub start_time_ms: i32,
    pub end_time_ms: i32,
    pub kind: LiveObjectKind,
    pub sound_type: i32,
    pub sample_set: i32,
    pub addition_set: i32,
    pub edge_sounds: Vec<LiveEdgeSound>,
}

/// Selected objects in `osu!stable`'s editor, sorted in time order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveSelectionSnapshot {
    pub selected: Vec<(i32, LiveObjectKind)>,
}

/// Incremental diff emitted by [`LiveEditorTracker`] when live unsaved hitsounds or selections change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveEditorDiff {
    /// Beatmap identifier (`TosuSnapshot::beatmap_file`) that produced this diff, used to reject
    /// stale cross-map diffs during rapid difficulty switches.
    pub beatmap_file: String,
    pub hitsound_deltas: Vec<LiveObjectHitsoundDelta>,
    pub selection_changed: Option<LiveSelectionSnapshot>,
}

impl LiveEditorDiff {
    pub fn is_empty(&self) -> bool {
        self.hitsound_deltas.is_empty() && self.selection_changed.is_none()
    }
}

/// Stateful diff tracker comparing consecutive read-only `HitObject[]` snapshots for one beatmap.
///
/// The first snapshot for a beatmap primes the baseline without emitting spurious hitsound edits;
/// every subsequent change emits minimal [`LiveObjectHitsoundDelta`] and selection transitions.
#[derive(Debug, Default)]
pub struct LiveEditorTracker {
    beatmap_key: Option<String>,
    prev_objects: Vec<LiveHitObject>,
    prev_selected: Vec<(i32, LiveObjectKind)>,
    primed: bool,
}

impl LiveEditorTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.beatmap_key = None;
        self.prev_objects.clear();
        self.prev_selected.clear();
        self.primed = false;
    }

    pub fn ingest(&mut self, beatmap_key: &str, objects: Vec<LiveHitObject>) -> LiveEditorDiff {
        let mut cur_selected: Vec<(i32, LiveObjectKind)> = objects.iter().filter(|o| o.selected).map(|o| (o.start_time_ms, o.kind)).collect();
        cur_selected.sort_by_key(|&(t, k)| (t, kind_order(k)));

        if !self.primed || self.beatmap_key.as_deref() != Some(beatmap_key) {
            self.beatmap_key = Some(beatmap_key.to_owned());
            self.prev_objects = objects;
            self.prev_selected = cur_selected;
            self.primed = true;
            return LiveEditorDiff { beatmap_file: beatmap_key.to_owned(), ..LiveEditorDiff::default() };
        }

        let mut deltas = Vec::new();
        let fast_aligned = self.prev_objects.len() == objects.len()
            && self.prev_objects.iter().zip(&objects).all(|(a, b)| a.start_time_ms == b.start_time_ms && a.kind == b.kind);

        if fast_aligned {
            for (prev, cur) in self.prev_objects.iter().zip(&objects) {
                if hitsound_fields_differ(prev, cur) {
                    deltas.push(delta_from(cur));
                }
            }
        } else {
            // Map count changed (object added/deleted/moved without saving): match uniquely keyed
            // `(start_time_ms, kind)` entries so edits on existing objects still stream cleanly.
            let mut prev_by_key: HashMap<(i32, LiveObjectKind), Option<usize>> = HashMap::with_capacity(self.prev_objects.len());
            for (idx, obj) in self.prev_objects.iter().enumerate() {
                prev_by_key.entry((obj.start_time_ms, obj.kind)).and_modify(|slot| *slot = None).or_insert(Some(idx));
            }
            for cur in &objects {
                if let Some(Some(prev_idx)) = prev_by_key.get(&(cur.start_time_ms, cur.kind))
                    && hitsound_fields_differ(&self.prev_objects[*prev_idx], cur)
                {
                    deltas.push(delta_from(cur));
                }
            }
        }

        let selection_changed = if cur_selected != self.prev_selected {
            self.prev_selected = cur_selected.clone();
            Some(LiveSelectionSnapshot { selected: cur_selected })
        } else {
            None
        };

        self.prev_objects = objects;
        LiveEditorDiff { beatmap_file: beatmap_key.to_owned(), hitsound_deltas: deltas, selection_changed }
    }
}

fn hitsound_fields_differ(a: &LiveHitObject, b: &LiveHitObject) -> bool {
    a.sound_type != b.sound_type || a.sample_set != b.sample_set || a.addition_set != b.addition_set || a.edge_sounds != b.edge_sounds
}

fn delta_from(obj: &LiveHitObject) -> LiveObjectHitsoundDelta {
    LiveObjectHitsoundDelta {
        start_time_ms: obj.start_time_ms,
        end_time_ms: obj.end_time_ms,
        kind: obj.kind,
        sound_type: obj.sound_type,
        sample_set: obj.sample_set,
        addition_set: obj.addition_set,
        edge_sounds: obj.edge_sounds.clone(),
    }
}

fn kind_order(kind: LiveObjectKind) -> u8 {
    match kind {
        LiveObjectKind::Circle => 0,
        LiveObjectKind::Slider => 1,
        LiveObjectKind::Spinner => 2,
    }
}

/// Validates a raw `osu!stable` Beat Snap Divisor integer against the 8 supported divisors.
pub fn valid_osu_beat_divisor(raw: i32) -> Option<u32> {
    let div = u32::try_from(raw).ok()?;
    OSU_BEAT_DIVISORS.contains(&div).then_some(div)
}

/// Validates a raw `osu!stable` `SampleSet` integer without turning corrupted GC garbage into `Drum`.
///
/// Accepts `0..=3` directly (`Auto`/`Normal`/`Soft`/`Drum`), maps small legacy out-of-range enum
/// values (`4..=15`) to `1` (`Normal`), and rejects anything else as a torn/corrupt read.
pub fn validate_osu_sample_set(raw: i32) -> Option<i32> {
    match raw {
        0..=3 => Some(raw),
        4..=15 => Some(1),
        _ => None,
    }
}

#[cfg(windows)]
pub(crate) mod win {
    use super::{LiveEdgeSound, LiveHitObject, LiveObjectKind, valid_osu_beat_divisor, validate_osu_sample_set};
    use crate::aob::{AobPattern, scan_chunked_region};
    use std::sync::atomic::{AtomicBool, Ordering};

    const WOW64_MAX_ADDR: usize = u32::MAX as usize;
    const CHUNK_BYTES: usize = 1024 * 1024;
    const MAX_REGION_BYTES: usize = 64 * 1024 * 1024;
    const MAX_TOTAL_SCAN_BYTES: usize = 512 * 1024 * 1024;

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

    const MAX_LIVE_OBJECTS: usize = 30_000;
    const MAX_LIVE_ARRAY_LEN: usize = 60_000;
    const MAX_SLIDER_EDGES: usize = 513;
    const HIT_OBJECT_BASE_READ_LEN: usize = 0x88;
    const SLIDER_EDGE_PTRS_OFFSET: usize = 0xE0;
    const SLIDER_EDGE_PTRS_LEN: usize = 12;

    // Verified read-only offsets for 32-bit osu!stable (`HitObjectManager`, `Editor`, `HitObject`).
    const OFF_HOM_BEATMAP: usize = 0x30;
    const OFF_HOM_OBJECTS_LIST: usize = 0x48;
    const OFF_LIST_ITEMS: usize = 0x04;
    const OFF_LIST_SIZE: usize = 0x0C;
    const OFF_ARRAY_LEN: usize = 0x04;
    const OFF_ARRAY_DATA: usize = 0x08;

    const OFF_EDITOR_HOM: usize = 0x1C;
    const OFF_EDITOR_BEAT_DIVISOR: usize = 0xAC;

    const OFF_OBJ_START_TIME: usize = 0x10;
    const OFF_OBJ_END_TIME: usize = 0x14;
    const OFF_OBJ_TYPE: usize = 0x18;
    const OFF_OBJ_SOUND_TYPE: usize = 0x1C;
    const OFF_OBJ_SEGMENT_COUNT: usize = 0x20;
    const OFF_OBJ_HOM_BACKPTR: usize = 0x48;
    const OFF_OBJ_SAMPLE_SET: usize = 0x70;
    const OFF_OBJ_ADDITION_SET: usize = 0x74;
    const OFF_OBJ_SELECTED: usize = 0x85;
    const OFF_OBJ_EDGE_SOUNDS: usize = 0xE0;
    const OFF_OBJ_EDGE_SAMPLE_SETS: usize = 0xE4;
    const OFF_OBJ_EDGE_ADDITION_SETS: usize = 0xE8;

    #[repr(C)]
    #[derive(Default)]
    struct MemoryBasicInformation {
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
        fn VirtualQueryEx(h_process: isize, lp_address: *const core::ffi::c_void, lp_buffer: *mut MemoryBasicInformation, dw_length: usize) -> usize;
        fn ReadProcessMemory(
            h_process: isize,
            lp_base_address: *const core::ffi::c_void,
            lp_buffer: *mut core::ffi::c_void,
            n_size: usize,
            lp_number_of_bytes_read: *mut usize,
        ) -> i32;
    }

    /// Optional Stage 2B static pointer slots discovered in JIT executable regions.
    #[derive(Debug, Clone, Copy, Default)]
    pub(crate) struct EditorMemSlots {
        /// Address of the static `HitObjectManager` pointer slot (`*slot -> HitObjectManager`).
        pub(crate) hom_static_slot: Option<usize>,
        /// Address of the static `Editor.Instance` pointer slot (`*slot -> Editor`).
        pub(crate) editor_static_slot: Option<usize>,
    }

    impl EditorMemSlots {
        pub(crate) fn is_complete(&self) -> bool {
            self.hom_static_slot.is_some() && self.editor_static_slot.is_some()
        }
    }

    /// Checked 32-bit remote pointer addition that never wraps or overflows on 32-bit or 64-bit hosts.
    fn ptr_add(base: u32, off: usize) -> Option<usize> {
        if (base as usize) < 0x10000 {
            return None;
        }
        let off32 = u32::try_from(off).ok()?;
        base.checked_add(off32).map(|a| a as usize)
    }

    fn read_bytes(handle: isize, addr: usize, dst: &mut [u8]) -> usize {
        if addr < 0x10000 || dst.is_empty() || addr > WOW64_MAX_ADDR {
            return 0;
        }
        if addr.checked_add(dst.len()).is_none_or(|end| end.saturating_sub(1) > WOW64_MAX_ADDR) {
            return 0;
        }
        let mut got: usize = 0;
        // SAFETY: `handle` is opened read-only (`PROCESS_VM_READ`); `dst` is valid writable memory.
        let ok = unsafe { ReadProcessMemory(handle, addr as *const core::ffi::c_void, dst.as_mut_ptr().cast(), dst.len(), &mut got) };
        if ok != 0 { got } else { 0 }
    }

    fn read_u32(handle: isize, addr: usize) -> Option<u32> {
        let mut buf = [0u8; 4];
        (read_bytes(handle, addr, &mut buf) == 4).then(|| u32::from_le_bytes(buf))
    }

    fn read_i32(handle: isize, addr: usize) -> Option<i32> {
        read_u32(handle, addr).map(|v| v as i32)
    }

    fn read_i32_le(buf: &[u8], off: usize) -> i32 {
        i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
    }

    fn read_u32_le(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
    }

    fn verify_editor_slot(handle: isize, ed_slot: usize, hom_slot: Option<usize>) -> bool {
        let Some(hom_slot) = hom_slot else {
            return false;
        };
        let Some(hom) = read_u32(handle, hom_slot) else {
            return false;
        };
        let Some(ed) = read_u32(handle, ed_slot) else {
            return false;
        };
        let Some(ed_hom_addr) = ptr_add(ed, OFF_EDITOR_HOM) else {
            return false;
        };
        (hom as usize) >= 0x10000 && read_u32(handle, ed_hom_addr) == Some(hom)
    }

    /// Scans executable JIT pages for the optional Stage 2B `HitObjectManager` and `Editor.Instance`
    /// static slots, requiring live pointer verification against `beatmap_ptr` (`>= 0x10000`).
    pub(crate) fn scan_editor_slots(handle: isize, beatmap_ptr: usize, existing: EditorMemSlots, stop: &AtomicBool) -> EditorMemSlots {
        if existing.is_complete() || beatmap_ptr < 0x10000 {
            return existing;
        }
        let Some(p_hom) = AobPattern::parse("83 3D ?? ?? ?? ?? 00 74 09 83 3D ?? ?? ?? ?? 00 75 07 8D 65 F8 5E 5F 5D C3") else {
            return existing;
        };
        let Some(p_ed_primary) = AobPattern::parse("83 3D ?? ?? ?? ?? 01 75 61 8B 15 ?? ?? ?? ?? 85 D2 74 16 81 3A") else {
            return existing;
        };
        let Some(p_ed_alt) = AobPattern::parse("A1 ?? ?? ?? ?? 83 78 70 00 74 0B 8B 48 70 8B 01 8B 40 34 FF 50 0C") else {
            return existing;
        };
        let max_pat = [p_hom.len(), p_ed_primary.len(), p_ed_alt.len()].into_iter().max().unwrap_or(25);

        let mut slots = existing;
        let mut ed_primary_candidates: Vec<usize> = Vec::new();
        let mut ed_alt_candidates: Vec<usize> = Vec::new();
        let mut addr = 0usize;
        let mut total_scanned = 0usize;
        let mut scratch = Vec::new();
        let mut mbi = MemoryBasicInformation::default();
        let mbi_size = core::mem::size_of::<MemoryBasicInformation>();

        while addr < WOW64_MAX_ADDR && total_scanned < MAX_TOTAL_SCAN_BYTES && !stop.load(Ordering::Acquire) {
            // SAFETY: `handle` has `PROCESS_QUERY_INFORMATION`; `mbi` is sized to `mbi_size`.
            let ret = unsafe { VirtualQueryEx(handle, addr as *const core::ffi::c_void, &mut mbi, mbi_size) };
            if ret == 0 || mbi.region_size == 0 {
                break;
            }
            let Some(next) = mbi.base_address.checked_add(mbi.region_size) else {
                break;
            };
            if next <= addr {
                break;
            }

            let readable_exec = mbi.state == MEM_COMMIT && (mbi.protect & EXEC_MASK) != 0 && (mbi.protect & BLOCKED_MASK) == 0;
            if readable_exec && mbi.region_size <= MAX_REGION_BYTES {
                let remaining = MAX_TOTAL_SCAN_BYTES.saturating_sub(total_scanned);
                let scan_len = mbi.region_size.min(remaining);
                total_scanned = total_scanned.saturating_add(scan_len);
                scan_chunked_region(
                    mbi.base_address,
                    scan_len,
                    CHUNK_BYTES,
                    max_pat.saturating_sub(1),
                    &mut scratch,
                    |a, dst| read_bytes(handle, a, dst),
                    |chunk_addr, chunk| {
                        if slots.hom_static_slot.is_none() {
                            p_hom.find_all(chunk, |rel| {
                                let Some(slot_addr) = chunk_addr.checked_add(rel).and_then(|c| c.checked_add(11)) else {
                                    return false;
                                };
                                if let Some(slot) = read_u32(handle, slot_addr).filter(|&p| p >= 0x10000)
                                    && let Some(hom) = read_u32(handle, slot as usize)
                                    && let Some(hom_bm_addr) = ptr_add(hom, OFF_HOM_BEATMAP)
                                    && read_u32(handle, hom_bm_addr).is_some_and(|b| b as usize == beatmap_ptr)
                                {
                                    slots.hom_static_slot = Some(slot as usize);
                                    return true;
                                }
                                false
                            });
                        }
                        if slots.editor_static_slot.is_none() {
                            p_ed_primary.find_all(chunk, |rel| {
                                let Some(slot_addr) = chunk_addr.checked_add(rel).and_then(|c| c.checked_add(11)) else {
                                    return false;
                                };
                                if let Some(slot) = read_u32(handle, slot_addr).filter(|&p| p >= 0x10000) {
                                    let s = slot as usize;
                                    if verify_editor_slot(handle, s, slots.hom_static_slot) {
                                        slots.editor_static_slot = Some(s);
                                        return true;
                                    }
                                    if !ed_primary_candidates.contains(&s) && ed_primary_candidates.len() < 8 {
                                        ed_primary_candidates.push(s);
                                    }
                                }
                                false
                            });
                        }
                        if slots.editor_static_slot.is_none() {
                            p_ed_alt.find_all(chunk, |rel| {
                                let Some(slot_addr) = chunk_addr.checked_add(rel).and_then(|c| c.checked_add(1)) else {
                                    return false;
                                };
                                if let Some(slot) = read_u32(handle, slot_addr).filter(|&p| p >= 0x10000) {
                                    let s = slot as usize;
                                    if !ed_alt_candidates.contains(&s) && ed_alt_candidates.len() < 8 {
                                        ed_alt_candidates.push(s);
                                    }
                                }
                                false
                            });
                        }
                        slots.is_complete()
                    },
                );
                if slots.is_complete() {
                    break;
                }
            }
            addr = next;
        }

        if slots.editor_static_slot.is_none() && slots.hom_static_slot.is_some() {
            for cand in ed_primary_candidates.into_iter().chain(ed_alt_candidates) {
                if verify_editor_slot(handle, cand, slots.hom_static_slot) {
                    slots.editor_static_slot = Some(cand);
                    break;
                }
            }
        }

        slots
    }

    /// Resolves and verifies the live `HitObjectManager` pointer against `beatmap_ptr`.
    fn verified_hom_ptr(handle: isize, slots: &EditorMemSlots, beatmap_ptr: usize) -> Option<u32> {
        if beatmap_ptr < 0x10000 {
            return None;
        }
        let hom_slot = slots.hom_static_slot?;
        let hom_ptr = read_u32(handle, hom_slot)?;
        let hom_bm_addr = ptr_add(hom_ptr, OFF_HOM_BEATMAP)?;
        let hom_bm = read_u32(handle, hom_bm_addr)? as usize;
        (hom_bm == beatmap_ptr).then_some(hom_ptr)
    }

    /// Reads `osu!stable`'s live Beat Snap Divisor from `Editor + 0xAC` after confirming
    /// `*(Editor + 0x1C) == hom_ptr && *(hom_ptr + 0x30) == beatmap_ptr`.
    pub(crate) fn read_live_beat_divisor(handle: isize, slots: &EditorMemSlots, beatmap_ptr: usize) -> Option<u32> {
        let hom_ptr = verified_hom_ptr(handle, slots, beatmap_ptr)?;
        let ed_slot = slots.editor_static_slot?;
        let ed_ptr = read_u32(handle, ed_slot)?;
        let ed_hom_addr = ptr_add(ed_ptr, OFF_EDITOR_HOM)?;
        if read_u32(handle, ed_hom_addr) != Some(hom_ptr) {
            return None;
        }
        let div_addr = ptr_add(ed_ptr, OFF_EDITOR_BEAT_DIVISOR)?;
        let raw = read_i32(handle, div_addr)?;
        valid_osu_beat_divisor(raw)
    }

    fn read_int_list(handle: isize, list_ptr: u32, max_len: usize, raw_buf: &mut Vec<u8>) -> Option<Vec<i32>> {
        if (list_ptr as usize) < 0x10000 {
            return None;
        }
        let mut hdr = [0u8; 16];
        if read_bytes(handle, list_ptr as usize, &mut hdr) != 16 {
            return None;
        }
        let items_ptr = read_u32_le(&hdr, OFF_LIST_ITEMS);
        let size = read_i32_le(&hdr, OFF_LIST_SIZE);
        if (items_ptr as usize) < 0x10000 || size < 0 || (size as usize) > max_len {
            return None;
        }
        let count = size as usize;
        if count == 0 {
            return Some(Vec::new());
        }
        let arr_len_addr = ptr_add(items_ptr, OFF_ARRAY_LEN)?;
        let arr_len = read_i32(handle, arr_len_addr)?;
        if arr_len < size || (arr_len as usize) > max_len.saturating_mul(2).max(16) {
            return None;
        }
        let data_addr = ptr_add(items_ptr, OFF_ARRAY_DATA)?;
        let byte_len = count.checked_mul(4)?;
        raw_buf.resize(byte_len, 0);
        if read_bytes(handle, data_addr, raw_buf) != byte_len {
            return None;
        }
        let mut out = Vec::with_capacity(count);
        for &chunk in raw_buf.as_chunks::<4>().0 {
            out.push(i32::from_le_bytes(chunk));
        }
        Some(out)
    }

    /// Reads an optional `List<int>` on a slider: null (`0`) yields an empty `Vec`, while a non-null
    /// pointer MUST read cleanly and have length `0` or `expected` (failing on GC tears).
    fn read_optional_edge_list(handle: isize, list_ptr: u32, expected: usize, raw_buf: &mut Vec<u8>) -> Option<Vec<i32>> {
        if list_ptr == 0 {
            return Some(Vec::new());
        }
        let list = read_int_list(handle, list_ptr, MAX_SLIDER_EDGES, raw_buf)?;
        (list.is_empty() || list.len() == expected).then_some(list)
    }

    /// Reads the full live `HitObject[]` snapshot from `HitObjectManager + 0x48`.
    ///
    /// Returns `None` if any invariant fails (not in Editor, mismatched `Beatmap`, torn GC move,
    /// corrupt enum/bool field, or out-of-bounds array length) so callers retry cleanly next tick.
    pub(crate) fn read_live_hit_objects(handle: isize, slots: &EditorMemSlots, beatmap_ptr: usize) -> Option<Vec<LiveHitObject>> {
        let hom_ptr = verified_hom_ptr(handle, slots, beatmap_ptr)?;
        let list_field_addr = ptr_add(hom_ptr, OFF_HOM_OBJECTS_LIST)?;
        let list_ptr = read_u32(handle, list_field_addr)?;
        if (list_ptr as usize) < 0x10000 {
            return None;
        }
        let mut list_hdr = [0u8; 16];
        if read_bytes(handle, list_ptr as usize, &mut list_hdr) != 16 {
            return None;
        }
        let items_ptr = read_u32_le(&list_hdr, OFF_LIST_ITEMS);
        let size = read_i32_le(&list_hdr, OFF_LIST_SIZE);
        if (items_ptr as usize) < 0x10000 || size < 0 || (size as usize) > MAX_LIVE_OBJECTS {
            return None;
        }
        let count = size as usize;
        if count == 0 {
            return Some(Vec::new());
        }
        let arr_len_addr = ptr_add(items_ptr, OFF_ARRAY_LEN)?;
        let arr_len = read_i32(handle, arr_len_addr)?;
        if arr_len < size || (arr_len as usize) > MAX_LIVE_ARRAY_LEN {
            return None;
        }

        let ptr_data_addr = ptr_add(items_ptr, OFF_ARRAY_DATA)?;
        let ptr_bytes = count.checked_mul(4)?;
        let mut ptr_raw = vec![0u8; ptr_bytes];
        if read_bytes(handle, ptr_data_addr, &mut ptr_raw) != ptr_bytes {
            return None;
        }

        let mut out = Vec::with_capacity(count);
        let mut obj_buf = [0u8; HIT_OBJECT_BASE_READ_LEN];
        let mut edge_ptrs_buf = [0u8; SLIDER_EDGE_PTRS_LEN];
        let mut edge_buf = Vec::new();

        for &chunk in ptr_raw.as_chunks::<4>().0 {
            let obj_ptr = u32::from_le_bytes(chunk);
            if (obj_ptr as usize) < 0x10000 || read_bytes(handle, obj_ptr as usize, &mut obj_buf) != HIT_OBJECT_BASE_READ_LEN {
                return None;
            }
            // Per-object GC-compaction tear guard: every valid HitObject points back to `hom_ptr`.
            if read_u32_le(&obj_buf, OFF_OBJ_HOM_BACKPTR) != hom_ptr {
                return None;
            }
            let start_time_ms = read_i32_le(&obj_buf, OFF_OBJ_START_TIME);
            let end_time_ms = read_i32_le(&obj_buf, OFF_OBJ_END_TIME);
            let raw_type = read_i32_le(&obj_buf, OFF_OBJ_TYPE);
            if !(-100_000..=3_600_000).contains(&start_time_ms) || end_time_ms < start_time_ms.saturating_sub(10) {
                return None;
            }
            let kind = if (raw_type & 1) != 0 {
                LiveObjectKind::Circle
            } else if (raw_type & 2) != 0 {
                LiveObjectKind::Slider
            } else if (raw_type & 8) != 0 {
                LiveObjectKind::Spinner
            } else {
                continue;
            };

            let raw_selected = obj_buf[OFF_OBJ_SELECTED];
            if raw_selected > 1 {
                return None;
            }
            let selected = raw_selected != 0;
            let sound_type = read_i32_le(&obj_buf, OFF_OBJ_SOUND_TYPE) & 0x0E;
            let sample_set = validate_osu_sample_set(read_i32_le(&obj_buf, OFF_OBJ_SAMPLE_SET))?;
            let addition_set = validate_osu_sample_set(read_i32_le(&obj_buf, OFF_OBJ_ADDITION_SET))?;

            let edge_sounds = if kind == LiveObjectKind::Slider {
                let segs = read_i32_le(&obj_buf, OFF_OBJ_SEGMENT_COUNT);
                if !(1..=(MAX_SLIDER_EDGES as i32 - 1)).contains(&segs) {
                    return None;
                }
                let expected = (segs as usize) + 1;
                let edge_ptrs_addr = ptr_add(obj_ptr, SLIDER_EDGE_PTRS_OFFSET)?;
                if read_bytes(handle, edge_ptrs_addr, &mut edge_ptrs_buf) != SLIDER_EDGE_PTRS_LEN {
                    return None;
                }
                let sounds_ptr = read_u32_le(&edge_ptrs_buf, OFF_OBJ_EDGE_SOUNDS - SLIDER_EDGE_PTRS_OFFSET);
                let sets_ptr = read_u32_le(&edge_ptrs_buf, OFF_OBJ_EDGE_SAMPLE_SETS - SLIDER_EDGE_PTRS_OFFSET);
                let adds_ptr = read_u32_le(&edge_ptrs_buf, OFF_OBJ_EDGE_ADDITION_SETS - SLIDER_EDGE_PTRS_OFFSET);
                let sounds = read_optional_edge_list(handle, sounds_ptr, expected, &mut edge_buf)?;
                let sets = read_optional_edge_list(handle, sets_ptr, expected, &mut edge_buf)?;
                let adds = read_optional_edge_list(handle, adds_ptr, expected, &mut edge_buf)?;
                if sounds.len() == expected {
                    let mut edges = Vec::with_capacity(expected);
                    for (i, &sound) in sounds.iter().enumerate() {
                        let s = validate_osu_sample_set(sets.get(i).copied().unwrap_or(0))?;
                        let a = validate_osu_sample_set(adds.get(i).copied().unwrap_or(0))?;
                        edges.push(LiveEdgeSound { sound_type: sound & 0x0E, sample_set: s, addition_set: a });
                    }
                    edges
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };

            out.push(LiveHitObject { start_time_ms, end_time_ms, kind, sound_type, sample_set, addition_set, selected, edge_sounds });
        }

        // Re-verify `*(hom + 0x30) == beatmap_ptr` after scanning to reject mid-switch reloads.
        if verified_hom_ptr(handle, slots, beatmap_ptr) != Some(hom_ptr) {
            return None;
        }
        Some(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn editor_mem_mbi_matches_win32_abi_size() {
            let expected = if cfg!(target_pointer_width = "64") { 48 } else { 28 };
            assert_eq!(core::mem::size_of::<MemoryBasicInformation>(), expected);
        }

        #[test]
        fn ptr_add_rejects_low_addresses_and_u32_overflow() {
            assert_eq!(ptr_add(0, 0x10), None);
            assert_eq!(ptr_add(0xFFFF, 4), None);
            assert_eq!(ptr_add(u32::MAX - 4, 8), None);
            assert_eq!(ptr_add(0x2000_0000, 0xE0), Some(0x2000_00E0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(t: i32, sound: i32, set: i32, add: i32, selected: bool) -> LiveHitObject {
        LiveHitObject {
            start_time_ms: t,
            end_time_ms: t,
            kind: LiveObjectKind::Circle,
            sound_type: sound,
            sample_set: set,
            addition_set: add,
            selected,
            edge_sounds: Vec::new(),
        }
    }

    #[test]
    fn tracker_primes_silently_then_emits_only_changed_hitsounds_and_selections() {
        let mut tracker = LiveEditorTracker::new();
        let initial = vec![circle(1000, 0, 0, 0, false), circle(2000, 2, 1, 0, false)];

        // First ingest primes without emitting spurious edits or selection changes.
        let first = tracker.ingest("map-a.osu", initial.clone());
        assert!(first.is_empty());

        // Press R (Clap = 8) on object 0 + select object 0.
        let mut step2 = initial.clone();
        step2[0].sound_type = 8;
        step2[0].selected = true;
        let diff2 = tracker.ingest("map-a.osu", step2.clone());
        assert_eq!(diff2.beatmap_file, "map-a.osu");
        assert_eq!(diff2.hitsound_deltas.len(), 1);
        assert_eq!(diff2.hitsound_deltas[0].start_time_ms, 1000);
        assert_eq!(diff2.hitsound_deltas[0].sound_type, 8);
        assert_eq!(diff2.selection_changed.as_ref().unwrap().selected, vec![(1000, LiveObjectKind::Circle)]);

        // Unchanged poll emits nothing.
        assert!(tracker.ingest("map-a.osu", step2.clone()).is_empty());

        // Switching beatmap re-primes cleanly without emitting deltas.
        let map_b = vec![circle(500, 4, 2, 3, true)];
        assert!(tracker.ingest("map-b.osu", map_b).is_empty());
    }

    #[test]
    fn tracker_detects_slider_edge_edits_and_survives_object_insertions() {
        let mut tracker = LiveEditorTracker::new();
        let slider = LiveHitObject {
            start_time_ms: 1000,
            end_time_ms: 1500,
            kind: LiveObjectKind::Slider,
            sound_type: 0,
            sample_set: 2,
            addition_set: 0,
            selected: false,
            edge_sounds: vec![
                LiveEdgeSound { sound_type: 2, sample_set: 2, addition_set: 0 },
                LiveEdgeSound { sound_type: 0, sample_set: 0, addition_set: 0 },
            ],
        };
        assert!(tracker.ingest("map.osu", vec![slider.clone()]).is_empty());

        // Insert a brand-new circle at 500 ms AND add Clap (8) to the slider tail edge!
        let mut edited_slider = slider.clone();
        edited_slider.edge_sounds[1].sound_type = 8;
        let diff = tracker.ingest("map.osu", vec![circle(500, 0, 0, 0, false), edited_slider]);
        assert_eq!(diff.hitsound_deltas.len(), 1);
        assert_eq!(diff.hitsound_deltas[0].kind, LiveObjectKind::Slider);
        assert_eq!(diff.hitsound_deltas[0].edge_sounds[1].sound_type, 8);
    }

    #[test]
    fn valid_osu_beat_divisor_and_sample_set_reject_corrupt_values() {
        for ok in OSU_BEAT_DIVISORS {
            assert_eq!(valid_osu_beat_divisor(ok as i32), Some(ok));
        }
        for bad in [-1, 0, 5, 7, 10, 32, 999] {
            assert_eq!(valid_osu_beat_divisor(bad), None);
        }
        assert_eq!(validate_osu_sample_set(0), Some(0));
        assert_eq!(validate_osu_sample_set(1), Some(1));
        assert_eq!(validate_osu_sample_set(2), Some(2));
        assert_eq!(validate_osu_sample_set(3), Some(3));
        assert_eq!(validate_osu_sample_set(4), Some(1));
        assert_eq!(validate_osu_sample_set(-1), None);
        assert_eq!(validate_osu_sample_set(999999), None);
    }
}
