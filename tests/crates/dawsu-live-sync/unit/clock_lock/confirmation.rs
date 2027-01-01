use super::*;

#[test]
fn play_and_pause_count_only_when_fresh_replies_show_them() {
    let mut clock = ClockLock::new();
    clock.ingest_sample(0, 1000.);
    clock.expect_playback(100_000_000, 600_000_000, true);
    for ms in [20, 40, 200, 350] {
        let step = clock.ingest_sample(ms * 1_000_000, 1000. + ms as f64);
        assert!(step.actions.is_empty(), "false Play acknowledgement at {ms} ms");
        assert!(clock.is_suppressed(ms * 1_000_000));
    }
    let step = clock.ingest_sample(500_000_000, 1500.);
    assert_eq!(step.transport, TransportState::Playing);
    assert!(!clock.is_suppressed(500_000_000));

    // Pause.
    let mut clock = ClockLock::new();
    clock.ingest_sample(0, 1000.);
    assert!(!clock.confirmed_pause(1));
    clock.ingest_sample(250_000_000, 1000.);
    assert!(clock.confirmed_pause(250_000_000));
    clock.expect_playback(300_000_000, 600_000_000, false);
    clock.ingest_sample(290_000_000, 1000.);
    clock.ingest_sample(500_000_000, 1000.);
    assert!(clock.is_suppressed(500_000_000));
    clock.ingest_sample(750_000_000, 1000.);
    assert!(clock.confirmed_pause(750_000_000));
    assert!(!clock.confirmed_pause(1_200_000_000));
    clock.ingest_sample(1_300_000_000, 1000.);
    assert!(!clock.confirmed_pause(1_300_000_000));
    clock.ingest_sample(1_550_000_000, 1000.);
    assert!(clock.confirmed_pause(1_550_000_000));
    clock.ingest_sample(1_560_000_000, 1010.);
    assert!(!clock.confirmed_pause(1_560_000_000));
    clock.reset();
    assert!(!clock.confirmed_pause(1_570_000_000));
}
