//! Running filters over one curve, as in `scipy.ndimage`.

use super::sum;
use std::collections::VecDeque;

/// `x` with `left` and `right` values added. `nearest` repeats the end value, otherwise the curve is
/// mirrored with its end value twice (d c b a | a b c d | d c b a).
fn extend(x: &[f64], left: usize, right: usize, nearest: bool) -> Vec<f64> {
    let n = x.len();
    let mirrored = |far: usize| {
        let place = far % (2 * n);
        if place < n { place } else { 2 * n - 1 - place }
    };
    let mut out = Vec::with_capacity(left + n + right);
    out.extend((0..left).rev().map(|far| x[if nearest { 0 } else { mirrored(far) }]));
    out.extend_from_slice(x);
    out.extend((0..right).map(|far| x[n - 1 - if nearest { 0 } else { mirrored(far) }]));
    out
}

/// Mean of `size` neighbors. An even window reaches one further to the left.
pub(crate) fn uniform(x: &[f64], size: usize, nearest: bool) -> Vec<f64> {
    if x.is_empty() || size == 0 {
        return x.to_vec();
    }
    let wide = extend(x, size / 2, size - size / 2 - 1, nearest);
    let width = size as f64;
    // SciPy keeps one running sum. The last bits depend on it.
    let mut total = wide[..size].iter().fold(0.0, |total, v| total + v);
    let mut out = Vec::with_capacity(x.len());
    out.push(total / width);
    for (old, new) in wide.iter().zip(&wide[size..]) {
        total += new - old;
        out.push(total / width);
    }
    out
}

/// Largest of `size` neighbors with mirrored ends. An even window reaches one further to the left.
pub(crate) fn maximum(x: &[f64], size: usize) -> Vec<f64> {
    if x.is_empty() || size < 2 {
        return x.to_vec();
    }
    let wide = extend(x, size / 2, size - size / 2 - 1, false);
    // Places whose value can still become the largest, in falling order of value.
    let mut open: VecDeque<usize> = VecDeque::new();
    let mut out = Vec::with_capacity(x.len());
    for (i, &v) in wide.iter().enumerate() {
        while open.back().is_some_and(|&j| wide[j] <= v) {
            open.pop_back();
        }
        open.push_back(i);
        if open[0] + size <= i {
            open.pop_front();
        }
        if i + 1 >= size {
            out.push(wide[open[0]]);
        }
    }
    out
}

/// Gaussian smoothing with mirrored ends, cut off at four times `sigma`.
pub(crate) fn gaussian(x: &[f64], sigma: f64) -> Vec<f64> {
    if x.is_empty() || !sigma.is_finite() || sigma <= 0.0 {
        return x.to_vec();
    }
    let radius = (4.0 * sigma + 0.5) as usize;
    let slope = -0.5 / (sigma * sigma);
    let mut kernel: Vec<f64> = (0..=2 * radius).map(|i| (slope * (i as f64 - radius as f64).powi(2)).exp()).collect();
    let total = sum(&kernel);
    kernel.iter_mut().for_each(|w| *w /= total);
    let wide = extend(x, radius, radius, false);
    wide.windows(2 * radius + 1)
        .map(|near| {
            // From the outside in, both sides at once.
            (0..radius).fold(near[radius] * kernel[radius], |total, j| total + (near[j] + near[2 * radius - j]) * kernel[j])
        })
        .collect()
}
