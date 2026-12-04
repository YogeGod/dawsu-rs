//! P3-04 S1: pins the engine fact that exclusive difficulty playback relies on.
//!
//! `Command::Load` swaps in one whole `Schedule` (song, cues, active cue list, index, speed),
//! so the cues of the previous list stop and two cue lists never sum. The oracle (plan
//! P3-04 § 8.2 m9) is a **fresh** harness that only ever had schedule B loaded, seeked to
//! the same position and filled for the same frames. No FX graph. Tolerance 1e-6 per sample.
//!
//! Signal levels stay below the master limiter ceiling (0.89), so the limiter is transparent
//! and its envelope cannot differ between the reloaded and the fresh harness. The sample rate
//! is 8 kHz, so one frame is exactly 0.125 ms and the reloaded harness reaches the reload
//! position with no floating-point drift against the oracle's seek.

use dawsu_audio::{AudioClip, RtBenchHarness, ScheduledSound};
use std::sync::Arc;

const RATE: u32 = 8_000;
const CHANNELS: usize = 2;
const FRAMES_PER_MS: usize = RATE as usize / 1000;
const TOLERANCE: f32 = 1e-6;

fn mono_clip(frames: usize, value: impl Fn(usize) -> f32) -> Arc<AudioClip> {
    Arc::new(AudioClip {
        samples: (0..frames).map(value).collect(),
        channels: 1,
        sample_rate: RATE,
    })
}

/// A long, steady cue clip for schedule A: easy to tell apart from B's ramps.
fn steady_clip(ms: usize, level: f32) -> Arc<AudioClip> {
    mono_clip(ms * FRAMES_PER_MS, |_| level)
}

/// A ramp clip whose every frame has a distinct value, so a wrong read offset shows.
fn ramp_clip(ms: usize, scale: f32) -> Arc<AudioClip> {
    let frames = ms * FRAMES_PER_MS;
    mono_clip(frames, move |i| scale * (0.25 + 0.5 * i as f32 / frames as f32))
}

fn cue(at_ms: f64, clip: Arc<AudioClip>) -> ScheduledSound {
    ScheduledSound {
        at_ms,
        end_ms: None,
        clip,
        gain: 1.0,
        strip_id: 0,
    }
}

fn fill_ms(harness: &mut RtBenchHarness, ms: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; ms * FRAMES_PER_MS * CHANNELS];
    harness.fill(&mut out);
    out
}

/// Plays schedule A from 0 ms for `played_ms`, then loads schedule B and returns the next
/// `after_ms` of output together with what A produced before the reload.
fn play_a_then_load_b(
    a_song: Option<Arc<AudioClip>>,
    a_cues: Vec<ScheduledSound>,
    played_ms: usize,
    b_song: Option<Arc<AudioClip>>,
    b_cues: Vec<ScheduledSound>,
    after_ms: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut harness = RtBenchHarness::new(RATE, CHANNELS);
    let load_a = harness.prepare_load(a_song, a_cues, 1.0);
    harness.push_prepared_load(load_a);
    harness.play(true);
    let before = fill_ms(&mut harness, played_ms);
    let load_b = harness.prepare_load(b_song, b_cues, 1.0);
    harness.push_prepared_load(load_b);
    let after = fill_ms(&mut harness, after_ms);
    (before, after)
}

/// The oracle: a fresh harness that only ever had schedule B, at the same position.
fn b_only(
    b_song: Option<Arc<AudioClip>>,
    b_cues: Vec<ScheduledSound>,
    position_ms: usize,
    after_ms: usize,
) -> Vec<f32> {
    let mut harness = RtBenchHarness::new(RATE, CHANNELS);
    let load_b = harness.prepare_load(b_song, b_cues, 1.0);
    harness.push_prepared_load(load_b);
    harness.seek(position_ms as f64);
    harness.play(true);
    fill_ms(&mut harness, after_ms)
}

fn assert_matches_oracle(actual: &[f32], oracle: &[f32]) {
    assert_eq!(actual.len(), oracle.len());
    for (i, (a, b)) in actual.iter().zip(oracle).enumerate() {
        assert!(
            (a - b).abs() <= TOLERANCE,
            "sample {i} (frame {}): reloaded {a} != B-only {b}",
            i / CHANNELS
        );
    }
}

fn frame_range(out: &[f32], from_ms: usize, to_ms: usize) -> &[f32] {
    &out[from_ms * FRAMES_PER_MS * CHANNELS..to_ms * FRAMES_PER_MS * CHANNELS]
}

#[test]
fn second_load_replaces_first_never_sums() {
    let a_level = 0.4;
    let a_cues = vec![cue(0.0, steady_clip(1_000, a_level))];
    let b_cues = vec![cue(20.0, ramp_clip(100, 0.5))];

    let (before, after) = play_a_then_load_b(None, a_cues, 10, None, b_cues.clone(), 60);
    let oracle = b_only(None, b_cues, 10, 60);

    // A was audible before the reload.
    assert!(before.iter().all(|s| (s - a_level).abs() <= TOLERANCE));
    // Every sample after the reload equals the B-only harness.
    assert_matches_oracle(&after, &oracle);
    // A's level is 0: between the reload (10 ms) and B's first cue (20 ms) there is silence.
    assert!(frame_range(&after, 0, 10).iter().all(|s| *s == 0.0));
    // B is heard from its cue on, and never with A's level added on top.
    let b_part = frame_range(&after, 10, 60);
    assert!(b_part.iter().all(|s| *s > 0.0 && *s < a_level));
}

#[test]
fn reload_mid_cue_rebuilds_only_new_overlapping_cues() {
    // A's two short cues move its cue cursor past B's ringing cue index, so a stale cursor
    // would skip that cue: only a rebuild from B's own list brings it back.
    let a_cues = vec![
        cue(0.0, steady_clip(1_000, 0.4)),
        cue(2.0, steady_clip(1, 0.1)),
        cue(5.0, steady_clip(1, 0.1)),
    ];
    let b_ringing = ramp_clip(100, 0.5);
    let b_cues = vec![
        // Started and finished before the reload position: must not come back.
        cue(1.0, steady_clip(2, 0.3)),
        // Started before the reload position and still ringing: rebuilt from B.
        cue(4.0, b_ringing.clone()),
        // Starts after the reload position.
        cue(30.0, ramp_clip(20, 0.3)),
    ];

    let (_, after) = play_a_then_load_b(None, a_cues, 10, None, b_cues.clone(), 50);
    let oracle = b_only(None, b_cues, 10, 50);

    assert_matches_oracle(&after, &oracle);
    // The first frame after the reload is B's ringing cue 6 ms into its clip, alone:
    // not A's steady level, not the finished short cue, not a sum.
    let expected = b_ringing.samples[6 * FRAMES_PER_MS];
    for (channel, sample) in after[..CHANNELS].iter().enumerate() {
        assert!(
            (sample - expected).abs() <= TOLERANCE,
            "channel {channel}: {sample} != rebuilt B cue {expected}"
        );
    }
}

#[test]
fn empty_reload_is_silent_hitsounds() {
    let a_song = Some(steady_clip(1_000, 0.2));
    let a_cues = vec![cue(0.0, steady_clip(1_000, 0.3))];

    let (before, after) = play_a_then_load_b(a_song, a_cues, 10, None, Vec::new(), 40);
    let oracle = b_only(None, Vec::new(), 10, 40);

    // A (song plus cue) was audible before the reload.
    assert!(before.iter().any(|s| s.abs() > 0.1));
    assert_matches_oracle(&after, &oracle);
    assert!(after.iter().all(|s| *s == 0.0), "empty reload must give zeros");
}
