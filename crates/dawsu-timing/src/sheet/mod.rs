//! Editable timing in sound time. Edits are checked on a copy before publication.
use crate::{Analysis, Attack, Line};
use serde::{Deserialize, Serialize};
mod carry;
mod grid;
mod passage;
pub(crate) mod region;
mod single;
mod snap;
pub use snap::{SNAP_DIVISORS, SnapGrid, SnapTick};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub time_ms: f64,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub lines: Vec<Line>,
    pub marks: Vec<Mark>,
    pub tolerance_ms: f64,
}
impl Default for Sheet {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    pub time_ms: f64,
    pub beat_ms: f64,
    pub meter: u8,
    pub bar: i32,
    pub index: u8,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub time_ms: f64,
    pub reason: String,
    pub severity: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    Song,
    FromHere,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Count {
    Half,
    Double,
    Later,
    ThreeForTwo,
    TwoForThree,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Drag { from_ms: f64, to_ms: f64, lock: bool },
    DragBeat { from_ms: f64, to_ms: f64, lock: bool },
    DragGrid { from_ms: f64, to_ms: f64, divisor: u8 },
    GridPoint { at_ms: f64, divisor: u8, downbeat: bool },
    Downbeat { at_ms: f64 },
    Confirm { at_ms: f64 },
    Lock { at_ms: f64 },
    Delete { at_ms: f64 },
    Split { at_ms: f64 },
    Tempo { at_ms: f64, bpm: f64, scope: Scope },
    Meter { at_ms: f64, meter: u8, scope: Scope },
    Count { at_ms: f64, count: Count, scope: Scope },
    Shift { delta_ms: i32 },
    Straighten { start_ms: f64, end_ms: f64 },
    Tighten { start_ms: f64, end_ms: f64, tolerance_ms: f64 },
}

const EPS: f64 = 1e-6;
const MAX_TIME: f64 = 3_600_000.;
fn valid_time(t: f64) -> bool {
    t.abs() <= MAX_TIME
}
fn valid_lines(lines: &[Line]) -> bool {
    lines.len() <= 50000
        && lines.iter().all(|l| valid_time(l.time_ms) && (100.0..=2000.0).contains(&l.beat_ms) && (1..=32).contains(&l.meter))
        && lines.windows(2).all(|p| p[1].time_ms - p[0].time_ms >= 1.)
}
fn closest<T>(items: &[T], t: f64, time: impl Fn(&T) -> f64) -> Option<usize> {
    let i = items.partition_point(|x| time(x) < t);
    (i.saturating_sub(1)..(i + 1).min(items.len())).min_by(|&a, &b| (time(&items[a]) - t).abs().total_cmp(&(time(&items[b]) - t).abs()))
}
fn attack(attacks: &[Attack], ms: f64, radius: f64) -> Option<f64> {
    let t = attacks[closest(attacks, ms, |a| a.time_ms)?].time_ms;
    ((ms - t).abs() <= radius).then_some(t)
}
/// Attack times come from analysis in ascending order.
pub fn nearest_attack(attacks: &[Attack], ms: f64) -> Option<f64> {
    attack(attacks, ms, 8.)
}

impl Sheet {
    pub fn new(lines: Vec<Line>) -> Self {
        let variable = lines.windows(2).any(|p| (p[1].beat_ms / p[0].beat_ms - 1.).abs() >= 0.005);
        Self { lines, marks: vec![], tolerance_ms: if variable { 10. } else { 5. } }
    }
    pub fn validate(&self) -> Result<(), String> {
        self.validate_structure()?;
        for m in self.marks.iter().filter(|m| m.locked) {
            let i = self.lines.partition_point(|l| l.time_ms <= m.time_ms);
            let line = self.lines.get(i.saturating_sub(1));
            if line.is_none_or(|l| supporting_beat(*l, self.lines.get(i), m.time_ms, 0.5, true).is_none()) {
                return Err("Keep locked marks on the grid or unlock them first.".into());
            }
        }
        Ok(())
    }
    fn validate_structure(&self) -> Result<(), String> {
        if !valid_lines(&self.lines) {
            return Err("Use ordered timing lines at least 1 ms apart, 30–600 BPM and 1–32 beats per bar.".into());
        }
        if self.marks.len() > 50000 || self.marks.iter().any(|m| !valid_time(m.time_ms)) || self.marks.windows(2).any(|p| p[1].time_ms - p[0].time_ms < 1.) {
            return Err("Keep marks in order and at least 1 ms apart.".into());
        }
        if !(3.0..=15.0).contains(&self.tolerance_ms) {
            return Err("Choose a tolerance from 3 to 15 ms.".into());
        }
        Ok(())
    }
    fn mark_at(&self, t: f64) -> Option<usize> {
        closest(&self.marks, t, |m| m.time_ms).filter(|&i| (self.marks[i].time_ms - t).abs() <= self.tolerance_ms)
    }
    fn put_mark(&mut self, t: f64, locked: bool) {
        let i = self.marks.partition_point(|m| m.time_ms < t - EPS);
        if let Some(m) = self.marks.get_mut(i).filter(|m| (m.time_ms - t).abs() < EPS) {
            m.locked |= locked
        } else {
            self.marks.insert(i, Mark { time_ms: t, locked })
        }
    }
    fn insert(&mut self, line: Line) {
        let i = self.lines.partition_point(|l| l.time_ms < line.time_ms - EPS);
        if let Some(l) = self.lines.get_mut(i).filter(|l| (line.time_ms - l.time_ms).abs() < EPS) { *l = line } else { self.lines.insert(i, line) }
    }
    /// Switch timing sources without moving marks or changing their tolerance.
    pub fn replace_lines(&mut self, lines: Vec<Line>) -> Result<usize, String> {
        if lines.is_empty() {
            return Err("Choose timing with at least one line.".into());
        }
        let mut next = Self { lines, marks: self.marks.clone(), tolerance_ms: self.tolerance_ms };
        next.validate_structure()?;
        let added = next.protect(false);
        next.validate()?;
        *self = next;
        Ok(added)
    }
    pub fn apply(&mut self, edit: Edit, found: &Analysis, duration_ms: f64) -> Result<String, String> {
        self.validate()?;
        if !valid_time(duration_ms) || duration_ms <= 0. {
            return Err("Open a song first.".into());
        }
        let mut next = self.clone();
        let grid_drag = matches!(edit, Edit::DragGrid { .. });
        let repair = matches!(
            edit,
            Edit::Drag { .. } | Edit::Straighten { .. } | Edit::Tighten { .. } | Edit::Split { .. } | Edit::Downbeat { .. } | Edit::GridPoint { .. }
        );
        let mut status = next.change(edit, found, duration_ms)?;
        if repair || (grid_drag && next != *self) {
            let added = next.protect(true);
            if added > 0 {
                status.push_str(&format!(" Added {added} timing lines at marks."))
            }
        }
        next.validate()?;
        *self = next;
        Ok(status)
    }
    fn change(&mut self, edit: Edit, found: &Analysis, end: f64) -> Result<String, String> {
        let (at, scope) = match edit {
            Edit::Shift { delta_ms } => {
                if self.lines.is_empty() {
                    return Err("Set beat 1 first.".into());
                }
                for line in &mut self.lines {
                    line.time_ms += f64::from(delta_ms);
                }
                for mark in &mut self.marks {
                    mark.time_ms += f64::from(delta_ms);
                }
                return Ok(format!("Moved everything by {delta_ms} ms."));
            }
            Edit::Drag { from_ms, to_ms, lock } => return self.drag(from_ms, to_ms, if lock { carry::Target::Lock } else { carry::Target::Mix }, found, end),
            Edit::DragGrid { from_ms, to_ms, divisor } => {
                let tick = self.grid_tick(to_ms, divisor, end)?;
                return self.drag(from_ms, tick.time_ms, carry::Target::Grid, found, end);
            }
            Edit::GridPoint { at_ms, divisor, downbeat } => return self.grid_point(at_ms, divisor, downbeat, found, end),
            Edit::DragBeat { from_ms, to_ms, lock } => return self.drag_beat(from_ms, to_ms, lock, found, end),
            Edit::Straighten { start_ms, end_ms } => return self.passage(start_ms, end_ms, None, found, end),
            Edit::Tighten { start_ms, end_ms, tolerance_ms } => return self.passage(start_ms, end_ms, Some(tolerance_ms), found, end),
            Edit::Tempo { at_ms, scope, .. } | Edit::Meter { at_ms, scope, .. } | Edit::Count { at_ms, scope, .. } => (at_ms, scope),
            Edit::Downbeat { at_ms } | Edit::Confirm { at_ms } | Edit::Lock { at_ms } | Edit::Delete { at_ms } | Edit::Split { at_ms } => {
                (at_ms, Scope::FromHere)
            }
        };
        if !valid_time(at) {
            return Err("Choose a place on the song.".into());
        }
        if self.lines.is_empty() {
            let bpm = match edit {
                Edit::Downbeat { .. } => 120.,
                Edit::Tempo { bpm, .. } => bpm,
                _ => return Err("Set beat 1 or enter a tempo first.".into()),
            };
            self.lines.push(Line::new(at, 60000. / bpm, 4));
            self.put_mark(at, false);
            return Ok(format!("Beat 1 at {at:.2} ms, {bpm} BPM."));
        }
        let beats = self.beats(end);
        let b = beats[beat_index(&beats, at)?];
        let t = b.time_ms;
        let mark = self.mark_at(at).or_else(|| self.mark_at(t));
        match edit {
            Edit::Confirm { .. } => {
                if mark.is_none() {
                    self.put_mark(t, false)
                }
                return Ok("Beat confirmed.".into());
            }
            Edit::Lock { .. } => {
                if let Some(i) = mark {
                    self.marks[i].locked = !self.marks[i].locked;
                    if !self.marks[i].locked {
                        return Ok("Mark unlocked.".into());
                    }
                } else {
                    self.put_mark(t, true)
                }
                self.protect(false);
                return Ok("Mark locked.".into());
            }
            Edit::Delete { .. } => {
                if let Some(i) = mark {
                    if self.marks[i].locked {
                        return Err("Unlock this mark before deleting it.".into());
                    }
                    self.marks.remove(i);
                    return Ok("Mark removed.".into());
                }
                let Some(i) = self.lines.iter().position(|l| (l.time_ms - t).abs() < EPS) else {
                    return Err("Choose a mark or a timing line to remove.".into());
                };
                self.lines.remove(i);
                if self.lines.is_empty() && !self.marks.is_empty() {
                    return Err("Keep a timing line for the remaining marks.".into());
                }
                self.protect(false);
                return Ok("Timing line removed.".into());
            }
            Edit::Downbeat { .. } => {
                self.insert(Line::new(t, b.beat_ms, b.meter));
                if mark.is_none() {
                    self.put_mark(t, false)
                }
                return Ok(format!("Beat 1 at {t:.2} ms."));
            }
            Edit::Split { .. } => {
                self.split(b);
                self.put_mark(t, false);
                return Ok(format!("New tempo starts at {t:.2} ms."));
            }
            _ => {}
        }
        let start = if scope == Scope::Song || t <= self.lines[0].time_ms + EPS {
            0
        } else {
            self.insert(Line { time_ms: t, beat_ms: b.beat_ms, meter: b.meter, omit_first_bar: b.index != 0 });
            self.lines.partition_point(|l| l.time_ms < t - EPS)
        };
        let mut label = match edit {
            Edit::Tempo { bpm, .. } => format!("{bpm} BPM"),
            Edit::Meter { meter, .. } => format!("{meter} beats per bar"),
            Edit::Count { .. } => "Count changed".to_owned(),
            _ => unreachable!(),
        };
        for line in &mut self.lines[start..] {
            match edit {
                Edit::Tempo { bpm, .. } => line.beat_ms = 60000. / bpm,
                Edit::Meter { meter, .. } => line.meter = meter,
                Edit::Count { count, .. } => match count {
                    Count::Half => line.beat_ms *= 2.,
                    Count::Double => line.beat_ms /= 2.,
                    Count::ThreeForTwo => line.beat_ms *= 2. / 3.,
                    Count::TwoForThree => line.beat_ms *= 1.5,
                    Count::Later => line.time_ms += line.beat_ms / 2.,
                },
                _ => unreachable!(),
            }
        }
        self.validate_structure()?;
        if start > 0 && b.index != 0 {
            let line = self.lines[start];
            self.split(Beat { time_ms: line.time_ms, beat_ms: line.beat_ms, meter: line.meter, index: b.index % line.meter, ..b });
        }
        let extra = self.protect(matches!(edit, Edit::Count { .. }));
        if extra > 0 {
            label.push_str(&format!(". Added {extra} timing lines at marks."))
        }
        Ok(label)
    }

