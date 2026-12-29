//! The parts of NumPy and SciPy that S1 relies on, with the same edges, ties and order of adding.

mod filters;
mod resample;

pub(crate) use filters::{gaussian, maximum, uniform};
pub(crate) use resample::resample;

use super::Features;

/// Adds in NumPy's pairwise order, so that long sums round the same way.
fn sum(x: &[f64]) -> f64 {
    if x.len() < 8 {
        return x.iter().fold(0.0, |total, v| total + v);
    }
    if x.len() > 128 {
        let half = x.len() / 2;
        let (left, right) = x.split_at(half - half % 8);
        return sum(left) + sum(right);
    }
    let (blocks, rest) = x.as_chunks::<8>();
    let mut r = [0.0; 8];
    for block in blocks {
        for (total, v) in r.iter_mut().zip(block) {
            *total += v;
        }
    }
    let total = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
    rest.iter().fold(total, |total, v| total + v)
}

/// 0 for an empty slice.
pub(crate) fn mean(x: &[f64]) -> f64 {
    if x.is_empty() { 0.0 } else { sum(x) / x.len() as f64 }
}

/// The values at sorted places `at` and `at + 1`. The second repeats the first at the end.
fn neighbors(x: &[f64], at: usize) -> (f64, f64) {
    let mut x = x.to_vec();
    let (_, &mut low, above) = x.select_nth_unstable_by(at, f64::total_cmp);
    (low, above.iter().copied().min_by(f64::total_cmp).unwrap_or(low))
}

/// Linear percentile, `p` from 0 to 100. 0 for an empty slice, NaN when a value is NaN.
pub(crate) fn percentile(x: &[f64], p: f64) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    if p.is_nan() || x.iter().any(|v| v.is_nan()) {
        return f64::NAN;
    }
    let place = (x.len() - 1) as f64 * (p.clamp(0.0, 100.0) / 100.0);
    let (low, high) = neighbors(x, place as usize);
    let part = place.fract();
    if part >= 0.5 { high - (high - low) * (1.0 - part) } else { low + (high - low) * part }
}

/// 0 for an empty slice, NaN when a value is NaN.
pub(crate) fn median(x: &[f64]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    if x.iter().any(|v| v.is_nan()) {
        return f64::NAN;
    }
    let (low, high) = neighbors(x, (x.len() - 1) / 2);
    // NumPy takes the mean even for a single middle value, so a median of -0 becomes +0.
    if x.len().is_multiple_of(2) { mean(&[low, high]) } else { mean(&[low]) }
}

/// Rounds to a 16-bit float and back, half to even.
pub(crate) fn half(x: f64) -> f64 {
    let size = x.abs();
    if x.is_nan() || size == 0.0 {
        return x;
    }
    // Halfway between the largest 16-bit float and the next power of two.
    if size >= 65_520.0 {
        return f64::INFINITY.copysign(x);
    }
    let exponent = ((size.to_bits() >> 52) as i32 - 1023).max(-14);
    let step = 2f64.powi(exponent - 10);
    ((size / step).round_ties_even() * step).copysign(x)
}

/// Value at place `at` between `x[i]` and `x[i + 1]`.
fn between(x: &[f64], i: usize, at: f64) -> f64 {
    x[i] + (at - i as f64) * (x[i + 1] - x[i])
}

/// Reads a curve with one value every 4 ms. It holds its ends.
pub(crate) fn read(x: &[f64], t_ms: f64) -> f64 {
    if x.len() < 2 {
        return x.first().copied().unwrap_or(0.0);
    }
    let at = (t_ms * 0.25).clamp(0.0, x.len() as f64 - 1.001);
    between(x, at as usize, at)
}

/// Reads `x` at the fractional index `u`. Outside, the first or last step goes on.
pub(crate) fn interpolate(u: f64, x: &[f64]) -> f64 {
    if x.len() < 2 {
        return x.first().copied().unwrap_or(0.0);
    }
    between(x, u.floor().clamp(0.0, (x.len() - 2) as f64) as usize, u)
}

/// Change of sound and harmony every 4 ms, evened out over time, from -2 to 2.
pub(crate) fn hue(q: &Features) -> Vec<f64> {
    let change: Vec<f64> =
        q.col[4].iter().zip(&q.col[5]).zip(&q.col[6]).map(|((colour, short), medium)| 0.20 * colour + 0.46 * short + 0.34 * medium).collect();
    let local = uniform(&change, 500, true);
    let signed: Vec<f64> = change.iter().zip(&local).map(|(c, m)| c - m).collect();
    let squares: Vec<f64> = signed.iter().map(|v| v * v).collect();
    let spread: Vec<f64> = uniform(&squares, 625, true).into_iter().map(|v| v.max(0.0).sqrt()).collect();
    let floor = (median(&spread) * 0.48).max(0.08);
    signed.iter().zip(&spread).map(|(v, d)| (v / d.max(floor)).clamp(-2.0, 2.0)).collect()
}

/// Both attack curves and the eight colour curves every 4 ms, each scaled by its own range.
pub(crate) fn pool_grid(q: &Features) -> [Vec<f64>; 10] {
    let n = q.col.iter().map(Vec::len).min().unwrap_or(0).min(q.s.len().div_ceil(4)).min(q.a.len().div_ceil(4));
    std::array::from_fn(|row| {
        let raw: Vec<f64> = match row {
            0 => q.s.iter().step_by(4).take(n).copied().collect(),
            1 => q.a.iter().step_by(4).take(n).copied().collect(),
            _ => q.col[row - 2][..n].to_vec(),
        };
        let mut curve = if row < 6 { maximum(&raw, 9) } else { gaussian(&raw, 1.6) };
        let low = percentile(&curve, 25.0);
        let range = (percentile(&curve, 95.0) - low).max(0.05);
        for v in &mut curve {
            *v = ((*v - low) / range).clamp(-0.3, 1.6);
        }
        curve
    })
}

#[cfg(test)]
mod tests;
