//! Behavioral reference: Mapset Verifier 7a4c18d by Naxesss and Mapset Verifier contributors (GPL-3.0).
//! Read-only estimates for osu!standard.
use crate::{Hitsounds, Place, rules::played_volume};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_osu_format::OsuFile;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Problem,
    Warning,
    Minor,
}
#[derive(Debug)]
pub struct Finding {
    pub level: Level,
    pub time: Option<f64>,
    pub message: String,
    pub dawsu_only: bool,
}
impl Finding {
    pub fn new(level: Level, time: Option<f64>, message: String) -> Self {
        Self { level, time, message, dawsu_only: false }
    }
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Kind {
    Circle,
    Head,
    Repeat,
    Tail,
}
impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Circle => "Circle",
            Self::Head => "Slider head",
            Self::Repeat => "Slider repeat",
            Self::Tail => "Slider tail",
        }
    }
}

fn clock(time: f64) -> String {
    let ms = time.round() as u64;
    format!("{:02}:{:02}:{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

// MV pin 7a4c18d: CheckMuted.cs:101-205. Ticks aren't editable moments.
fn quiet(kind: Kind, v: i32, addition: bool) -> Option<Level> {
    if kind == Kind::Tail && v == 5 && !addition {
        return None;
    }
    match (kind, played_volume(v)) {
        (Kind::Tail, ..=10) | (Kind::Circle | Kind::Head, 11..=20) => Some(Level::Minor),
        (Kind::Circle | Kind::Head | Kind::Repeat, ..=10) => Some(Level::Warning),
        _ => None,
    }
}
pub fn breaks(file: &OsuFile) -> Vec<(f64, f64)> {
    let mut events = false;
    file.lines()
        .filter_map(|line| {
            let s = std::str::from_utf8(line.content()).ok()?.trim();
            if s.starts_with('[') {
                events = s.eq_ignore_ascii_case("[Events]");
                return None;
            }
            if !events {
                return None;
            }
            let mut fields = s.split(',').map(str::trim);
            if !matches!(fields.next()?, "2" | "Break") {
                return None;
            }
            let (a, b) = (fields.next()?.parse::<f64>().ok()?, fields.next()?.parse::<f64>().ok()?);
            (a.is_finite() && b.is_finite() && a < b).then_some((a, b))
        })
        .collect()
}
// MV pin 7a4c18d: CheckHitSounds.cs:291-353.
fn gap(ms: f64, n: usize) -> Option<Level> {
    let score = ms + n as f64 * 200.;
    if ms > 36000. && n > 8 && score > 30000. {
        Some(Level::Problem)
    } else if ms > 12000. && n > 2 && score > 10000. {
        Some(Level::Warning)
    } else {
        None
    }
}
fn close_gap(rows: &mut Vec<Finding>, start: f64, end: f64, plain: usize) {
    if let Some(level) = gap(end - start, plain) {
        rows.push(Finding::new(level, Some(start), format!("{plain} hits without an accent or sample set change through {}", clock(end))));
    }
}

pub fn check(hits: &Hitsounds, file: &OsuFile, hs_mode: bool) -> Vec<Finding> {
    let mut excluded = breaks(file);
    let objects = file.hit_objects_shared();
    let mut raw = BTreeMap::new();
    for obj in objects.iter() {
        if let Some(end) = obj.spinner_end() {
            excluded.push((obj.time(), end));
        } else {
            raw.insert(obj.line(), obj);
        }
    }
    let points = std::cell::LazyCell::new(|| crate::lazer::control_points::ControlPoints::from_file(file));
    excluded.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut boundaries = excluded.into_iter().peekable();
    let mut tails = BTreeMap::new();
    for m in hits.moments() {
        if let Place::SliderNode { object, node } = m.place() {
            tails.entry(object).and_modify(|last: &mut usize| *last = (*last).max(node)).or_insert(node);
        }
    }
    let mut out: Vec<Finding> = vec![];
    let mut found_feedback = false;
    let mut beginning = None;
    let mut last_hit = None;
    let mut gaps = Vec::new();
    let mut plain = 0;
    let mut base = None;
    struct Run {
        kind: Kind,
        level: Level,
        last: f64,
        count: usize,
        index: usize,
        min: i32,
        max: i32,
    }
    let mut run: Option<Run> = None;
    // Live Sync adds new hits at the end of the list.
    let mut by_time: Vec<_> = hits.moments().iter().collect();
    by_time.sort_by(|a, b| a.time().ms().total_cmp(&b.time().ms()));
    for m in by_time {
        let (kind, obj, node) = match m.place() {
            Place::Circle(id) => (Kind::Circle, id, 0),
            Place::SliderNode { object, node } => (
                if node == 0 {
                    Kind::Head
                } else if tails[&object] == node {
                    Kind::Tail
                } else {
                    Kind::Repeat
                },
                object,
                node,
            ),
            _ => continue,
        };
        let time = m.time().ms();

        let mut addition = false;
        let mut set = None;
        for id in m.hits() {
            if let SampleIdentity::Standard { set: s, sound: Sound::Hit(sound), .. } = id {
                if *sound == Hitsound::Normal { set = Some(*s) } else { addition = true }
            }
        }
        // The object volume is shared. Save may raise this lower bound for mix headroom.
        let stored = m.hits().map(|id| m.hit_volume(id)).max().unwrap_or(m.volume());
        let v = played_volume(stored);
        if let Some(level) = quiet(kind, stored, addition) {
            if let Some(Run { kind: k, level: l, last, count, index, min, max }) = &mut run
                && *k == kind
                && *l == level
                && time - *last <= 2000.
            {
                *last = time;
                *count += 1;
                *min = (*min).min(v);
                *max = (*max).max(v);
                let volume = if min == max { format!("{min}%") } else { format!("{min}–{max}%") };
                let label = kind.label().to_ascii_lowercase();
                out[*index].message = format!("{count} quiet {label}s ({volume}) through {}", clock(time));
            } else {
                run = Some(Run { kind, level, last: time, count: 1, index: out.len(), min: v, max: v });
                out.push(Finding::new(level, Some(time), format!("{} volume is {v}%", kind.label())));
            }
        } else {
            run = None
        }
        if hs_mode {
            continue;
        }
        let source = raw.get(&obj.line());
        if kind == Kind::Circle && set.is_none() && m.hits().any(|id| matches!(id, SampleIdentity::File(_))) {
            set = Some(match source.and_then(|o| o.hit_sample()).map_or(0, |sample| sample.normal_set) {
                2 => SampleSet::Soft,
                3 => SampleSet::Drum,
                0 => match points.sample_point_at(time).map(|p| p.bank.as_str()) {
                    Some("soft") => SampleSet::Soft,
                    Some("drum") => SampleSet::Drum,
                    _ => SampleSet::Normal,
                },
                _ => SampleSet::Normal,
            });
        }
        let explicit = !m.is_changed()
            && source.is_some_and(|o| {
                let flags = o
                    .slider()
                    .and_then(|s| s.edge_sounds.as_ref())
                    .and_then(|edges| edges.get(node))
                    .map_or(o.hitsound(), |edge| dawsu_osu_format::number::try_parse_int(edge));
                flags & 1 != 0
            });
        // A break or spinner ends the run at the preceding hit. Silence either side
        // of the exclusion does not count towards either interval.
        while let Some((a, b)) = boundaries.next_if(|&(_, end)| end < time) {
            if let (Some(start), Some(last)) = (beginning, last_hit)
                && start < b
                && last <= a
            {
                close_gap(&mut gaps, start, last, plain);
                beginning = None;
                plain = 0;
            }
        }
        last_hit = Some(time);
        let start = *beginning.get_or_insert(time);
        let change = set.is_some() && base.is_some() && set != base;
        if base.is_none() {
            base = set
        }
        if addition || change || explicit {
            close_gap(&mut gaps, start, time, plain);
            found_feedback = true;
            beginning = Some(time);
            plain = 0;
            if set.is_some() {
                base = set
            }
        } else {
            plain += 1
        }
    }
    if found_feedback {
        out.extend(gaps);
    } else if !hs_mode {
        out.push(Finding::new(Level::Problem, None, "No explicit hitsounds or sample set changes in this difficulty".into()))
    }
    out
}
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/ranking_criteria.rs"]
mod tests;
