use super::*;
fn hit(rate: u32, lead: usize, duration: usize, hz: f32, gain: f32) -> AudioClip {
    let samples = (0..rate as usize / 3)
        .map(|i| {
            let t = i as f32 / rate as f32 - lead as f32 / 1000.;
            if (0.0..duration as f32 / 1000.).contains(&t) { gain * (t * hz * std::f32::consts::TAU).cos() } else { 0. }
        })
        .collect();
    AudioClip { samples, sample_rate: rate, channels: 1 }
}
#[test]
fn attack_match_aligns_levels_rates_and_ignores_padding() {
    let reference = measure(&hit(48000, 0, 215, 440., 0.2), 25).unwrap();
    let short = measure(&hit(44100, 41, 90, 440., 0.8), 25).unwrap();
    let wrong = measure(&hit(48000, 0, 90, 3100., 0.2), 25).unwrap();
    assert!((short.wave.duration_ms - 90.).abs() < 0.1);
    assert!(reference.wave.duration_ms > 214.);
    assert!((short.wave.onset_ms - 41.).abs() < 0.1);
    assert!(short.wave.peaks[0] == 0. && short.wave.peaks[40] > 0.9);
    assert!(reference.similarity(&short) > 0.95);
    assert!(reference.similarity(&wrong) < 0.5);
}
#[test]
fn attack_match_silence_repeat_and_isolated_spike() {
    assert!(measure(&hit(48000, 0, 90, 440., 0.0009), 25).is_none());
    let mut clip = hit(48000, 0, 90, 440., 0.8);
    clip.samples[9600..10080].fill(0.003);
    clip.samples[12000] = 0.1;
    assert!((measure(&clip, 25).unwrap().wave.duration_ms - 210.).abs() < 0.1);
}
