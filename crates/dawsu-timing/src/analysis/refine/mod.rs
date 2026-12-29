//! S1 scoreline. Choose the count and beat position before inferring the bars.
mod barplan;
mod evidence;
mod features;
mod meter;
mod reading;
mod tables;
#[cfg(test)]
mod tests;

use crate::{
    Line, Margin,
    analysis::{Audio, valid},
};

pub(crate) fn refine(audio: Audio<'_>, lines: &[Line], cancel: &dyn Fn() -> bool) -> (Vec<Line>, Vec<Margin>) {
    let end = audio.duration_ms();
    let attempt = || {
        if end < 6000. || !valid(lines) || cancel() {
            return None;
        }
        let (beats, constant, margins) = reading::choose(audio, lines, cancel)?;
        if beats.len() < 10 || beats.windows(2).any(|p| !(100. - 1e-6..=2000. + 1e-6).contains(&(p[1] - p[0]))) || cancel() {
            return None;
        }
        let sound = features::extract(audio, &beats, cancel)?;
        let bars = meter::group(&beats, &sound, cancel)?;
        let result = barplan::represent(&beats, &bars, constant, cancel)?;
        valid(&result).then_some((result, margins))
    };
    attempt().unwrap_or_else(|| (lines.to_vec(), vec![Margin { start_ms: 0., end_ms: end.ceil(), count: 0., phase: 0. }]))
}

fn best(x: &[f64]) -> usize {
    (1..x.len()).fold(0, |i, j| if x[j] > x[i] { j } else { i })
}

fn gap(scores: impl Iterator<Item = f64>) -> f64 {
    let (mut top, mut runner) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for v in scores {
        if v > top {
            runner = top;
            top = v
        } else if v > runner {
            runner = v
        }
    }
    (top - runner).max(0.)
}
