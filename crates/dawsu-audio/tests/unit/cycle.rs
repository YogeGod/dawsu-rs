use super::cycle_step;
use crate::{LiveAudioSource, Mixer};

const RATE: u32 = 48_000;
const MPF: f64 = 1000.0 / RATE as f64;

#[test]
fn loop_wraps_at_right_and_splits_block() {
    // Before R: no jump, the boundary is R, 100 ms away.
    assert_eq!(cycle_step(400.0, Some((100.0, 500.0)), MPF), (None, Some(4800)));
    // At R: jump to L.
    assert_eq!(cycle_step(500.0, Some((100.0, 500.0)), MPF).0, Some(100.0));
    // Past R: jump to L.
    assert_eq!(cycle_step(600.0, Some((100.0, 500.0)), MPF).0, Some(100.0));
}

#[test]
fn loop_boundary_measured_from_left_after_wrap() {
    assert_eq!(cycle_step(500.0, Some((100.0, 500.0)), MPF), (Some(100.0), Some(19_200)));
}

#[test]
fn skip_jumps_from_right_to_left_once() {
    // R = 100 before L = 500: playback skips 100..500.
    let skip = Some((500.0, 100.0));
    assert_eq!(cycle_step(50.0, skip, MPF), (None, Some(2400)));
    assert_eq!(cycle_step(100.0, skip, MPF), (Some(500.0), None));
    // After the jump the position is L, where nothing more happens.
    assert_eq!(cycle_step(500.0, skip, MPF), (None, None));
}

#[test]
fn skip_epsilon_before_right_jumps_without_a_one_frame_block() {
    // Float drift can leave the position a hair short of R; that must count as R.
    let skip = Some((500.0, 100.0));
    assert_eq!(cycle_step(100.0 - MPF * 1e-5, skip, MPF), (Some(500.0), None));
    let lp = Some((100.0, 500.0));
    assert_eq!(cycle_step(500.0 - MPF * 1e-5, lp, MPF).0, Some(100.0));
}

#[test]
fn start_inside_skip_span_jumps_to_left() {
    assert_eq!(cycle_step(300.0, Some((500.0, 100.0)), MPF), (Some(500.0), None));
}

#[test]
fn past_left_in_skip_mode_has_no_boundary() {
    assert_eq!(cycle_step(900.0, Some((500.0, 100.0)), MPF), (None, None));
}

#[test]
fn equal_locators_do_nothing() {
    assert_eq!(cycle_step(300.0, Some((300.0, 300.0)), MPF), (None, None));
    assert_eq!(cycle_step(300.0, None, MPF), (None, None));
    assert_eq!(cycle_step(300.0, Some((f64::NAN, 500.0)), MPF), (None, None));
}

/// Fills each block with 0.1, or 0.5 for the first block after a reset, and records calls.
struct ResetMarker {
    was_reset: bool,
}
impl LiveAudioSource for ResetMarker {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _: u32, _: bool) {
        left.fill(0.0);
        right.fill(0.0);
    }
    fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], _: u32, _: bool, _: f64, _: f64) {
        let v = if std::mem::take(&mut self.was_reset) { 0.5 } else { 0.1 };
        left.fill(v);
        right.fill(v);
    }
    fn reset(&mut self) {
        self.was_reset = true;
    }
}

fn skip_mixer(position_ms: f64) -> Mixer {
    let mut mixer = Mixer::new(RATE);
    mixer.playing = true;
    mixer.limiter_enabled = false;
    mixer.cycle = Some((500.0, 100.0));
    mixer.seek(position_ms);
    mixer.set_live_source(Some(Box::new(ResetMarker { was_reset: false })));
    mixer
}

#[test]
fn mixer_skip_range_splits_block_and_resets_once() {
    // 64 frames before R = 100 ms, then the jump to L = 500 ms.
    let mut mixer = skip_mixer(100.0 - 64.0 * MPF);
    let mut out = vec![0.0_f32; 256 * 2];
    mixer.render(&mut out, 2);

    assert!((out[0] - 0.1).abs() < 1e-6);
    assert!((out[63 * 2] - 0.1).abs() < 1e-6, "pre-skip frames end exactly at R");
    assert!((out[64 * 2] - 0.5).abs() < 1e-6, "the reset source sounds right after the jump");
    assert!((out[255 * 2] - 0.5).abs() < 1e-6, "no second split after L");
    let expected = 500.0 + 192.0 * MPF;
    assert!((mixer.position_ms - expected).abs() < 1e-6, "expected {expected}, got {}", mixer.position_ms);
}

#[test]
fn mixer_skip_jump_counts_as_a_wrap() {
    let mut mixer = skip_mixer(100.0 - 64.0 * MPF);
    let mut out = vec![0.0_f32; 1024 * 2];
    mixer.render(&mut out, 2);
    assert_eq!(mixer.cycle_wraps, 1, "one skip, then playback runs on past L");
}

#[test]
fn mixer_play_from_inside_skip_span_jumps_to_left_first() {
    let mut mixer = skip_mixer(300.0);
    let mut out = vec![0.0_f32; 128 * 2];
    mixer.render(&mut out, 2);
    assert_eq!(mixer.cycle_wraps, 1);
    assert!((mixer.position_ms - (500.0 + 128.0 * MPF)).abs() < 1e-6);
}
