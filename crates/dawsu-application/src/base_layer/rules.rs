// `apply_rules_to_map` is adapted from hitsounds-rs
// (https://github.com/SEApodEErman/hitsounds-rs) at 5dc0850d3480b1e04f636806f78c5d7b850aee2b:
//   crates/hs-core/src/diff.rs (apply_overrides)
// Copyright (c) 2026 hitsounds-rs contributors. Licensed under the MIT Licence; see THIRD-PARTY-NOTICES.md.

use super::{BaseHit, BaseMoment, BaseRule, MomentSnapshot, TimeRangeMs};
use crate::project::{lane_identity, lane_key};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::rules::read_sample_file_name;
use dawsu_hitsounding::{Hitsounds, MomentId, ObjectId, Place};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideObjectKind {
    Circle,
    SliderHead,
    SliderRepeat,
    SliderTail,
    SpinnerEnd,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuideObject {
    pub time_ms: f64,
    pub kind: GuideObjectKind,
}

/// Extracts sorted [`GuideObject`] markers directly from `dawsu_hitsounding::decompile()` moments.
pub(crate) fn extract_guide_objects(hitsounds: &Hitsounds) -> Arc<[GuideObject]> {
    let mut slider_max_node: BTreeMap<ObjectId, usize> = BTreeMap::new();
    for moment in hitsounds.moments() {
        if let Place::SliderNode { object, node } = moment.place() {
            slider_max_node.entry(object).and_modify(|max| *max = (*max).max(node)).or_insert(node);
        }
    }
    let mut out = Vec::new();
    for moment in hitsounds.moments() {
        let kind = match moment.place() {
            Place::Circle(_) => GuideObjectKind::Circle,
            Place::SpinnerEnd(_) => GuideObjectKind::SpinnerEnd,
            Place::SliderNode { object, node } => {
                if node == 0 {
                    GuideObjectKind::SliderHead
                } else if slider_max_node.get(&object).copied() == Some(node) {
                    GuideObjectKind::SliderTail
                } else {
                    GuideObjectKind::SliderRepeat
                }
            }
            Place::NoObject => continue,
        };
        out.push(GuideObject { time_ms: moment.time().ms(), kind });
    }
    out.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    Arc::from(out)
}

/// Sorted timestamp index for `O(log M)` matching against gameplay object moments.
#[derive(Debug, Clone, Default)]
pub(crate) struct ObjectTimeIndex {
    entries: Vec<(f64, usize)>,
}

impl ObjectTimeIndex {
    pub(crate) fn from_hitsounds(hitsounds: &Hitsounds) -> Self {
        let mut entries: Vec<(f64, usize)> =
            hitsounds.moments().iter().enumerate().filter(|(_, m)| !matches!(m.place(), Place::NoObject)).map(|(idx, m)| (m.time().ms(), idx)).collect();
        entries.sort_by(|(ta, ia), (tb, ib)| ta.total_cmp(tb).then_with(|| ia.cmp(ib)));
        Self { entries }
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// When the last object ends.
    pub(crate) fn last_ms(&self) -> Option<f64> {
        self.entries.last().map(|&(time, _)| time)
    }

    pub(crate) fn find_nearest(&self, time_ms: i64, leniency_ms: f64) -> Option<(MomentId, i64)> {
        if !leniency_ms.is_finite() || leniency_ms < 0.0 || self.entries.is_empty() {
            return None;
        }
        let target = time_ms as f64;
        // Pad the scan window slightly so IEEE 754 rounding near boundary leniencies never misses
        // a moment that passes `(t - target).abs() <= leniency_ms`.
        let lo = target - leniency_ms - 1e-6;
        let hi = target + leniency_ms + 1e-6;
        let start = self.entries.partition_point(|&(t, _)| t < lo);
        let mut best: Option<(f64, usize, f64)> = None;
        for &(t, idx) in &self.entries[start..] {
            if t > hi {
                break;
            }
            let dist = (t - target).abs();
            if dist <= leniency_ms {
                let replace = best.is_none_or(|(best_dist, best_idx, _)| dist < best_dist || (dist.total_cmp(&best_dist).is_eq() && idx < best_idx));
                if replace {
                    best = Some((dist, idx, t));
                }
            }
        }
        best.map(|(_, idx, t)| (MomentId(idx), t.round() as i64))
    }
}

fn sample_matches(sample: &str, rule_lane: &str) -> bool {
    if sample.eq_ignore_ascii_case(rule_lane) {
        return true;
    }
    match (resolve_sample(sample), resolve_sample(rule_lane)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn apply_rules_to_map(base_moments: &[BaseMoment], rules: &[BaseRule]) -> BTreeMap<i64, Vec<BaseHit>> {
    let mut by_time: BTreeMap<i64, Vec<BaseHit>> = BTreeMap::new();
    for m in base_moments {
        by_time.insert(m.time_ms, m.hits.clone());
    }
    let in_range = |range: Option<TimeRangeMs>, t: i64| range.is_none_or(|r| r.contains(t));

    for rule in rules {
        match rule {
            BaseRule::MuteLane { lane, range } => {
                for (&t, hits) in &mut by_time {
                    if in_range(*range, t) {
                        hits.retain(|h| !sample_matches(&h.sample, lane));
                    }
                }
            }
            BaseRule::ReplaceLane { from, to, range } => {
                for (&t, hits) in &mut by_time {
                    if in_range(*range, t) {
                        for h in hits.iter_mut() {
                            if sample_matches(&h.sample, from) {
                                h.sample = to.clone();
                            }
                        }
                        // Deduplicate if `to` was already present at this timestamp.
                        let mut seen_identities: Vec<SampleIdentity> = Vec::new();
                        let mut seen_names: BTreeSet<String> = BTreeSet::new();
                        hits.retain(|h| {
                            if let Some(id) = resolve_sample(&h.sample) {
                                if seen_identities.contains(&id) {
                                    false
                                } else {
                                    seen_identities.push(id);
                                    true
                                }
                            } else {
                                seen_names.insert(h.sample.to_ascii_lowercase())
                            }
                        });
                    }
                }
            }
            BaseRule::AddHit { lane, time_ms, volume } => {
                let hits = by_time.entry(*time_ms).or_default();
                let vol = (*volume).clamp(5, 100);
                if let Some(existing) = hits.iter_mut().find(|h| sample_matches(&h.sample, lane)) {
                    existing.volume = vol;
                } else {
                    hits.push(BaseHit { sample: lane.clone(), volume: vol });
                }
            }
            BaseRule::RemoveHit { lane, time_ms } => {
                if let Some(hits) = by_time.get_mut(time_ms) {
                    hits.retain(|h| !sample_matches(&h.sample, lane));
                }
            }
            BaseRule::SliderBody { .. } => {}
        }
    }
    by_time
}

/// Applies non-destructive per-difficulty [`BaseRule`]s to a copy of the Shared Base moments.
pub fn apply_base_rules(base_moments: &[BaseMoment], rules: &[BaseRule]) -> Vec<BaseMoment> {
    if rules.is_empty() {
        return base_moments.to_vec();
    }
    apply_rules_to_map(base_moments, rules).into_iter().filter(|(_, hits)| !hits.is_empty()).map(|(time_ms, hits)| BaseMoment { time_ms, hits }).collect()
}

/// Like [`apply_base_rules`], but retains moments from `base_moments` whose hits became empty so
/// Apply clears previously applied additions cleanly.
pub(crate) fn apply_base_rules_for_apply(base_moments: &[BaseMoment], rules: &[BaseRule]) -> Vec<BaseMoment> {
    if rules.is_empty() {
        return base_moments.to_vec();
    }
    let base_times: BTreeSet<i64> = base_moments.iter().map(|m| m.time_ms).collect();
    apply_rules_to_map(base_moments, rules)
        .into_iter()
        .filter(|(time_ms, hits)| !hits.is_empty() || base_times.contains(time_ms))
        .map(|(time_ms, hits)| BaseMoment { time_ms, hits })
        .collect()
}

pub(crate) fn parse_sample_set(raw: &str) -> Result<SampleSet, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "normal" => Ok(SampleSet::Normal),
        "soft" => Ok(SampleSet::Soft),
        "drum" => Ok(SampleSet::Drum),
        _ => Err("Choose normal, soft, or drum for the slider body sample set.".into()),
    }
}

/// Refuses a rule the Shared Base file must not hold, whoever builds it: a hit volume outside
/// 5-100, an invalid slider body sample set, or a missing lane. A range typed end first stays
/// allowed: `TimeRangeMs::contains` reads it either way round.
pub(super) fn check_rule(rule: &BaseRule) -> Result<(), String> {
    use BaseRule::{AddHit, MuteLane, RemoveHit, ReplaceLane, SliderBody};
    match rule {
        AddHit { volume, .. } if !(5..=100).contains(volume) => Err("Type a volume from 5 to 100.".into()),
        MuteLane { lane, .. } | ReplaceLane { from: lane, .. } | AddHit { lane, .. } | RemoveHit { lane, .. } if lane.trim().is_empty() => {
            Err("Choose a lane first.".into())
        }
        ReplaceLane { to, .. } if to.trim().is_empty() => Err("Choose the lane to replace it with.".into()),
        SliderBody { sample_set, .. } => {
            parse_sample_set(sample_set)?;
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(super) fn plan_slider_body_rules(hitsounds: &Hitsounds, rules: &[BaseRule], leniency_ms: f64) -> Vec<(usize, SampleSet, bool)> {
    if !leniency_ms.is_finite() || leniency_ms < 0.0 {
        return Vec::new();
    }
    let bodies = hitsounds.bodies();
    let mut planned = Vec::new();
    for rule in rules {
        let BaseRule::SliderBody { slider_time_ms, sample_set, whistle } = rule else {
            continue;
        };
        let Ok(set) = parse_sample_set(sample_set) else {
            continue;
        };
        let target = *slider_time_ms as f64;
        if let Some((body_idx, _)) = bodies.iter().enumerate().filter(|(_, body)| (body.start().ms() - target).abs() <= leniency_ms).min_by(|(_, a), (_, b)| {
            let da = (a.start().ms() - target).abs();
            let db = (b.start().ms() - target).abs();
            da.total_cmp(&db)
        }) {
            planned.push((body_idx, set, *whistle));
        }
    }
    planned
}

pub(super) fn apply_slider_body_rules(hits: &mut Hitsounds, rules: &[BaseRule], leniency_ms: f64) -> Vec<usize> {
    let planned = plan_slider_body_rules(hits, rules, leniency_ms);
    let mut touched = Vec::with_capacity(planned.len());
    for (body_idx, set, whistle) in planned {
        hits.set_body_set(body_idx, set);
        hits.set_body_whistle(body_idx, whistle);
        hits.set_body_whistle_set(body_idx, None);
        if !touched.contains(&body_idx) {
            touched.push(body_idx);
        }
    }
    touched
}

pub(super) fn is_hitnormal(lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })
}

fn baseline_hitnormal() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) }
}

