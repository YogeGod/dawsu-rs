use super::*;
use crate::mixer::Mixer;
use crate::ring::spsc_ring;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn clip(value: f32, frames: usize) -> Arc<AudioClip> {
    Arc::new(AudioClip { samples: vec![value; frames * 2], channels: 2, sample_rate: 1000 })
}

#[test]
fn send_command_never_drops_critical_stop_or_unload_under_full_ring() {
    let (tx, mut rx) = spsc_ring::<Command, CMD_RING_CAPACITY>();
    let (_retire_tx, retire_rx) = spsc_ring::<Box<dyn LiveAudioSource>, RETIRE_LIVE_CAPACITY>();
    let (_retire_fx_tx, retire_fx_rx) = spsc_ring::<Box<MixerFxGraph>, RETIRE_FX_CAPACITY>();
    let tx = Arc::new(Mutex::new(tx));
    let retire_rx = Mutex::new(retire_rx);
    let retire_fx_rx = Mutex::new(retire_fx_rx);
    {
        let mut guard = tx.lock().unwrap();
        for i in 0..CMD_RING_CAPACITY {
            assert!(guard.try_push(Command::HitsoundGain(1.0)).is_ok(), "slot {i}");
        }
    }
    let reader = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(5));
        // Keep draining until the stop arrives: the sender's retry can land after the ring
        // empties, so stopping at the first empty pop made this test flaky under load.
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match rx.try_pop() {
                Some(Command::Play(false, 99)) => return true,
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        false
    });
    send_command_with_retry(&tx, &retire_rx, &retire_fx_rx, Command::Play(false, 99), true);
    let seen_stop = reader.join().unwrap();
    assert!(seen_stop);
}

#[test]
fn send_sequenced_command_does_not_advance_seq_when_ring_is_full() {
    let (mut cmd_tx, _cmd_rx) = spsc_ring::<Command, CMD_RING_CAPACITY>();
    let (_retire_live_tx, retire_live_rx) = spsc_ring::<Box<dyn LiveAudioSource>, RETIRE_LIVE_CAPACITY>();
    let (_retire_fx_tx, retire_fx_rx) = spsc_ring::<Box<MixerFxGraph>, RETIRE_FX_CAPACITY>();

    for _ in 0..CMD_RING_CAPACITY {
        assert!(cmd_tx.try_push(Command::Gains(1.0, 1.0)).is_ok());
    }
    let cmd_tx = Mutex::new(cmd_tx);
    let retire_live_rx = Mutex::new(retire_live_rx);
    let retire_fx_rx = Mutex::new(retire_fx_rx);
    let seq = AtomicU64::new(7);

    let committed = AtomicBool::new(false);
    let pushed = send_sequenced_command_with_retry(
        &cmd_tx,
        &retire_live_rx,
        &retire_fx_rx,
        &seq,
        |s| Command::Play(true, s),
        || committed.store(true, Ordering::Release),
    );
    assert!(!pushed, "full ring must fail to push");
    assert!(!committed.load(Ordering::Acquire), "full ring must not publish optimistic telemetry");
    assert_eq!(seq.load(Ordering::Acquire), 7, "dropped sequenced command must not advance command_seq");
}

