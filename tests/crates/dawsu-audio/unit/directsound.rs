use super::*;

#[test]
fn stalled_playback_exits_after_a_second_and_a_working_pump_restarts_the_timeout() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut failed_since = None;
    assert!(!recovery_stalled(&mut failed_since, false, at(0)));
    assert!(!recovery_stalled(&mut failed_since, false, at(999)));
    assert!(recovery_stalled(&mut failed_since, false, at(1000)));

    let mut failed_since = None;
    assert!(!recovery_stalled(&mut failed_since, false, at(1100)));
    assert!(!recovery_stalled(&mut failed_since, true, at(1600)));
    assert!(failed_since.is_none());
    assert!(!recovery_stalled(&mut failed_since, false, at(1800)));
    assert!(!recovery_stalled(&mut failed_since, false, at(2799)));
    assert!(recovery_stalled(&mut failed_since, false, at(2800)));
}

#[test]
fn queues_only_the_requested_frames_across_the_ring_boundary() {
    assert_eq!(refill(1000, 730, 880, None, 200), Some((880, 200)));
    assert_eq!(refill(1000, 792, 942, Some(80), 200), Some((80, 62)));
    assert_eq!(refill(1000, 792, 942, Some(142), 200), Some((142, 0)));
}

#[test]
fn refuses_an_underrun_or_a_queue_that_reaches_the_play_cursor() {
    assert_eq!(refill(1000, 100, 200, Some(199), 300), None);
    assert_eq!(refill(1000, 100, 200, Some(100), 300), None);
    assert_eq!(refill(1000, 20, 760, None, 500), None);
}

#[test]
fn rounds_the_write_cursor_away_from_the_protected_region() {
    assert_eq!(write_frame(1), WRITE_GUARD_FRAMES + 1);
    assert_eq!(write_frame(RING_FRAMES * FRAME_BYTES - 1), WRITE_GUARD_FRAMES);
}

#[test]
fn device_ids_distinguish_equal_names_and_omit_the_default_alias() {
    let mut devices = Vec::<Device>::new();
    let name = [u16::from(b'A'), 0];
    let mut first = GUID::from_u128(1);
    let mut second = GUID::from_u128(2);
    let context = ptr::from_mut(&mut devices).cast();
    // Feed the same in-memory descriptors DirectSound would pass to the callback.
    for guid in [ptr::null_mut(), ptr::from_mut(&mut first), ptr::from_mut(&mut second)] {
        assert!(unsafe { enumerate(guid, PCWSTR::from_raw(name.as_ptr()), PCWSTR::null(), context,).as_bool() });
    }
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].info.name, devices[1].info.name);
    assert_eq!(devices[0].info.id, "00000000000000000000000000000001");
    assert_ne!(devices[0].info.id, devices[1].info.id);
}
