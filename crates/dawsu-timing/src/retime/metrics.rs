use super::{Attack, Beat, FitStats, Sheet, check};

// A short cluster of peaks from the same attack gets one vote, at its strongest peak.
// Listen calibrates strength locally. Use the same floor and sample for every grid.
pub(super) fn distinct(mut hits: Vec<Attack>, range: (f64, f64), cancel: &dyn Fn() -> bool) -> Result<Vec<Attack>, String> {
    let mut n = 0;
    for i in 0..hits.len() {
        if i % 4096 == 0 {
            check(cancel)?;
        }
        let hit = hits[i];
        if !(range.0..=range.1).contains(&hit.time_ms) || !hit.strength.is_finite() || hit.strength < 0.1 {
            continue;
        }
        if n > 0 && hit.time_ms - hits[n - 1].time_ms < 12. {
            if hit.strength > hits[n - 1].strength {
                hits[n - 1] = hit;
            }
        } else {
            hits[n] = hit;
            n += 1;
        }
    }
    hits.truncate(n);
    Ok(hits)
}

pub(super) fn same_clicks(a: &[Beat], b: &[Beat], end: f64) -> bool {
    let audible = |beat: &&Beat| (0.0..=end).contains(&beat.time_ms);
    let mut other = b.iter().filter(audible);
    a.iter().filter(audible).all(|x| other.next().is_some_and(|y| (x.time_ms - y.time_ms).abs() <= 1e-6 && (x.index == 0) == (y.index == 0)))
        && other.next().is_none()
}

pub(super) fn score(sheet: &Sheet, grid: &[Beat], attacks: &[Attack], range: (f64, f64), whole: bool, cancel: &dyn Fn() -> bool) -> Result<FitStats, String> {
    let inside = |t| (range.0..=range.1).contains(&t);
    let mut stats = FitStats {
        red_lines: sheet.lines.iter().filter(|l| whole || inside(l.time_ms)).count(),
        beats: grid.iter().filter(|b| inside(b.time_ms)).count(),
        matched: 0,
    };
    // Merge sorted streams. The twelfths below are the union of thirds and
    // quarters, stopping at the next actual beat even across a bar reset.
    let mut slots = grid
        .iter()
        .enumerate()
        .flat_map(|(i, b)| {
            let stop = grid.get(i + 1).map_or(f64::INFINITY, |next| next.time_ms);
            [0., 3., 4., 6., 8., 9.].into_iter().map(move |k| b.time_ms + b.beat_ms * k / 12.).filter(move |&t| inside(t) && t < stop)
        })
        .peekable();
    let mut prior = None;
    for (i, hit) in attacks.iter().enumerate() {
        if i % 1024 == 0 {
            check(cancel)?;
        }
        let t = hit.time_ms;
        if !inside(t) {
            continue;
        }
        while slots.peek().is_some_and(|&s| s <= t) {
            prior = slots.next();
        }
        let before = prior.map_or(f64::INFINITY, |s| t - s);
        let after = slots.peek().map_or(f64::INFINITY, |s| s - t);
        if before.min(after) <= 5. {
            if after < before {
                slots.next();
            }
            prior = None;
            stats.matched += 1;
        }
    }
    Ok(stats)
}