#[test]
fn sounds_that_no_longer_play_are_let_go_but_never_on_the_audio_thread() {
    let slot = ListenSlot::default();
    let first = clip(0.1, 1000);
    let freed = Arc::downgrade(&first);
    // `audio` stands for the audio thread's handle.
    let audio = slot.start(Some(first));
    assert!(slot.is_listening());
    // Replaced: the old clip waits in the slot until the audio thread lets go of it.
    let second = slot.start(Some(clip(0.2, 1000)));
    assert!(slot.collect());
    assert!(freed.upgrade().is_some());
    drop(audio);
    assert!(slot.collect(), "the second clip still plays");
    assert!(freed.upgrade().is_none(), "freed by collect, on the caller's thread");
    // A clip the audio thread let go of is also freed by the next Listen.
    let third = slot.start(Some(clip(0.3, 1000)));
    let replaced = slot.start(Some(clip(0.4, 1000)));
    drop(third);
    let last = slot.start(None);
    assert!(last.is_none());
    assert_eq!(slot.0.lock().unwrap().1.len(), 2, "the third clip is freed; the two still held wait");
    drop(replaced);
    // The audio thread finished the clip: Listen is over and the slot releases it here.
    drop(second);
    assert!(!slot.is_listening());
    assert!(!slot.collect());
    assert!(slot.start(None).is_none() && !slot.is_listening());

    // Sounds that were heard more than once.
    {
        let heard = Heard::default();
        let (one, two) = (clip(0.2, 1000), clip(0.3, 1000));
        for sound in [&one, &one, &two] {
            heard.audition(sound);
        }
        for sound in [&one, &two, &one, &one] {
            heard.listen(Some(sound.clone()));
        }
        for sound in [&one, &two] {
            heard.audition(sound);
        }
        drop((one, two));
        assert!(!heard.collect(), "nothing plays, but a sound is still held");
    }
    // A replaced song, without another load.
    {
        let song = Arc::new(AudioClip { samples: vec![0.1], channels: 1, sample_rate: 48_000 });
        let weak = Arc::downgrade(&song);
        let mut mixer = Mixer::new(48_000);
        mixer.song = Some(song);
        let slot = Arc::new(OnceLock::new());
        let mut slots = vec![slot.clone()];
        let old = Schedule::prepare(None, vec![], 1.0).swap_into(&mut mixer);
        assert!(slot.set(old).is_ok());
        assert!(collect_retired(&mut slots));
        drop(slot);
        assert!(!collect_retired(&mut slots));
        assert!(weak.upgrade().is_none());
    }
}

/// Looks every `poll_ms` whether the worker of `output` has done what it was told.
#[cfg(windows)]
fn wait_for(output: &str, poll_ms: u64, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !condition() {
        assert!(Instant::now() < deadline, "{output} worker did not process its command");
        std::thread::sleep(Duration::from_millis(poll_ms));
    }
}

#[cfg(windows)]
#[test]
#[ignore = "opens Windows audio devices"]
fn native_outputs_process_silent_transport_commands() {
    for backend in [OutputBackend::Mme, OutputBackend::DirectSound] {
        let devices = AudioEngine::output_devices(backend).unwrap();
        assert!(!devices.is_empty(), "{} returned no devices", backend.label());
        let invalid = AudioEngine::open_output(backend, Some("nonexistent-device-id"), Some(80));
        assert!(invalid.is_err(), "{} accepted an invalid device ID", backend.label());
        for device in [None, devices.first()] {
            let audio = AudioEngine::open_output(backend, device.map(|item| item.id.as_str()), Some(80))
                .unwrap_or_else(|error| panic!("{} could not open: {error}", backend.label()));
            assert_eq!(audio.backend(), backend);
            if let Some(device) = device {
                assert_eq!(audio.device_name, device.name);
            }
            assert!(audio.effective_buffer_ms().unwrap() >= 60);
            // An empty schedule exercises the actual callback without producing audible samples.
            audio.seek(1000.0);
            wait_for(backend.label(), 10, || audio.position_ms() == 1000.0);
            audio.play(true);
            wait_for(backend.label(), 10, || audio.is_playing() && audio.position_ms() > 1000.0);
            assert_eq!(audio.peaks().0.to_bits(), 0);
            audio.play(false);
            wait_for(backend.label(), 10, || !audio.is_playing());
            assert_eq!(audio.errors.load(Ordering::Relaxed), 0, "{} stream errored", backend.label());
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "opens Windows audio devices"]
fn wasapi_low_latency_shared_mode_negotiates_low_latency_without_underruns() {
    let audio = AudioEngine::open_output(OutputBackend::System, None, None).expect("default WASAPI output opens");
    let eff = audio.effective_buffer_ms();
    eprintln!("WASAPI default device '{}' ({} Hz) effective_buffer_ms={eff:?}", audio.device_name, audio.sample_rate());
    assert!(eff.is_some_and(|ms| ms <= 10), "expected low-latency WASAPI buffer, got {eff:?}");
    audio.seek(500.0);
    wait_for("WASAPI", 5, || audio.position_ms() == 500.0);
    audio.play(true);
    wait_for("WASAPI", 5, || audio.is_playing() && audio.position_ms() > 500.0);
    audio.play(false);
    wait_for("WASAPI", 5, || !audio.is_playing());
    assert_eq!(audio.errors.load(Ordering::Relaxed), 0);
    assert_eq!(audio.underruns(), 0);
}
