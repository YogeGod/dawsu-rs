//! Local bar and click patterns in sound time, independent of the map beat ladder.
use crate::{Line, sheet::Beat};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod conversion;
pub use conversion::{MeterExport, export_file_lines, export_lines};
#[cfg(test)]
mod tests;

const LIMIT: f64 = 3_600_000.;
const EPS: f64 = 1e-6;

/// Cumulative musical quarters from the first line. Continue the outer tempos
/// beyond the anchors so pickups and the end of the last bar use the same clock.
pub(super) struct QuarterClock<'a> {
    lines: &'a [Line],
    quarters: Vec<f64>,
}
impl<'a> QuarterClock<'a> {
    fn new(lines: &'a [Line]) -> Self {
        let mut quarters = Vec::with_capacity(lines.len());
        quarters.push(0.);
        for (i, p) in lines.windows(2).enumerate() {
            quarters.push(quarters[i] + (p[1].time_ms - p[0].time_ms) / p[0].beat_ms);
        }
        Self { lines, quarters }
    }
    fn quarter(&self, ms: f64) -> f64 {
        let i = self.lines.partition_point(|l| l.time_ms <= ms).saturating_sub(1);
        let l = self.lines[i];
        self.quarters[i] + (ms - l.time_ms) / l.beat_ms
    }
    fn time(&self, q: f64) -> f64 {
        let i = self.quarters.partition_point(|&v| v <= q).saturating_sub(1);
        let l = self.lines[i];
        l.time_ms + (q - self.quarters[i]) * l.beat_ms
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signature {
    pub numerator: u8,
    pub denominator: u8,
    pub accents: Vec<u8>,
}
impl Signature {
    pub fn plain(numerator: u8, denominator: u8) -> Self {
        let mut accents = vec![2; usize::from(numerator)];
        if let Some(first) = accents.first_mut() {
            *first = 4;
        }
        Self { numerator, denominator, accents }
    }
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=32).contains(&self.numerator) || !matches!(self.denominator, 4 | 8 | 16 | 32) {
            return Err("Choose 1–32 beats per bar and a denominator of 4, 8, 16 or 32.".into());
        }
        let max = (usize::from(self.numerator) * 32 / usize::from(self.denominator)).min(32);
        if !(1..=max).contains(&self.accents.len()) || self.accents.iter().any(|&v| v > 4) {
            return Err(format!("Choose 1–{max} clicks per bar and accent levels from 0 to 4."));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeterChange {
    pub time_ms: f64,
    pub signature: Signature,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeterTrack {
    pub whole: Option<Signature>,
    pub changes: Vec<MeterChange>,
}
impl MeterTrack {
    pub fn validate(&self) -> Result<(), String> {
        if self.changes.len() > 4096 || self.changes.windows(2).any(|p| p[1].time_ms - p[0].time_ms < 1.) {
            return Err("Keep up to 4096 signature changes in order, at least 1 ms apart.".into());
        }
        if let Some(s) = &self.whole {
            s.validate()?;
        }
        for c in &self.changes {
            if !(-LIMIT..=LIMIT).contains(&c.time_ms) {
                return Err("Keep signature changes within one hour of the song start.".into());
            }
            c.signature.validate()?;
        }
        Ok(())
    }
    pub fn is_empty(&self) -> bool {
        self.whole.is_none() && self.changes.is_empty()
    }
    pub fn at(&self, time_ms: f64) -> Option<&Signature> {
        let i = self.changes.partition_point(|c| c.time_ms <= time_ms);
        i.checked_sub(1).map(|j| &self.changes[j].signature).or(self.whole.as_ref())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClickCue {
    pub time_ms: f64,
    pub level: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CountBar {
    pub start_ms: f64,
    pub end_ms: f64,
    pub number: i32,
    pub numerator: u8,
    pub denominator: u8,
}

#[derive(Clone, Debug, Default)]
pub struct MeterPlan {
    pub bars: Vec<CountBar>,
    pub clicks: Arc<[ClickCue]>,
    positions: Vec<(f64, u8)>,
}

impl MeterPlan {
    pub fn bar_at(&self, ms: f64) -> Option<CountBar> {
        let i = self.bars.partition_point(|b| b.start_ms <= ms);
        self.bars.get(i.checked_sub(1)?).copied().filter(|b| ms < b.end_ms)
    }

    /// The musical beat, even if clicks are muted or spaced differently.
    pub fn beat_number(&self, ms: f64) -> Option<u8> {
        self.bar_at(ms)?;
        let i = self.positions.partition_point(|&(t, _)| t <= ms);
        Some(self.positions.get(i.checked_sub(1)?)?.1)
    }

    pub fn project(track: &MeterTrack, lines: &[Line], beats: &[Beat], duration_ms: f64) -> Self {
        if track.is_empty()
            || track.validate().is_err()
            || !(0.0..=LIMIT).contains(&duration_ms)
            || lines.is_empty()
            || lines.len() > 50000
            || lines.iter().any(|l| !(-LIMIT..=LIMIT).contains(&l.time_ms) || !(100.0..=2000.0).contains(&l.beat_ms) || !(1..=32).contains(&l.meter))
            || lines.windows(2).any(|p| p[1].time_ms - p[0].time_ms < 1.)
        {
            return Self::default();
        }
        let clock = QuarterClock::new(lines);
        let mut out = Projection { clock, duration: duration_ms, bars: vec![], clicks: vec![], positions: vec![] };
        let active = &track.changes[..track.changes.partition_point(|c| c.time_ms <= duration_ms)];
        let first = active.first().map_or(f64::INFINITY, |c| c.time_ms);
        if first > 0. {
            if let Some(s) = &track.whole {
                let anchor = lines.iter().find(|l| !l.omit_first_bar).unwrap_or(&lines[0]).time_ms;
                out.section(s, anchor, first, true);
            } else {
                let generated;
                let beats = if beats.is_empty() {
                    generated = crate::sheet::Sheet::new(lines.to_vec()).beats(duration_ms);
                    &generated
                } else {
                    beats
                };
                if beats.iter().any(|b| !b.time_ms.is_finite() || !(1..=32).contains(&b.meter) || b.index >= b.meter || !(100.0..=2000.0).contains(&b.beat_ms))
                    || beats.windows(2).any(|p| p[1].time_ms <= p[0].time_ms)
                {
                    return Self::default();
                }
                out.map_prefix(beats, first);
            }
        }
        for (i, c) in active.iter().enumerate() {
            let end = active.get(i + 1).map_or(f64::INFINITY, |n| n.time_ms);
            if end > 0. {
                out.section(&c.signature, c.time_ms, end, false);
            }
        }
        Self { bars: out.bars, clicks: out.clicks.into(), positions: out.positions }
    }
}

struct Projection<'a> {
    clock: QuarterClock<'a>,
    duration: f64,
    bars: Vec<CountBar>,
    clicks: Vec<ClickCue>,
    positions: Vec<(f64, u8)>,
}

impl Projection<'_> {
    fn map_prefix(&mut self, beats: &[Beat], until: f64) {
        // Use the sheet's actual count, including short joins and omitted first bars.
        let mut start = 0;
        while start < beats.len() {
            let b = beats[start];
            if b.time_ms >= until - EPS || b.time_ms > self.duration {
                break;
            }
            let mut end = start + 1;
            while end < beats.len() && beats[end].index != 0 {
                end += 1;
            }
            let last = beats[end - 1];
            let end_ms = beats.get(end).map_or_else(|| last.time_ms + f64::from(last.meter - last.index) * last.beat_ms, |next| next.time_ms).min(until);
            if end_ms > 0. {
                let start_ms = b.time_ms - f64::from(b.index) * b.beat_ms;
                self.bars.push(CountBar { start_ms, end_ms, number: b.bar, numerator: b.meter, denominator: 4 });
                for beat in &beats[start..end] {
                    if beat.time_ms >= until - EPS {
                        break;
                    }
                    self.positions.push((beat.time_ms, beat.index + 1));
                    if (0.0..=self.duration).contains(&beat.time_ms) {
                        self.clicks.push(ClickCue { time_ms: beat.time_ms, level: if beat.index == 0 { 4 } else { 2 } });
                    }
                }
            }
            start = end;
        }
    }

    fn section(&mut self, s: &Signature, anchor: f64, until: f64, whole: bool) {
        let origin = self.clock.quarter(anchor);
        let unit = 4. / f64::from(s.denominator);
        let length = unit * f64::from(s.numerator);
        // Jump directly to the bar containing zero. Include one preceding
        // candidate for floating-point error when zero is itself a boundary.
        let first = if whole || anchor < 0. { ((self.clock.quarter(0.) - origin) / length).floor() as i32 - 1 } else { 0 };
        let first = if whole { first } else { first.max(0) };
        let last = ((self.clock.quarter(self.duration.min(until)) - origin) / length).ceil() as i32 + 1;
        for k in first..=last {
            let q = origin + f64::from(k) * length;
            let start_ms = if k == 0 { anchor } else { self.projected(q) };
            if start_ms > self.duration || start_ms >= until - EPS {
                break;
            }
            let next = if k == -1 { anchor } else { self.projected(origin + f64::from(k + 1) * length) };
            let end_ms = if next >= until - EPS { until } else { next };
            if end_ms <= 0. {
                continue;
            }
            let number = self.bars.last().map_or_else(|| if whole && k < 0 { k + 1 } else { i32::from(start_ms >= 0.) }, |b| b.number + 1);
            self.bars.push(CountBar { start_ms, end_ms, number, numerator: s.numerator, denominator: s.denominator });
            for i in 0..s.numerator {
                let t = if i == 0 { start_ms } else { self.projected(q + f64::from(i) * unit) };
                if t >= end_ms - EPS {
                    break;
                }
                self.positions.push((t, i + 1));
            }
            for (i, &level) in s.accents.iter().enumerate() {
                let time_ms = if i == 0 { start_ms } else { self.projected(q + length * i as f64 / s.accents.len() as f64) };
                if time_ms >= end_ms - EPS || time_ms > self.duration {
                    break;
                }
                if time_ms >= 0. {
                    self.clicks.push(ClickCue { time_ms, level });
                }
            }
        }
    }

    fn projected(&self, q: f64) -> f64 {
        let t = self.clock.time(q);
        if t.abs() <= EPS {
            0.
        } else if (t - self.duration).abs() <= EPS {
            self.duration
        } else {
            t
        }
    }
}
