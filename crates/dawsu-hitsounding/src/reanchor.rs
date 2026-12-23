//! Reanchoring an in-memory [`Hitsounds`] document onto a newly parsed on-disk [`Hitsounds`].
//!
//! When an external editor saves a `.osu` file, hit objects may be inserted, deleted, or
//! reordered, shifting every [`LineId`](dawsu_osu_format::LineId) and therefore every [`ObjectId`].
//! [`Hitsounds::reanchor_to_disk`] remaps existing moments and slider bodies onto the new
//! on-disk object identities and baselines while preserving unsaved local hits and keeping all
//! [`MomentId`] indices (referenced by sound-set placements) valid.

use crate::hs::group_time;
use crate::lazer::control_points::offset_for;
use crate::model::{Hitsounds, Moment, MomentId, ObjectId, Place, SliderBody, with_set};
use dawsu_foundation::{SampleIdentity, SongTime};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Default timestamp matching tolerance for reanchoring objects across saves (ms).
pub const REANCHOR_TIME_TOLERANCE_MS: f64 = 1.0;

/// Structural kind of a [`Place`], independent of a file-specific [`ObjectId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaceKind {
    Circle,
    SliderNode(usize),
    SpinnerEnd,
    NoObject,
}

/// Extracts the object-identity-free [`PlaceKind`] from a [`Place`].
pub fn place_kind(place: Place) -> PlaceKind {
    match place {
        Place::Circle(_) => PlaceKind::Circle,
        Place::SliderNode { node, .. } => PlaceKind::SliderNode(node),
        Place::SpinnerEnd(_) => PlaceKind::SpinnerEnd,
        Place::NoObject => PlaceKind::NoObject,
    }
}

fn object_of(place: Place) -> Option<ObjectId> {
    match place {
        Place::Circle(id) | Place::SliderNode { object: id, .. } | Place::SpinnerEnd(id) => Some(id),
        Place::NoObject => None,
    }
}

/// Times in order, to find the nearest one without looking at all of them.
struct TimeIndex(Vec<(f64, usize)>);

impl TimeIndex {
    fn new(times: impl Iterator<Item = (f64, usize)>) -> Self {
        let mut times: Vec<_> = times.collect();
        times.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        Self(times)
    }

    /// The nearest one within the tolerance that is not taken. Of two equally near, the first in
    /// the file.
    fn nearest(&self, time_ms: f64, taken: &[bool]) -> Option<usize> {
        // A little wider than the tolerance: the exact distance decides below.
        let reach = REANCHOR_TIME_TOLERANCE_MS + 0.5;
        let start = self.0.partition_point(|(time, _)| *time < time_ms - reach);
        self.0[start..]
            .iter()
            .take_while(|(time, _)| *time <= time_ms + reach)
            .filter(|(_, index)| !taken[*index])
            .map(|(time, index)| ((time - time_ms).abs(), *index))
            .filter(|(delta, _)| *delta <= REANCHOR_TIME_TOLERANCE_MS)
            .min_by(|(da, ia), (db, ib)| da.total_cmp(db).then_with(|| ia.cmp(ib)))
            .map(|(_, index)| index)
    }
}

fn index_moments(moments: &[Moment]) -> HashMap<PlaceKind, TimeIndex> {
    let mut by_kind = HashMap::<PlaceKind, Vec<(f64, usize)>>::new();
    for (index, moment) in moments.iter().enumerate().filter(|(_, m)| m.place != Place::NoObject) {
        by_kind.entry(place_kind(moment.place)).or_default().push((moment.time.ms(), index));
    }
    by_kind.into_iter().map(|(kind, times)| (kind, TimeIndex::new(times.into_iter()))).collect()
}

/// `known` answers for the moments that need no search.
fn match_indexed(
    source: &[Moment],
    index: &HashMap<PlaceKind, TimeIndex>,
    mut taken: Vec<bool>,
    known: impl Fn(&Moment) -> Option<Option<usize>>,
) -> Vec<Option<usize>> {
    source
        .iter()
        .map(|moment| {
            if let Some(found) = known(moment) {
                return found;
            }
            let found = index.get(&place_kind(moment.place))?.nearest(moment.time.ms(), &taken)?;
            taken[found] = true;
            Some(found)
        })
        .collect()
}

/// Which moment of `target`, another version of the map, each moment of `source` is: the same kind
/// of hit within 1 ms, the nearest first, each one once. Loose hits have none.
pub fn match_moments(source: &[Moment], target: &[Moment]) -> Vec<Option<usize>> {
    match_moments_except(source, target, &BTreeSet::new())
}

/// As [`match_moments`], but nothing finds the moments of `target` in `except`.
pub fn match_moments_except(source: &[Moment], target: &[Moment], except: &BTreeSet<usize>) -> Vec<Option<usize>> {
    let taken = (0..target.len()).map(|index| except.contains(&index)).collect();
    match_indexed(source, &index_moments(target), taken, |_| None)
}

