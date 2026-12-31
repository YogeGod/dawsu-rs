//! Smart member lane resolution, grouped `ToolTarget` editing adapter, and grouped timeline
//! operations for merged rows in Drums view.

use crate::drum_view::DrumRowGroups;
use dawsu_editor::tools::{PointerInput, PointerSurface, ToolTarget};
use dawsu_editor_composer::{Composer, HitKey};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::lazer::control_points::{CONTROL_POINT_LENIENCY, ControlPoints};
use dawsu_hitsounding::model::DrumStrike;
use dawsu_hitsounding::{Hitsounds, MomentId};
use dawsu_osu_format::OsuFile;
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;

pub(crate) type DrumMoveStroke = (Hitsounds, Vec<(HitKey, f64, i32, Option<String>)>, f64, i32);

pub(crate) fn is_hitnormal(lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })
}

pub(crate) fn nearest_moment(h: &Hitsounds, time: f64, tolerance: f64) -> Option<MomentId> {
    h.moments()
        .iter()
        .enumerate()
        .filter(|(_, m)| (m.time().ms() - time).abs() <= tolerance)
        .min_by(|(_, a), (_, b)| (a.time().ms() - time).abs().total_cmp(&(b.time().ms() - time).abs()))
        .map(|(i, _)| MomentId(i))
}

fn can_remove_hit(composer: &Composer, key: &HitKey) -> bool {
    (!composer.protect_normals || !is_hitnormal(&key.lane)) && composer.hitsounds().moments().get(key.moment).is_some_and(|moment| moment.has_hit(&key.lane))
}

fn parse_tp_set(bank: &str) -> Option<SampleSet> {
    match bank.to_ascii_lowercase().as_str() {
        "normal" => Some(SampleSet::Normal),
        "soft" => Some(SampleSet::Soft),
        "drum" => Some(SampleSet::Drum),
        _ => None,
    }
}

fn std_parts(lane: &SampleIdentity) -> Option<(SampleSet, Hitsound, CustomIndex)> {
    match lane {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index } => Some((*set, *sound, *index)),
        _ => None,
    }
}

/// Picks which underlying member lane in `members` should receive an edit at `at_ms`.
///
/// Priority:
/// 1. Existing co-timed hit within 5 ms (matching `(set, index)` or `index`),
/// 2. Active timing point at `at_ms + CONTROL_POINT_LENIENCY`,
/// 3. `preferred` (when in `members`), else `members[0]`.
pub(crate) fn choose_member_lane(
    hits: &Hitsounds,
    file: &OsuFile,
    at_ms: f64,
    members: &[SampleIdentity],
    preferred: Option<&SampleIdentity>,
) -> SampleIdentity {
    if members.is_empty() {
        return preferred.cloned().unwrap_or(SampleIdentity::Standard {
            set: SampleSet::Normal,
            sound: Sound::Hit(Hitsound::Normal),
            index: CustomIndex::default(),
        });
    }
    if members.len() == 1 {
        return members[0].clone();
    }

    let is_normal_member = std_parts(&members[0]).is_some_and(|(_, sound, _)| sound == Hitsound::Normal);

    // 1. Moment match within 5 ms.
    if let Some(moment_id) = nearest_moment(hits, at_ms, 5.0) {
        let mut normals: Vec<(SampleSet, CustomIndex)> = Vec::new();
        let mut additions: Vec<(SampleSet, CustomIndex)> = Vec::new();
        let mut all: Vec<(SampleSet, CustomIndex)> = Vec::new();
        for hit_lane in hits.moments()[moment_id.0].hits() {
            if let Some((set, sound, index)) = std_parts(hit_lane) {
                all.push((set, index));
                if sound == Hitsound::Normal {
                    normals.push((set, index));
                } else {
                    additions.push((set, index));
                }
            }
        }
        if !all.is_empty() {
            let find_pair = |pairs: &[(SampleSet, CustomIndex)]| members.iter().find(|m| std_parts(m).is_some_and(|(ms, _, mi)| pairs.contains(&(ms, mi))));
            let find_index =
                |pairs: &[(SampleSet, CustomIndex)]| members.iter().find(|m| std_parts(m).is_some_and(|(_, _, mi)| pairs.iter().any(|&(_, pi)| pi == mi)));
            let matched = if is_normal_member {
                find_pair(&all).or_else(|| find_index(&all))
            } else {
                find_pair(&additions).or_else(|| find_pair(&normals)).or_else(|| find_index(&additions)).or_else(|| find_index(&normals))
            };
            if let Some(lane) = matched {
                return lane.clone();
            }
        }
    }

    // 2. Active timing point match.
    let cp = ControlPoints::from_file(file);
    if let Some(tp) = cp.sample_point_at(at_ms + CONTROL_POINT_LENIENCY) {
        let tp_set = parse_tp_set(&tp.bank);
        let tp_index = tp.custom_sample_bank.max(0) as u32;
        if let Some(set) = tp_set
            && let Some(exact) = members.iter().find(|m| std_parts(m).is_some_and(|(ms, _, mi)| ms == set && mi.get() == tp_index))
        {
            return exact.clone();
        }
        if tp_index > 0
            && let Some(by_idx) = members.iter().find(|m| std_parts(m).is_some_and(|(_, _, mi)| mi.get() == tp_index))
        {
            return by_idx.clone();
        }
        if let Some(set) = tp_set
            && let Some(by_set) = members
                .iter()
                .enumerate()
                .filter_map(|(pos, m)| std_parts(m).filter(|(ms, _, _)| *ms == set).map(|(_, _, mi)| ((mi.get(), pos), m)))
                .min_by_key(|&(order, _)| order)
                .map(|(_, m)| m)
        {
            return by_set.clone();
        }
    }

    // 3. Fallback: keep preferred if it belongs to this merged group, else primary.
    if let Some(pref) = preferred
        && members.contains(pref)
    {
        return pref.clone();
    }
    members[0].clone()
}

