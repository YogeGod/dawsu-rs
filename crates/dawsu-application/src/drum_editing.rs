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
mod tests {
    use super::*;
    use dawsu_foundation::SongTime;
    use dawsu_hitsounding::{Decompiled, decompile};
    use dawsu_osu_format::OsuFile;

    fn std_id(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    fn decompile_fixture(osu_text: &str, files: &[&str]) -> (Hitsounds, OsuFile) {
        let parsed = OsuFile::read(osu_text.as_bytes().to_vec()).file;
        let folder: Vec<String> = files.iter().map(|s| (*s).to_string()).collect();
        let mut progress = |_, _| {};
        let Decompiled::Done(hits) = decompile(&parsed, &folder, &|| false, &mut progress) else {
            panic!("expected osu standard fixture to decompile");
        };
        (hits, parsed)
    }

    #[test]
    fn choose_member_lane_follows_moment_then_timing_point_then_preferred_or_primary() {
        let osu = "osu file format v14\n\n[General]\nMode:0\nSampleSet:Drum\n\n[TimingPoints]\n0,500,4,3,1,100,1,0\n1000,-100,4,2,2,100,0,0\n2000,-100,4,3,0,100,0,0\n\n[HitObjects]\n256,192,500,1,8,1:2:2:0:\n";
        let (mut hits, file) = decompile_fixture(osu, &["drum-hitnormal.wav", "drum-hitnormal2.wav", "drum-hitnormal3.wav", "normal-hitclap2.wav"]);

        let d1 = std_id(SampleSet::Drum, Hitsound::Normal, 1);
        let d2 = std_id(SampleSet::Drum, Hitsound::Normal, 2);
        let d3 = std_id(SampleSet::Drum, Hitsound::Normal, 3);
        let s2 = std_id(SampleSet::Soft, Hitsound::Normal, 2);
        let members = vec![d1.clone(), d2.clone(), d3.clone()];

        // 1. Moment match at 500 ms: existing addition is Clap index 2 -> index matches d2 (over d1 primary).
        assert_eq!(choose_member_lane(&hits, &file, 500.0, &members, None), d2);

        // If an exact (Soft, 2) member is present at 500 ms (Soft Clap 2) or 750 ms (Soft Normal 2), exact pair wins over index-only match.
        let members_with_s2 = vec![d1.clone(), d2.clone(), d3.clone(), s2.clone()];
        assert_eq!(choose_member_lane(&hits, &file, 500.0, &members_with_s2, None), s2);
        let clap_s2 = std_id(SampleSet::Soft, Hitsound::Clap, 2);
        let clap_members = vec![std_id(SampleSet::Normal, Hitsound::Clap, 2), clap_s2.clone()];
        let m_clap = hits.add_moment(SongTime::from_ms(750.0), 100);
        hits.add_hit(m_clap, s2.clone());
        assert_eq!(choose_member_lane(&hits, &file, 750.0, &clap_members, None), clap_s2);

        // 2. Active timing point match at 1200 ms: (Soft, 2) active -> picks s2.
        assert_eq!(choose_member_lane(&hits, &file, 1200.0, &members_with_s2, None), s2);

        // At 2000 ms (Drum, index 0): Skin (Drum, 0) exact match wins if present.
        let d0 = std_id(SampleSet::Drum, Hitsound::Normal, 0);
        let with_skin = vec![d2.clone(), d1.clone(), d0.clone()];
        assert_eq!(choose_member_lane(&hits, &file, 2000.0, &with_skin, None), d0);

        // 3. Fallback when neither moment nor timing point narrows within members -> preferred else primary.
        let generic_members = vec![SampleIdentity::File("kick-a.wav".into()), SampleIdentity::File("kick-b.wav".into())];
        assert_eq!(choose_member_lane(&hits, &file, 1500.0, &generic_members, Some(&generic_members[1])), generic_members[1]);
        assert_eq!(choose_member_lane(&hits, &file, 1500.0, &generic_members, None), generic_members[0]);
    }

    // Grouped editing fixture: rows 0+1 merge into one kick group, row 2 is a snare, row 3 the
    // hitnormal. File lanes keep `choose_member_lane` on its preferred/primary fallback.
    fn kick_a() -> SampleIdentity {
        SampleIdentity::File("kick-a.wav".into())
    }
    fn kick_b() -> SampleIdentity {
        SampleIdentity::File("kick-b.wav".into())
    }
    fn snare() -> SampleIdentity {
        SampleIdentity::File("snare.wav".into())
    }
    fn normal() -> SampleIdentity {
        std_id(SampleSet::Normal, Hitsound::Normal, 0)
    }

    fn merged(rows: &[usize]) -> PaintRow<'_> {
        PaintRow { members: rows, sounds: rows, strike: None }
    }

