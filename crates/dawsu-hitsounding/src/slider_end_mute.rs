//! Shared idempotent slider-end (and optional spinner-end) muting core.
//!
//! Used by both Export (`copy::mute_ends`) and the Difficulty Inspector's 1-click
//! "Mute empty slider ends" action so both surfaces apply identical osu! rules:
//! - Only final slider tails (`node >= 1 && node == last_node[object]`), never heads or
//!   intermediate reverse arrows, and optional spinner ends.
//! - Never mutes an end with a matched source hitsound or a placed non-hitnormal addition
//!   (when `only_unhit` is true).
//! - Enforces `min_beats` against the active uninherited timing point and optional beat divisors.
//! - Skips ends already muted at `MINIMUM_PLAYED_VOLUME` (5%) with the resolved hitnormal so
//!   repeated runs are strictly idempotent.

use crate::copy::SliderEndMuteOptions;
use crate::lazer::control_points::{ControlPoints, offset_for};
use crate::model::{Hitsounds, Moment, MomentId, ObjectId, Place};
use crate::rules::MINIMUM_PLAYED_VOLUME;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_osu_format::OsuFile;
use std::collections::{HashMap, HashSet};

/// One slider tail (or spinner end) eligible to be muted to 5% volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliderEndMuteCandidate {
    pub moment_index: usize,
    pub set: SampleSet,
    pub index: u32,
}

/// Default options for the Difficulty Inspector's 1-click "Mute empty slider ends" action.
pub fn default_open_diff_mute_options() -> SliderEndMuteOptions {
    SliderEndMuteOptions { enabled: true, min_beats: 0.5, mute_spinner_ends: false, only_unhit: true, divisors: Vec::new() }
}

/// Standard hitnormal lane identity for `(set, index)`.
pub(crate) fn hitnormal(set: SampleSet, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(index) }
}

/// Returns `true` when `moment` is already muted to `MINIMUM_PLAYED_VOLUME` (5%) with no per-hit
/// volume overrides, holding only `hitnormal(set, index)` — muting it again would be a no-op.
pub fn is_moment_already_muted(moment: &Moment, set: SampleSet, index: u32) -> bool {
    if moment.volume() != MINIMUM_PLAYED_VOLUME || moment.has_hit_volume_overrides() {
        return false;
    }
    let mut hits = moment.hits();
    matches!(
        (hits.next(), hits.next()),
        (Some(SampleIdentity::Standard { set: s, sound: Sound::Hit(Hitsound::Normal), index: i }), None)
            if *s == set && i.get() == index
    )
}

/// Returns `true` if `time` snaps coarsest to one of `divisors` under the active red timing point.
pub(crate) fn matches_beat_divisor(time: f64, red_time: f64, beat_length: f64, divisors: &[u32]) -> bool {
    let mut priority: Vec<u32> = vec![1, 2, 4, 3, 8, 6, 16, 12];
    for &d in divisors {
        if !priority.contains(&d) {
            priority.push(d);
        }
    }
    let snapped = priority
        .iter()
        .map(|&d| {
            let step = beat_length / f64::from(d);
            red_time + ((time - red_time) / step).round_ties_even() * step
        })
        .fold((f64::INFINITY, 0.0), |best, t| if (t - time).abs() < best.0 { ((t - time).abs(), t) } else { best })
        .1;
    let beats = (snapped - red_time) / beat_length;
    let on = |d: u32| {
        let f = f64::from(d);
        ((beats * f) - (beats * f).round_ties_even()).abs() < 1e-6
    };
    let Some(coarsest) = priority.iter().copied().find(|&d| on(d)) else { return false };
    divisors.contains(&coarsest)
}

fn sample_state_at(cp: &ControlPoints, song_time: f64) -> (SampleSet, u32) {
    match cp.sample_point_at(song_time) {
        Some(p) => {
            let set = match p.bank.as_str() {
                "soft" => SampleSet::Soft,
                "drum" => SampleSet::Drum,
                _ => SampleSet::Normal,
            };
            (set, p.custom_sample_bank.max(0) as u32)
        }
        None => (SampleSet::Normal, 0),
    }
}

