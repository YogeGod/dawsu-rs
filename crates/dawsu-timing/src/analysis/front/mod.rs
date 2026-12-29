//! S1's millisecond attack curves and 4 ms sound colour.
mod attacks;
mod colour;
mod spectrum;
#[cfg(test)]
mod tests;

use crate::analysis::{Audio, Features, numeric::percentile};

pub(crate) fn describe(audio: Audio<'_>, cancel: &dyn Fn() -> bool) -> Option<Features> {
    if cancel()
        || audio.channels == 0
        || audio.samples.is_empty()
        || !audio.samples.len().is_multiple_of(audio.channels)
        || !(8000..=384000).contains(&audio.rate)
    {
        return None;
    }
    let n = (audio.frames() as f64 / f64::from(audio.rate) * 1000.) as usize;
    let mut q = Features { n, s: vec![0.; n], a: vec![0.; n], ..Features::default() };
    if n >= 100 {
        attacks::measure(audio, &mut q, cancel)?;
    }
    if n < 200 {
        q.col = std::array::from_fn(|_| vec![0.; 1 + n / 4]);
    } else {
        let novel = spectrum::bands(audio, &mut q, cancel)?;
        q.col = colour::sound_colour(novel, &q.energy, &q.chroma, cancel)?;
    }
    (!cancel()).then_some(q)
}

fn sorted(mut events: Vec<(f64, f64)>) -> (Vec<f64>, Vec<f64>) {
    events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    events.into_iter().unzip()
}

/// Edgefit with CFG.mix. Only attacks strictly less than 5 ms apart share weight.
pub(crate) fn combine(q: &Features) -> (Vec<f64>, Vec<f64>) {
    let (times, z, _) = &q.edge;
    if times.is_empty() {
        return (q.t.clone(), q.w.clone());
    }
    let norm = percentile(z, 97.).max(1.8);
    let mut used = vec![false; q.t.len()];
    let mut events = Vec::with_capacity(times.len() + q.t.len());
    const MIX: f64 = 0.85;
    for (&t, &height) in times.iter().zip(z) {
        let edge = (height.max(0.1) / norm).powf(1.4).min(1.6);
        if q.t.is_empty() {
            events.push((t, edge));
            continue;
        }
        let mut j = q.t.partition_point(|&x| x < t).min(q.t.len() - 1);
        if j > 0 && (q.t[j - 1] - t).abs() < (q.t[j] - t).abs() {
            j -= 1;
        }
        let near = (q.t[j] - t).abs() < 5.;
        used[j] |= near;
        events.push((t, MIX * edge + (1. - MIX) * if near { q.w[j] } else { 0. }));
    }
    for (i, &t) in q.t.iter().enumerate() {
        if !used[i] {
            events.push((t, (1. - MIX) * q.w[i]));
        }
    }
    sorted(events)
}

/// The final fit moves one fifth of the way toward the crisp onset.
pub(crate) fn focus(q: &Features) -> (Vec<f64>, Vec<f64>) {
    let (times, z, _) = &q.edge;
    if times.is_empty() {
        return combine(q);
    }
    let norm = percentile(z, 97.).max(1.8);
    let (confidence, locations) = &q.crisp;
    sorted(
        times
            .iter()
            .enumerate()
            .map(|(i, &t)| {
                let w = (z[i] / norm).min(1.25).powf(1.05);
                let evidence = ((confidence[i] - 0.12) / 0.88).max(0.);
                (0.8 * t + 0.2 * locations[i], 0.55 * evidence + (1. - 0.55) * w)
            })
            .collect(),
    )
}
