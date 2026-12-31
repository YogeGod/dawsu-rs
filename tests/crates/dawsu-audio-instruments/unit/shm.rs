use super::*;
use crate::host::{CTX_FLAG_PLAYING, RESTART_LATENCY_CHANGED};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

type Handle = *mut c_void;
const FILE_MAP_ALL_ACCESS: u32 = 0x000F_001F;
const EVENT_MODIFY_STATE: u32 = 0x0002;
const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_OBJECT_0: u32 = 0;

use super::imp::{CloseHandle, MapViewOfFile, SetEvent, UnmapViewOfFile, WaitForSingleObject, wide};

unsafe extern "system" {
    fn OpenFileMappingW(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u16) -> Handle;
    fn OpenEventW(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u16) -> Handle;
}

/// Plays the sidecar until `stop`: opens the shared objects of `name`, says so on `ready`, and lets `answer`
/// fill in each block that is asked for.
fn run_sidecar(name: &str, ready: mpsc::Sender<()>, stop: &AtomicBool, mut answer: impl FnMut(*mut ShmBlock, u32)) {
    let map_name = wide(&format!("Local\\{name}"));
    let req_name = wide(&format!("Local\\{name}-req"));
    let done_name = wide(&format!("Local\\{name}-done"));
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, map_name.as_ptr());
        assert!(!mapping.is_null());
        let view = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, std::mem::size_of::<ShmBlock>());
        assert!(!view.is_null());
        let shm = view.cast::<ShmBlock>();
        let req = OpenEventW(SYNCHRONIZE | EVENT_MODIFY_STATE, 0, req_name.as_ptr());
        let done = OpenEventW(SYNCHRONIZE | EVENT_MODIFY_STATE, 0, done_name.as_ptr());
        assert!(!req.is_null() && !done.is_null());
        let _ = ready.send(());

        while !stop.load(Ordering::Relaxed) {
            if WaitForSingleObject(req, 50) != WAIT_OBJECT_0 {
                continue;
            }
            let req_seq = (*shm).request_seq.load(Ordering::Acquire);
            answer(shm, req_seq);
            (*shm).done_seq.store(req_seq, Ordering::Release);
            SetEvent(done);
        }
        CloseHandle(req);
        CloseHandle(done);
        UnmapViewOfFile(view);
        CloseHandle(mapping);
    }
}

