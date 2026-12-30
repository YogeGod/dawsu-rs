//! P3-04 S1: pins the engine fact that exclusive difficulty playback relies on.
//!
//! `Command::Load` swaps in one whole `Schedule` (song, cues, active cue list, index, speed),
//! so the cues of the previous list stop and two cue lists never sum. The oracle (plan
//! P3-04 § 8.2 m9) is a **fresh** harness that only ever had schedule B loaded, seeked to
//! the same position and filled for the same frames. Tolerance 1e-6 per sample.
//!
//! The mixer has two render paths that each rebuild the active cue list after a reload: the
//! plain path (no FX graph) and the FX-graph path (every session with a non-empty mixer).
//! Each test runs on both; the FX variant gives the reloaded harness and the oracle the same
//! insert-free graph, so the graph adds no state of its own (no tail effect, R4).
//!
//! Signal levels stay below the master limiter ceiling (0.89), so the limiter is transparent
//! and its envelope cannot differ between the reloaded and the fresh harness. The sample rate
//! is 8 kHz, so one frame is exactly 0.125 ms and the reloaded harness reaches the reload
//! position with no floating-point drift against the oracle's seek.

use dawsu_audio::{
    AudioClip, AudioEffectProcessor, FxInsertSpec, FxStripSpec, MixerFxGraph, RtBenchHarness, STRIP_DRY, STRIP_HITSOUNDS, STRIP_MASTER, STRIP_SONG,
    ScheduledSound,
};
use std::sync::Arc;

/// Which mixer render path a harness uses.
#[derive(Clone, Copy, Debug)]
enum RenderPath {
    /// No FX graph: the plain cue loop.
    Plain,
    /// An insert-free FX graph: the FX-graph cue loop, signal unchanged.
    FxGraph,
}

fn new_harness(path: RenderPath) -> RtBenchHarness {
    let mut harness = RtBenchHarness::new(RATE, CHANNELS);
    if let RenderPath::FxGraph = path {
        let strip = |id, outputs| FxStripSpec { id, inserts: vec![], outputs };
        let graph = MixerFxGraph::new(
            RATE,
            vec![
                strip(STRIP_DRY, vec![(STRIP_HITSOUNDS, 1.0)]),
                strip(STRIP_HITSOUNDS, vec![(STRIP_MASTER, 1.0)]),
                strip(STRIP_SONG, vec![(STRIP_MASTER, 1.0)]),
                strip(STRIP_MASTER, vec![]),
            ],
        )
        .expect("insert-free graph builds");
        harness.set_fx_graph(Some(Box::new(graph)));
    }
    harness
}

const RATE: u32 = 8_000;
const CHANNELS: usize = 2;
const FRAMES_PER_MS: usize = RATE as usize / 1000;
const TOLERANCE: f32 = 1e-6;

fn mono_clip(frames: usize, value: impl Fn(usize) -> f32) -> Arc<AudioClip> {
    Arc::new(AudioClip { samples: (0..frames).map(value).collect(), channels: 1, sample_rate: RATE })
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
    ScheduledSound { at_ms, end_ms: None, clip, gain: 1.0, strip_id: 0, shape: Default::default() }
}

fn fill_ms(harness: &mut RtBenchHarness, ms: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; ms * FRAMES_PER_MS * CHANNELS];
    harness.fill(&mut out);
    out
}