pub(crate) struct DrumGroupContext {
    pub(crate) defaults: Option<crate::midi_record::routing::Defaults>,
    pub(crate) preview_move: bool,
    coord_lanes: Vec<Vec<SampleIdentity>>,
    all_group_lanes: Vec<Vec<SampleIdentity>>,
    group_of_identity: HashMap<SampleIdentity, usize>,
    coord_of_group: HashMap<usize, usize>,
    row_to_coord: HashMap<usize, usize>,
    /// For each lane of a folded piece, the lanes with the same sound.
    sounds: HashMap<SampleIdentity, Vec<SampleIdentity>>,
}

impl DrumGroupContext {
    pub(crate) fn new(groups: &DrumRowGroups, composer_lanes: &[SampleIdentity], visible_rows: Option<&[usize]>) -> Self {
        let mut group_of_identity = HashMap::new();
        let all_group_lanes: Vec<Vec<SampleIdentity>> = groups
            .groups
            .iter()
            .enumerate()
            .map(|(g, member_rows)| {
                member_rows
                    .iter()
                    .filter_map(|&r| {
                        let id = composer_lanes.get(r)?.clone();
                        group_of_identity.entry(id.clone()).or_insert(g);
                        Some(id)
                    })
                    .collect()
            })
            .collect();

        let mut active_group_ids: Vec<usize> = Vec::new();
        if let Some(vis) = visible_rows.filter(|v| !v.is_empty()) {
            let mut seen = HashSet::new();
            for &r in vis {
                if let Some(&g) = groups.group_of_lane.get(&r)
                    && seen.insert(g)
                {
                    active_group_ids.push(g);
                }
            }
        }
        if active_group_ids.is_empty() {
            active_group_ids = (0..groups.groups.len()).collect();
        }

        let mut coord_lanes = Vec::with_capacity(active_group_ids.len());
        let mut coord_of_group = HashMap::with_capacity(active_group_ids.len());
        let mut row_to_coord = HashMap::new();
        for (coord, &g) in active_group_ids.iter().enumerate() {
            coord_of_group.insert(g, coord);
            coord_lanes.push(all_group_lanes[g].clone());
            for &r in &groups.groups[g] {
                row_to_coord.entry(r).or_insert(coord);
            }
        }

        let lane = |&row: &usize| composer_lanes.get(row).cloned();
        let sounds = groups.sounds.iter().filter_map(|(row, same)| Some((lane(row)?, same.iter().filter_map(lane).collect()))).collect();
        Self { defaults: None, preview_move: false, coord_lanes, all_group_lanes, group_of_identity, coord_of_group, row_to_coord, sounds }
    }

