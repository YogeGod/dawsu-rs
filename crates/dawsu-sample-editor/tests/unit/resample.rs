use super::*;

/// The left and right side of a sound that has `frame` in its channels.
fn opened(frame: &[f32]) -> [f32; 2] {
    let source = AudioClip { samples: frame.repeat(16), channels: frame.len(), sample_rate: 48_000 };
    let clip = sanitize_and_prepare(&source).unwrap().clip;
    [clip.samples[0], clip.samples[1]]
}

#[test]
fn the_centre_of_a_5_1_sound_is_as_loud_on_both_sides() {
    let [left, right] = opened(&[0.0, 0.0, 0.8, 0.0, 0.0, 0.0]);
    assert!(left > 0.1);
    assert_eq!(left, right);
}

#[test]
fn the_front_of_a_5_1_sound_is_as_loud_on_both_sides() {
    let [left, right] = opened(&[0.8, 0.8, 0.0, 0.0, 0.0, 0.0]);
    assert!(left > 0.1);
    assert_eq!(left, right);
}

#[test]
fn the_bass_channel_of_a_5_1_sound_is_left_out() {
    assert_eq!(opened(&[0.0, 0.0, 0.0, 0.8, 0.0, 0.0]), [0.0, 0.0]);
}

#[test]
fn the_back_of_a_four_channel_sound_stays_on_its_side() {
    let [left, right] = opened(&[0.0, 0.0, 0.0, 0.8]);
    assert!(left == 0.0 && right > 0.1, "back right: {left} and {right}");
    let [left, right] = opened(&[0.0, 0.0, 0.8, 0.0]);
    assert!(left > 0.1 && right == 0.0, "back left: {left} and {right}");
}

#[test]
fn a_6_1_sound_keeps_its_sides() {
    let [left, right] = opened(&[0.0, 0.0, 0.0, 0.0, 0.8, 0.0, 0.0]);
    assert!(left > 0.05 && left == right, "back centre: {left} and {right}");
    let [left, right] = opened(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 0.0]);
    assert!(left > 0.1 && right == 0.0, "side left: {left} and {right}");
    let [left, right] = opened(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8]);
    assert!(left == 0.0 && right > 0.1, "side right: {left} and {right}");
}