/// Applies resolved hits to `moment_id`. When `new_hits` is empty:
/// - On gameplay objects (`!matches!(place, Place::NoObject)`), strips additions/custom files while
///   preserving a single valid hitnormal (existing if present, else baseline normal).
/// - On `Place::NoObject`, clears all hits cleanly.
pub(super) fn apply_moment_hits(hits: &mut Hitsounds, moment_id: MomentId, new_hits: &[(SampleIdentity, i32)]) -> Option<SampleIdentity> {
    if new_hits.is_empty() {
        let is_object = !matches!(hits.moment(moment_id).place(), Place::NoObject);
        if is_object {
            let keep = hits.moment(moment_id).hits().find(|lane| is_hitnormal(lane)).cloned();
            if let Some(keep) = keep {
                let to_remove: Vec<_> = hits.moment(moment_id).hits().filter(|lane| *lane != &keep).cloned().collect();
                for lane in to_remove {
                    hits.remove_hit(moment_id, &lane);
                }
                return Some(keep);
            }
            let to_remove: Vec<_> = hits.moment(moment_id).hits().cloned().collect();
            for lane in to_remove {
                hits.remove_hit(moment_id, &lane);
            }
            let normal = baseline_hitnormal();
            let vol = hits.moment(moment_id).volume();
            hits.add_hit_with_volume(moment_id, normal.clone(), vol);
            return Some(normal);
        }
        let to_remove: Vec<_> = hits.moment(moment_id).hits().cloned().collect();
        for lane in to_remove {
            hits.remove_hit(moment_id, &lane);
        }
        return None;
    }

    let existing: Vec<SampleIdentity> = hits.moment(moment_id).hits().cloned().collect();
    for lane in existing {
        hits.remove_hit(moment_id, &lane);
    }
    for (lane, volume) in new_hits {
        hits.add_hit_with_volume(moment_id, lane.clone(), *volume);
    }
    None
}

