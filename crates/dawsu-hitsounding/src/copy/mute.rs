//! Muting slider and spinner ends that no hit lands on.

use super::{CopyOptions, hitnormal, set_moment, state_at};
use crate::lazer::control_points::ControlPoints;
use crate::model::{Hitsounds, MomentId, ObjectId, Place};
use crate::rules::MINIMUM_PLAYED_VOLUME;
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_osu_format::OsuFile;
use std::collections::{HashMap, HashSet};

/// Automatic slider-end (and optional spinner-end) muting.
/// Returns how many were muted and their moment indices.
#[allow(clippy::too_many_arguments)]
pub(super) fn mute_ends(
    to: &mut Hitsounds,
    target: &OsuFile,
    cp: &ControlPoints,
    offset: f64,
    matched: &HashSet<usize>,
    o: &CopyOptions,
    changed: &mut usize,
    changed_moments: &mut HashSet<usize>,
) -> (usize, HashSet<usize>) {
    if o.slider_end_mute.enabled {
        let candidates = crate::slider_end_mute::find_slider_end_mute_candidates(
            to,
            target,
            cp,
            offset,
            matched,
            &o.slider_end_mute,
            o.muted_sample_set,
            o.muted_index,
            false,
        );
        let mut muted_indices = HashSet::with_capacity(candidates.len());
        for c in &candidates {
            muted_indices.insert(c.moment_index);
            if set_moment(to, MomentId(c.moment_index), &[hitnormal(c.set, c.index)], MINIMUM_PLAYED_VOLUME) && changed_moments.insert(c.moment_index) {
                *changed += 1;
            }
        }
        return (candidates.len(), muted_indices);
    }

    let starts: HashMap<ObjectId, f64> = target.hit_objects().iter().map(|h| (ObjectId(h.line()), h.time() + offset)).collect();
    let mut last_node: HashMap<ObjectId, usize> = HashMap::new();
    for m in to.moments() {
        if let Place::SliderNode { object, node } = m.place() {
            let e = last_node.entry(object).or_default();
            *e = (*e).max(node);
        }
    }
    let mut muted = 0;
    let mut muted_indices = HashSet::new();
    for i in 0..to.moments().len() {
        let m = to.moments()[i].clone();
        let (object, is_spinner) = match m.place() {
            Place::SliderNode { object, node: 1 } if last_node.get(&object) == Some(&1) => (object, false),
            Place::SpinnerEnd(object) => (object, true),
            _ => continue,
        };
        // Crucial rule: never mute an end that already has a matched source hitsound.
        if matched.contains(&i) {
            continue;
        }
        let has_placed_hitsound = m.hits().any(|l| match l {
            SampleIdentity::Standard { sound: Sound::Hit(h), .. } => *h != Hitsound::Normal,
            _ => true,
        });
        if has_placed_hitsound {
            continue;
        }
        let time = m.time().ms();
        if !cp.timing.iter().any(|t| t.time <= time - 1.0) {
            continue;
        }
        let red = cp.timing_point_at(time - 1.0);
        if red.beat_length <= 0.0 {
            continue;
        }
        if !is_spinner && time - starts.get(&object).copied().unwrap_or(time) < o.min_length * red.beat_length - 1e-6 {
            continue;
        }
        let all: Vec<f64> = o.beat_divisors.iter().chain(&o.muted_divisors).map(|d| f64::from(*d)).collect();
        let snapped = all
            .iter()
            .map(|d| red.time + ((time - red.time) / (red.beat_length / d)).round_ties_even() * (red.beat_length / d))
            .fold((f64::INFINITY, 0.0), |best, t| if (t - time).abs() < best.0 { ((t - time).abs(), t) } else { best })
            .1;
        let beats = (snapped - red.time) / red.beat_length;
        let on = |d: f64| ((beats * d) - (beats * d).round_ties_even()).abs() < 1e-6;
        let Some(first) = all.iter().copied().find(|d| on(*d)) else { continue };
        if !o.muted_divisors.iter().any(|d| f64::from(*d) == first) {
            continue;
        }
        let normal = m.hits().find_map(|l| match l {
            SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index } => Some((*set, index.get())),
            _ => None,
        });
        let state = state_at(cp, time);
        let set = o.muted_sample_set.or(normal.map(|n| n.0)).unwrap_or(state.set);
        let index = o.muted_index.or(normal.map(|n| n.1)).unwrap_or(state.index);
        muted += 1;
        muted_indices.insert(i);
        if set_moment(to, MomentId(i), &[hitnormal(set, index)], MINIMUM_PLAYED_VOLUME) && changed_moments.insert(i) {
            *changed += 1;
        }
    }
    (muted, muted_indices)
}