    fn grouped_fixture() -> (Composer, OsuFile, DrumRowGroups) {
        let osu = "osu file format v14\n\n[General]\nMode:0\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";
        let (hits, file) = decompile_fixture(osu, &[]);
        let mut composer = Composer::new(hits);
        composer.lanes = vec![kick_a(), kick_b(), snare(), normal()];
        composer.tempo = dawsu_editor::tempo::TempoMap::new(vec![dawsu_editor::tempo::TimingSection {
            start: SongTime::from_ms(0.0),
            beat_length_ms: 500.0,
            beats_per_bar: 4,
        }]);
        let groups =
            DrumRowGroups { groups: vec![vec![0, 1], vec![2], vec![3]], group_of_lane: HashMap::from([(0, 0), (1, 0), (2, 1), (3, 2)]), ..Default::default() };
        (composer, file, groups)
    }

    fn seed(composer: &mut Composer, at_ms: f64, lanes: &[SampleIdentity], volume: i32) -> usize {
        // `add_moment` appends, so the new moment's index is the current length.
        let id = composer.hitsounds().moments().len();
        composer.history.update_external(|h| {
            let m = h.add_moment(SongTime::from_ms(at_ms), volume);
            for lane in lanes {
                h.add_hit_with_volume(m, lane.clone(), volume);
            }
        });
        id
    }

    fn moment_at(composer: &Composer, at_ms: f64) -> Option<usize> {
        nearest_moment(composer.hitsounds(), at_ms, 0.5).map(|m| m.0)
    }

    fn has(composer: &Composer, at_ms: f64, lane: &SampleIdentity) -> bool {
        moment_at(composer, at_ms).is_some_and(|m| composer.hitsounds().moments()[m].has_hit(lane))
    }