/// Summary returned by [`Hitsounds::reanchor_to_disk`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReanchorReport {
    pub remapped_moments: usize,
    pub orphaned_moments: usize,
    pub added_moments: usize,
    pub remapped_bodies: usize,
    pub added_bodies: usize,
}

/// The last state that was moved. The undo steps of a map share nearly all their moments, so the
/// next one takes over what is the same.
struct Moved {
    before: Vec<Moment>,
    partners: Vec<Option<usize>>,
    steps: Vec<i64>,
    after: Vec<Moment>,
    bodies: Vec<(ObjectId, SongTime)>,
    body_partners: Vec<Option<usize>>,
}

/// A circle that Hitsounding mode made for loose hits, in the newly read version.
#[derive(Debug, Clone, Copy)]
pub struct OwnCircle {
    /// Its number among the incoming moments.
    pub moment: usize,
    /// By how many ms osu! moved it.
    pub step: i64,
    /// The circle here that it is, when that one is empty beside the loose hits. In another Undo
    /// step a hit can sit on it.
    pub stands_for: Option<Place>,
}

/// Which hits go with their object when it is gone ([`Reanchor::dropping`]).
struct Drops {
    saved: HashMap<Place, Moment>,
    staying: HashSet<Place>,
}

/// Moves any number of states of one map onto a newly read version of it
/// ([`Hitsounds::reanchor_to_disk`]).
pub struct Reanchor<'a> {
    incoming: &'a Hitsounds,
    index: HashMap<PlaceKind, TimeIndex>,
    body_lanes: BTreeSet<SampleIdentity>,
    offset: f64,
    /// By the file time of the loose hits each one was made for.
    own: BTreeMap<i64, OwnCircle>,
    /// The own circle that a circle here is ([`OwnCircle::stands_for`]).
    same: HashMap<Place, usize>,
    /// The own circles without their hits, by their number.
    emptied: HashMap<usize, Moment>,
    drops: Option<Drops>,
    last: Option<Moved>,
}

impl<'a> Reanchor<'a> {
    pub fn new(incoming: &'a Hitsounds) -> Self {
        let body_lanes = incoming.bodies.iter().flat_map(body_lanes).collect();
        Self {
            incoming,
            index: index_moments(&incoming.moments),
            body_lanes,
            offset: 0.0,
            own: BTreeMap::new(),
            same: HashMap::new(),
            emptied: HashMap::new(),
            drops: None,
            last: None,
        }
    }

    /// The loose hits keep the word over the circles that were made for them. One loose hit goes
    /// onto its circle. With none or several, the circle is there without hits, so the next Save
    /// takes it out of the map and makes a new one when it is needed. `file` is the new version.
    pub fn with_own_circles(mut self, file: &OsuFile, circles: BTreeMap<i64, OwnCircle>) -> Self {
        self.offset = offset_for(file.format_version());
        for circle in circles.values() {
            let mut moment = self.incoming.moments[circle.moment].clone();
            clear(&mut moment);
            self.emptied.insert(circle.moment, moment);
        }
        self.same = circles.values().filter_map(|circle| Some((circle.stands_for?, circle.moment))).collect();
        self.own = circles;
        self
    }

    /// Hits go with their object when that is gone, in every Undo step. Only those on a place in
    /// `staying` stay without one, and only where they are not as in `saved`. Without this, all
    /// hits stay.
    pub fn dropping(mut self, saved: &Hitsounds, staying: HashSet<Place>) -> Self {
        let saved = saved.moments.iter().filter(|m| staying.contains(&m.place)).map(|m| (m.place, m.clone())).collect();
        self.drops = Some(Drops { saved, staying });
        self
    }

    /// Which incoming moment each moment of `hits` with an object becomes.
    pub fn moment_partners(&self, hits: &Hitsounds) -> Vec<Option<usize>> {
        self.partners(&hits.moments)
    }

    /// Which slider of `hits` each incoming slider takes its edits from.
    pub fn body_partners(&self, hits: &Hitsounds) -> Vec<Option<usize>> {
        self.partners_of_bodies(&hits.moments, &self.partners(&hits.moments), &hits.bodies)
    }

    fn partners(&self, moments: &[Moment]) -> Vec<Option<usize>> {
        let taken = (0..self.incoming.moments.len()).map(|index| self.emptied.contains_key(&index)).collect();
        match_indexed(moments, &self.index, taken, |moment| self.on_own(moment))
    }

    /// A hit on a circle that is an own one stays on it. The empty circle takes no other.
    fn on_own(&self, moment: &Moment) -> Option<Option<usize>> {
        self.same.get(&moment.place).map(|circle| (!moment.hits.is_empty()).then_some(*circle))
    }