/// Finds all structured slider-end (and optional spinner-end) candidates for `hits` against `file`.
///
/// - `excluded_moments`: moments that already received a matched source hitsound during Copy
///   (empty when called directly on an open difficulty).
/// - `skip_already_muted`: when `true`, skips ends that already sit at 5% with the resolved
///   hitnormal so repeated runs return `0` candidates and create no undo step.
#[allow(clippy::too_many_arguments)]
pub fn find_slider_end_mute_candidates(
    hits: &Hitsounds,
    file: &OsuFile,
    cp: &ControlPoints,
    offset: f64,
    excluded_moments: &HashSet<usize>,
    options: &SliderEndMuteOptions,
    muted_sample_set: Option<SampleSet>,
    muted_index: Option<u32>,
    skip_already_muted: bool,
) -> Vec<SliderEndMuteCandidate> {
    let starts: HashMap<ObjectId, f64> = file.hit_objects().iter().map(|h| (ObjectId(h.line()), h.time() + offset)).collect();
    let mut last_node: HashMap<ObjectId, usize> = HashMap::new();
    for m in hits.moments() {
        if let Place::SliderNode { object, node } = m.place() {
            let e = last_node.entry(object).or_default();
            *e = (*e).max(node);
        }
    }

    let mut out = Vec::new();
    for (i, m) in hits.moments().iter().enumerate() {
        let (object, is_spinner) = match m.place() {
            Place::SliderNode { object, node } if node >= 1 && last_node.get(&object) == Some(&node) => (object, false),
            Place::SpinnerEnd(object) if options.mute_spinner_ends => (object, true),
            _ => continue,
        };
        if excluded_moments.contains(&i) {
            continue;
        }
        let has_placed_hitsound = m.hits().any(|l| match l {
            SampleIdentity::Standard { sound: Sound::Hit(h), .. } => *h != Hitsound::Normal,
            _ => true,
        });
        if options.only_unhit && has_placed_hitsound {
            continue;
        }

        let time = m.time().ms();
        if !is_spinner {
            if !cp.timing.iter().any(|t| t.time <= time - 1.0) {
                continue;
            }
            let red = cp.timing_point_at(time - 1.0);
            if red.beat_length <= 0.0 {
                continue;
            }
            if time - starts.get(&object).copied().unwrap_or(time) < options.min_beats * red.beat_length - 1e-6 {
                continue;
            }
            if !options.divisors.is_empty() && !matches_beat_divisor(time, red.time, red.beat_length, &options.divisors) {
                continue;
            }
        } else if !options.divisors.is_empty() {
            if !cp.timing.iter().any(|t| t.time <= time - 1.0) {
                continue;
            }
            let red = cp.timing_point_at(time - 1.0);
            if red.beat_length <= 0.0 || !matches_beat_divisor(time, red.time, red.beat_length, &options.divisors) {
                continue;
            }
        }

        let normal = m.hits().find_map(|l| match l {
            SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index } => Some((*set, index.get())),
            _ => None,
        });
        let (state_set, state_index) = sample_state_at(cp, time);
        let set = muted_sample_set.or(normal.map(|n| n.0)).unwrap_or(state_set);
        let index = muted_index.or(normal.map(|n| n.1)).unwrap_or(state_index);

        if skip_already_muted && is_moment_already_muted(m, set, index) {
            continue;
        }
        out.push(SliderEndMuteCandidate { moment_index: i, set, index });
    }
    out
}

/// Convenience entry point for finding unmuted empty slider ends in an open difficulty.
pub fn find_unmuted_empty_slider_ends(hits: &Hitsounds, file: &OsuFile, options: &SliderEndMuteOptions) -> Vec<SliderEndMuteCandidate> {
    let cp = ControlPoints::from_file(file);
    let offset = offset_for(file.format_version());
    let none = HashSet::new();
    find_slider_end_mute_candidates(hits, file, &cp, offset, &none, options, None, None, true)
}

