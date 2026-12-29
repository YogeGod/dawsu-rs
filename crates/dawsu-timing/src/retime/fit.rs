use super::Method;
use crate::Attack;

#[cfg(test)]
mod tests;

// Search corrections in steps of 2 ms. Keep the fractional part of the original
// clock, including at the pins. Both models use the same path search.
const MID: usize = 17;
const BEAT_MS: std::ops::RangeInclusive<f64> = 99.999999..=2000.000001;
const N: usize = 2 * MID + 1;
const UNREACHABLE: f64 = f64::NEG_INFINITY;

fn shift(k: usize) -> f64 {
    2. * (k as f64 - MID as f64)
}

#[derive(Clone, Copy)]
struct Target {
    time: f64,
    fraction: f64,
    weight: f64,
}

// clocktight assigns each observation once on the original clock. A later
// correction may improve that match, but cannot change the assigned rhythm.
fn attach(times: &[f64], interrupted: &[bool], groups: &mut [Vec<Target>], hit: Attack) {
    if hit.strength <= 0.42 {
        return;
    }
    let i = times.partition_point(|&t| t <= hit.time_ms).saturating_sub(1).min(times.len() - 2);
    if interrupted[i] {
        return;
    }
    let period = times[i + 1] - times[i];
    let u = ((hit.time_ms - times[i]) / period).clamp(0., 1.);
    let mut best = 0.;
    let mut target = Target { time: hit.time_ms, fraction: 0., weight: 0. };
    for (den, importance) in [(1., 1.), (2., 0.98), (4., 0.93), (3., 0.8), (6., 0.36), (8., 0.25)] {
        let f = (u * den).round_ties_even() / den;
        let error = times[i] + period * f - hit.time_ms;
        let prior = importance / (1. + (error / 42.).powi(2));
        if error.abs() < 38. && prior > best {
            best = prior;
            target.fraction = f;
            target.weight = (importance * prior).sqrt();
        }
    }
    if best == 0. {
        return;
    }
    target.weight *= ((hit.strength - 0.42) / 0.39).min(1.).powf(0.82);
    // Canonicalize beats so peaks either side of the beat compete.
    let mut j = i;
    if target.fraction == 1. && i + 1 < groups.len() && !interrupted[i + 1] {
        target.fraction = 0.;
        j += 1;
    }
    let group = &mut groups[j];
    if let Some(old) = group.iter_mut().find(|h| h.fraction == target.fraction) {
        if old.weight < target.weight {
            *old = target;
        }
    } else {
        group.push(target);
    }
}

// Both rewards flatten within one search step so detector jitter alone cannot move a beat.
fn tight(group: &[Target], left: f64, d: f64, change: f64) -> f64 {
    let mut reward = 0.;
    for h in group {
        let e = (h.time - left - h.fraction * d).abs().max(2.);
        if e <= 22. {
            reward += h.weight * (0.51 / (1. + (e / 4.55).powi(8)) + 0.43 / (1. + (e / 9.45).powi(10)) + 0.06 / (1. + (e / 2.8).powi(2)));
        }
    }
    // Here the user's existing local period supplies the tempo prior.
    let v = change.abs() / 0.022;
    let score = reward - 0.004 * (v * v + 2. * (v - 1.).max(0.).powi(2));
    score - (0.035 + 0.51 * score.max(0.)) * (1. - 1. / (1. + v.powi(8)))
}

// open71 searches for newly reachable strikes on *each proposed interval*.
// Midpoints in twelfths assign a strike to only one snap. Across the join,
// adjacent slots are >=25 ms apart, so the 10 ms windows cannot overlap.
const SLOTS: [f64; 6] = [0., 3., 4., 6., 8., 9.];
fn flexible(group: &[Target], left: f64, d: f64, change: f64) -> f64 {
    let mut best = [0_f64; 6];
    for h in group {
        let t = h.time - left;
        let u = t * 12. / d;
        let slot = [1.5, 3.5, 5., 7., 8.5].partition_point(|&mid| mid <= u);
        let e = (t - SLOTS[slot] * d / 12.).abs().max(2.);
        if e <= 10. {
            let value = if e <= 5. { 1. } else { 0.53 };
            best[slot] = best[slot].max(h.weight * (value + 0.058 / (1. + (e / 2.5).powi(2))));
        }
    }
    best[0] + best[3] + 0.96 * (best[1] + best[5]) + 0.92 * (best[2] + best[4]) - 0.001 * (change / 0.025).powi(2)
}

