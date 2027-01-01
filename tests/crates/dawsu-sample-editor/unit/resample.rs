use super::*;

/// The left and right side of a sound that has `frame` in its channels.
fn opened(frame: &[f32]) -> [f32; 2] {
    let source = AudioClip { samples: frame.repeat(16), channels: frame.len(), sample_rate: 48_000 };
    let clip = sanitize_and_prepare(&source).unwrap().clip;
    [clip.samples[0], clip.samples[1]]
}

#[test]
fn a_surround_sound_keeps_its_sides_and_leaves_out_the_bass() {
    let [left, right] = opened(&[0.0, 0.0, 0.8, 0.0, 0.0, 0.0]);
    assert!(left > 0.1, "centre: {left}");
    assert_eq!(left, right, "centre");
    let [left, right] = opened(&[0.8, 0.8, 0.0, 0.0, 0.0, 0.0]);
    assert!(left > 0.1, "front: {left}");
    assert_eq!(left, right, "front");
    assert_eq!(opened(&[0.0, 0.0, 0.0, 0.8, 0.0, 0.0]), [0.0, 0.0], "the bass is left out");

    // Four channels.
    let [left, right] = opened(&[0.0, 0.0, 0.0, 0.8]);
    assert!(left == 0.0 && right > 0.1, "back right: {left} and {right}");
    let [left, right] = opened(&[0.0, 0.0, 0.8, 0.0]);
    assert!(left > 0.1 && right == 0.0, "back left: {left} and {right}");

    // 6.1.
    let [left, right] = opened(&[0.0, 0.0, 0.0, 0.0, 0.8, 0.0, 0.0]);
    assert!(left > 0.05 && left == right, "back centre: {left} and {right}");
    let [left, right] = opened(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 0.0]);
    assert!(left > 0.1 && right == 0.0, "side left: {left} and {right}");
    let [left, right] = opened(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8]);
    assert!(left == 0.0 && right > 0.1, "side right: {left} and {right}");
}