    /// Which of `members` a hit may land on: in a folded piece, those with the sound of `own` (the
    /// lane the hit already has) or else of the main sound; in any other row, all of them.
    fn landing<'a>(&'a self, members: &'a [SampleIdentity], own: Option<&SampleIdentity>) -> &'a [SampleIdentity] {
        let lane = own.filter(|lane| members.contains(lane)).or(members.first());
        lane.and_then(|lane| self.sounds.get(lane)).map_or(members, Vec::as_slice)
    }

    /// The strike of a hit that changes from lane `from` to lane `to`: a lane with a velocity of
    /// its own gives it, so a medium hit dragged to the ghost notes plays as one.
    fn moved_strike(&self, from: &SampleIdentity, to: &SampleIdentity, old: Option<&DrumStrike>) -> Option<DrumStrike> {
        if from == to {
            return old.cloned();
        }
        let row_of = |lane: &SampleIdentity| self.sounds.get(lane).or_else(|| self.all_group_lanes.get(*self.group_of_identity.get(lane)?));
        let same_row = row_of(from).is_some_and(|row| row.contains(to));
        let own = || {
            let defaults = self.defaults.as_ref()?;
            defaults.get(to).or_else(|| row_of(to)?.iter().find_map(|lane| defaults.get(lane)))
        };
        (!same_row).then(own).flatten().cloned().or_else(|| old.map(|old| DrumStrike { velocity: old.velocity, row_id: None }))
    }

    pub(crate) fn translate_pointer(&self, mut input: PointerInput) -> PointerInput {
        if input.surface == PointerSurface::Grid {
            input.row = usize::try_from(input.row).ok().and_then(|r| self.row_to_coord.get(&r).copied()).map_or(-1, |c| c as i32);
        }
        input
    }
}

pub(crate) struct DrumRowTarget<'a> {
    pub composer: &'a mut Composer,
    pub file: &'a OsuFile,
    pub ctx: DrumGroupContext,
    pub move_stroke: &'a mut Option<DrumMoveStroke>,
}

/// The `ToolTarget` methods that rows do not change: they go straight to `self.composer`. Shared
/// with the Hitsounds view's `SamplesRowTarget`.
macro_rules! pass_to_composer {
    () => {
        fn item_time(&self, item: &HitKey) -> SongTime {
            ToolTarget::item_time(self.composer, item)
        }

        fn selection(&mut self) -> &mut dawsu_editor::Selection<HitKey> {
            ToolTarget::selection(self.composer)
        }

        fn snap(&self, time: SongTime) -> SongTime {
            ToolTarget::snap(self.composer, time)
        }

        fn snap_steps(&self, from: SongTime, to: SongTime) -> Vec<SongTime> {
            ToolTarget::snap_steps(self.composer, from, to)
        }

        fn snap_offset(&self, from: SongTime, raw_ms: f64) -> f64 {
            ToolTarget::snap_offset(self.composer, from, raw_ms)
        }

        fn snap_offset_relative(&self, from: SongTime, raw_ms: f64) -> f64 {
            ToolTarget::snap_offset_relative(self.composer, from, raw_ms)
        }

        fn set_values(&mut self, values: &[(HitKey, i32)]) {
            ToolTarget::set_values(self.composer, values);
        }

        fn insert_value(&self) -> i32 {
            ToolTarget::insert_value(self.composer)
        }

        fn audition(&mut self, item: &HitKey) {
            ToolTarget::audition(self.composer, item);
        }

        fn pan(&mut self, delta_ms: f64, delta_rows: f64) {
            ToolTarget::pan(self.composer, delta_ms, delta_rows);
        }

        fn set_range(&mut self, range: Option<dawsu_editor::tools::TimeRange>) {
            ToolTarget::set_range(self.composer, range);
            // The rows are places on the screen, not the order of the lanes.
            self.composer.range_lanes = range.map(|r| self.lanes_on_rows(r.from_row..=r.to_row)).unwrap_or_default();
        }

        fn open_tool_picker(&mut self, at: &PointerInput) {
            ToolTarget::open_tool_picker(self.composer, at);
        }

        fn show_preview(&mut self, preview: dawsu_editor::tools::ToolPreview) {
            ToolTarget::show_preview(self.composer, preview);
        }
    };
}
pub(crate) use pass_to_composer;