fn observations(method: Method, times: &[f64], interrupted: &[bool], hits: &[Attack], cancel: &dyn Fn() -> bool) -> Result<Vec<Vec<Target>>, String> {
    let mut groups = vec![vec![]; times.len() - 1];
    let mut last = f64::NEG_INFINITY;
    let mut distinct = 0;
    for (i, &hit) in hits.iter().enumerate() {
        if i % 1024 == 0 && cancel() {
            return Err("Cancelled".into());
        }
        if !hit.time_ms.is_finite() || !hit.strength.is_finite() || hit.time_ms < last {
            return Err("Invalid attack times or strengths".into());
        }
        let unique = hit.time_ms > last;
        last = hit.time_ms;
        if method == Method::Tight {
            attach(times, interrupted, &mut groups, hit);
        } else if hit.strength >= 0.16 {
            // Check the original snaps plus the full movement and match allowance.
            let start = times.partition_point(|&t| t < last - 44.).saturating_sub(1);
            let mut used = false;
            for j in start..groups.len() {
                if times[j] > last + 44. {
                    break;
                }
                if interrupted[j] {
                    continue;
                }
                let period = times[j + 1] - times[j];
                if SLOTS.iter().any(|&f| (times[j] + f * period / 12. - last).abs() <= 44.) {
                    groups[j].push(Target { time: last, weight: hit.strength.min(1.).powf(0.84), fraction: 0. });
                    used = true;
                }
            }
            distinct += usize::from(unique && used);
        }
    }
    if method == Method::Tight {
        distinct = groups.iter().map(Vec::len).sum();
    }
    if distinct < 2 {
        return Err(if method == Method::Tight { "Too few strong hits near beats or subdivisions" } else { "Too few hits within reach of the grid" }.into());
    }
    Ok(groups)
}

pub(super) fn optimize(
    method: Method,
    times: &[f64],
    pinned: &[bool],
    interrupted: &[bool],
    hits: &[Attack],
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<f64>, String> {
    let n = times.len();
    if n < 3
        || pinned.len() != n
        || interrupted.len() != n - 1
        || !pinned[0]
        || !pinned[n - 1]
        || !times[0].is_finite()
        || times.windows(2).any(|p| !(p[1] - p[0]).is_finite() || p[1] - p[0] < 1.)
    {
        return Err("Choose at least two complete beats with fixed ends".into());
    }
    let (width, rate, jump, center, cap) = match method {
        Method::Tight => (15, 0.0026, 0.17, 0.000062, 0.06),
        Method::Flexible => (17, 0.0014, 0.14, 0.000017, 0.115),
        _ => return Err("Choose Tight or Flexible".into()),
    };
    let groups = observations(method, times, interrupted, hits, cancel)?;
    // The state is the previous two shifts. For a fixed middle shift,
    // two linear sweeps give the best predecessor at every continuation
    // slope. Penalize changes to the existing tempo, so the original grid
    // always has zero motion cost even at an intentional tempo change.
    let mut trace = Vec::with_capacity(n - 1);
    let mut old = vec![UNREACHABLE; N * N];
    let mut next = old.clone();
    old[MID * N + MID] = 0.;
    for (i, group) in groups.iter().enumerate() {
        if cancel() {
            return Err("Cancelled".into());
        }
        let period = times[i + 1] - times[i];
        // A red line can interrupt a beat or suppress the previous click.
        // Freeze both endpoints and never score this gap as a tempo.
        let fixed = super::fixed_end(pinned, interrupted, i + 1) || (group.is_empty() && groups[i + 1].is_empty());
        let interrupted = interrupted[i];
        let radius = if fixed { 0 } else { width };
        let mut back = [0u8; N * N];
        next.fill(UNREACHABLE);
        for (k, row) in old.as_chunks::<N>().0.iter().enumerate() {
            let mut scores = *row;

            let mut from: [usize; N] = std::array::from_fn(|h| h);
            let mut peak = 0;
            for h in 1..N {
                if row[h] > row[peak] {
                    peak = h;
                }
                if scores[h - 1] - 2. * rate > scores[h] {
                    scores[h] = scores[h - 1] - 2. * rate;
                    from[h] = from[h - 1];
                }
            }
            if row[peak] == UNREACHABLE {
                continue;
            }
            for h in (0..N - 1).rev() {
                if scores[h + 1] - 2. * rate > scores[h] {
                    scores[h] = scores[h + 1] - 2. * rate;
                    from[h] = from[h + 1];
                }
            }
            let a = shift(k);
            for j in MID - radius..=MID + radius {
                let b = shift(j);
                let d = period + (b - a);
                let change = (b - a) / period;
                if change.abs() > cap || (!interrupted && !BEAT_MS.contains(&d)) {
                    continue;
                }
                let h = (2 * k).saturating_sub(j).min(N - 1);
                let mut value = scores[h] - 2. * rate * (2 * k).abs_diff(j + h) as f64;
                let mut prev = from[h];
                if i == 0 || value < row[peak] - jump {
                    value = if i == 0 { 0. } else { row[peak] - jump };
                    prev = peak;
                }
                back[j * N + k] = prev as u8;
                let local = if interrupted {
                    0.
                } else if method == Method::Tight {
                    tight(group, times[i] + a, d, change)
                } else {
                    flexible(group, times[i] + a, d, change)
                };
                next[j * N + k] = value + local - 0.5 * center * (a * a + b * b);
            }
        }
        trace.push(back);
        std::mem::swap(&mut old, &mut next);
    }
    let mut j = MID;
    let mut k = MID;
    for h in 0..N {
        if old[j * N + h] > old[j * N + k] {
            k = h;
        }
    }
    let mut out = times.to_vec();
    for i in (1..n).rev() {
        out[i] += shift(j);
        (j, k) = (k, trace[i - 1][j * N + k] as usize);
    }
    Ok(out)
}
