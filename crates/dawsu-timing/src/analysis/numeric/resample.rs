//! Changes the sample rate by a whole ratio, as `scipy.signal.resample_poly` does for 32-bit sound.

use super::sum;
use std::f64::consts::PI;

const KAISER_BETA: f64 = 5.0;
/// Zero crossings of the filter on each side.
const REACH: usize = 10;

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Modified Bessel function of the first kind, order 0. The series converges fast for x up to 5.
fn bessel_i0(x: f64) -> f64 {
    let quarter = x * x / 4.0;
    let (mut term, mut total, mut k) = (1.0, 1.0, 1.0);
    while term > total * 1e-18 {
        term *= quarter / (k * k);
        total += term;
        k += 1.0;
    }
    total
}

/// Low-pass with a Kaiser window. Cuts at the lower of both rates and makes up for the added zeros.
fn low_pass(up: usize, down: usize, cancel: &dyn Fn() -> bool) -> Option<Vec<f32>> {
    let cutoff = 1.0 / up.max(down) as f64;
    let middle = (REACH * up.max(down)) as f64;
    let edge = bessel_i0(KAISER_BETA);
    let count = 2 * REACH * up.max(down) + 1;
    let mut taps = Vec::with_capacity(count);
    for i in 0..count {
        if i % 4096 == 0 && cancel() {
            return None;
        }
        let far = i as f64 - middle;
        let angle = PI * if far == 0.0 { 1e-20 } else { cutoff * far };
        let window = bessel_i0(KAISER_BETA * (1.0 - (far / middle).powi(2)).max(0.0).sqrt()) / edge;
        taps.push(cutoff * (angle.sin() / angle) * window);
    }
    let total = sum(&taps);
    let mut filter = Vec::with_capacity(count);
    for block in taps.chunks(4096) {
        if cancel() {
            return None;
        }
        filter.extend(block.iter().map(|tap| (tap / total) as f32 * up as f32));
    }
    Some(filter)
}

/// One channel, `up / down` times as many samples, rounded up. Outside the sound there is silence.
/// A ratio with a zero gives nothing.
pub(crate) fn resample(x: &[f32], up: usize, down: usize, cancel: &dyn Fn() -> bool) -> Option<Vec<f32>> {
    if x.is_empty() || up == 0 || down == 0 {
        return Some(Vec::new());
    }
    let shared = gcd(up, down);
    let (up, down) = (up / shared, down / shared);
    if up == down {
        let mut out = Vec::with_capacity(x.len());
        for block in x.chunks(16384) {
            if cancel() {
                return None;
            }
            out.extend_from_slice(block);
        }
        return Some(out);
    }
    let taps = low_pass(up, down, cancel)?;
    let middle = taps.len() / 2;

    // The taps that meet real samples, for each place between two samples, oldest sample first.
    let row = taps.len().div_ceil(up);
    let mut rows = vec![0.0f32; row * up];
    for (i, tap) in taps.into_iter().enumerate() {
        if i % 16384 == 0 && cancel() {
            return None;
        }
        rows[(i % up) * row + row - 1 - i / up] = tap;
    }

    let count = (x.len() * up).div_ceil(down);
    let mut out = Vec::with_capacity(count);
    for k in 0..count {
        if k % 4096 == 0 && cancel() {
            return None;
        }
        let at = k * down + middle;
        let newest = at / up;
        let taps = &rows[(at % up) * row..][..row];
        // Sample `first + j - skip` meets tap `j`; `skip` taps lie before the sound.
        let skip = (row - 1).saturating_sub(newest);
        let first = (newest + 1).saturating_sub(row);
        let near = x.get(first..).unwrap_or_default();
        // S1 adds in 32 bits, in this order.
        out.push(taps[skip..].iter().zip(near).fold(0.0f32, |total, (tap, v)| total + v * tap));
    }
    Some(out)
}