    // A count change can put the old beats on halves or thirds.
    fn protect(&mut self, subdivisions: bool) -> usize {
        let mut extra = Vec::new();
        let mut lines = self.lines.iter().copied().peekable();
        // An earlier mark may add a line before the first anchor. Keep that anchor pending.
        let Some(mut l) = lines.peek().copied() else { return 0 };
        let mut previous = None;
        for m in &self.marks {
            while let Some(next) = lines.next_if(|next| next.time_ms <= m.time_ms) {
                previous = None;
                l = next
            }
            let limit = if m.locked { 0.5 } else { self.tolerance_ms };
            if let Some(t) = supporting_beat(l, lines.peek(), m.time_ms, limit, subdivisions) {
                previous = Some(t);
                continue;
            }
            // A new first line changes every backward beat. A later one can suppress
            // the preceding beat at the half-beat join. Pin its original phase first.
            if let Some(t) = previous.take()
                && t < m.time_ms
                && (t < l.time_ms || (t > l.time_ms && m.time_ms - t <= l.beat_ms * 0.5 + EPS))
            {
                extra.push(Line::new(t, l.beat_ms, l.meter));
            }
            l = Line::new(m.time_ms, l.beat_ms, l.meter);
            extra.push(l);
        }
        let added = extra.len();
        if added > 0 {
            self.lines.extend(extra);
            self.lines.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
        }
        added
    }
    fn split(&mut self, b: Beat) {
        let mut line = Line::new(b.time_ms, b.beat_ms, b.meter);
        line.omit_first_bar = b.index != 0;
        self.insert(line);
        if b.index != 0 {
            let reset = b.time_ms + f64::from(b.meter - b.index) * b.beat_ms;
            let i = self.lines.partition_point(|l| l.time_ms <= b.time_ms + EPS);
            // Let the next section set the downbeat if a reset would crowd it.
            if self.lines.get(i).is_none_or(|l| l.time_ms >= reset + b.beat_ms - EPS) {
                self.insert(Line::new(reset, b.beat_ms, b.meter))
            }
        }
    }
}
fn beat_index(beats: &[Beat], at: f64) -> Result<usize, String> {
    closest(beats, at, |b| b.time_ms).filter(|&i| (beats[i].time_ms - at).abs() <= beats[i].beat_ms).ok_or_else(|| "Choose a beat on the song.".into())
}

// Return the projected beat supporting this mark, including a half or third
// only when allowed. Match the join rule in Sheet::beats for the base beat.
fn supporting_beat(line: Line, next: Option<&Line>, time: f64, limit: f64, subdivisions: bool) -> Option<f64> {
    if let Some(next) = next.filter(|l| l.time_ms - time <= limit + EPS) {
        return Some(next.time_ms);
    }
    let n = (time - line.time_ms) / line.beat_ms;
    for d in [1., 2., 3.] {
        let slot = (n * d).round() / d;
        if (d == 1. || subdivisions) && (slot - n).abs() * line.beat_ms <= limit + EPS {
            let base = line.time_ms + slot.floor() * line.beat_ms;
            if slot.floor() <= 0. || next.is_none_or(|l| l.time_ms - base > line.beat_ms * 0.5 + EPS) {
                return Some(base);
            }
        }
    }
    None
}