#[test]
fn protocol_v4_shm_effect_round_trip_and_metadata() {
    let name = format!("dawsu_v4_fx_test_{}", std::process::id());
    let mut channel = ShmChannel::create(&name, 48_000.0).unwrap();
    channel.set_timeout_override_ms(Some(500));
    let (ready_tx, ready_rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = stop.clone();

    let worker = std::thread::spawn(move || {
        run_sidecar(&name, ready_tx, &stop_bg, |shm, req_seq| unsafe {
            assert_ne!((*shm).flags.load(Ordering::Relaxed) & SHM_FLAG_HAS_AUDIO_IN, 0);
            let context = (*shm).context;
            assert_eq!(context.time_sig_num, 3);
            assert_eq!(context.tempo, 175.0);
            for i in 0..(*shm).frames as usize {
                (*shm).left[i] = (*shm).in_left[i] * 0.5;
                (*shm).right[i] = (*shm).in_right[i] * 0.25;
            }
            (*shm).latency_samples.store(256, Ordering::Release);
            (*shm).tail_samples.store(1024, Ordering::Release);
            (*shm).restart_flags.fetch_or(RESTART_LATENCY_CHANGED, Ordering::AcqRel);
            (*shm).status.store(if req_seq == 2 { STATUS_RESTARTING } else { 0 }, Ordering::Release);
        });
    });

    let ctx = ShmProcessContext { state_flags: CTX_FLAG_PLAYING, time_sig_num: 3, time_sig_den: 4, tempo: 175.0, ..ShmProcessContext::default() };
    let in_l = [0.8_f32; 64];
    let in_r = [0.4_f32; 64];
    let mut out_l = [0.0_f32; 64];
    let mut out_r = [0.0_f32; 64];

    ready_rx.recv().unwrap();
    let ok = channel.process_audio_block(48_000.0, Some(&ctx), &[], Some(&in_l), Some(&in_r), &mut out_l, &mut out_r, false);
    // The plug-in restarts itself with the second block, and is back with the third.
    let mut next = || {
        let (mut l, mut r) = ([1.0_f32; 64], [1.0_f32; 64]);
        let ok = channel.process_audio_block(48_000.0, Some(&ctx), &[], Some(&in_l), Some(&in_r), &mut l, &mut r, false);
        (ok, channel.is_restarting(), l[0])
    };
    let (gone, back) = (next(), next());
    stop.store(true, Ordering::Relaxed);
    worker.join().unwrap();

    assert!(ok);
    assert_eq!((gone, back), ((false, true, 0.0), (true, false, 0.4)));
    assert!((out_l[0] - 0.4).abs() < 1e-6);
    assert!((out_r[0] - 0.1).abs() < 1e-6);
    assert_eq!(channel.latency_samples(), 256);
    assert_eq!(channel.tail_samples(), 1024);
    assert_eq!(channel.take_restart_flags(), RESTART_LATENCY_CHANGED);
    assert_eq!(channel.take_restart_flags(), 0);
    assert_eq!(channel.late_blocks(), 0);
}

#[test]
fn slow_synthetic_sidecar_triggers_late_blocks_without_corrupting_shm_and_recovers() {
    let name = format!("dawsu_v4_late_test_{}", std::process::id());
    let mut channel = ShmChannel::create(&name, 48_000.0).unwrap();
    channel.set_max_spin_us(0);
    channel.set_timeout_override_ms(Some(2));
    let (ready_tx, ready_rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = stop.clone();
    let clobbered = Arc::new(AtomicBool::new(false));
    let clobbered_bg = clobbered.clone();

    let worker = std::thread::spawn(move || {
        run_sidecar(&name, ready_tx, &stop_bg, |shm, req_seq| unsafe {
            let in0 = (*shm).in_left[0];
            if req_seq == 1 {
                // Simulate slow block longer than caller timeout; verify caller never clobbers SHM!
                std::thread::sleep(std::time::Duration::from_millis(35));
            }
            if (*shm).request_seq.load(Ordering::Acquire) != req_seq || ((*shm).in_left[0] - in0).abs() > 1e-6 {
                clobbered_bg.store(true, Ordering::Relaxed);
            }
            for i in 0..(*shm).frames as usize {
                (*shm).left[i] = (*shm).in_left[i] * 2.0;
                (*shm).right[i] = (*shm).in_right[i] * 2.0;
            }
            (*shm).status.store(0, Ordering::Release);
        });
    });

    let in_slow = [0.25_f32; 64];
    let in_attempt_2 = [0.75_f32; 64];
    let mut out_l = [1.0_f32; 64];
    let mut out_r = [1.0_f32; 64];

    ready_rx.recv().unwrap();
    // Block 1 times out -> false + silence + late_blocks = 1.
    let r1 = channel.process_audio_block(48_000.0, None, &[], Some(&in_slow), Some(&in_slow), &mut out_l, &mut out_r, false);
    assert!(!r1);
    assert_eq!(out_l[0], 0.0);
    assert_eq!(channel.late_blocks(), 1);

    // Immediate second call while seq 1 is still in flight: MUST NOT clobber SHM!
    let r2 = channel.process_audio_block(48_000.0, None, &[], Some(&in_attempt_2), Some(&in_attempt_2), &mut out_l, &mut out_r, false);
    assert!(!r2);
    assert_eq!(channel.late_blocks(), 2);

    // Wait until worker finishes slow seq 1, then send next block with normal timeout.
    std::thread::sleep(std::time::Duration::from_millis(80));
    channel.set_timeout_override_ms(Some(500));
    let in_ok = [0.3_f32; 64];
    let r3 = channel.process_audio_block(48_000.0, None, &[], Some(&in_ok), Some(&in_ok), &mut out_l, &mut out_r, false);
    stop.store(true, Ordering::Relaxed);
    worker.join().unwrap();

    assert!(!clobbered.load(Ordering::Relaxed), "SHM must never be overwritten while a seq is in flight");
    assert!(r3);
    assert!((out_l[0] - 0.6).abs() < 1e-6);
}

#[test]
fn duplicate_shm_name_is_rejected_without_clobbering() {
    let name = format!("dawsu_dup_shm_test_{}", std::process::id());
    let first = ShmChannel::create(&name, 48_000.0).expect("first mapping succeeds");
    let second = ShmChannel::create(&name, 48_000.0);
    assert!(second.is_err(), "colliding SHM name must be refused via ERROR_ALREADY_EXISTS");
    drop(first);
}

#[test]
fn a_block_that_is_done_within_the_last_millisecond_still_counts() {
    use super::imp::wait_until_done;
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let done_at = start + Duration::from_micros(500);
    assert!(wait_until_done(start + Duration::from_millis(1), || Instant::now() >= done_at, |_| {}), "the block was done after half a millisecond");

    let deadline = Instant::now() + Duration::from_millis(1);
    let mut late_looks = 0;
    let never = || {
        late_looks += u32::from(Instant::now() >= deadline);
        false
    };
    assert!(!wait_until_done(deadline, never, |_| {}));
    assert!(Instant::now() >= deadline, "it gave up before the deadline");
    // Counted in looks and not in time, so a busy computer changes nothing.
    assert!(late_looks <= 2, "it looked {late_looks} times after the deadline");
}