/// Applies `candidates` to `hits` in place, returning how many moments actually changed.
pub fn apply_slider_end_mutes(hits: &mut Hitsounds, candidates: &[SliderEndMuteCandidate]) -> usize {
    let mut changed = 0;
    for c in candidates {
        let id = MomentId(c.moment_index);
        if crate::copy::set_moment(hits, id, &[hitnormal(c.set, c.index)], MINIMUM_PLAYED_VOLUME) {
            changed += 1;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Decompiled, decompile};

    fn map_with_objects(objects: &str) -> (OsuFile, Hitsounds) {
        let text = format!(
            "osu file format v14\r\n\
             [General]\r\nMode: 0\r\n\
             [Difficulty]\r\nSliderMultiplier: 1.4\r\nSliderTickRate: 1\r\n\
             [TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n\
             [HitObjects]\r\n{objects}\r\n"
        );
        let file = OsuFile::read(text.into_bytes()).file;
        let Decompiled::Done(hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else {
            panic!("decompile should succeed");
        };
        (file, hits)
    }

    #[test]
    fn finds_and_mutes_empty_tails_idempotently_while_preserving_accented_short_and_reverses() {
        // 120 BPM (500 ms/beat), SliderMultiplier = 1.4 -> 140 px = 1 beat, 70 px = 0.5 beat, 35 px = 0.25 beat.
        // 1) 1-beat unaccented slider at 1000..1500 -> SHOULD mute tail (1500).
        // 2) 1-beat slider with clap on tail at 2000..2500 -> accented tail, MUST preserve.
        // 3) 0.25-beat short slider at 3000..3125 -> < 0.5 beats, MUST preserve.
        // 4) 2-repeat slider (slides=2, 1 beat per slide) at 4000..5000 -> reverse at 4500 preserved, tail at 5000 muted.
        let objects = concat!(
            "100,192,1000,2,0,L|240:192,1,140,0|0,0:0|0:0,0:0:0:0:\r\n",
            "100,192,2000,2,0,L|240:192,1,140,0|8,0:0|0:0,0:0:0:0:\r\n",
            "100,192,3000,2,0,L|135:192,1,35,0|0,0:0|0:0,0:0:0:0:\r\n",
            "100,192,4000,2,0,L|240:192,2,140,0|0|0,0:0|0:0|0:0,0:0:0:0:",
        );
        let (file, mut hits) = map_with_objects(objects);
        let opts = default_open_diff_mute_options();

        let first = find_unmuted_empty_slider_ends(&hits, &file, &opts);
        let times: Vec<i64> = first.iter().map(|c| hits.moments()[c.moment_index].time().ms().round() as i64).collect();
        assert_eq!(times, vec![1500, 5000], "only >=0.5 beat unaccented final tails should be candidates");

        let changed = apply_slider_end_mutes(&mut hits, &first);
        assert_eq!(changed, 2);

        // Tail 1500 and 5000 are at 5%; accented 2500, short 3125, and reverse 4500 stay at 80%.
        let vol_at = |ms: f64| hits.moments().iter().find(|m| (m.time().ms() - ms).abs() < 1.0).unwrap().volume();
        assert_eq!(vol_at(1500.0), MINIMUM_PLAYED_VOLUME);
        assert_eq!(vol_at(5000.0), MINIMUM_PLAYED_VOLUME);
        assert_eq!(vol_at(2500.0), 80);
        assert_eq!(vol_at(3125.0), 80);
        assert_eq!(vol_at(4500.0), 80);

        // Repeat pass is strictly idempotent: 0 candidates, 0 changes.
        let second = find_unmuted_empty_slider_ends(&hits, &file, &opts);
        assert!(second.is_empty(), "already-muted tails must not reappear as candidates");
        assert_eq!(apply_slider_end_mutes(&mut hits, &second), 0);
    }

    #[test]
    fn empty_difficulty_has_zero_candidates() {
        let (file, hits) = map_with_objects("256,192,1000,1,0,0:0:0:0:");
        assert!(find_unmuted_empty_slider_ends(&hits, &file, &default_open_diff_mute_options()).is_empty());
    }

    #[test]
    fn slider_tail_with_per_hit_volume_override_is_muted_and_becomes_idempotent() {
        let (file, mut hits) = map_with_objects("100,192,1000,2,0,L|240:192,1,140,0|0,0:0|0:0,0:0:0:0:");
        let tail_idx = hits.moments().iter().position(|m| (m.time().ms() - 1500.0).abs() < 1.0).unwrap();
        let normal = hits.moments()[tail_idx].hits().next().unwrap().clone();
        // Moment default is 5%, but the hit itself has an 80% per-hit override -> still audible!
        hits.set_volume(MomentId(tail_idx), MINIMUM_PLAYED_VOLUME);
        hits.set_hit_volume(MomentId(tail_idx), &normal, 80);
        assert_eq!(hits.moments()[tail_idx].hit_volume(&normal), 80);

        let opts = default_open_diff_mute_options();
        let candidates = find_unmuted_empty_slider_ends(&hits, &file, &opts);
        assert_eq!(candidates.len(), 1);
        assert_eq!(apply_slider_end_mutes(&mut hits, &candidates), 1);
        assert!(!hits.moments()[tail_idx].has_hit_volume_overrides());
        assert_eq!(hits.moments()[tail_idx].hit_volume(&normal), MINIMUM_PLAYED_VOLUME);
        assert!(find_unmuted_empty_slider_ends(&hits, &file, &opts).is_empty());
    }
}
