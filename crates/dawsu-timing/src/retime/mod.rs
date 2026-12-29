//! Compare timing on one pinned passage or the whole song without editing the source sheet.
mod fit;
mod listen;
mod metrics;
#[cfg(test)]
mod tests;

use crate::{
    Attack, CANCELLED,
    sheet::{Beat, Sheet, region},
};
use metrics::{distinct, same_clicks, score};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    All,
    Bass,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Auto,
    Tight,
    Flexible,
    Steady,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FitStats {
    pub matched: usize,
    pub red_lines: usize,
    pub beats: usize,
}

#[derive(Clone, Debug)]
pub struct OptionFit {
    pub method: Method,
    pub sheet: Option<Sheet>,
    pub stats: FitStats,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct Comparison {
    pub range: (f64, f64),
    pub current: FitStats,
    /// Common denominator for every hit count, in absolute sound time.
    pub attacks: Vec<Attack>,
    pub choices: Vec<OptionFit>,
}

fn check(cancel: &dyn Fn() -> bool) -> Result<(), String> {
    if cancel() { Err(CANCELLED.into()) } else { Ok(()) }
}

fn steady(times: &[f64], pinned: &[bool]) -> Vec<f64> {
    let mut result = times.to_vec();
    let mut start = 0;
    for (end, &fixed) in pinned.iter().enumerate().skip(1) {
        if fixed {
            let period = (times[end] - times[start]) / (end - start) as f64;
            for (i, t) in result[start + 1..end].iter_mut().enumerate() {
                *t = times[start] + period * (i + 1) as f64;
            }
            start = end;
        }
    }
    result
}

/// Run one fresh scan. Auto can choose a new count. The other methods keep
/// the current count, or Auto's count when the song has no timing yet.
///
/// # Errors
/// Returns [`CANCELLED`] on cancellation or a reason the sound or range cannot be used.
/// A failure specific to one method is returned in its [`OptionFit`].
#[allow(clippy::too_many_arguments)]
pub fn compare(
    sheet: &Sheet,
    samples: &[f32],
    channels: usize,
    rate: u32,
    range: Option<(f64, f64)>,
    focus: Focus,
    cancel: &dyn Fn() -> bool,
    progress: &dyn Fn(f32),
) -> Result<Comparison, String> {
    check(cancel)?;
    sheet.validate()?;
    if samples.is_empty() || channels == 0 || !samples.len().is_multiple_of(channels) || !(8000..=384000).contains(&rate) {
        return Err("Choose sound with complete frames at 8–384 kHz.".into());
    }
    let end = (samples.len() / channels) as f64 * 1000. / f64::from(rate);
    if end > 3_600_000. {
        return Err("Choose a song up to one hour long.".into());
    }
    let whole = range.is_none();
    let selection = if let Some((a, b)) = range {
        if sheet.lines.is_empty() {
            return Err("Time the whole song before selecting a passage.".into());
        }
        if !a.is_finite() || !b.is_finite() || a.max(0.) >= b.min(end) {
            return Err("Select a passage within the song.".into());
        }
        Some(region::window(sheet, end, Some((a.max(0.), b.min(end))))?)
    } else {
        None
    };
    let crop = selection.as_ref().map(|w| w.range);
    let range = crop.unwrap_or((0., end));
    let (fresh, hits) = listen::scan(samples, channels, rate, crop, focus, cancel, &|p| progress(p * 0.7))?;
    check(cancel)?;
    let attacks = distinct(hits, range, cancel)?;
    if attacks.is_empty() {
        return Err("No clear hits here. Try a longer passage or all sounds.".into());
    }

    let mut provisional;
    let basis = if sheet.lines.is_empty() {
        if fresh.is_empty() || attacks.len() < 2 {
            return Err("No beat found. Set a starting beat first.".into());
        }
        provisional = sheet.clone();
        provisional.replace_lines(fresh.clone())?;
        &provisional
    } else {
        sheet
    };
    let window = match selection {
        Some(w) => w,
        None => region::window(basis, end, None)?,
    };
    let original = sheet.beats(end);
    let current = score(sheet, &original, &attacks, range, whole, cancel)?;
    let mut choices = Vec::with_capacity(4);
    for (i, method) in [Method::Auto, Method::Tight, Method::Flexible, Method::Steady].into_iter().enumerate() {
        check(cancel)?;
        let propose = || -> Result<Sheet, String> {
            if attacks.len() < 2 {
                return Err("Need at least two distinct hits.".into());
            }
            let times = match method {
                Method::Auto => {
                    if fresh.is_empty() {
                        return Err("No fresh count found here.".into());
                    }
                    if sheet.lines.is_empty() {
                        return Ok(basis.clone());
                    }
                    return region::automatic(sheet, &window, &fresh, end, cancel);
                }
                Method::Steady => steady(&window.times, &window.pinned),
                Method::Tight | Method::Flexible => fit::optimize(method, &window.times, &window.pinned, &attacks, cancel)?,
            };
            region::rebuild(basis, &window, &times, end, cancel)
        };
        let choice = match propose() {
            Err(reason) if reason == CANCELLED => return Err(reason),
            Err(note) => OptionFit { method, sheet: None, stats: FitStats::default(), note },
            Ok(candidate) => {
                let grid = candidate.beats(end);
                let stats = score(&candidate, &grid, &attacks, range, whole, cancel)?;
                let same = same_clicks(&original, &grid, end);
                let note = if same {
                    "Same clicks as current."
                } else if method == Method::Auto {
                    "Fresh count."
                } else if sheet.lines.is_empty() {
                    "Keeps Auto’s count."
                } else {
                    "Keeps current count."
                };
                OptionFit { method, sheet: (!same).then_some(candidate), stats, note: note.into() }
            }
        };
        choices.push(choice);
        progress([0.75, 0.85, 0.95, 1.][i]);
        check(cancel)?;
    }
    Ok(Comparison { range, current, attacks, choices })
}