/// Plays schedule A from 0 ms for `played_ms`, then loads schedule B and returns the next
/// `after_ms` of output together with what A produced before the reload.
fn play_a_then_load_b(
    path: RenderPath,
    a_song: Option<Arc<AudioClip>>,
    a_cues: Vec<ScheduledSound>,
    played_ms: usize,
    b_song: Option<Arc<AudioClip>>,
    b_cues: Vec<ScheduledSound>,
    after_ms: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut harness = new_harness(path);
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
fn b_only(path: RenderPath, b_song: Option<Arc<AudioClip>>, b_cues: Vec<ScheduledSound>, position_ms: usize, after_ms: usize) -> Vec<f32> {
    let mut harness = new_harness(path);
    let load_b = harness.prepare_load(b_song, b_cues, 1.0);
    harness.push_prepared_load(load_b);
    harness.seek(position_ms as f64);
    harness.play(true);
    fill_ms(&mut harness, after_ms)
}

fn assert_matches_oracle(path: RenderPath, actual: &[f32], oracle: &[f32]) {
    assert_eq!(actual.len(), oracle.len());
    for (i, (a, b)) in actual.iter().zip(oracle).enumerate() {
        assert!((a - b).abs() <= TOLERANCE, "{path:?} sample {i} (frame {}): reloaded {a} != B-only {b}", i / CHANNELS);
    }
}

fn frame_range(out: &[f32], from_ms: usize, to_ms: usize) -> &[f32] {
    &out[from_ms * FRAMES_PER_MS * CHANNELS..to_ms * FRAMES_PER_MS * CHANNELS]
}

#[test]
fn second_load_replaces_first_never_sums() {
    check_second_load_replaces_first(RenderPath::Plain);
}

#[test]
fn second_load_replaces_first_never_sums_through_fx_graph() {
    check_second_load_replaces_first(RenderPath::FxGraph);
}

fn check_second_load_replaces_first(path: RenderPath) {
    let a_level = 0.4;
    let a_cues = vec![cue(0.0, steady_clip(1_000, a_level))];
    let b_cues = vec![cue(20.0, ramp_clip(100, 0.5))];

    let (before, after) = play_a_then_load_b(path, None, a_cues, 10, None, b_cues.clone(), 60);
    let oracle = b_only(path, None, b_cues, 10, 60);

    // A was audible before the reload.
    assert!(before.iter().all(|s| (s - a_level).abs() <= TOLERANCE));
    // Every sample after the reload equals the B-only harness.
    assert_matches_oracle(path, &after, &oracle);
    // A's level is 0: between the reload (10 ms) and B's first cue (20 ms) there is silence.
    assert!(frame_range(&after, 0, 10).iter().all(|s| *s == 0.0));
    // B is heard from its cue on, and never with A's level added on top.
    let b_part = frame_range(&after, 10, 60);
    assert!(b_part.iter().all(|s| *s > 0.0 && *s < a_level));
}

#[test]
fn reload_mid_cue_rebuilds_only_new_overlapping_cues() {
    check_reload_mid_cue_rebuilds(RenderPath::Plain);
}

#[test]
fn reload_mid_cue_rebuilds_only_new_overlapping_cues_through_fx_graph() {
    check_reload_mid_cue_rebuilds(RenderPath::FxGraph);
}

fn check_reload_mid_cue_rebuilds(path: RenderPath) {
    // A's two short cues move its cue cursor past B's ringing cue index, so a stale cursor
    // would skip that cue: only a rebuild from B's own list brings it back.
    let a_cues = vec![cue(0.0, steady_clip(1_000, 0.4)), cue(2.0, steady_clip(1, 0.1)), cue(5.0, steady_clip(1, 0.1))];
    let b_ringing = ramp_clip(100, 0.5);
    let b_cues = vec![
        // Started and finished before the reload position: must not come back.
        cue(1.0, steady_clip(2, 0.3)),
        // Started before the reload position and still ringing: rebuilt from B.
        cue(4.0, b_ringing.clone()),
        // Starts after the reload position.
        cue(30.0, ramp_clip(20, 0.3)),
    ];

    let (_, after) = play_a_then_load_b(path, None, a_cues, 10, None, b_cues.clone(), 50);
    let oracle = b_only(path, None, b_cues, 10, 50);

    assert_matches_oracle(path, &after, &oracle);
    // The first frame after the reload is B's ringing cue 6 ms into its clip, alone:
    // not A's steady level, not the finished short cue, not a sum.
    let expected = b_ringing.samples[6 * FRAMES_PER_MS];
    for (channel, sample) in after[..CHANNELS].iter().enumerate() {
        assert!((sample - expected).abs() <= TOLERANCE, "{path:?} channel {channel}: {sample} != rebuilt B cue {expected}");
    }
}

#[test]
fn empty_reload_is_silent_hitsounds() {
    check_empty_reload_is_silent(RenderPath::Plain);
}

#[test]
fn empty_reload_is_silent_hitsounds_through_fx_graph() {
    check_empty_reload_is_silent(RenderPath::FxGraph);
}

fn check_empty_reload_is_silent(path: RenderPath) {
    let a_song = Some(steady_clip(1_000, 0.2));
    let a_cues = vec![cue(0.0, steady_clip(1_000, 0.3))];

    let (before, after) = play_a_then_load_b(path, a_song, a_cues, 10, None, Vec::new(), 40);
    let oracle = b_only(path, None, Vec::new(), 10, 40);

    // A (song plus cue) was audible before the reload.
    assert!(before.iter().any(|s| s.abs() > 0.1));
    assert_matches_oracle(path, &after, &oracle);
    assert!(after.iter().all(|s| *s == 0.0), "empty reload must give zeros");
}

/// R4 (plan P3-04 § 8.5): a feedback delay with a tail of a few hundred ms. Each echo comes
/// `DELAY_MS` after the last one at `FEEDBACK` times its level, so the tail decays in steps.
struct TailDelay {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    pos: usize,
}

const DELAY_MS: usize = 20;
const FEEDBACK: f32 = 0.6;

impl TailDelay {
    fn new() -> Self {
        let len = DELAY_MS * FRAMES_PER_MS;
        Self { buf_l: vec![0.0; len], buf_r: vec![0.0; len], pos: 0 }
    }
}

impl AudioEffectProcessor for TailDelay {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _sample_rate: u32, _is_playing: bool, _position_ms: f64, _speed: f64, _bypassed: bool) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            *l += FEEDBACK * self.buf_l[self.pos];
            *r += FEEDBACK * self.buf_r[self.pos];
            self.buf_l[self.pos] = *l;
            self.buf_r[self.pos] = *r;
            self.pos = (self.pos + 1) % self.buf_l.len();
        }
    }

    fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
    }
}

