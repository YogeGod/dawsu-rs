use super::{Composer, HitKey, collapse_uniform_moment_volume, normal};
use dawsu_editor::tempo::Snap;
use dawsu_editor::tools::ToolTarget;
use dawsu_foundation::{SampleIdentity, SongTime};
use dawsu_hitsounding::{Hitsounds, MomentId, Place};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
};

#[derive(Clone, Copy)]
pub enum RangeOperation {
    Copy,
    Move,
    Delete,
}

#[derive(Clone, Copy)]
pub enum VolumeScope {
    Selected,
    SelectedLanes,
    All,
}

impl Composer {
    /// Enables matching each target moment's existing volume when inserting new hits
    /// (preventing accidental per-hit `VolumesDiffer` sample mixes on existing beatmap objects).
    pub fn with_inherit_moment_volume(mut self) -> Self {
        self.inherit_moment_volume = true;
        self
    }

    /// Resolves the insert volume for `existing`: matches the moment's reference volume when
    /// `inherit` is enabled and `existing` is `Some`, otherwise clamps `fallback` to `5..=100`.
    pub fn resolve_insert_volume(hits: &Hitsounds, existing: Option<MomentId>, inherit: bool, fallback: i32) -> i32 {
        let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
        match existing {
            Some(id) if inherit => hits.moment(id).reference_volume().clamp(floor, 100),
            _ => fallback.clamp(floor, 100),
        }
    }

    /// Returns the insert volume to apply when adding a hit at `existing` under the current
    /// `inherit_moment_volume` setting.
    pub fn effective_insert_volume(&self, existing: Option<MomentId>) -> i32 {
        Self::resolve_insert_volume(self.hitsounds(), existing, self.inherit_moment_volume, self.insert_volume)
    }

    pub(super) fn selected_keys_in_order(&self) -> Vec<HitKey> {
        let mut keys: Vec<_> = self.selected.items().iter().cloned().collect();
        let primary = self.selected.primary();
        keys.sort_unstable_by(|a, b| (Some(a) != primary, a.moment, &a.lane).cmp(&(Some(b) != primary, b.moment, &b.lane)));
        keys
    }

    pub fn quantize(&mut self) {
        self.quantize_with_strength(100.0);
    }

    pub fn quantize_with_strength(&mut self, strength: f64) -> bool {
        if !strength.is_finite() {
            return false;
        }
        let strength = strength.clamp(1.0, 100.0) / 100.0;
        let hits = self.hitsounds();
        let mut values: Vec<_> = self
            .selected_keys_in_order()
            .into_iter()
            .filter_map(|key| {
                let moment = hits.moments().get(key.moment).filter(|moment| moment.has_hit(&key.lane))?;
                let time = moment.time();
                // Snap mode Objects quantizes to the closest object, the grid modes to the grid.
                let target = Snap { on: true, mode: self.snap_mode, spacing: self.spacing }.time(&self.tempo, &self.object_times, time);
                let time_shift = (target.ms() - time.ms()) * strength;
                let moved = (moment.place() == Place::NoObject && time_shift.abs() > 1e-6).then(|| {
                    (time.ms() + time_shift, moment.hit_volume(&key.lane), (moment.hit_color(&key.lane).map(str::to_owned), moment.strike(&key.lane).cloned()))
                });
                Some((key, moved))
            })
            .collect();
        if !values.iter().any(|(_, moved)| moved.is_some()) {
            return false;
        }
        let default_mode = self.default_hitsound_mode;
        self.apply("Quantize hits", |hits| {
            for (key, moved) in &values {
                if moved.is_some() {
                    hits.remove_hit(MomentId(key.moment), &key.lane);
                }
            }
            let mut destinations = Destinations::new(hits);
            let mut touched = BTreeSet::new();
            for (key, moved) in &mut values {
                if let Some((time, volume, color)) = moved {
                    key.moment = destinations.place(hits, *time, key.lane.clone(), *volume, color, 0.0).0;
                    touched.insert((key.moment, *volume));
                }
            }
            if default_mode {
                for (m_idx, vol) in touched {
                    crate::default_mode::enforce_default_moment(hits, MomentId(m_idx), None, vol);
                }
            }
        });
        self.selected.replace(values.into_iter().map(|(key, _)| key));
        if default_mode {
            self.prune_selection();
        }
        true
    }

