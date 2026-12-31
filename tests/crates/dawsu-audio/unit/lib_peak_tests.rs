use super::*;

#[test]
fn peaks_take_the_loudest_frame_of_each_bar_over_every_channel_scaled_to_the_loudest_bar() {
    let mono = AudioClip { samples: vec![0.0, 0.25, -0.5, 0.125, 0.0, 0.0, 0.0, 0.05], channels: 1, sample_rate: 8 };
    assert_eq!(mono.peaks(4), [0.5, 1.0, 0.0, 0.1]);
    // Stereo: frames interleave left and right; the louder channel counts.
    let stereo = AudioClip { samples: vec![0.1, -0.4, 0.2, 0.0], channels: 2, sample_rate: 8 };
    assert_eq!(stereo.peaks(2), [1.0, 0.5]);
    // More bars than frames: a bar without a frame is silent.
    assert_eq!(stereo.peaks(4), [0.0, 1.0, 0.0, 0.5]);
    let silent = AudioClip { samples: vec![0.0; 6], channels: 2, sample_rate: 8 };
    assert_eq!(silent.peaks(3), [0.0, 0.0, 0.0]);
    assert!(mono.peaks(0).is_empty());
}