pub(super) fn resolve_sample(key: &str) -> Option<SampleIdentity> {
    if let Some(identity) = lane_identity(key) {
        return Some(identity);
    }
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(identity) = read_sample_file_name(trimmed) {
        return Some(identity);
    }
    if !trimmed.contains('|')
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains('.')
        && let Some(identity) = read_sample_file_name(&format!("{trimmed}.wav"))
    {
        return Some(match identity {
            SampleIdentity::Standard { set, sound, index } if index.get() == 1 => SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) },
            other => other,
        });
    }
    Some(SampleIdentity::File(trimmed.to_owned()))
}

pub(super) fn capture_moments(hitsounds: &Hitsounds) -> Vec<BaseMoment> {
    let mut by_time: BTreeMap<i64, BTreeMap<String, u8>> = BTreeMap::new();
    for moment in hitsounds.moments() {
        let time_ms = moment.time().ms().round() as i64;
        for lane in moment.hits() {
            let sample = lane_key(lane);
            let volume = moment.hit_volume(lane).clamp(0, 100) as u8;
            by_time.entry(time_ms).or_default().insert(sample, volume);
        }
    }
    by_time
        .into_iter()
        .map(|(time_ms, hits)| BaseMoment { time_ms, hits: hits.into_iter().map(|(sample, volume)| BaseHit { sample, volume }).collect() })
        .collect()
}

