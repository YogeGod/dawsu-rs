use super::*;

#[test]
fn mme_splits_its_buffer_in_three_and_refills_only_what_has_played() {
    let short = BufferPlan::new(Some(10));
    assert_eq!(short.effective_ms(), 60);
    assert_eq!(short.samples(), 1920);

    let long = BufferPlan::new(Some(500));
    assert_eq!(long.effective_ms(), 498);
    assert_eq!(long.samples(), 15_936);

    let queue = completed_in_order(2, [true, false, true]);
    assert_eq!(queue.len(), 2);
    assert_eq!(queue.collect::<Vec<_>>(), [2, 0]);

    let blocked = completed_in_order(0, [false, true, false]);
    assert_eq!(blocked.len(), 0);
    assert_eq!(blocked.collect::<Vec<_>>(), Vec::<usize>::new());
    // An underrun is one full batch.
    assert_eq!(completed_in_order(1, [true; 3]).len(), 3);

    // A buffer that the driver still has is not ready, even if its done bit is set.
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