    /// Finds the own circle of each loose hit, and how far it moved.
    fn place_loose(&self, moments: &[Moment], partners: &mut [Option<usize>]) -> Vec<i64> {
        let mut steps = vec![0; moments.len()];
        if self.own.is_empty() {
            return steps;
        }
        // The partners can come from another step.
        let mut held = BTreeSet::new();
        for (moment, partner) in moments.iter().zip(partners.iter_mut()) {
            if let Some(circle) = self.on_own(moment) {
                *partner = circle;
                held.extend(circle);
            }
        }
        let mut groups = BTreeMap::<i64, Vec<usize>>::new();
        for (index, moment) in moments.iter().enumerate().filter(|(_, m)| m.place == Place::NoObject && !m.hits.is_empty()) {
            let time = group_time(self.offset, moment.time);
            if self.own.contains_key(&time) {
                groups.entry(time).or_default().push(index);
            }
        }
        for (time, members) in groups {
            let circle = self.own[&time];
            for index in &members {
                steps[*index] = circle.step;
            }
            if let [only] = members[..]
                && !held.contains(&circle.moment)
            {
                partners[only] = Some(circle.moment);
            }
        }
        steps
    }

    fn partners_of_bodies(&self, moments: &[Moment], partners: &[Option<usize>], bodies: &[SliderBody]) -> Vec<Option<usize>> {
        let mut new_object = HashMap::<ObjectId, ObjectId>::new();
        for (moment, partner) in moments.iter().zip(partners) {
            if let (Place::SliderNode { object, .. }, Some(partner)) = (moment.place, partner)
                && let Some(new) = object_of(self.incoming.moments[*partner].place)
            {
                new_object.entry(object).or_insert(new);
            }
        }
        let mut by_object = HashMap::<ObjectId, Vec<usize>>::new();
        for (index, body) in bodies.iter().enumerate() {
            if let Some(new) = new_object.get(&body.object) {
                by_object.entry(*new).or_default().push(index);
            }
        }
        let by_start = TimeIndex::new(bodies.iter().enumerate().map(|(index, body)| (body.start.ms(), index)));
        let mut taken = vec![false; bodies.len()];
        self.incoming
            .bodies
            .iter()
            .map(|incoming| {
                let same_object = by_object.get(&incoming.object).and_then(|found| found.iter().copied().find(|index| !taken[*index]));
                let found = same_object.or_else(|| by_start.nearest(incoming.start.ms(), &taken))?;
                taken[found] = true;
                Some(found)
            })
            .collect()
    }

    /// Moves `hits`.
    pub fn apply(&mut self, hits: &mut Hitsounds) -> ReanchorReport {
        let mut report = ReanchorReport::default();
        let incoming = self.incoming;

        // Refresh mapset folder files and lanes while keeping any local custom/virtual lanes.
        if hits.folder_files != incoming.folder_files {
            hits.folder_files = incoming.folder_files.clone();
        }
        hits.object_xs = incoming.object_xs.clone();
        for lane in &incoming.lanes {
            if let Some(existing) = hits.lanes.iter_mut().find(|l| l.identity == lane.identity) {
                if existing.source != lane.source {
                    existing.source = lane.source.clone();
                }
            } else {
                let at = hits.lanes.partition_point(|l| l.identity < lane.identity);
                hits.lanes.insert(at, lane.clone());
            }
        }

        let before = std::mem::take(&mut hits.moments);
        let old_bodies = std::mem::take(&mut hits.bodies);
        let bodies: Vec<_> = old_bodies.iter().map(|body| (body.object, body.start)).collect();
        let last = self.last.take().filter(|last| same_objects(&last.before, &before));
        let mut partners: Vec<Option<usize>> = match &last {
            Some(last) => before.iter().enumerate().map(|(i, m)| last.partners.get(i).copied().flatten().filter(|_| m.place != Place::NoObject)).collect(),
            None => self.partners(&before),
        };
        let body_partners = match &last {
            Some(last) if last.bodies == bodies => last.body_partners.clone(),
            _ => self.partners_of_bodies(&before, &partners, &old_bodies),
        };

        let steps = self.place_loose(&before, &mut partners);

        let mut used = vec![false; incoming.moments.len()];
        let mut after = Vec::with_capacity(before.len());
        for (index, moment) in before.iter().enumerate() {
            let partner = partners[index];
            match partner {
                Some(found) => {
                    used[found] = true;
                    report.remapped_moments += 1;
                }
                None if moment.place != Place::NoObject => report.orphaned_moments += 1,
                None => {}
            }
            let same = last.as_ref().filter(|last| {
                last.before.get(index).is_some_and(|old| Arc::ptr_eq(&old.0, &moment.0)) && (last.partners[index], last.steps[index]) == (partner, steps[index])
            });
            after.push(match same {
                Some(last) => last.after[index].clone(),
                None => self.moved(moment, partner.map(|found| &incoming.moments[found]), steps[index]),
            });
        }

        // Append brand-new object-backed moments from incoming without shifting existing MomentIds.
        for (index, moment) in incoming.moments.iter().enumerate() {
            if !used[index] && moment.place != Place::NoObject {
                after.push(self.emptied.get(&index).unwrap_or(moment).clone());
                report.added_moments += 1;
            }
        }
        hits.moments = after.clone();

        // Remap and refresh slider bodies while preserving local unsaved edits.
        let mut old_bodies: Vec<_> = old_bodies.into_iter().map(Some).collect();
        let mut edited_lanes = BTreeSet::new();
        for (body, partner) in incoming.bodies.iter().zip(&body_partners) {
            let Some(old) = partner.and_then(|index| old_bodies[index].take()) else {
                hits.bodies.push(body.clone());
                report.added_bodies += 1;
                continue;
            };
            report.remapped_bodies += 1;
            hits.bodies.push(moved_body(old, body));
            if let Some(next) = hits.bodies.last().filter(|next| next.is_changed()) {
                edited_lanes.extend(body_lanes(next));
            }
        }
        for lane in self.body_lanes.iter().chain(&edited_lanes) {
            hits.ensure_lane(lane);
        }

        let moment_count = hits.moments.len();
        hits.placements.retain(|p| p.moment.0 < moment_count);

        self.last = Some(Moved { before, partners, steps, after, bodies, body_partners });
        report
    }

