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
mod tests {
    use super::*;
    #[test]
    fn file_circles_still_change_sample_set() {
        let objects = "100,100,0,1,0,1:0:0:0:a.wav\n100,100,500,1,0,2:0:0:0:b.wav";
        assert!(inspect("", objects, 80).is_empty());
        assert_eq!(inspect("", &objects.replace("2:0:", "1:0:"), 80)[0].level, Level::Problem);
    }

    #[test]
    fn unordered_slider_nodes_keep_the_highest_node_as_tail() {
        let file =
            OsuFile::read(b"osu file format v14\n[TimingPoints]\n0,500,4,1,1,10,1,0\n[HitObjects]\n100,100,1000,2,0,L|200:100,2,100,2|0|0\n".to_vec()).file;
        let crate::Decompiled::Done(mut h) = crate::decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!() };
        h.moments.reverse();
        assert_eq!(check(&h, &file, true)[2].level, Level::Minor);
    }

    fn inspect(events: &str, objects: &str, volume: i32) -> Vec<Finding> {
        let file = OsuFile::read(format!(
            "osu file format v14\n[General]\nMode:0\n[Events]\n{events}\n[Difficulty]\nSliderMultiplier:1\n[TimingPoints]\n0,500,4,1,1,{volume},1,0\n[HitObjects]\n{objects}\n"
        ).into_bytes()).file;
        let crate::Decompiled::Done(h) = crate::decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!() };
        check(&h, &file, false)
    }

    #[test]
    fn normal_bit_belongs_to_each_slider_edge() {
        for (slides, edges) in [(1, "1|0"), (1, "0|1"), (2, "0|1|0")] {
            assert!(inspect("", &format!("100,100,1000,2,0,L|200:100,{slides},100,{edges}"), 80).is_empty(), "{edges}");
        }
        assert!(inspect("", "100,100,1000,2,1,L|200:100,1,100", 80).is_empty());
        assert_eq!(inspect("", "100,100,1000,2,1,L|200:100,1,100,0|0", 80)[0].level, Level::Problem);
    }

    #[test]
    fn exclusions_split_gaps_and_close_unfinished_runs() {
        for (events, spinner) in [("2,7000,12000", ""), ("", "256,192,7100,8,0,12000")] {
            let objects = format!("100,100,0,1,2\n100,100,3000,1,0\n100,100,7000,1,0\n{spinner}\n100,100,13000,1,0\n100,100,16000,1,0\n100,100,19000,1,2");
            assert!(inspect(events, &objects, 80).is_empty());
        }
        for (events, spinner) in [("2,13100,18000", ""), ("", "256,192,13100,8,0,18000")] {
            let objects = format!("100,100,0,1,2\n100,100,3000,1,0\n100,100,7000,1,0\n100,100,13000,1,0\n{spinner}\n100,100,19000,1,0");
            let rows = inspect(events, &objects, 80);
            assert_eq!(rows.len(), 1);
            assert_eq!((rows[0].level, rows[0].time), (Level::Warning, Some(0.)));
        }
    }

    #[test]
    fn grouped_circles_show_one_volume_and_end_clock() {
        let objects = (0..7).map(|i| format!("100,100,{},1,2", 59500 + i * 1000)).collect::<Vec<_>>().join("\n");
        let rows = inspect("", &objects, 10);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].time, Some(59500.));
        assert_eq!(rows[0].message, "7 quiet circles (10%) through 01:05:500");
    }

    #[test]
    fn slider_labels_and_intentional_tail_mutes() {
        let slider = "100,100,1000,2,0,L|200:100,2,100,2|0|0";
        let rows = inspect("", slider, 10);
        assert_eq!(
            rows.iter().map(|r| (r.level, r.message.as_str())).collect::<Vec<_>>(),
            [(Level::Warning, "Slider head volume is 10%"), (Level::Warning, "Slider repeat volume is 10%"), (Level::Minor, "Slider tail volume is 10%"),]
        );
        assert_eq!(inspect("", slider, 5).len(), 2);
        assert_eq!(inspect("", &slider.replace("2|0|0", "2|0|2"), 5).len(), 3);
    }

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

    #[test]
    fn a_hit_added_last_counts_at_its_time() {
        let circles = (1..15).map(|i| format!("100,100,{},1,0", i * 3000)).collect::<Vec<_>>().join("\n");
        let objects = format!("100,100,0,1,2\n{circles}\n100,100,20000,1,8\n100,100,45000,1,2");
        let file = OsuFile::read(format!("osu file format v14\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n{objects}\n").into_bytes()).file;
        let crate::Decompiled::Done(mut h) = crate::decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!() };
        h.moments.sort_by(|a, b| a.time().ms().total_cmp(&b.time().ms()));
        let in_order = format!("{:?}", check(&h, &file, false));
        let clap = h.moments.iter().position(|m| m.time().ms() == 20000.).unwrap();
        let clap = h.moments.remove(clap);
        h.moments.push(clap);
        assert_eq!(format!("{:?}", check(&h, &file, false)), in_order);
    }
}
