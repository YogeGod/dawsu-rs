use super::Focus;
use crate::{
    Attack, CANCELLED, Line,
    analysis::{self, Audio},
};

#[cfg(test)]
mod tests;

fn check(cancel: &dyn Fn() -> bool) -> Result<(), String> {
    if cancel() { Err(CANCELLED.into()) } else { Ok(()) }
}

fn peak(samples: &[f32], cancel: &dyn Fn() -> bool) -> Result<f32, String> {
    let mut level = 0f32;
    for block in samples.chunks(32768) {
        check(cancel)?;
        for &x in block {
            if !x.is_finite() {
                return Err("The sound contains broken values.".into());
            }
            level = level.max(x.abs());
        }
    }
    Ok(level)
}

const NO_MEMORY: &str = "Not enough memory to scan this passage.";

fn copy_pcm(source: &[f32], padding: usize, cancel: &dyn Fn() -> bool) -> Result<Vec<f32>, String> {
    check(cancel)?;
    let len = source.len().checked_add(padding.checked_mul(2).ok_or(NO_MEMORY)?).ok_or(NO_MEMORY)?;
    let mut pcm = Vec::new();
    pcm.try_reserve_exact(len).map_err(|_| NO_MEMORY)?;
    let pad_to = |pcm: &mut Vec<f32>, end: usize| -> Result<(), String> {
        while pcm.len() < end {
            check(cancel)?;
            pcm.resize((pcm.len() + 32768).min(end), 0.);
        }
        Ok(())
    };
    pad_to(&mut pcm, padding)?;
    for block in source.chunks(32768) {
        check(cancel)?;
        pcm.extend_from_slice(block);
    }
    pad_to(&mut pcm, len)?;
    Ok(pcm)
}

pub(super) fn scan(
    samples: &[f32],
    channels: usize,
    rate: u32,
    range: Option<(f64, f64)>,
    focus: Focus,
    cancel: &dyn Fn() -> bool,
    progress: &dyn Fn(f32),
) -> Result<(Vec<Line>, Vec<Attack>), String> {
    check(cancel)?;
    if channels == 0 || !samples.len().is_multiple_of(channels) || samples.is_empty() || !(8000..=384000).contains(&rate) {
        return Err("Cannot scan these audio frames.".into());
    }
    let frames = samples.len() / channels;
    let per_ms = f64::from(rate) / 1000.;
    let (left, right) = range.unwrap_or((0., frames as f64 / per_ms));
    if !(0. <= left && left < right && right <= frames as f64 / per_ms + 1e-6) {
        return Err("Choose a passage inside the song.".into());
    }
    let first = ((left * per_ms).floor() as usize).min(frames);
    let last = ((right * per_ms).ceil() as usize).min(frames);
    let start = first.saturating_sub(rate as usize);
    let end = last.saturating_add(rate as usize).min(frames);
    let source = &samples[start * channels..end * channels];
    let a = (first - start) * channels;
    let b = (last - start) * channels;
    let level = peak(&source[a..b], cancel)?;
    if level == 0. {
        progress(1.);
        return Ok((vec![], vec![]));
    }

    // Keep S1's noise floor local. Attenuate loud context and lift very faint
    // selections above its absolute floor. Ordinary full mixes stay borrowed.
    let gain = (0.1 / level).clamp(1., 1e8);
    let context_gain = |part: &[f32]| -> Result<f32, String> { Ok(gain * (level / peak(part, cancel)?.max(level))) };
    let scales = [(0..a, context_gain(&source[..a])?), (a..b, gain), (b..source.len(), context_gain(&source[b..])?)];
    // The edge detector needs 200 ms and excludes 24 ms at either end.
    let pad = if end - start < (rate as usize).div_ceil(5) { rate as usize / 10 + 1 } else { 0 };
    let mut owned;
    let pcm = if pad > 0 || focus != Focus::All || scales.iter().any(|(_, scale)| *scale != 1.) {
        let padding = pad.checked_mul(channels).ok_or(NO_MEMORY)?;
        owned = copy_pcm(source, padding, cancel)?;
        // Keep padding silent even when filtering the clip in reverse.
        let clip = &mut owned[padding..padding + source.len()];
        for (part, scale) in scales {
            if scale == 1. {
                continue;
            }
            for block in clip[part].chunks_mut(32768) {
                check(cancel)?;
                for x in block {
                    *x *= scale;
                }
            }
        }
        if focus != Focus::All {
            filter(clip, channels, rate, focus, cancel)?;
        }
        owned.as_slice()
    } else {
        source
    };
    let offset = (start as f64 - pad as f64) / per_ms;
    let mut result = analysis::run(Audio { samples: pcm, channels, rate }, cancel, progress)?;
    for line in &mut result.lines {
        line.time_ms += offset;
    }
    let mut hits = Vec::<Attack>::new();
    for mut hit in result.attacks {
        check(cancel)?;
        hit.time_ms += offset;
        if !(left..=right).contains(&hit.time_ms) {
            continue;
        }
        if focus != Focus::All {
            // S1 normalizes each frequency band separately. Discount edges
            // where the chosen filter removed almost all the original energy.
            let i = ((hit.time_ms - offset) * per_ms).round() as usize;
            let lo = (i.saturating_sub(pad + rate as usize / 250) * channels).max(a);
            let hi = ((i.saturating_sub(pad) + rate as usize / 50) * channels).min(b);
            let energy = |x: &[f32]| x.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
            let ratio = energy(&pcm[pad * channels + lo..pad * channels + hi]) / (energy(&source[lo..hi]) * f64::from(gain).powi(2)).max(1e-24);
            if ratio < 0.005 {
                continue;
            }
            hit.strength *= (ratio / 0.25).min(1.).sqrt();
        }
        if let Some(prev) = hits.last_mut().filter(|prev| hit.time_ms - prev.time_ms < 10.) {
            if hit.strength > prev.strength {
                *prev = hit;
            }
        } else {
            hits.push(hit);
        }
    }
    let mut weights: Vec<_> = hits.iter().map(|h| h.strength).collect();
    let idx = weights.len() * 9 / 10;
    if !weights.is_empty() {
        let reference = weights.select_nth_unstable_by(idx, f64::total_cmp).1.max(1.8);
        for hit in &mut hits {
            hit.strength = (hit.strength / reference).min(1.25);
        }
    }
    Ok((result.lines, hits))
}

// Filter forward and backward to avoid delaying the attack. Keep channels
// separate so that opposite stereo phases cannot cancel.
fn filter(pcm: &mut [f32], channels: usize, rate: u32, focus: Focus, cancel: &dyn Fn() -> bool) -> Result<(), String> {
    let hz = if focus == Focus::Bass { 220. } else { 1500. };
    let decay = (-std::f64::consts::TAU * hz / f64::from(rate)).exp();
    for ch in 0..channels {
        for reverse in [false, true] {
            let mut low = 0.;
            for i in 0..pcm.len() / channels {
                if i % 16384 == 0 {
                    check(cancel)?;
                }
                let index = if reverse { pcm.len() / channels - 1 - i } else { i };
                let x = &mut pcm[index * channels + ch];
                low += (1. - decay) * (f64::from(*x) - low);
                *x = if focus == Focus::Bass { low } else { f64::from(*x) - low } as f32;
            }
        }
    }
    Ok(())
}
