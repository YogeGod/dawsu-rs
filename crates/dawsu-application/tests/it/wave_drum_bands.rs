//! The Song row's drum colors start in `waveform::analyse` (R-SONG-WAVE-CUBASE): in one song with
//! a synthetic kick, snare and hi-hat, each hit makes its own band (low, mid, high) the strongest.

use dawsu_application::waveform::analyse;
use dawsu_audio::AudioClip;
use std::f32::consts::TAU;

const RATE: u32 = 44_100;

fn kick(t: f32) -> f32 {
    (TAU * 55.0 * t).sin()
}

fn snare(t: f32) -> f32 {
    (TAU * 400.0 * t).sin() * 0.55 + (TAU * 900.0 * t).sin() * 0.45
}

fn hat(t: f32) -> f32 {
    (TAU * 7000.0 * t).sin() * 0.55 + (TAU * 9500.0 * t).sin() * 0.45
}

/// The strongest band (0 low, 1 mid, 2 high) over the loud bins from `from` to `to` (0-1 of the song).
fn strongest(bins: &[dawsu_application::WaveBin], from: f32, to: f32) -> usize {
    let (a, b) = ((from * bins.len() as f32) as usize, (to * bins.len() as f32) as usize);
    let loud: Vec<_> = bins[a..b].iter().filter(|bin| bin.amp_l > 0.2).collect();
    assert!(!loud.is_empty(), "the hit at {from} is loud");
    let n = loud.len() as f32;
    let sums = [loud.iter().map(|b| b.low).sum::<f32>() / n, loud.iter().map(|b| b.mid).sum::<f32>() / n, loud.iter().map(|b| b.high).sum::<f32>() / n];
    (0..3).max_by(|&x, &y| sums[x].total_cmp(&sums[y])).unwrap()
}

#[test]
fn a_kick_snare_and_hat_each_make_their_band_the_strongest() {
    // 1.5 s of mono: a kick at 0 s, a snare at 0.5 s and a hat at 1 s, each 200 ms and decaying.
    let samples = (0..RATE as usize * 3 / 2)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            let (slot, local) = ((t / 0.5) as usize, t % 0.5);
            if local >= 0.2 {
                return 0.0;
            }
            let wave = [kick, snare, hat][slot.min(2)];
            wave(local) * 0.9 * (-local * 15.0).exp()
        })
        .collect();
    let bins = analyse(&AudioClip { samples, channels: 1, sample_rate: RATE });
    assert_eq!(strongest(&bins, 0.0, 1.0 / 3.0), 0, "kick: low band");
    assert_eq!(strongest(&bins, 1.0 / 3.0, 2.0 / 3.0), 1, "snare: mid band");
    assert_eq!(strongest(&bins, 2.0 / 3.0, 1.0), 2, "hat: high band");
}