/// The FX-graph harness of [`new_harness`] with the tail delay inserted on the hitsounds strip.
fn tail_harness() -> RtBenchHarness {
    let mut harness = RtBenchHarness::new(RATE, CHANNELS);
    let graph = MixerFxGraph::new(
        RATE,
        vec![
            FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
            FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![FxInsertSpec::new(Box::new(TailDelay::new()))], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_SONG, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
        ],
    )
    .expect("tail graph builds");
    harness.set_fx_graph(Some(Box::new(graph)));
    harness
}

/// Peak absolute sample in `[from_ms, to_ms)` of `out`.
fn peak(out: &[f32], from_ms: usize, to_ms: usize) -> f32 {
    frame_range(out, from_ms, to_ms).iter().fold(0.0_f32, |m, s| m.max(s.abs()))
}

/// Plays `cues` from 0 ms on a fresh tail harness and returns the first `first_ms` of output.
fn start_tail(cues: Vec<ScheduledSound>, first_ms: usize) -> (RtBenchHarness, Vec<f32>) {
    let mut harness = tail_harness();
    let load = harness.prepare_load(None, cues, 1.0);
    harness.push_prepared_load(load);
    harness.play(true);
    let out = fill_ms(&mut harness, first_ms);
    (harness, out)
}

/// R4: an FX tail that rings when the mapper switches difficulty keeps decaying after
/// `Command::Load`: it is not cut to silence and not doubled. Both schedules hold the same
/// short hit at 0 ms (a hit both difficulties share), so after the reload at 30 ms no new hit
/// starts. The oracle is the same harness that never reloads: from 30 ms on it plays the
/// tail alone.
#[test]
fn fx_tail_keeps_decaying_across_a_difficulty_switch() {
    let hit = steady_clip(1, 0.5);
    let reload_ms = 30;
    let after_ms = 300;

    let (mut reloaded, before) = start_tail(vec![cue(0.0, hit.clone())], reload_ms);
    let load_b = reloaded.prepare_load(None, vec![cue(0.0, hit.clone())], 1.0);
    reloaded.push_prepared_load(load_b);
    let after = fill_ms(&mut reloaded, after_ms);

    let (mut never_reloaded, oracle_before) = start_tail(vec![cue(0.0, hit)], reload_ms);
    let oracle = fill_ms(&mut never_reloaded, after_ms);

    assert_matches_oracle(RenderPath::FxGraph, &before, &oracle_before);
    // The first echo (20 ms) rang before the reload.
    assert!(peak(&before, DELAY_MS, DELAY_MS + 1) > 0.25, "first echo missing before the reload");
    // Not cut: the echo at 40 ms (10 ms after the reload) still sounds.
    let second_echo = peak(&after, 2 * DELAY_MS - reload_ms, 2 * DELAY_MS - reload_ms + 1);
    let third_echo = peak(&after, 3 * DELAY_MS - reload_ms, 3 * DELAY_MS - reload_ms + 1);
    assert!(second_echo > 0.1, "tail cut at the reload: second echo peak {second_echo}");
    // Decaying, not doubled: each echo is FEEDBACK times the one before.
    assert!((third_echo - FEEDBACK * second_echo).abs() <= 1e-4, "third echo {third_echo} != {FEEDBACK} x {second_echo}");
    // Sample for sample the same tail as the harness that never reloaded.
    assert_matches_oracle(RenderPath::FxGraph, &after, &oracle);
    // And it fades out: the last 50 ms are far below the second echo.
    assert!(peak(&after, after_ms - 50, after_ms) < second_echo * 0.01, "tail does not decay");
}

fn load_matching(h: &mut RtBenchHarness, sound: ScheduledSound, speed: f64) {
    let load = h.prepare_load_with_sample_speed(None, vec![sound], speed, true);
    h.push_prepared_load(load);
    h.play(true);
}

fn sample_ramp() -> ScheduledSound {
    let samples = (1..=12).map(|i| i as f32 / 32.0).collect();
    cue(1.5, Arc::new(AudioClip { samples, channels: 1, sample_rate: RATE / 2 }))
}