    /// `moment` on its `partner`, or without an object when that is gone. Unsaved hits stay on it.
    /// A loose one moves by `step` ms.
    fn moved(&self, moment: &Moment, partner: Option<&Moment>, step: i64) -> Moment {
        let mut next = moment.clone();
        if moment.place == Place::NoObject {
            if step != 0 {
                next.time = SongTime::from_ms(moment.time.ms() + step as f64);
            }
            if let Some(partner) = partner {
                next.place = partner.place;
                next.baseline = partner.baseline.clone();
            }
        } else if let Some(partner) = partner {
            if next.place != partner.place || next.time != partner.time || next.baseline != partner.baseline {
                next.place = partner.place;
                next.time = partner.time;
                next.baseline = partner.baseline.clone();
            }
        } else {
            next.place = Place::NoObject;
            next.baseline = None;
            let goes = |drops: &Drops| !drops.staying.contains(&moment.place) || drops.saved.get(&moment.place).is_some_and(|m| m.is_drawn_like(moment));
            if self.drops.as_ref().is_some_and(goes) {
                clear(&mut next);
            }
        }
        next
    }
}

impl Hitsounds {
    /// The objects at `places` are not in the map any more: hits there have none.
    pub fn take_off(&mut self, places: &HashSet<Place>) {
        for moment in self.moments.iter_mut().filter(|moment| places.contains(&moment.place)) {
            moment.place = Place::NoObject;
            moment.baseline = None;
        }
    }
}

/// Whether the moments of both have the same partners: the same objects in the same order, with
/// any loose hits between and after them.
fn same_objects(a: &[Moment], b: &[Moment]) -> bool {
    let same = |(a, b): (&Moment, &Moment)| Arc::ptr_eq(&a.0, &b.0) || a.place == b.place && (a.place == Place::NoObject || a.time == b.time);
    let shared = a.len().min(b.len());
    a.iter().zip(b).all(same) && a[shared..].iter().chain(&b[shared..]).all(|moment| moment.place == Place::NoObject)
}

fn clear(moment: &mut Moment) {
    moment.hits.clear();
    moment.hit_volumes.clear();
    moment.hit_colors.clear();
    moment.strikes.clear();
}

/// `incoming` with the edits of `old`, the same slider before.
fn moved_body(mut old: SliderBody, incoming: &SliderBody) -> SliderBody {
    if !old.is_changed() {
        old.object = incoming.object;
        // Nothing else changed: keep it, a copy is slower.
        return if old == *incoming { old } else { incoming.clone() };
    }
    let mut next = incoming.clone();
    if old.set_changed()
        && let Some(set) = old.set()
    {
        next.slide = with_set(&next.slide, set);
        next.set_tick_bank(set);
    }
    if old.volume_changed() {
        next.volume = old.volume;
    }
    if old.whistle_changed() {
        next.whistle = old.whistle;
    }
    if old.whistle_set_changed() {
        next.whistle_set = old.whistle_set;
        next.whistle_lane = old.whistle_lane;
    }
    next
}

/// The lanes the slider plays.
fn body_lanes(body: &SliderBody) -> impl Iterator<Item = SampleIdentity> + '_ {
    let whistle = body.whistle.then_some(&body.whistle_lane);
    std::iter::once(&body.slide).chain(body.tick_events().map(|(_, lane, _)| lane)).chain(whistle).cloned()
}

