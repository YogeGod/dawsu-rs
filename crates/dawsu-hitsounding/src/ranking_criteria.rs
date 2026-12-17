//! Behavioral reference: Mapset Verifier 7a4c18d by Naxesss and Mapset Verifier contributors (GPL-3.0).
//! Read-only estimates for osu!standard. Reference: Mapset Verifier 7a4c18d.
use crate::{Hitsounds, Place, rules::played_volume};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeMap, BTreeSet};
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
    Head,
    Repeat,
    Tail,
}
// MV pin 7a4c18d: CheckMuted.cs:101-205. Ticks aren't editable moments.
fn quiet(kind: Kind, v: i32, addition: bool) -> Option<Level> {
    if kind == Kind::Tail && v == 5 && !addition {
        return None;
    }
    match (kind, played_volume(v)) {
        (Kind::Tail, ..=10) | (Kind::Head, 11..=20) => Some(Level::Minor),
        (Kind::Head | Kind::Repeat, ..=10) => Some(Level::Warning),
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
pub fn check(hits: &Hitsounds, file: &OsuFile, hs_mode: bool) -> Vec<Finding> {
    let mut excluded = breaks(file);
    let mut explicit = BTreeSet::new();
    for obj in file.hit_objects() {
        if let Some(end) = obj.spinner_end() {
            excluded.push((obj.time(), end))
        }
        if obj.hitsound() & 1 != 0 {
            explicit.insert(obj.line());
        }
    }
    excluded.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut tails = BTreeMap::new();
    for m in hits.moments() {
        if let Place::SliderNode { object, node } = m.place() {
            tails.insert(object, node);
        }
    }
    let mut out: Vec<Finding> = vec![];
    let mut previous = None;
    let mut beginning = None;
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
    for m in hits.moments() {
        let (kind, obj) = match m.place() {
            Place::Circle(id) => (Kind::Head, id),
            Place::SliderNode { object, node } => (
                if node == 0 {
                    Kind::Head
                } else if tails[&object] == node {
                    Kind::Tail
                } else {
                    Kind::Repeat
                },
                object,
            ),
            _ => continue,
        };
        let time = m.time().ms();
        beginning.get_or_insert(time);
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
                out[*index] = Finding::new(level, out[*index].time, format!("{count} quiet {kind:?} hits ({min}–{max}%) through {:.3} s", time / 1000.));
            } else {
                run = Some(Run { kind, level, last: time, count: 1, index: out.len(), min: v, max: v });
                out.push(Finding::new(level, Some(time), format!("{kind:?} volume is {v}%")));
            }
        } else {
            run = None
        }
        if hs_mode {
            continue;
        }
        let change = set.is_some() && base.is_some() && set != base;
        if base.is_none() {
            base = set
        }
        if addition || change || kind == Kind::Head && !m.is_changed() && explicit.contains(&obj.line()) {
            if let Some(start) = previous.or(beginning) {
                let mut cursor: f64 = start;
                let mut active = 0.;
                for &(a, b) in &excluded {
                    if a >= time {
                        break;
                    }
                    if b > cursor {
                        active += (a - cursor).max(0.);
                        cursor = b;
                    }
                }
                active += (time - cursor).max(0.);
                if let Some(level) = gap(active, plain) {
                    out.push(Finding::new(level, Some(start), format!("{plain} parts without an addition or sample set change in {:.1} s", active / 1000.)))
                }
            }
            previous = Some(time);
            plain = 0;
            if set.is_some() {
                base = set
            }
        } else {
            plain += 1
        }
    }
    if !hs_mode && previous.is_none() {
        out.push(Finding::new(Level::Problem, None, "No hitsound additions or sample set changes in this difficulty".into()))
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn feedback_excludes_breaks_spinners_and_index_changes() {
        fn run(events: &str, spinner: &str, flag: i32, hs: bool) -> Vec<Finding> {
            let file=OsuFile::read(format!("osu file format v14\n[General]\nMode:0\n[Events]\n{events}\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,{flag},0:0:1:0:\n256,192,2000,1,0,0:0:2:0:\n256,192,3000,1,0,0:0:3:0:\n256,192,4000,1,0,0:0:4:0:\n{spinner}\n256,192,15000,1,{flag},0:0:1:0:\n").into_bytes()).file;
            let crate::Decompiled::Done(h) = crate::decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!() };
            check(&h, &file, hs)
        }
        assert_eq!(run("", "", 2, false)[0].level, Level::Warning);
        assert_eq!(run("", "", 1, false)[0].level, Level::Warning);
        assert!(run("2,6000,10000", "", 2, false).is_empty());
        assert!(run("", "256,192,5000,8,0,9000,0:0:0:5:", 2, false).is_empty());
        assert_eq!(run("", "", 0, false)[0].level, Level::Problem);
        assert!(run("", "", 0, true).is_empty());
    }
    #[test]
    fn boundaries() {
        use Level::*;
        for (k, expected) in [
            (Kind::Head, [Some(Warning), Some(Warning), Some(Minor), Some(Minor), None]),
            (Kind::Repeat, [Some(Warning), Some(Warning), None, None, None]),
            (Kind::Tail, [None, Some(Minor), None, None, None]),
        ] {
            assert_eq!([5, 10, 11, 20, 21].map(|v| quiet(k, v, false)), expected)
        }
        assert_eq!(quiet(Kind::Tail, 5, true), Some(Minor));
        assert_eq!(quiet(Kind::Tail, 4, false), Some(Minor));
        assert_eq!(gap(12000., 3), None);
        assert_eq!(gap(12001., 2), None);
        assert_eq!(gap(12001., 3), Some(Warning));
        assert_eq!(gap(36000., 9), Some(Warning));
        assert_eq!(gap(36001., 9), Some(Problem));
    }
}
