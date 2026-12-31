use super::*;

const RATE: u32 = 44_100;

/// A stereo 3 kHz hit after `silence` frames, rising over `attack` ms.
fn hit(silence: usize, attack: f32) -> Vec<f32> {
    let mut pcm = vec![0.0; silence * 2];
    pcm.extend((0..8_820).flat_map(|i| {
        let ms = i as f32 / 44.1;
        let v = ((ms + 0.01) / attack).min(1.0) * (-ms / 40.0).exp() * (ms * 3.0 * std::f32::consts::TAU + 0.5).sin();
        [0.8 * v, 0.6 * v]
    }));
    pcm
}

#[test]
fn only_the_silence_is_cut_and_the_hit_stays_as_it_is() {
    for (silence, attack, delay) in [(22, 0.01, 0), (529, 0.01, 0), (22, 8.0, 2), (529, 300.0, 2)] {
        let dry = hit(silence, attack);
        let mut wet = dry.clone();
        assert!(cut_leading_silence(&mut wet, 2));
        assert!(wet == dry[silence * 2..], "sample for sample");
        assert!(delay_ms(&dry, 2, RATE) > delay_ms(&wet, 2, RATE) || silence < 45);
        assert_eq!(delay_ms(&wet, 2, RATE) > 0, delay > 0, "a natural attack is kept, delay {}", delay_ms(&wet, 2, RATE));
        assert!(!cut_leading_silence(&mut wet, 2), "a sound on time is left alone");
    }
}

#[test]
fn half_a_ms_of_padding_is_what_mapset_verifier_shows_as_1_ms() {
    // A click: its first 0.4 ms is quieter than half the peak, which 0.5 ms of padding pushes past the first ms.
    let mut padded = vec![0.0; 22 * 2];
    padded.extend((0..4_410).flat_map(|i| [0.9 * (i as f32 / 60.0).min(1.0) * (-(i as f32) / 900.0).exp() + 0.001; 2]));
    assert_eq!(delay_ms(&padded, 2, RATE), 1);
    cut_leading_silence(&mut padded, 2);
    assert_eq!(delay_ms(&padded, 2, RATE), 0);
}

#[test]
fn silence_and_broken_samples_are_safe() {
    for mut pcm in [Vec::new(), vec![0.0; 900], vec![f32::NAN; 900], vec![0.1; 7]] {
        let before = pcm.len();
        assert!(!cut_leading_silence(&mut pcm, 2) && pcm.len() == before);
        assert_eq!(delay_ms(&pcm, 2, RATE), 0);
    }
}