impl Hitsounds {
    /// Reanchors `self`'s moments, baselines, lanes, and slider bodies to `incoming` (a freshly
    /// decompiled on-disk `.osu`).
    ///
    /// - Existing object-backed moments are matched 1-to-1 (in order) to `incoming` by
    ///   `(PlaceKind, time_ms)` within `±1.0 ms`, remapping their [`ObjectId`] and updating their
    ///   baseline to `incoming` while preserving unsaved local hits.
    /// - Object-backed moments whose object no longer exists in `incoming` become
    ///   [`Place::NoObject`] with `baseline = None`, preserving any unsaved hits as orphaned hits.
    /// - New object-backed moments in `incoming` are appended at the end so all existing
    ///   [`MomentId`] indices (including sound-set placements) stay valid.
    /// - Slider bodies adopt `incoming`'s [`ObjectId`], geometry, ticks, and decompiled baseline
    ///   while preserving any local unsaved slider-body edits.
    ///
    /// For many states of one map, use one [`Reanchor`].
    pub fn reanchor_to_disk(&mut self, incoming: &Hitsounds) -> ReanchorReport {
        Reanchor::new(incoming).apply(self)
    }

    /// Adopts external hits and volumes on `id` and refreshes its decoded baseline (for
    /// object-backed moments) so the moment reflects the on-disk state without appearing dirty.
    pub fn apply_external_moment_hits(&mut self, id: MomentId, default_volume: i32, hits: impl IntoIterator<Item = (SampleIdentity, i32)>) {
        self.set_moment_state(id, default_volume, hits);
        if self.moments[id.0].place != Place::NoObject {
            self.moments[id.0].remember_baseline();
        }
    }

    /// Counts `id` as changed where it differs from `saved`, the same moment as the difficulty has
    /// it. A moment put back to what the mapper drew ([`Self::restore_moment_hits`]) does not.
    pub fn compare_with(&mut self, id: MomentId, saved: &Moment) {
        self.moments[id.0].baseline = saved.baseline.clone();
    }

    /// Clears all hits, per-hit volumes/colors, and baseline on `id` (used when an unmodified
    /// object was deleted externally, keeping its [`MomentId`] slot inert and clean).
    pub fn clear_moment_hits(&mut self, id: MomentId) {
        let moment = &mut self.moments[id.0];
        moment.hits.clear();
        moment.hit_volumes.clear();
        moment.hit_colors.clear();
        moment.baseline = None;
    }

