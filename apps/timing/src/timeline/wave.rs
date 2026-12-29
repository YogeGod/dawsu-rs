//! One signed envelope per device pixel. Only the displayed signal follows solo.
use crate::theme;
use dawsu_timing_session::{Attack, AttackColor, Document};
use eframe::egui;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Column {
    pub min: f32,
    pub max: f32,
    pub rms: f32,
    pub tint: Option<(egui::Color32, f32)>,
    pub onset: bool,
}

pub(super) fn columns(doc: &Document, start_ms: f64, end_ms: f64, width: usize, overview: bool, plain: bool) -> Vec<Column> {
    let step = (end_ms - start_ms) / width as f64;
    if !step.is_finite() || step <= 0. {
        return vec![Column::default(); width];
    }
    let mut out = if step <= 0.4 {
        let mix = &doc.source.clip;
        let signal = if overview { (mix.samples.as_slice(), mix.channels, mix.sample_rate) } else { doc.display_samples() };
        let mut out = vec![Column::default(); width];
        pcm(&mut out, signal, start_ms, step);
        out
    } else {
        let levels = if overview { &doc.waveform } else { doc.display_waveform() };
        levels
            .pixels(start_ms, step, width)
            .into_iter()
            .map(|pixel| pixel.map_or_else(Column::default, |p| Column { min: p.min, max: p.max, rms: p.rms, ..Default::default() }))
            .collect()
    };
    if !plain {
        tint(&mut out, &doc.analysis.attacks, &doc.analysis.attack_colors, start_ms, step, overview);
    }
    out
}

fn pcm(out: &mut [Column], (samples, channels, rate): (&[f32], usize, u32), start: f64, step: f64) {
    let Some(frames) = samples.len().checked_div(channels) else { return };
    if frames == 0 || rate == 0 {
        return;
    }
    // Compute each shared boundary once. Remove rounding noise at integral
    // sample positions before taking ceil for both ends of [left, right).
    let frame = |x: usize| {
        let t = start + x as f64 * step;
        let f = t * f64::from(rate) / 1000.;
        let tolerance = 4. * f64::EPSILON * (start.abs() + t.abs()) * f64::from(rate) / 1000.;
        if (f - f.round()).abs() <= tolerance { f.round() } else { f }
    };
    let clean = |v: f32| if v.is_finite() { v.clamp(-1., 1.) } else { 0. };
    let mut left = frame(0);
    for (x, pixel) in out.iter_mut().enumerate() {
        let right = frame(x + 1);
        let a = left;
        left = right;
        if right <= 0. || a >= frames as f64 || right <= a {
            continue;
        }
        let first = a.ceil() as usize;
        let end = (right.ceil() as usize).min(frames);
        if first < end {
            *pixel = envelope(samples[first * channels..end * channels].iter().copied().map(clean));
        } else {
            // Between sample instants, interpolate each channel independently.
            // Hold the final frame only until the actual end of the clip.
            let i = a.floor() as usize;
            let j = (i + 1).min(frames - 1);
            let fraction = a.fract() as f32;
            *pixel = envelope((0..channels).map(|ch| {
                let v = clean(samples[i * channels + ch]);
                v + (clean(samples[j * channels + ch]) - v) * fraction
            }));
        }
    }
}

fn envelope(values: impl ExactSizeIterator<Item = f32>) -> Column {
    let count = values.len();
    let mut min = 1_f32;
    let mut max = -1_f32;
    let mut energy = 0_f64;
    for v in values {
        min = min.min(v);
        max = max.max(v);
        energy += f64::from(v).powi(2);
    }
    Column { min, max, rms: (energy / count as f64).sqrt() as f32, ..Default::default() }
}

fn display_peak(strength: f32) -> f32 {
    // Cubic ease-out keeps moderate hits away from the grey midpoint of the cyan/orange blend.
    1. - (1. - strength).powi(3)
}

fn tint(out: &mut [Column], attacks: &[Attack], colors: &[AttackColor], start: f64, step: f64, overview: bool) {
    // Sorted mix attacks. Include releases entering the view from the left.
    let lookback = if overview { 0. } else { 22_f64.max(3. * step) };
    let first = attacks.partition_point(|hit| hit.time_ms < start - lookback);
    let Some(colors) = colors.get(first..) else { return };
    // Compete on the original decaying intensity. Overview has no tails, so
    // it can defer the display curve until after thinning.
    let mut scores = if overview { Vec::new() } else { vec![0.; out.len()] };
    for (hit, color) in attacks[first..].iter().zip(colors) {
        if !hit.time_ms.is_finite() || hit.time_ms < 0. || !color.intensity.is_finite() || color.intensity <= 0. {
            continue;
        }
        let x = (hit.time_ms - start) / step;
        let tolerance = 4. * f64::EPSILON * (hit.time_ms + start.abs()) / step;
        let x = if (x - x.round()).abs() <= tolerance { x.round() } else { x };
        if x >= out.len() as f64 {
            break;
        }
        if !x.is_finite() {
            continue;
        }
        let strength = color.intensity.min(1.);
        let hue = theme::hit_color(color.band);
        let begin = x.floor() as usize;
        if overview {
            let p = &mut out[begin];
            if (p.min != 0. || p.max != 0.) && p.tint.is_none_or(|(_, old)| strength > old) {
                p.tint = Some((hue, strength));
                p.onset = true;
            }
            continue;
        }
        let peak = display_peak(strength);
        let duration = ((5. + 17. * f64::from(strength)) / step).max(3.);
        let end = ((x + duration).ceil() as usize).min(out.len());
        for (offset, p) in out[begin..end].iter_mut().enumerate() {
            if p.min == 0. && p.max == 0. {
                continue;
            }
            let age = (begin + offset) as f64 - x;
            let fade = (1. - age.max(0.) / duration) as f32;
            let amount = strength * fade;
            let score = &mut scores[begin + offset];
            if p.tint.is_none() || amount > *score {
                *score = amount;
                p.tint = Some((hue, peak * fade));
                p.onset = age <= 0.;
            }
        }
    }
    if overview {
        // Keep only the strongest actual edge per four device pixels.
        for group in out.chunks_mut(4) {
            let best = group.iter().enumerate().filter_map(|(i, p)| Some((i, p.tint?.1))).max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((index, _)) = best {
                for (i, p) in group.iter_mut().enumerate() {
                    if i == index {
                        p.tint = p.tint.map(|(hue, strength)| (hue, display_peak(strength)));
                    } else {
                        p.tint = None;
                        p.onset = false;
                    }
                }
            }
        }
    }
}