pub(crate) fn snapshot_moments(hitsounds: &Hitsounds) -> MomentSnapshot {
    let mut by_time: BTreeMap<i64, BTreeMap<String, i32>> = BTreeMap::new();
    for moment in hitsounds.moments() {
        let time_ms = moment.time().ms().round() as i64;
        let entry = by_time.entry(time_ms).or_default();
        for lane in moment.hits() {
            entry.insert(lane_key(lane), moment.hit_volume(lane));
        }
    }
    by_time.into_iter().filter(|(_, hits)| !hits.is_empty()).map(|(time_ms, hits)| (time_ms, hits.into_iter().collect())).collect()
}

#[cfg(test)]
pub(super) fn find_matching_object_moment(hitsounds: &Hitsounds, time_ms: i64, leniency_ms: f64) -> Option<(MomentId, i64)> {
    let target = time_ms as f64;
    hitsounds
        .moments()
        .iter()
        .enumerate()
        .filter(|(_, m)| !matches!(m.place(), Place::NoObject))
        .filter(|(_, m)| (m.time().ms() - target).abs() <= leniency_ms)
        .min_by(|(_, a), (_, b)| {
            let da = (a.time().ms() - target).abs();
            let db = (b.time().ms() - target).abs();
            da.total_cmp(&db)
        })
        .map(|(idx, m)| (MomentId(idx), m.time().ms().round() as i64))
}
