use crate::{AttackBand, AttackColor};

pub(super) fn color(energy: &[[f64; 8]], time_ms: f64, strength: f64, crisp: f64) -> AttackColor {
    // S1's FFT windows are centered. Leave a gap before the edge to keep the
    // onset out of the baseline, then catch both short clicks and slower bass.
    let at = ((time_ms / 4.).round() as usize).min(energy.len());
    let before = &energy[at.saturating_sub(7)..at.saturating_sub(3)];
    let after = &energy[at.saturating_sub(1)..(at + 4).min(energy.len())];
    let mut rise = [0f64; 8];
    for (i, value) in rise.iter_mut().enumerate() {
        let floor = before.iter().map(|row| row[i]).sum::<f64>() / before.len().max(1) as f64;
        *value = after.iter().map(|row| row[i] - floor).fold(0., f64::max);
    }
    // Peaks keep broad frequency groups from winning by bin count. A flat
    // broadband click reaches the highest band too.
    let low = rise[0].max(rise[1]); // 25–270 Hz
    let mid = rise[2].max(rise[3]).max(rise[4]); // 270–1750 Hz
    let high = rise[5].max(rise[6]).max(rise[7]);
    let peak = low.max(mid).max(high);
    let band = if high == peak {
        AttackBand::High
    } else if mid == peak {
        AttackBand::Mid
    } else {
        AttackBand::Low
    };
    // Saturate smoothly at S1's edge scale so a single loud hit cannot dim the song.
    let emphasis = (0.8 * strength / (strength + 1.8) + 0.2 * crisp) * peak / (peak + 0.03);
    AttackColor { band, intensity: emphasis.clamp(0., 1.) as f32 }
}

#[cfg(test)]
mod tests {
    use crate::{AttackBand, analyze};
    use std::f32::consts::TAU;

    #[test]
    fn a_bright_edge_over_steady_bass_gets_brighter_with_strength_and_clarity() {
        let mut energy = [[0.; 8]; 12];
        for row in &mut energy {
            row[0] = 3.;
        }
        energy[11][6] = 0.5;
        let weak = super::color(&energy, 44., 0.4, 0.);
        let strong = super::color(&energy, 44., 4., 0.);
        let clear = super::color(&energy, 44., 4., 1.);
        assert_eq!(clear.band, AttackBand::High);
        assert!(weak.intensity < strong.intensity && strong.intensity < clear.intensity);
        assert_eq!(super::color(&[], 0., 4., 1.).intensity, 0.);
    }

    #[test]
    fn colors_follow_the_sound_at_each_edge_even_without_a_pulse() {
        let hits = [(100, 6700., AttackBand::High), (370, 75., AttackBand::Low), (710, 830., AttackBand::Mid)];
        for gain in [0.8, 0.04] {
            let mut samples = vec![0.; 24000];
            for (ms, hz, _) in hits {
                for (i, sample) in samples[ms * 24..].iter_mut().take(1440).enumerate() {
                    let t = i as f32 / 24000.;
                    *sample = gain * (TAU * hz * t).sin() * (-65. * t).exp();
                }
            }
            let found = analyze(&samples, 1, 24000, &|| false, &|_| {}).unwrap();
            assert!(found.pulse.is_empty());
            assert_eq!(found.attacks.len(), found.attack_colors.len());
            assert!(found.attack_colors.iter().all(|c| (0.0..=1.0).contains(&c.intensity)));
            for (ms, _, band) in hits {
                let index = found.attacks.iter().position(|a| (a.time_ms - ms as f64).abs() < 8.).unwrap();
                assert_eq!(found.attack_colors[index].band, band);
                assert!(found.attack_colors[index].intensity > 0.);
            }
        }
    }

    #[test]
    fn quiet_and_short_clips_have_no_stray_colors() {
        for samples in [&[0.0][..], &[0.; 4000], &[1e-10; 4000]] {
            let found = analyze(samples, 1, 8000, &|| false, &|_| {}).unwrap();
            assert!(found.attacks.is_empty() && found.attack_colors.is_empty());
        }
    }
}
