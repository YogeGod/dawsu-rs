use super::*;

#[test]
fn requested_buffer_is_split_into_three_pcm16_blocks_with_a_20_ms_floor() {
    let short = BufferPlan::new(Some(10));
    assert_eq!(short.effective_ms(), 60);
    assert_eq!(short.samples(), 1920);

    let long = BufferPlan::new(Some(500));
    assert_eq!(long.effective_ms(), 498);
    assert_eq!(long.samples(), 15_936);
}

#[test]
fn coalesced_notifications_refill_completed_buffers_in_submission_order() {
    let queue = completed_in_order(2, [true, false, true]);
    assert_eq!(queue.len(), 2);
    assert_eq!(queue.collect::<Vec<_>>(), [2, 0]);

    let blocked = completed_in_order(0, [false, true, false]);
    assert_eq!(blocked.len(), 0);
    assert_eq!(blocked.collect::<Vec<_>>(), Vec::<usize>::new());
}

#[test]
fn underrun_is_one_full_completion_batch() {
    assert_eq!(completed_in_order(1, [true; 3]).len(), 3);
}

#[test]
fn a_driver_owned_buffer_is_not_ready_even_if_its_done_bit_is_set() {
    let buffer = Buffer::new(4);
    assert!(!buffer.done());
    // This buffer was never given to WinMM. Simulate the driver updating its header.
    unsafe {
        let flags = &raw mut (*buffer.ptr()).dwFlags;
        assert!(flags.is_aligned());
        flags.write_volatile(WHDR_DONE | WHDR_INQUEUE);
        assert!(!buffer.done());
        flags.write_volatile(WHDR_DONE);
        assert!(buffer.done());
    }
}