#[test]
fn matching_samples_follow_song_time_on_both_render_paths() {
    for path in [RenderPath::Plain, RenderPath::FxGraph] {
        for speed in [0.5, 1.5] {
            for keep in [false, true] {
                let mut h = new_harness(path);
                load_matching(&mut h, sample_ramp(), speed);
                h.keep_pitch(keep);
                let out = fill_ms(&mut h, 10);
                let onset = (12.0 / speed) as usize;
                let end = (36.0 / speed) as usize;
                assert!(out[..onset * CHANNELS].iter().all(|&x| x == 0.0));
                assert_eq!(out[onset * CHANNELS], 1.0 / 32.0);
                assert_eq!(out[(onset + 4) * CHANNELS], (1.0 + 2.0 * speed as f32) / 32.0);
                assert!(out[(end - 1) * CHANNELS] > 0.0);
                assert!(out[end * CHANNELS..].iter().all(|&x| x == 0.0));
            }
        }
    }
}

#[test]
fn matching_samples_keep_onsets_on_the_song_clock_at_every_speed() {
    for rate in [44_100, 48_000, 96_000] {
        for speed in [0.25, 0.5, 0.75, 1.0, 1.25, 1.5] {
            for matched in [false, true] {
                let mut h = RtBenchHarness::new(rate, CHANNELS);
                let at_ms = 87.37;
                let load = h.prepare_load_with_sample_speed(None, vec![cue(at_ms, steady_clip(5, 0.25))], speed, matched);
                h.push_prepared_load(load);
                h.play(true);
                let expected = at_ms * f64::from(rate) / (1000.0 * speed);
                let mut output = vec![0.0; (expected.ceil() as usize + 8) * CHANNELS];
                for block in output.chunks_mut(127 * CHANNELS) {
                    h.fill(block);
                }
                let onset = output.as_chunks::<CHANNELS>().0.iter().position(|frame| frame[0] != 0.0).unwrap();
                assert!((onset as f64 - expected).abs() <= 1.0, "{rate} Hz, {speed}x, match {matched}, frame {onset} vs {expected}");
            }
        }
    }
}

#[test]
fn matching_samples_seek_into_indexed_tail_and_wrapped_loop() {
    for path in [RenderPath::Plain, RenderPath::FxGraph] {
        for speed in [0.5, 1.5] {
            for (end_ms, seek, expected) in [(None, 4.0, 11.0), (None, 4.5, 0.0), (Some(12.0), 8.0, 3.0)] {
                let mut h = new_harness(path);
                load_matching(&mut h, ScheduledSound { end_ms, ..sample_ramp() }, speed);
                h.seek(seek);
                assert_eq!(fill_ms(&mut h, 1)[0], expected / 32.0);
            }
        }
    }
}

#[test]
fn matching_samples_track_live_sync_through_loop_wrap_and_seek() {
    for path in [RenderPath::Plain, RenderPath::FxGraph] {
        let mut h = new_harness(path);
        load_matching(&mut h, ScheduledSound { end_ms: Some(12.0), ..sample_ramp() }, 1.5);
        h.seek(1.5);
        h.set_sync_rate_ratio(1.02);
        fill_ms(&mut h, 2);
        h.set_sync_rate_ratio(0.98);
        let mut four = [0.0; 4 * CHANNELS];
        h.fill(&mut four);
        // 16 frames at 1.53x read 12.24 source frames, wrapping once.
        assert!((four[0] - 1.24 / 32.0).abs() < TOLERANCE);
        let position = h.position_ms();
        let next = fill_ms(&mut h, 1)[0];
        assert!((next - 4.18 / 32.0).abs() < TOLERANCE);
        h.seek(position);
        assert!((fill_ms(&mut h, 1)[0] - next).abs() < TOLERANCE);
    }
}

#[test]
fn matching_samples_leave_raw_voices_and_subsequent_default_load_at_native_rate() {
    for path in [RenderPath::Plain, RenderPath::FxGraph] {
        for speed in [0.5, 1.5] {
            let mut h = new_harness(path);
            let load = h.prepare_load_with_sample_speed(None, vec![], speed, true);
            h.push_prepared_load(load);
            h.play(true);
            h.audition(sample_ramp().clip, 1.0);
            h.listen(Some(sample_ramp().clip));
            let raw = fill_ms(&mut h, 4);
            let load = h.prepare_load(None, vec![sample_ramp()], speed);
            h.push_prepared_load(load);
            h.seek(1.5);
            let default = fill_ms(&mut h, 4);
            let load = h.prepare_load_with_sample_speed(None, vec![sample_ramp()], speed, false);
            h.push_prepared_load(load);
            h.seek(1.5);
            assert_eq!(fill_ms(&mut h, 4), default);
            assert_eq!(default[4 * CHANNELS], 3.0 / 32.0);
            assert!(default[24 * CHANNELS..].iter().all(|&x| x == 0.0));
            assert!(raw.iter().zip(default).all(|(&x, y)| x == 2.0 * y));
        }
    }
}