impl DrumRowTarget<'_> {
    /// The lanes of the drums on the rows.
    fn lanes_on_rows(&self, rows: std::ops::RangeInclusive<i32>) -> HashSet<SampleIdentity> {
        self.ctx.coord_lanes.iter().zip(0..).filter(|(_, row)| rows.contains(row)).flat_map(|(lanes, _)| lanes.iter().cloned()).collect()
    }
}

impl ToolTarget for DrumRowTarget<'_> {
    type Item = HitKey;

    fn hit_test(&self, at: &PointerInput) -> Option<HitKey> {
        let coord = usize::try_from(at.row).ok()?;
        let lanes = self.ctx.coord_lanes.get(coord)?;
        let mut best: Option<((f64, usize), HitKey)> = None;
        for (moment_idx, m) in self.composer.hitsounds().moments().iter().enumerate() {
            let dist = (m.time().ms() - at.time.ms()).abs();
            if dist > 10.0 {
                continue;
            }
            for (pos, lane) in lanes.iter().enumerate() {
                if m.has_hit(lane) {
                    let score = (dist, pos);
                    if best.as_ref().is_none_or(|(b_score, _)| score.0.total_cmp(&b_score.0).then_with(|| score.1.cmp(&b_score.1)).is_lt()) {
                        best = Some((score, HitKey { moment: moment_idx, lane: lane.clone() }));
                    }
                }
            }
        }
        best.map(|(_, k)| k)
    }

    fn in_range(&self, from: SongTime, to: SongTime, first: i32, last: i32) -> Vec<HitKey> {
        let lo = from.ms().min(to.ms());
        let hi = from.ms().max(to.ms());
        let mut keys = Vec::new();
        if first == i32::MIN && last == i32::MAX {
            for (i, m) in self.composer.hitsounds().moments().iter().enumerate() {
                if m.time().ms() < lo || m.time().ms() > hi {
                    continue;
                }
                for lane in m.hits() {
                    keys.push(HitKey { moment: i, lane: lane.clone() });
                }
            }
            return keys;
        }
        if self.ctx.coord_lanes.is_empty() || last < 0 {
            return keys;
        }
        let max_c = (self.ctx.coord_lanes.len() - 1) as i32;
        let lo_c = first.max(0);
        let hi_c = last.min(max_c);
        if lo_c > hi_c {
            return keys;
        }
        let allowed: HashSet<&SampleIdentity> = self.ctx.coord_lanes[lo_c as usize..=hi_c as usize].iter().flatten().collect();
        if allowed.is_empty() {
            return keys;
        }
        for (i, m) in self.composer.hitsounds().moments().iter().enumerate() {
            if m.time().ms() < lo || m.time().ms() > hi {
                continue;
            }
            for lane in m.hits() {
                if allowed.contains(lane) {
                    keys.push(HitKey { moment: i, lane: lane.clone() });
                }
            }
        }
        keys
    }

    pass_to_composer!();

    fn begin(&mut self, label: &str) {
        *self.move_stroke = None;
        ToolTarget::begin(self.composer, label);
    }

    fn commit(&mut self) {
        *self.move_stroke = None;
        ToolTarget::commit(self.composer);
    }

    fn cancel(&mut self) {
        *self.move_stroke = None;
        ToolTarget::cancel(self.composer);
    }

    fn insert(&mut self, at: SongTime, row: i32) -> Option<HitKey> {
        *self.move_stroke = None;
        let coord = usize::try_from(row).ok()?;
        let lanes = self.ctx.coord_lanes.get(coord)?;
        if lanes.is_empty() {
            return None;
        }
        let existing = nearest_moment(self.composer.hitsounds(), at.ms(), 5.0);
        if let Some(id) = existing
            && let Some(occupied) = lanes.iter().find(|l| self.composer.hitsounds().moments()[id.0].has_hit(l))
        {
            return Some(HitKey { moment: id.0, lane: occupied.clone() });
        }
        let default_mode = self.composer.default_hitsound_mode;
        let volume = if default_mode {
            dawsu_editor_composer::default_mode::insert_volume_for(self.composer.hitsounds(), existing, self.composer.insert_volume)
        } else {
            self.composer.effective_insert_volume(existing)
        };
        let chosen = choose_member_lane(self.composer.hitsounds(), self.file, at.ms(), self.ctx.landing(lanes, None), None);
        if default_mode && !dawsu_editor_composer::default_mode::is_default_skin_lane(self.composer.hitsounds(), &chosen) {
            return None;
        }
        let mut placed_key = None;
        let _ = self.composer.history.edit(true, |h| {
            let id = existing.unwrap_or_else(|| h.add_moment(at, volume));
            if let Some(placed) = dawsu_editor_composer::default_mode::place_hit(h, id, chosen.clone(), volume, None, default_mode) {
                if let Some(strike) =
                    self.ctx.defaults.as_ref().and_then(|defaults| defaults.get(&placed).or_else(|| lanes.first().and_then(|lane| defaults.get(lane))))
                {
                    h.set_strike(id, &placed, strike.clone());
                }
                placed_key = Some(HitKey { moment: id.0, lane: placed });
            }
            Ok::<_, Infallible>(())
        });
        if let Some(ref key) = placed_key {
            self.composer.audition_requests.push(key.lane.clone());
        }
        placed_key
    }

    fn delete(&mut self, items: &[HitKey]) {
        let mut removable: Vec<(MomentId, SampleIdentity)> = Vec::new();
        for key in items {
            let Some(moment) = self.composer.hitsounds().moments().get(key.moment) else {
                continue;
            };
            let candidates: &[SampleIdentity] = match self.ctx.group_of_identity.get(&key.lane) {
                Some(&g) => &self.ctx.all_group_lanes[g],
                None => std::slice::from_ref(&key.lane),
            };
            for lane in candidates {
                let candidate_key = HitKey { moment: key.moment, lane: lane.clone() };
                if moment.has_hit(lane) && can_remove_hit(self.composer, &candidate_key) && !removable.iter().any(|(m, l)| m.0 == key.moment && l == lane) {
                    removable.push((MomentId(key.moment), lane.clone()));
                }
            }
        }
        if removable.is_empty() {
            return;
        }
        let _ = self.composer.history.edit(true, |hits| {
            for (moment, lane) in &removable {
                hits.remove_hit(*moment, lane);
            }
            Ok::<_, Infallible>(())
        });
        for (moment, lane) in removable {
            self.composer.selected.remove(&HitKey { moment: moment.0, lane });
        }
    }

    fn move_by(&mut self, items: &[HitKey], delta: f64, rows: i32) {
        if self.ctx.preview_move || items.is_empty() || self.ctx.coord_lanes.is_empty() {
            return;
        }
        let primary = self.composer.selected.primary().cloned();
        if self.move_stroke.is_none() {
            let base_hits = self.composer.hitsounds().clone();
            let mut values: Vec<_> = items
                .iter()
                .filter_map(|k| {
                    let moment = base_hits.moments().get(k.moment)?;
                    moment.has_hit(&k.lane).then(|| (k.clone(), moment.time().ms(), moment.hit_volume(&k.lane), moment.hit_color(&k.lane).map(str::to_owned)))
                })
                .collect();
            if values.is_empty() {
                return;
            }
            values.sort_unstable_by(|(a, _, _, _), (b, _, _, _)| {
                (Some(a) != primary.as_ref(), a.moment, &a.lane).cmp(&(Some(b) != primary.as_ref(), b.moment, &b.lane))
            });
            *self.move_stroke = Some((base_hits, values, 0.0, 0));
        }
        let Some((base_hits, values, total_delta, total_rows)) = self.move_stroke.as_mut() else {
            return;
        };
        *total_delta += delta;
        *total_rows += rows;
        let base_snapshot = base_hits.clone();
        let snapshot_values = values.clone();
        let applied_delta = *total_delta;
        let applied_rows = *total_rows;
        let default_mode = self.composer.default_hitsound_mode;
        let mut new = Vec::new();
        let _ = self.composer.history.edit(true, |h| {
            *h = base_snapshot;
            for (k, _, _, _) in &snapshot_values {
                h.remove_hit(MomentId(k.moment), &k.lane);
            }
            let max_c = self.ctx.coord_lanes.len() as i32 - 1;
            // The hits to place, and their slot in `keys` (the selection keeps its order). They go
            // in with one put_back, so skin lanes are placed before the others.
            let (mut keys, mut slots) = (Vec::<Option<HitKey>>::new(), Vec::new());
            let mut items: Vec<(MomentId, SampleIdentity, i32, Option<String>)> = Vec::new();
            for (k, t, v, color) in snapshot_values {
                let orig_g = self.ctx.group_of_identity.get(&k.lane).copied();
                let old_c = orig_g.and_then(|g| self.ctx.coord_of_group.get(&g).copied());
                // A drum that is not shown: its hits move in time only.
                let hidden = orig_g.is_some() && old_c.is_none();
                let dest_members: &[SampleIdentity] = if let Some(old_c) = old_c {
                    let new_c = (old_c as i32 + applied_rows).clamp(0, max_c) as usize;
                    &self.ctx.coord_lanes[new_c]
                } else if applied_rows != 0 && !hidden {
                    let new_c = applied_rows.clamp(0, max_c) as usize;
                    &self.ctx.coord_lanes[new_c]
                } else {
                    std::slice::from_ref(&k.lane)
                };
                let dest_ms = (t + applied_delta).max(0.0);
                // Past the first or last lane the hit stays on its row, and so on its sound.
                let dest_members = if hidden { dest_members } else { self.ctx.landing(dest_members, Some(&k.lane)) };
                if let Some(existing) = nearest_moment(h, dest_ms, 5.0)
                    && let Some(existing_lane) =
                        dest_members.iter().find(|l| h.moments()[existing.0].has_hit(l) || items.iter().any(|(m, lane, ..)| *m == existing && lane == *l))
                {
                    keys.push(Some(HitKey { moment: existing.0, lane: existing_lane.clone() }));
                    continue;
                }
                let preferred = (applied_rows == 0).then_some(&k.lane);
                let lane = choose_member_lane(h, self.file, dest_ms, dest_members, preferred);
                let moment = nearest_moment(h, dest_ms, 5.0).unwrap_or_else(|| h.add_moment(SongTime::from_ms(dest_ms), v));
                slots.push(keys.len());
                keys.push(None);
                items.push((moment, lane, v, color));
            }
            // put_back keeps a hit on a lane outside the default skin (index 2+, a map file).
            let strikes = slots.iter().zip(&items).map(|(&slot, (_, lane, ..))| {
                let key = &values[slot].0;
                self.ctx.moved_strike(&key.lane, lane, base_hits.moments()[key.moment].strike(&key.lane))
            });
            let placed = dawsu_editor_composer::default_mode::put_back_recorded(h, &items, default_mode, strikes);
            for ((slot, (moment, ..)), lane) in slots.into_iter().zip(&items).zip(placed) {
                keys[slot] = lane.map(|lane| HitKey { moment: moment.0, lane });
            }
            new.extend(keys.into_iter().flatten());
            Ok::<_, Infallible>(())
        });
        if rows != 0 {
            let mut seen = HashSet::new();
            for k in &new {
                if seen.insert(k.lane.clone()) {
                    self.composer.audition_requests.push(k.lane.clone());
                }
            }
        }
        self.composer.selected.replace(new);
    }

    fn move_items(&mut self, items: &[HitKey], delta: f64, rows: i32) -> Vec<HitKey> {
        let saved = self.composer.selected.snapshot();
        self.move_by(items, delta, rows);
        let moved = self.composer.selected.snapshot().0;
        self.composer.selected.restore(saved);
        moved
    }

    fn reset_move_anchor(&mut self) {
        *self.move_stroke = None;
    }

    fn set_hit_values(&mut self, values: &[(HitKey, i32)]) {
        *self.move_stroke = None;
        ToolTarget::set_hit_values(self.composer, values);
    }

    fn toggle_listen_mute(&mut self, item: &HitKey) {
        let mute = !self.composer.listen_muted.contains(item);
        let candidates: Vec<SampleIdentity> = match self.ctx.group_of_identity.get(&item.lane) {
            Some(&g) => self.ctx.all_group_lanes[g].clone(),
            None => vec![item.lane.clone()],
        };
        let co_timed: Vec<HitKey> = self
            .composer
            .hitsounds()
            .moments()
            .get(item.moment)
            .map(|moment| candidates.into_iter().filter(|lane| moment.has_hit(lane)).map(|lane| HitKey { moment: item.moment, lane }).collect())
            .unwrap_or_else(|| vec![item.clone()]);
        for key in co_timed {
            if mute {
                if !self.composer.listen_muted.contains(&key) {
                    self.composer.listen_muted.push(key);
                }
            } else if let Some(pos) = self.composer.listen_muted.iter().position(|k| k == &key) {
                self.composer.listen_muted.remove(pos);
            }
        }
        self.composer.listen_version += 1;
    }
}