    /// Finds the closest moment matching `kind` within `tolerance_ms` of `time_ms`.
    pub fn find_moment_by_time_and_kind(&self, time_ms: f64, kind: PlaceKind, tolerance_ms: f64) -> Option<MomentId> {
        self.moments
            .iter()
            .enumerate()
            .filter(|(_, m)| place_kind(m.place) == kind)
            .filter_map(|(idx, m)| {
                let delta = (m.time.ms() - time_ms).abs();
                (delta <= tolerance_ms).then_some((idx, delta))
            })
            .min_by(|(ia, da), (ib, db)| da.total_cmp(db).then_with(|| ia.cmp(ib)))
            .map(|(idx, _)| MomentId(idx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Decompiled, Placement, compile, decompile};
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_osu_format::OsuFile;

    fn make_file(objects: &str) -> OsuFile {
        let raw = format!(
            "osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n{objects}"
        );
        OsuFile::read(raw.into_bytes()).file
    }

    fn dec(file: &OsuFile) -> Hitsounds {
        match decompile(file, &[], &|| false, &mut |_, _| {}) {
            Decompiled::Done(h) => h,
            other => panic!("unexpected decompile outcome: {other:?}"),
        }
    }

    fn hit(set: SampleSet, sound: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
    }

    fn old_match(source: &[Moment], target: &[Moment]) -> Vec<Option<usize>> {
        let mut used = vec![false; target.len()];
        let mut matches = Vec::new();
        for moment in source {
            let kind = place_kind(moment.place);
            let best = target
                .iter()
                .enumerate()
                .filter(|(index, other)| kind != PlaceKind::NoObject && !used[*index] && place_kind(other.place) == kind)
                .map(|(index, other)| (index, (other.time.ms() - moment.time.ms()).abs()))
                .filter(|(_, delta)| *delta <= REANCHOR_TIME_TOLERANCE_MS)
                .min_by(|(ia, da), (ib, db)| da.total_cmp(db).then_with(|| ia.cmp(ib)))
                .map(|(index, _)| index);
            if let Some(index) = best {
                used[index] = true;
            }
            matches.push(best);
        }
        matches
    }

    fn circles(times: &[f64]) -> Vec<Moment> {
        let id = match dec(&make_file("256,192,1000,1,0,0:0:0:0:\r\n")).moments()[0].place() {
            Place::Circle(id) => id,
            other => panic!("expected circle, got {other:?}"),
        };
        times.iter().map(|time| Moment::decoded(SongTime::from_ms(*time), Place::Circle(id), 70, BTreeSet::new())).collect()
    }

    #[test]
    fn the_matcher_finds_the_same_pairs_as_the_loop_it_replaces() {
        // Repeatable numbers: a plain linear congruential generator.
        let mut seed = 7_u64;
        let mut next = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % below
        };
        for _ in 0..200 {
            let mut map = |spread: u64| {
                let mut objects = String::new();
                for _ in 0..40 {
                    let time = 1000 + next(spread);
                    match next(4) {
                        0 => objects.push_str(&format!("100,192,{time},2,0,L|240:192,2,70\r\n")),
                        1 => objects.push_str(&format!("256,192,{time},12,0,{},0:0:0:0:\r\n", time + 40)),
                        _ => objects.push_str(&format!("256,192,{time},1,0,0:0:0:0:\r\n")),
                    }
                }
                dec(&make_file(&objects))
            };
            let (mut a, b) = (map(60), map(60));
            a.add_moment(SongTime::from_ms(1010.), 70);
            assert_eq!(match_moments(a.moments(), b.moments()), old_match(a.moments(), b.moments()));
        }
        // Between two milliseconds, right at the tolerance, and times that are no number.
        let a = circles(&[1000., 1000.4, 1001.2, 2000., 3000., f64::NAN, 4000.]);
        let b = circles(&[1001., 999.5, 1000.5, 2001., 3001.0000001, f64::NAN, 3999., 4001.]);
        assert_eq!(match_moments(&a, &b), old_match(&a, &b));
    }

    #[test]
    fn a_moment_is_found_once_and_of_two_equally_near_the_first_wins() {
        assert_eq!(match_moments(&circles(&[1000., 1000., 1000.]), &circles(&[1001., 999.])), [Some(0), Some(1), None]);
        let except = BTreeSet::from([0]);
        assert_eq!(match_moments_except(&circles(&[1000.]), &circles(&[1000., 1001.]), &except), [Some(1)]);
    }

    /// One [`Reanchor`] takes over what two states share, and gives what a new one gives.
    #[test]
    fn many_states_move_like_each_one_alone() {
        let objects = "256,192,1000,1,0,0:0:0:0:\r\n100,192,2000,2,0,L|240:192,1,140\r\n256,192,3000,1,0,0:0:0:0:\r\n";
        let clap = hit(SampleSet::Normal, Hitsound::Clap);
        let mut states = vec![dec(&make_file(objects))];
        let mut step = |edit: &dyn Fn(&mut Hitsounds)| {
            let mut next = states.last().unwrap().clone();
            edit(&mut next);
            states.push(next);
        };
        step(&|h| h.add_hit(MomentId(0), clap.clone()));
        step(&|h| h.set_body_set(0, SampleSet::Drum));
        step(&|h| {
            let id = h.add_moment(SongTime::from_ms(1500.), 70);
            h.add_hit(id, clap.clone());
        });
        step(&|h| h.set_body_whistle(0, true));
        step(&|h| h.set_volume(MomentId(3), 40));
        let incoming = dec(&make_file(&format!("256,192,500,1,0,0:0:0:0:\r\n{}", objects.replace("3000,1,0", "3500,1,2"))));
        let mut together = Reanchor::new(&incoming);
        for state in &states {
            let (mut one, mut alone) = (state.clone(), state.clone());
            assert_eq!(together.apply(&mut one), alone.reanchor_to_disk(&incoming));
            assert_eq!(one, alone);
            assert_eq!(one.moments().len(), state.moments().len() + 2, "500 and 3500 are new");
        }
        let (mut first, mut second) = (states[0].clone(), states[1].clone());
        together.apply(&mut first);
        together.apply(&mut second);
        assert!(!first.moment(MomentId(0)).shares_allocation(second.moment(MomentId(0))), "another hit");
        assert!(first.moment(MomentId(1)).shares_allocation(second.moment(MomentId(1))), "the same hit is kept once");
    }

    /// A map with the circles 1000 and 3000, where the one at 3000 was made for loose hits.
    fn on_own_circle(times: &[f64], step: i64) -> Hitsounds {
        let clap = hit(SampleSet::Normal, Hitsound::Clap);
        let mut hits = dec(&make_file("100,192,1000,1,0,0:0:0:0:\r\n"));
        for time in times {
            let id = hits.add_moment(SongTime::from_ms(*time), 70);
            hits.add_hit(id, clap.clone());
        }
        let file = make_file(&format!("100,192,1000,1,0,0:0:0:0:\r\n256,192,{},1,8,0:0:0:0:\r\n", 3000 + step));
        let incoming = dec(&file);
        let own = BTreeMap::from([(3000, OwnCircle { moment: 1, step, stands_for: None })]);
        Reanchor::new(&incoming).with_own_circles(&file, own).apply(&mut hits);
        hits
    }

    #[test]
    fn one_loose_hit_goes_onto_the_circle_that_was_made_for_it() {
        for step in [0, 10] {
            let hits = on_own_circle(&[3000.25], step);
            assert_eq!(hits.moments().len(), 2, "no second circle");
            assert!(matches!(hits.moments()[1].place(), Place::Circle(_)));
            assert_eq!(hits.moments()[1].time().ms(), 3000.25 + step as f64);
            assert_eq!(hits.moments()[1].hits().collect::<Vec<_>>(), [&hit(SampleSet::Normal, Hitsound::Clap)]);
        }
    }

    #[test]
    fn an_own_circle_without_one_loose_hit_is_there_without_hits() {
        let cases: [&[f64]; 2] = [&[], &[3000., 3000.25]];
        for times in cases {
            let hits = on_own_circle(times, 0);
            assert_eq!(hits.moments().len(), 2 + times.len());
            let circle = hits.moments().last().unwrap();
            assert!(matches!(circle.place(), Place::Circle(_)) && circle.hits().next().is_none() && circle.is_changed());
            let loose: Vec<_> = hits.moments().iter().filter(|m| m.place() == Place::NoObject).map(|m| m.time().ms()).collect();
            assert_eq!(loose, times);
        }
    }

    #[test]
    fn saved_hits_go_with_their_object_and_unsaved_ones_stay() {
        let saved = dec(&make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n"));
        let mut hits = saved.clone();
        hits.add_hit(MomentId(1), hit(SampleSet::Normal, Hitsound::Clap));
        let incoming = dec(&make_file("256,192,1010,1,0,0:0:0:0:\r\n256,192,2010,1,0,0:0:0:0:\r\n"));
        // The step before the last Save: neither hit is as saved.
        let mut older = saved.clone();
        older.set_volume(MomentId(0), 30);
        older.set_volume(MomentId(1), 30);
        let staying = HashSet::from([hits.moment(MomentId(1)).place()]);
        let mut reanchor = Reanchor::new(&incoming).dropping(&saved, staying);
        reanchor.apply(&mut hits);
        reanchor.apply(&mut older);
        assert!(hits.moments()[..2].iter().all(|m| m.place() == Place::NoObject));
        assert_eq!(hits.moments().iter().map(|m| m.hits().count()).collect::<Vec<_>>(), [0, 2, 1, 1]);
        assert_eq!(older.moments().iter().map(|m| m.hits().count()).collect::<Vec<_>>(), [0, 1, 1, 1]);
    }

    /// Prints how long a merge of a big map takes with a full Undo list. Run it by hand, in release.
    #[test]
    #[ignore = "measures time"]
    fn time_of_5000_objects_with_256_undo_steps() {
        for sliders in [false, true] {
            let object = |n: usize| match sliders && n.is_multiple_of(2) {
                true => format!("100,192,{},2,0,L|240:192,1,35\r\n", 1000 + n * 200),
                false => format!("256,192,{},1,0,0:0:0:0:\r\n", 1000 + n * 200),
            };
            let objects: String = (0..5000).map(object).collect();
            let base = dec(&make_file(&objects));
            let clap = hit(SampleSet::Normal, Hitsound::Clap);
            let mut states = vec![base];
            for n in 0..256 {
                let mut next = states[n].clone();
                next.add_hit(MomentId(n * 7), clap.clone());
                states.push(next);
            }
            let incoming = dec(&make_file(&format!("256,192,500,1,0,0:0:0:0:\r\n{objects}")));
            let start = std::time::Instant::now();
            let mut reanchor = Reanchor::new(&incoming);
            for state in &mut states {
                reanchor.apply(state);
            }
            println!("5000 objects, sliders: {sliders}, 257 states: {:?}", start.elapsed());
        }
    }

    #[test]
    fn reanchor_remaps_object_ids_after_insertion_and_preserves_unsaved_hits() {
        let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
        let mut local = dec(&base_file);
        let clap = hit(SampleSet::Normal, Hitsound::Clap);
        // Unsaved local edit on the 2000 ms circle (MomentId 1).
        local.add_hit(MomentId(1), clap.clone());
        let old_id_2000 = match local.moment(MomentId(1)).place() {
            Place::Circle(id) => id,
            other => panic!("expected circle, got {other:?}"),
        };

        // Insert a brand-new circle at 500 ms BEFORE both existing circles, shifting LineIds!
        let incoming_file = make_file("256,192,500,1,0,0:0:0:0:\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
        let incoming = dec(&incoming_file);
        let expected_id_2000 = match incoming.moments()[2].place() {
            Place::Circle(id) => id,
            other => panic!("expected circle, got {other:?}"),
        };
        assert_ne!(old_id_2000, expected_id_2000, "inserted line must shift ObjectId");

        let report = local.reanchor_to_disk(&incoming);
        assert_eq!(report.remapped_moments, 2);
        assert_eq!(report.added_moments, 1);
        assert_eq!(report.orphaned_moments, 0);

        // MomentId(1) keeps its index, gets the new ObjectId, and preserves the unsaved clap!
        assert_eq!(local.moment(MomentId(1)).place(), Place::Circle(expected_id_2000));
        assert!(local.moment(MomentId(1)).has_hit(&clap));
        assert!(local.moment(MomentId(1)).is_changed());

        // Compiling the reanchored Hitsounds onto `incoming_file` succeeds with zero LineRefused!
        let compiled = compile(&incoming_file, &local, Placement::GreenLines, &|| false, &mut |_, _| {});
        let crate::Compiled::Done { file: out_file, problems } = compiled else {
            panic!("compile cancelled");
        };
        assert!(problems.is_empty(), "expected clean compile after reanchor, got {problems:?}");
        let round_trip = dec(&out_file);
        assert!(round_trip.moments()[2].has_hit(&clap));
    }

    /// A line that osu! adds shifts every object id by one. Each hit still plays from its own side.
    #[test]
    fn reanchor_keeps_each_hit_on_the_side_of_its_object() {
        let objects = "0,192,1000,1,0,0:0:0:0:\r\n512,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n";
        let mut local = dec(&make_file(objects));
        let sides = |hits: &Hitsounds| {
            let cues = crate::cue_list(hits, &[], &[]);
            cues.iter().map(|cue| (cue.time().ms(), cue.sides())).collect::<Vec<_>>()
        };
        let expected = [(1000.0, [1.0, 0.6]), (2000.0, [0.6, 1.0]), (3000.0, [1.0, 1.0])];
        assert_eq!(sides(&local), expected);
        local.reanchor_to_disk(&dec(&make_file(&format!("256,192,500,1,0,0:0:0:0:\r\n{objects}"))));
        assert_eq!(sides(&local)[1..], expected);
    }

    #[test]
    fn reanchor_converts_deleted_object_to_no_object_and_preserves_unsaved_hits() {
        let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
        let mut local = dec(&base_file);
        let whistle = hit(SampleSet::Soft, Hitsound::Whistle);
        local.add_hit(MomentId(1), whistle.clone());

        // Attach a sound-set placement on MomentId(0) to prove MomentId indices stay valid.
        let pid = local.place_sound_set(MomentId(0), "set-a", "digest-1", 80, &[("m1".into(), hit(SampleSet::Normal, Hitsound::Finish), 80)]);
        assert!(pid.is_some());

        // Delete the 2000 ms circle on disk.
        let incoming_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n");
        let incoming = dec(&incoming_file);

        let report = local.reanchor_to_disk(&incoming);
        assert_eq!(report.remapped_moments, 1);
        assert_eq!(report.orphaned_moments, 1);
        assert_eq!(local.moment(MomentId(1)).place(), Place::NoObject);
        assert!(local.moment(MomentId(1)).has_hit(&whistle));
        assert!(local.moment(MomentId(1)).is_changed());
        assert_eq!(local.placements().len(), 1);
        assert_eq!(local.placements()[0].moment, MomentId(0));
    }

    #[test]
    fn reanchor_remaps_slider_body_and_preserves_unsaved_body_edits() {
        let base_file = make_file("100,192,1000,2,0,L|240:192,1,140\r\n");
        let mut local = dec(&base_file);
        assert_eq!(local.bodies().len(), 1);
        local.set_body_set(0, SampleSet::Drum);
        local.set_body_whistle(0, true);
        assert!(local.bodies()[0].is_changed());

        // Insert a circle before the slider so the slider's ObjectId shifts.
        let incoming_file = make_file("256,192,500,1,0,0:0:0:0:\r\n100,192,1000,2,0,L|240:192,1,140\r\n");
        let incoming = dec(&incoming_file);
        let new_slider_obj = incoming.bodies()[0].object();
        assert_ne!(local.bodies()[0].object(), new_slider_obj);

        let report = local.reanchor_to_disk(&incoming);
        assert_eq!(report.remapped_bodies, 1);
        assert_eq!(local.bodies().len(), 1);
        assert_eq!(local.bodies()[0].object(), new_slider_obj);
        assert_eq!(local.bodies()[0].set(), Some(SampleSet::Drum));
        assert!(local.bodies()[0].whistle());
        assert!(local.bodies()[0].is_changed());
    }
}