    pub fn move_selection_start(&mut self, position: f64) -> bool {
        if !position.is_finite() {
            return false;
        }
        let keys = self.selected_keys_in_order();
        let Some(start) = keys
            .iter()
            .filter_map(|key| self.hitsounds().moments().get(key.moment).filter(|moment| moment.has_hit(&key.lane)).map(|moment| moment.time().ms()))
            .reduce(f64::min)
        else {
            return false;
        };
        let offset = position.max(0.0) - start;
        offset.abs() >= 0.5 && self.offset_hits(&keys, &[offset], true, "Move selection start")
    }

    /// Ctrl+Enter on the Inspector's Start (P2-04): every selected hit moves to `position`, in one
    /// undo step. Refused when two selected hits share a lane, as they would stack on one moment.
    pub fn move_selection_to(&mut self, position: f64) -> Result<bool, &'static str> {
        if !position.is_finite() {
            return Ok(false);
        }
        let target = position.max(0.0);
        let originals: Vec<_> = self
            .selected_keys_in_order()
            .into_iter()
            .filter_map(|key| {
                let moment = self.hitsounds().moments().get(key.moment)?;
                moment.has_hit(&key.lane).then(|| {
                    (moment.time().ms(), moment.hit_volume(&key.lane), (moment.hit_color(&key.lane).map(str::to_owned), moment.strike(&key.lane).cloned()), key)
                })
            })
            .collect();
        if originals.iter().enumerate().any(|(i, a)| originals[..i].iter().any(|b| b.3.lane == a.3.lane)) {
            return Err("Two selected hits share a lane; Ctrl+Enter would stack them");
        }
        if originals.iter().all(|(time, ..)| (time - target).abs() < 0.5) {
            return Ok(false);
        }
        let default_mode = self.default_hitsound_mode;
        let mut selected = Vec::new();
        self.apply("Move selection to", |hits| {
            for (.., key) in &originals {
                hits.remove_hit(MomentId(key.moment), &key.lane);
            }
            let mut destinations = Destinations::new(hits);
            let mut touched = BTreeSet::new();
            for (_, volume, color, key) in &originals {
                let moment = destinations.place(hits, target, key.lane.clone(), *volume, color, 5.0).0;
                touched.insert((moment, *volume));
                selected.push(HitKey { moment, lane: key.lane.clone() });
            }
            if default_mode {
                for (m_idx, vol) in touched {
                    crate::default_mode::enforce_default_moment(hits, MomentId(m_idx), None, vol);
                }
            }
        });
        self.selected.replace(selected);
        if default_mode {
            self.prune_selection();
        }
        Ok(true)
    }

    pub fn select_across_lanes(&mut self, rows: &[usize], direction: isize, max_distance: f64) {
        let keys = self.selected_keys_in_order();
        let moments = self.hitsounds().moments();
        let Some((anchor, time)) = keys
            .iter()
            .filter_map(|key| {
                let moment = moments.get(key.moment)?;
                moment.has_hit(&key.lane).then(|| (key, moment.time().ms()))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
        else {
            return;
        };
        let Some(start) = rows.iter().position(|&row| self.lanes.get(row) == Some(&anchor.lane)) else {
            return;
        };
        let mut rank = HashMap::new();
        for offset in 1..rows.len() {
            let Some(row) = start.checked_add_signed(offset as isize * direction).and_then(|index| rows.get(index)) else {
                break;
            };
            if let Some(lane) = self.lanes.get(*row).filter(|lane| *lane != &anchor.lane) {
                rank.entry(lane).or_insert(offset);
            }
        }

        let mut closest = None;
        for (index, moment) in moments.iter().enumerate() {
            let distance = (moment.time().ms() - time).abs();
            if distance > max_distance {
                continue;
            }
            for lane in moment.hits() {
                let Some(&lane_rank) = rank.get(lane) else {
                    continue;
                };
                let score = (lane_rank, distance, index);
                if closest.as_ref().is_none_or(|(best, _)| score < *best) {
                    closest = Some((score, lane));
                }
            }
        }
        if let Some(((_, _, moment), lane)) = closest {
            let hit = HitKey { moment, lane: lane.clone() };
            if !self.selected.contains(&hit) {
                self.selected.replace(keys.into_iter().chain([hit]));
            }
        }
    }

    pub fn duplicate(&mut self) {
        let Some((start, step, gap)) = self.selection_gap() else {
            return;
        };
        let shift = if self.spacing.is_long() { self.step_forward(start, gap).ms() - start.ms() } else { step * f64::from(gap) };
        let keys = self.selected_keys_in_order();
        self.offset_hits(&keys, &[shift], false, "Duplicate hits");
    }

    pub fn repeat_gap(&self) -> Option<u32> {
        self.selection_gap().map(|(_, _, gap)| gap.min(1024))
    }

    fn selection_gap(&self) -> Option<(SongTime, f64, u32)> {
        let times = self.selected.items().iter().filter_map(|key| self.hitsounds().moments().get(key.moment)).map(|moment| moment.time().ms());
        let first = times.clone().reduce(f64::min)?;
        let last = times.reduce(f64::max)?;
        let start = SongTime::from_ms(first);
        let step = self.spacing.step_ms(self.tempo.beat_length_at(start));
        let gap = (((last - first) / step + 0.5).ceil() as u32).max(1);
        Some((start, step, gap))
    }

    fn step_forward(&self, mut cursor: SongTime, count: u32) -> SongTime {
        for _ in 0..count {
            cursor = self.tempo.grid_step(cursor, 1, self.spacing);
        }
        cursor
    }

    pub fn repeat_selected(&mut self, copies: u32, gap_steps: u32) -> bool {
        if !(1..=64).contains(&copies) || !(1..=1024).contains(&gap_steps) {
            return false;
        }
        let originals = self.selected_keys_in_order();
        let Some(first) = originals.iter().filter_map(|key| self.hitsounds().moments().get(key.moment)).map(|moment| moment.time().ms()).reduce(f64::min)
        else {
            return false;
        };
        let mut cursor = SongTime::from_ms(first);
        let shifts: Vec<_> = (0..copies)
            .map(|_| {
                cursor = self.step_forward(cursor, gap_steps);
                cursor.ms() - first
            })
            .collect();
        self.offset_hits(&originals, &shifts, false, "Repeat hits")
    }

    pub fn edit_marked_range(&mut self, operation: RangeOperation, offset: f64, rows: Option<&[usize]>) -> bool {
        let Some(range) = self.range else {
            return false;
        };
        if !offset.is_finite() {
            return false;
        }
        let originals = if let Some(rows) = rows {
            let lanes: HashSet<_> = rows.iter().filter_map(|row| self.lanes.get(*row)).collect();
            self.in_range(range.from, range.to, i32::MIN, i32::MAX).into_iter().filter(|key| lanes.contains(&key.lane)).collect()
        } else {
            self.in_range(range.from, range.to, range.from_row, range.to_row)
        };
        let originals: Vec<_> = originals.into_iter().filter(|key| self.hitsounds().moments()[key.moment].time().ms() < range.to.ms()).collect();
        match operation {
            RangeOperation::Copy => self.offset_hits(&originals, &[offset], false, "Copy range"),
            RangeOperation::Move => self.offset_hits(&originals, &[offset], true, "Move range"),
            RangeOperation::Delete => {
                let remove: Vec<_> = originals.into_iter().filter(|key| !self.protect_normals || !normal(&key.lane)).collect();
                if remove.is_empty() {
                    return false;
                }
                self.apply("Delete range", |hits| {
                    for key in remove {
                        hits.remove_hit(MomentId(key.moment), &key.lane);
                    }
                });
                self.selected.clear();
                true
            }
        }
    }

    fn offset_hits(&mut self, keys: &[HitKey], shifts: &[f64], remove: bool, label: &str) -> bool {
        let originals: Vec<_> = keys
            .iter()
            .filter_map(|key| {
                let moment = self.hitsounds().moments().get(key.moment)?;
                moment.has_hit(&key.lane).then(|| {
                    (key, moment.time().ms(), moment.hit_volume(&key.lane), (moment.hit_color(&key.lane).map(str::to_owned), moment.strike(&key.lane).cloned()))
                })
            })
            .collect();
        if originals.is_empty() || shifts.iter().all(|shift| shift.abs() < 1e-6) {
            return false;
        }
        let default_mode = self.default_hitsound_mode;
        let mut selected = Vec::new();
        self.apply(label, |hits| {
            if remove {
                for (key, _, _, _) in &originals {
                    hits.remove_hit(MomentId(key.moment), &key.lane);
                }
            }
            let mut destinations = Destinations::new(hits);
            let mut touched = BTreeSet::new();
            for shift in shifts {
                for (key, time, volume, color) in &originals {
                    let lane = key.lane.clone();
                    let moment = destinations.place(hits, (time + shift).max(0.0), lane.clone(), *volume, color, 5.0).0;
                    touched.insert((moment, *volume));
                    selected.push(HitKey { moment, lane });
                }
            }
            if default_mode {
                for (m_idx, vol) in touched {
                    crate::default_mode::enforce_default_moment(hits, MomentId(m_idx), None, vol);
                }
            }
        });
        self.selected.replace(selected);
        if default_mode {
            self.prune_selection();
        }
        true
    }

    pub fn scale_by_volume(&mut self, scope: VolumeScope, min: i32, max: i32, percent: f64) -> bool {
        let (min, max) = (min.min(max), min.max(max));
        if !(0..=100).contains(&min) || !(min..=100).contains(&max) || !percent.is_finite() || percent < 0.0 {
            return false;
        }
        let selected_moments: HashSet<_> = self.selected.items().iter().map(|hit| hit.moment).collect();
        let selected_lanes: HashSet<_> = self.selected.items().iter().map(|hit| &hit.lane).collect();
        // A silent sound stays silent. Scale never takes a sound under 5% (R15); one that was
        // already quieter is not pushed lower.
        let scale = |volume: i32| {
            if volume == 0 {
                return 0;
            }
            let floor = f64::from(volume.min(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR));
            (f64::from(volume) * percent / 100.0).round().clamp(floor, 100.0) as i32
        };
        // "Lanes of selected hits" changes only those lanes, each picked by its own volume.
        let lanes_only = matches!(scope, VolumeScope::SelectedLanes);
        let default_mode = self.default_hitsound_mode;
        let hits = self.hitsounds();
        let changes: Vec<_> = hits
            .moments()
            .iter()
            .enumerate()
            .filter_map(|(index, moment)| {
                if default_mode && !lanes_only {
                    // The skin hits as one group, a kept hit only when selected; each in range by its own volume.
                    let selected = |lane: &SampleIdentity| self.selected.contains(&crate::HitKey { moment: index, lane: lane.clone() });
                    let picked = matches!(scope, VolumeScope::Selected).then_some(&selected as &dyn Fn(&SampleIdentity) -> bool);
                    let in_scope = !matches!(scope, VolumeScope::Selected) || selected_moments.contains(&index);
                    let gains: Vec<_> = crate::default_mode::volume_targets(hits, MomentId(index), picked)
                        .into_iter()
                        .filter(|lane| (min..=max).contains(&moment.hit_volume(lane)) && scale(moment.hit_volume(lane)) != moment.hit_volume(lane))
                        .map(|lane| {
                            let gain = scale(moment.hit_volume(&lane));
                            (lane, gain)
                        })
                        .collect();
                    return (in_scope && !gains.is_empty()).then_some((MomentId(index), None, gains));
                }
                let before = moment.reference_volume();
                let volume = scale(before);
                // Every sound is multiplied by the same factor, so their balance stays.
                let gains: Vec<_> = moment
                    .hits()
                    .filter(|lane| !lanes_only || selected_lanes.contains(lane) && (min..=max).contains(&moment.hit_volume(lane)))
                    .map(|lane| (lane.clone(), scale(moment.hit_volume(lane))))
                    .collect();
                let in_scope = match scope {
                    VolumeScope::Selected => selected_moments.contains(&index),
                    VolumeScope::SelectedLanes => moment.hits().any(|lane| selected_lanes.contains(lane)),
                    VolumeScope::All => moment.hits().next().is_some(),
                };
                ((lanes_only || (min..=max).contains(&before))
                    && in_scope
                    && (!lanes_only && volume != before || gains.iter().any(|(lane, gain)| *gain != moment.hit_volume(lane))))
                .then_some((MomentId(index), (!lanes_only).then_some(volume), gains))
            })
            .collect();
        if changes.is_empty() {
            return false;
        }
        self.apply("Scale by volume", |hits| {
            for (id, volume, gains) in changes {
                if default_mode {
                    // The skin hits keep one volume; a kept hit not in `gains` keeps its own.
                    crate::default_mode::set_default_volumes(hits, id, &gains);
                    continue;
                }
                if let Some(volume) = volume {
                    hits.set_volume(id, volume);
                }
                for (lane, gain) in gains {
                    hits.set_hit_volume(id, &lane, gain);
                }
                crate::collapse_uniform_moment_volume(hits, id);
            }
        });
        true
    }

    /// Scales volume by `percent` (`0..=400%`) for ONLY the currently selected hits, leaving
    /// sibling lanes and unselected timestamps untouched (single undo step).
    pub fn scale_volume_for_selected_hits(&mut self, percent: f64) -> bool {
        if !percent.is_finite() || percent < 0.0 {
            return false;
        }
        let scale = |volume: i32| {
            if volume == 0 {
                return 0;
            }
            let floor = f64::from(volume.min(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR));
            (f64::from(volume) * percent / 100.0).round().clamp(floor, 100.0) as i32
        };
        let hits = self.hitsounds();
        let updates: Vec<(MomentId, SampleIdentity, i32)> = self
            .selected
            .items()
            .iter()
            .filter_map(|key| {
                let moment = hits.moments().get(key.moment)?;
                if !moment.has_hit(&key.lane) {
                    return None;
                }
                let before = moment.hit_volume(&key.lane);
                let after = scale(before);
                (after != before).then(|| (MomentId(key.moment), key.lane.clone(), after))
            })
            .collect();
        if updates.is_empty() {
            return false;
        }
        let default_mode = self.default_hitsound_mode;
        self.apply("Scale volume", |hits| {
            let mut touched = BTreeSet::new();
            for (moment, lane, target) in &updates {
                if default_mode {
                    crate::default_mode::set_default_volume(hits, *moment, Some(lane), *target);
                } else {
                    hits.set_hit_volume(*moment, lane, *target);
                    touched.insert(moment.0);
                }
            }
            for idx in touched {
                collapse_uniform_moment_volume(hits, MomentId(idx));
            }
        });
        true
    }

    /// Scales volume by `percent` (`0..=400%`) at ONLY the selected timestamps — either across
    /// all lanes (`lanes == None`) or only lanes in `lanes` (`Some(lanes)`), leaving unselected
    /// timestamps untouched (single undo step).
    pub fn scale_volume_for_lanes(&mut self, percent: f64, lanes: Option<&BTreeSet<SampleIdentity>>) -> bool {
        if !percent.is_finite() || percent < 0.0 {
            return false;
        }
        let scale = |volume: i32| {
            if volume == 0 {
                return 0;
            }
            let floor = f64::from(volume.min(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR));
            (f64::from(volume) * percent / 100.0).round().clamp(floor, 100.0) as i32
        };
        let hits = self.hitsounds();
        let moments: BTreeSet<_> =
            self.selected.items().iter().filter_map(|key| hits.moments().get(key.moment)?.has_hit(&key.lane).then_some(key.moment)).collect();
        let mut updates: Vec<(MomentId, SampleIdentity, i32)> = Vec::new();
        let default_mode = self.default_hitsound_mode;
        for index in moments {
            let id = MomentId(index);
            let moment = hits.moment(id);
            let picked = |lane: &SampleIdentity| match lanes {
                Some(allowed) => allowed.contains(hits.lane_slot(lane).unwrap_or(lane)),
                None => !default_mode || self.selected.contains(&crate::HitKey { moment: index, lane: lane.clone() }),
            };
            // Default mode: the skin hits as one group, a kept hit only when picked.
            let targets: Vec<_> = if default_mode {
                crate::default_mode::volume_targets(hits, id, Some(&picked))
            } else {
                moment.hits().filter(|l| picked(l)).cloned().collect()
            };
            for lane in &targets {
                let before = moment.hit_volume(lane);
                let after = scale(before);
                if after != before {
                    updates.push((id, lane.clone(), after));
                }
            }
        }
        if updates.is_empty() {
            return false;
        }
        self.apply("Scale volume", |hits| {
            let mut touched = BTreeSet::new();
            for (moment, lane, target) in &updates {
                if default_mode {
                    crate::default_mode::set_default_volume(hits, *moment, Some(lane), *target);
                } else {
                    hits.set_hit_volume(*moment, lane, *target);
                }
                touched.insert(moment.0);
            }
            for idx in touched {
                collapse_uniform_moment_volume(hits, MomentId(idx));
            }
        });
        true
    }
}

/// An ordered index lets large repeats reuse nearby objects without rescanning every moment for each hit.
struct Destinations {
    exact: BTreeMap<EditTime, MomentId>,
    objects: BTreeMap<EditTime, MomentId>,
}

impl Destinations {
    fn new(hits: &Hitsounds) -> Self {
        let mut exact = BTreeMap::new();
        let mut objects = BTreeMap::new();
        for (index, moment) in hits.moments().iter().enumerate() {
            let key = EditTime(moment.time().ms());
            let id = MomentId(index);
            if moment.place() != Place::NoObject {
                objects.entry(key).or_insert(id);
            }
            if moment.place() != Place::NoObject || moment.hits().next().is_some() {
                exact.entry(key).or_insert(id);
            }
        }
        Self { exact, objects }
    }

    fn place(
        &mut self,
        hits: &mut Hitsounds,
        time: f64,
        lane: SampleIdentity,
        volume: i32,
        style: &(Option<String>, Option<dawsu_hitsounding::model::DrumStrike>),
        tolerance: f64,
    ) -> MomentId {
        let key = EditTime(time);
        let id = self
            .exact
            .get(&key)
            .copied()
            .or_else(|| {
                self.objects
                    .range(EditTime(time - tolerance)..=EditTime(time + tolerance))
                    .min_by(|(a, ai), (b, bi)| (a.0 - time).abs().total_cmp(&(b.0 - time).abs()).then(ai.0.cmp(&bi.0)))
                    .map(|(_, &id)| id)
            })
            .unwrap_or_else(|| {
                let id = hits.add_moment(SongTime::from_ms(time), volume);
                self.exact.insert(key, id);
                id
            });
        if !hits.moment(id).has_hit(&lane) {
            hits.add_hit_with_volume_and_color(id, lane.clone(), volume, style.0.as_deref());
            if let Some(strike) = &style.1 {
                hits.set_strike(id, &lane, strike.clone());
            }
        }
        id
    }
}

#[derive(Clone, Copy)]
struct EditTime(f64);

impl PartialEq for EditTime {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for EditTime {}

impl PartialOrd for EditTime {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for EditTime {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_hitsounding::{Decompiled, decompile};
    use dawsu_osu_format::OsuFile;

    fn multi_moment_composer() -> (Composer, SampleIdentity, SampleIdentity) {
        let f = OsuFile::read(b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n".to_vec()).file;
        let Decompiled::Done(h) = decompile(&f, &[], &|| false, &mut |_, _| {}) else {
            panic!("empty fixture");
        };
        let mut composer = Composer::new(h);
        let normal = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) };
        let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
        // Moment 0 at 1000 ms: normal=80, clap=80.
        composer.add(1000.0, normal.clone(), 80, 5.0);
        composer.add(1000.0, clap.clone(), 80, 5.0);
        // Moment 1 at 2000 ms (unselected): normal=90, clap=90.
        composer.add(2000.0, normal.clone(), 90, 5.0);
        composer.add(2000.0, clap.clone(), 90, 5.0);
        (composer, normal, clap)
    }

    #[test]
    fn scale_volume_for_selected_hits_leaves_sibling_lanes_and_other_moments_untouched() {
        let (mut composer, normal, clap) = multi_moment_composer();
        composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }]);

        assert!(composer.scale_volume_for_selected_hits(50.0));
        let m0 = composer.hitsounds().moment(MomentId(0));
        let m1 = composer.hitsounds().moment(MomentId(1));
        assert_eq!(m0.hit_volume(&normal), 40);
        assert_eq!(m0.hit_volume(&clap), 80, "unselected sibling lane must stay untouched");
        assert_eq!(m1.hit_volume(&normal), 90, "unselected timestamp must stay untouched");
        assert_eq!(m1.hit_volume(&clap), 90, "unselected timestamp must stay untouched");

        composer.undo();
        assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&normal), 80);
    }

    #[test]
    fn scale_volume_for_lanes_only_touches_selected_timestamps_and_allowed_lanes() {
        let (mut composer, normal, clap) = multi_moment_composer();
        composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }]);

        // SelectedLanes (clap only) at selected timestamp 0.
        let clap_only = BTreeSet::from([clap.clone()]);
        assert!(composer.scale_volume_for_lanes(50.0, Some(&clap_only)));
        assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&normal), 80);
        assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&clap), 40);
        assert_eq!(composer.hitsounds().moment(MomentId(1)).hit_volume(&normal), 90);
        assert_eq!(composer.hitsounds().moment(MomentId(1)).hit_volume(&clap), 90);
        composer.undo();

        // AllLanes at selected timestamp 0 only.
        assert!(composer.scale_volume_for_lanes(50.0, None));
        assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&normal), 40);
        assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&clap), 40);
        assert_eq!(composer.hitsounds().moment(MomentId(1)).hit_volume(&normal), 90);
        assert_eq!(composer.hitsounds().moment(MomentId(1)).hit_volume(&clap), 90);
    }
}