pub(crate) use crate::drum_paint::{PaintRow, paint_hits_on_group, toggle_step_hit_group};

pub(crate) fn select_across_drum_groups(composer: &mut Composer, rows: &[usize], groups: &DrumRowGroups, direction: isize, max_distance: f64) {
    let mut keys: Vec<HitKey> = composer.selected.items().iter().cloned().collect();
    let primary = composer.selected.primary();
    keys.sort_unstable_by(|a, b| (Some(a) != primary, a.moment, &a.lane).cmp(&(Some(b) != primary, b.moment, &b.lane)));
    let moments = composer.hitsounds().moments();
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
    let Some(anchor_row) = composer.lanes.iter().position(|l| l == &anchor.lane) else {
        return;
    };
    let Some(&anchor_g) = groups.group_of_lane.get(&anchor_row) else {
        composer.select_across_lanes(rows, direction, max_distance);
        return;
    };
    let row_groups: Vec<Option<usize>> = rows.iter().map(|&r| groups.group_of_lane.get(&r).copied()).collect();
    let Some(start) = row_groups.iter().position(|&g| g == Some(anchor_g)) else {
        return;
    };

    let mut rank: HashMap<SampleIdentity, usize> = HashMap::new();
    for offset in 1..rows.len() {
        let Some(idx) = start.checked_add_signed(offset as isize * direction) else {
            break;
        };
        let Some(&row) = rows.get(idx) else {
            break;
        };
        if let Some(&g) = groups.group_of_lane.get(&row)
            && g != anchor_g
        {
            for &member_row in &groups.groups[g] {
                if let Some(lane) = composer.lanes.get(member_row) {
                    rank.entry(lane.clone()).or_insert(offset);
                }
            }
        } else if let Some(lane) = composer.lanes.get(row)
            && lane != &anchor.lane
        {
            rank.entry(lane.clone()).or_insert(offset);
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
                closest = Some((score, lane.clone()));
            }
        }
    }
    if let Some(((_, _, moment), lane)) = closest {
        let hit = HitKey { moment, lane };
        if !composer.selected.contains(&hit) {
            composer.selected.replace(keys.into_iter().chain([hit]));
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/drum_editing.rs"]
mod tests;