    #[test]
    fn group_context_maps_visible_rows_to_coords_and_translates_grid_pointer() {
        let (composer, _file, groups) = grouped_fixture();
        // Only snare + kick rows visible, snare first: coord 0 = snare group, coord 1 = kick group.
        let ctx = DrumGroupContext::new(&groups, &composer.lanes, Some(&[2, 0, 1]));
        assert_eq!(ctx.coord_lanes, vec![vec![snare()], vec![kick_a(), kick_b()]]);
        assert_eq!(ctx.all_group_lanes.len(), 3);
        assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, 0)).row, 1);
        assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, 1)).row, 1);
        assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, 2)).row, 0);
        // Hidden group and negative rows map to "no row".
        assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, 3)).row, -1);
        assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, -1)).row, -1);
        // Value-lane input passes through untouched.
        let mut value = PointerInput::at(0.0, 7);
        value.surface = PointerSurface::ValueLane;
        assert_eq!(ctx.translate_pointer(value).row, 7);

        // No (or empty) visible rows: every group, in group order.
        let all = DrumGroupContext::new(&groups, &composer.lanes, Some(&[]));
        assert_eq!(all.coord_lanes.len(), 3);
        assert_eq!(all.coord_lanes[0], vec![kick_a(), kick_b()]);
    }

    #[test]
    fn insert_hit_test_and_grouped_delete_with_undo_redo() {
        let (mut composer, file, groups) = grouped_fixture();
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };

        target.begin("Insert");
        let key = target.insert(SongTime::from_ms(1000.0), 0).expect("inserted on kick group");
        target.commit();
        assert_eq!(key.lane, kick_a(), "new grouped hit lands on the primary member");
        assert_eq!(target.composer.audition_requests, vec![kick_a()]);
        // A second insert within 5 ms returns the occupied member instead of stacking.
        let again = target.insert(SongTime::from_ms(1003.0), 0).unwrap();
        assert_eq!(again, key);
        assert!(target.insert(SongTime::from_ms(1000.0), 9).is_none());
        assert!(target.insert(SongTime::from_ms(1000.0), -1).is_none());

        assert_eq!(target.hit_test(&PointerInput::at(1008.0, 0)), Some(key.clone()));
        assert_eq!(target.hit_test(&PointerInput::at(1020.0, 0)), None);
        assert_eq!(target.hit_test(&PointerInput::at(1000.0, 1)), None);
        assert_eq!(target.hit_test(&PointerInput::at(1000.0, -1)), None);
        assert_eq!(target.item_time(&key).ms(), 1000.0);

        // A sibling member on the same moment is removed together with the clicked one.
        let m = moment_at(target.composer, 1000.0).expect("inserted moment exists");
        assert_eq!(m, key.moment);
        // `update_external` also rewrites undo snapshots, so add through a normal undo step.
        target.composer.apply("Add sibling", |h| h.add_hit(MomentId(m), kick_b()));
        target.composer.selected.replace([key.clone()]);
        target.begin("Delete");
        target.delete(&[key.clone(), HitKey { moment: 99, lane: kick_a() }]);
        target.commit();
        assert!(!has(target.composer, 1000.0, &kick_a()) && !has(target.composer, 1000.0, &kick_b()));
        assert!(target.composer.selected.is_empty());
        // Deleting nothing removable is a no-op (no transaction needed).
        target.delete(std::slice::from_ref(&key));

        composer.undo();
        assert!(has(&composer, 1000.0, &kick_a()) && has(&composer, 1000.0, &kick_b()));
        composer.redo();
        assert!(!has(&composer, 1000.0, &kick_a()));
    }

    #[test]
    fn delete_keeps_protected_hitnormals() {
        let (mut composer, file, groups) = grouped_fixture();
        let m = seed(&mut composer, 500.0, &[normal(), snare()], 80);
        composer.protect_normals = true;
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
        target.begin("Delete");
        target.delete(&[
            HitKey { moment: m, lane: normal() },
            HitKey { moment: m, lane: snare() },
            // An ungrouped lane falls back to itself.
            HitKey { moment: m, lane: SampleIdentity::File("loose.wav".into()) },
        ]);
        target.commit();
        assert!(has(&composer, 500.0, &normal()), "protected hitnormal survives");
        assert!(!has(&composer, 500.0, &snare()));
    }

    #[test]
    fn in_range_filters_by_group_coords_and_time_window() {
        let (mut composer, file, groups) = grouped_fixture();
        seed(&mut composer, 1000.0, &[kick_b(), snare()], 100);
        seed(&mut composer, 2000.0, &[normal()], 100);
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
        let lanes = |keys: Vec<HitKey>| keys.into_iter().map(|k| k.lane).collect::<HashSet<_>>();
        let (t0, t1) = (SongTime::from_ms(0.0), SongTime::from_ms(3000.0));
        assert_eq!(target.in_range(t0, t1, i32::MIN, i32::MAX).len(), 3);
        assert_eq!(lanes(target.in_range(t1, t0, 0, 0)), HashSet::from([kick_b()]));
        assert_eq!(lanes(target.in_range(t0, t1, -3, 1)), HashSet::from([kick_b(), snare()]));
        assert_eq!(lanes(target.in_range(SongTime::from_ms(1500.0), t1, 0, 9)), HashSet::from([normal()]));
        assert!(target.in_range(t0, t1, 5, 9).is_empty());
        assert!(target.in_range(t0, t1, 0, -1).is_empty());
    }

    #[test]
    fn move_by_accumulates_stroke_switches_group_and_merges_into_existing_hit() {
        let (mut composer, file, groups) = grouped_fixture();
        let m = seed(&mut composer, 1000.0, &[kick_b()], 70);
        seed(&mut composer, 1500.0, &[snare()], 100);
        let key = HitKey { moment: m, lane: kick_b() };
        composer.selected.replace([key.clone()]);
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };

        target.begin("Move");
        target.move_by(std::slice::from_ref(&key), 250.0, 0);
        // Same row: the preferred member lane and the hit's own volume are kept.
        assert!(has(target.composer, 1250.0, &kick_b()));
        let moved = moment_at(target.composer, 1250.0).unwrap();
        assert_eq!(target.composer.hitsounds().moments()[moved].hit_volume(&kick_b()), 70);
        assert!(target.move_stroke.is_some());
        assert!(target.composer.audition_requests.is_empty());

        // The second step adds to the stroke: +500 ms, one group down onto the snare at 1500.
        target.move_by(std::slice::from_ref(&key), 250.0, 1);
        target.commit();
        assert!(target.move_stroke.is_none());
        assert!(!has(target.composer, 1250.0, &kick_b()) && !has(target.composer, 1000.0, &kick_b()));
        let snare_m = moment_at(target.composer, 1500.0).unwrap();
        assert!(target.composer.selected.contains(&HitKey { moment: snare_m, lane: snare() }));
        assert_eq!(target.composer.audition_requests, vec![snare()]);

        composer.undo();
        assert!(has(&composer, 1000.0, &kick_b()));
    }

    /// R-B3-HIDDEN-HITS fix round 4 item 2: a Drums-view nudge in default mode keeps a hit on a
    /// lane outside the default skin (here a map file) with its volume.
    #[test]
    fn default_mode_nudge_keeps_a_file_lane_hit() {
        let (mut composer, file, groups) = grouped_fixture();
        composer.default_hitsound_mode = true;
        let m = seed(&mut composer, 1000.0, &[kick_b()], 70);
        let key = HitKey { moment: m, lane: kick_b() };
        composer.selected.replace([key.clone()]);
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };

        target.begin("Nudge");
        target.move_by(std::slice::from_ref(&key), 250.0, 0);
        target.commit();
        assert!(has(&composer, 1250.0, &kick_b()), "the nudged file-lane hit still exists");
        let moved = moment_at(&composer, 1250.0).unwrap();
        assert_eq!(composer.hitsounds().moments()[moved].hit_volume(&kick_b()), 70, "it keeps its volume");
        assert_eq!(composer.selected.items().len(), 1, "it stays selected");
    }

    /// Fix round 5 item 2: a file hit (primary, volume 30) dragged with a skin hit (volume 60) in
    /// default mode: each keeps its own volume (the skin hit is placed first).
    #[test]
    fn default_mode_drag_of_a_file_hit_and_a_skin_hit_keeps_both_volumes() {
        let (mut composer, file, groups) = grouped_fixture();
        composer.default_hitsound_mode = true;
        let m = composer.hitsounds().moments().len();
        composer.history.update_external(|h| {
            let id = h.add_moment(SongTime::from_ms(1000.0), 30);
            h.add_hit_with_volume(id, kick_b(), 30);
            h.add_hit_with_volume(id, normal(), 60);
        });
        let keys = [HitKey { moment: m, lane: kick_b() }, HitKey { moment: m, lane: normal() }];
        composer.selected.replace(keys.clone());
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };

        target.begin("Move");
        target.move_by(&keys, 250.0, 0);
        target.commit();
        let moved = moment_at(&composer, 1250.0).expect("the hits moved");
        let at = &composer.hitsounds().moments()[moved];
        assert_eq!(at.hit_volume(&normal()), 60, "the skin hit keeps its volume");
        assert_eq!(at.hit_volume(&kick_b()), 30, "the file hit keeps its volume");
        assert_eq!(composer.selected.primary(), Some(&HitKey { moment: moved, lane: kick_b() }), "the primary stays first");
    }

    /// R-B3-HIDDEN-HITS-FOLLOWUP item 2: kick_a (70) and kick_b (40) on one beat, dragged one row
    /// down onto the snare group, become one snare hit with the first hit's volume.
    #[test]
    fn move_of_two_kicks_onto_the_snare_group_merges_into_one_snare_hit() {
        let (mut composer, file, groups) = grouped_fixture();
        let m = composer.hitsounds().moments().len();
        composer.history.update_external(|h| {
            let id = h.add_moment(SongTime::from_ms(1000.0), 70);
            h.add_hit_with_volume(id, kick_a(), 70);
            h.add_hit_with_volume(id, kick_b(), 40);
        });
        let keys = [HitKey { moment: m, lane: kick_a() }, HitKey { moment: m, lane: kick_b() }];
        composer.selected.replace(keys.clone());
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };

        target.begin("Move");
        target.move_by(&keys, 0.0, 1);
        target.commit();
        let at = moment_at(&composer, 1000.0).expect("the moment stays");
        let moment = &composer.hitsounds().moments()[at];
        assert_eq!(moment.hits().cloned().collect::<Vec<_>>(), vec![snare()], "one snare hit, no kicks");
        assert_eq!(moment.hit_volume(&snare()), 70, "the snare hit has the first hit's volume");
        let one = HitKey { moment: at, lane: snare() };
        assert_eq!(composer.selected.snapshot(), (vec![one.clone()], Some(one)), "one selected key");
    }

    /// Item 2: a clamp of several hits at 0 ms. The primary snare merges into an unselected snare
    /// at 0 ms, kick_b merges into kick_a; the selection keeps its order (primary first).
    #[test]
    fn move_clamp_of_several_hits_at_zero_merges_and_keeps_the_selection_order() {
        let (mut composer, file, groups) = grouped_fixture();
        seed(&mut composer, 0.0, &[snare()], 50);
        let s = seed(&mut composer, 300.0, &[snare()], 90);
        let a = seed(&mut composer, 100.0, &[kick_a()], 70);
        let b = seed(&mut composer, 200.0, &[kick_b()], 40);
        let keys = [HitKey { moment: s, lane: snare() }, HitKey { moment: a, lane: kick_a() }, HitKey { moment: b, lane: kick_b() }];
        composer.selected.replace(keys.clone());
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };

        target.begin("Move");
        target.move_by(&keys, -400.0, 0);
        target.commit();
        let zero = moment_at(&composer, 0.0).expect("the 0 ms moment");
        let moment = &composer.hitsounds().moments()[zero];
        assert_eq!(moment.hits().count(), 2, "one snare and one kick at 0 ms");
        assert_eq!(moment.hit_volume(&snare()), 50, "the unselected snare at 0 ms keeps its volume");
        assert_eq!(moment.hit_volume(&kick_a()), 70, "kick_b merged into kick_a, which keeps the first volume");
        assert!(!has(&composer, 100.0, &kick_a()) && !has(&composer, 200.0, &kick_b()) && !has(&composer, 300.0, &snare()));
        assert_eq!(
            composer.selected.snapshot(),
            (vec![HitKey { moment: zero, lane: snare() }, HitKey { moment: zero, lane: kick_a() }], Some(HitKey { moment: zero, lane: snare() })),
            "the merged primary stays first, the placed kick follows"
        );
    }

    #[test]
    fn move_items_restores_selection_and_moves_clamp_at_zero() {
        let (mut composer, file, groups) = grouped_fixture();
        let m = seed(&mut composer, 100.0, &[snare()], 90);
        let key = HitKey { moment: m, lane: snare() };
        composer.selected.replace([key.clone()]);
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
        target.begin("Move");
        let moved = target.move_items(std::slice::from_ref(&key), -400.0, -5);
        target.commit();
        assert_eq!(moved.len(), 1);
        // Rows clamp to coord 0 (kick group) and time clamps to 0 ms.
        assert_eq!(moved[0].lane, kick_a());
        assert_eq!(target.item_time(&moved[0]).ms(), 0.0);
        assert_eq!(target.composer.selected.items().iter().cloned().collect::<Vec<_>>(), vec![key.clone()]);

        // Nothing to move: empty items and stale keys leave no stroke.
        target.move_by(&[], 10.0, 0);
        target.move_by(&[HitKey { moment: m, lane: kick_b() }], 10.0, 0);
        assert!(target.move_stroke.is_none());
        target.reset_move_anchor();
        assert!(target.move_stroke.is_none());
    }

    #[test]
    fn toggle_listen_mute_covers_co_timed_group_members() {
        let (mut composer, file, groups) = grouped_fixture();
        let m = seed(&mut composer, 1000.0, &[kick_a(), kick_b()], 100);
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
        let key = HitKey { moment: m, lane: kick_a() };
        target.toggle_listen_mute(&key);
        assert_eq!(target.composer.listen_muted.len(), 2);
        assert_eq!(target.composer.listen_version, 1);
        target.toggle_listen_mute(&key);
        assert!(target.composer.listen_muted.is_empty());
        // A key on a missing moment mutes just itself.
        let stale = HitKey { moment: 42, lane: SampleIdentity::File("loose.wav".into()) };
        target.toggle_listen_mute(&stale);
        assert_eq!(target.composer.listen_muted, vec![stale]);
    }

    #[test]
    fn delegated_tool_target_calls_reach_the_composer() {
        let (mut composer, file, groups) = grouped_fixture();
        let m = seed(&mut composer, 1000.0, &[snare()], 60);
        let mut stroke = None;
        let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
        let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
        let key = HitKey { moment: m, lane: snare() };
        assert_eq!(target.snap(SongTime::from_ms(1010.0)).ms(), 1000.0);
        assert!(!target.snap_steps(SongTime::from_ms(0.0), SongTime::from_ms(500.0)).is_empty());
        assert_eq!(target.insert_value(), 100);
        target.selection().replace([key.clone()]);
        assert!(target.composer.selected.contains(&key));

        target.begin("Volume");
        target.set_hit_values(&[(key.clone(), 40)]);
        target.set_values(&[(key.clone(), 40)]);
        target.commit();
        assert_eq!(target.composer.hitsounds().moments()[m].hit_volume(&snare()), 40);
        target.begin("Abandoned");
        target.cancel();
        assert!(!target.composer.history.is_transaction_open());

        target.open_tool_picker(&PointerInput::at(0.0, 0));
        assert!(target.composer.picker_requested);
    }

    #[test]
    fn paint_hits_on_group_skips_occupied_steps_in_one_undo_step() {
        let (mut composer, file, _groups) = grouped_fixture();
        seed(&mut composer, 1000.0, &[kick_b()], 100);
        let steps = composer.paint_stroke_steps(1000.0, 1500.0).len();
        assert!(steps > 1);
        let placed = paint_hits_on_group(&mut composer, &file, &merged(&[0, 1]), 1000.0, 1500.0);
        assert_eq!(placed, steps - 1, "the occupied 1000 ms step is skipped");
        assert!(has(&composer, 1500.0, &kick_a()));
        assert!(!has(&composer, 1000.0, &kick_a()));
        assert_eq!(composer.audition_requests, vec![kick_a()]);
        // Repainting the same span places nothing; empty members place nothing.
        assert_eq!(paint_hits_on_group(&mut composer, &file, &merged(&[0, 1]), 1000.0, 1500.0), 0);
        assert_eq!(paint_hits_on_group(&mut composer, &file, &merged(&[99]), 1000.0, 1500.0), 0);
        assert_eq!(paint_hits_on_group(&mut composer, &file, &merged(&[0]), f64::NAN, 1500.0), 0);

        composer.undo();
        assert!(!has(&composer, 1500.0, &kick_a()));
        assert!(has(&composer, 1000.0, &kick_b()));
    }

    #[test]
    fn toggle_step_hit_group_adds_snapped_hit_then_removes_it() {
        let (mut composer, file, _groups) = grouped_fixture();
        assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[0, 1]), 1010.0));
        assert!(has(&composer, 1000.0, &kick_a()), "grid snap moves the step onto 1000 ms");
        assert_eq!(composer.audition_requests, vec![kick_a()]);
        assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[0, 1]), 1002.0));
        assert!(!has(&composer, 1000.0, &kick_a()));

        composer.snap_mode = dawsu_editor::tempo::SnapMode::Objects;
        assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[2]), 1010.0));
        assert!(has(&composer, 1010.0, &snare()), "object snap keeps the raw time");

        assert!(!toggle_step_hit_group(&mut composer, &file, &merged(&[0]), f64::NAN));
        assert!(!toggle_step_hit_group(&mut composer, &file, &merged(&[0]), -1.0));
        assert!(!toggle_step_hit_group(&mut composer, &file, &merged(&[99]), 100.0));

        composer.undo();
        assert!(!has(&composer, 1010.0, &snare()));
        composer.undo();
        assert!(has(&composer, 1000.0, &kick_a()));
    }

    #[test]
    fn toggle_step_hit_group_in_objects_snap_lands_on_the_closest_object() {
        // Snap mode Objects: a drum step lands only on a hit object (owner, 2026-12-12).
        let osu = "osu file format v14\n\n[General]\nMode:0\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";
        let (hits, file) = decompile_fixture(osu, &[]);
        let mut composer = Composer::new(hits);
        composer.lanes = vec![kick_a(), kick_b(), snare(), normal()];
        composer.snap_mode = dawsu_editor::tempo::SnapMode::Objects;
        assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[2]), 1130.0));
        assert!(has(&composer, 1000.0, &snare()), "the step snaps to the object at 1000 ms");
        assert!(!has(&composer, 1130.0, &snare()), "no hit at the raw click time");
        assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[0, 1]), 1800.0));
        assert!(has(&composer, 2000.0, &kick_a()) || has(&composer, 2000.0, &kick_b()), "a grouped step snaps to the object at 2000 ms");
    }

    #[test]
    fn select_across_drum_groups_steps_to_the_nearest_next_group() {
        let (mut composer, _file, groups) = grouped_fixture();
        let m = seed(&mut composer, 1000.0, &[kick_a()], 100);
        let s = seed(&mut composer, 1010.0, &[snare()], 100);
        let rows = [0, 1, 2, 3];
        // Nothing selected: nothing happens.
        select_across_drum_groups(&mut composer, &rows, &groups, 1, 50.0);
        assert!(composer.selected.is_empty());

        composer.selected.replace([HitKey { moment: m, lane: kick_a() }]);
        select_across_drum_groups(&mut composer, &rows, &groups, 1, 50.0);
        assert!(composer.selected.contains(&HitKey { moment: s, lane: snare() }));
        assert_eq!(composer.selected.len(), 2);
        // Out of reach: the selection stays.
        composer.selected.replace([HitKey { moment: m, lane: kick_a() }]);
        select_across_drum_groups(&mut composer, &rows, &groups, 1, 5.0);
        assert_eq!(composer.selected.len(), 1);

        // An anchor outside every group falls back to plain lane stepping.
        let loose = DrumRowGroups { groups: vec![vec![2]], group_of_lane: HashMap::from([(2, 0)]), ..Default::default() };
        select_across_drum_groups(&mut composer, &rows, &loose, 1, 50.0);
        // Anchor group not among the given rows: nothing happens.
        let before = composer.selected.len();
        select_across_drum_groups(&mut composer, &[2, 3], &groups, 1, 50.0);
        assert_eq!(composer.selected.len(), before);
    }
}
