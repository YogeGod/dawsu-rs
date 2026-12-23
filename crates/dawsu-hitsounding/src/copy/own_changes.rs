//! Your changes stay (owner, 2026-12-23): Export keeps what the mapper changed in a target since the
//! last Export, whatever program changed it, and copies everything else.
//!
//! Three versions decide: the target as the last Export wrote it, the target now, and the new hits.
//! A kept change is part of the file that Export writes, so the next Export cannot see it by comparing
//! files. That is why the list goes from one Export to the next ([`OwnChanges::entries`]).

use super::{CopyMode, CopyOptions, retarget, state_at};
use crate::decompile::{Decompiled, decompile};
use crate::lazer::control_points::{CONTROL_POINT_LENIENCY, ControlPoints, offset_for};
use crate::model::{BodyState, Hitsounds, Moment, ObjectId, Place, SliderBody};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_osu_format::{ObjectKind, OsuFile};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The parts of one object that are the mapper's own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Parts(u8);

impl Parts {
    pub const NORMAL: Parts = Parts(1);
    pub const WHISTLE: Parts = Parts(2);
    pub const FINISH: Parts = Parts(4);
    pub const CLAP: Parts = Parts(8);
    pub const VOLUME: Parts = Parts(16);
    /// The set and whistle of the slide, of the slider that starts here.
    pub const BODY_SOUNDS: Parts = Parts(32);
    pub const BODY_VOLUME: Parts = Parts(64);
    const SOUNDS: [(Hitsound, Parts); 4] =
        [(Hitsound::Normal, Self::NORMAL), (Hitsound::Whistle, Self::WHISTLE), (Hitsound::Finish, Self::FINISH), (Hitsound::Clap, Self::CLAP)];
    const ALL_SOUNDS: Parts = Parts(15);
    /// Everything a hit plays, without the slide.
    const HIT: Parts = Parts(31);

    pub fn bits(self) -> u8 {
        self.0
    }
    /// `None` for bits this version does not know.
    pub fn from_bits(bits: u8) -> Option<Parts> {
        (bits & !127 == 0).then_some(Parts(bits))
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn has(self, other: Parts) -> bool {
        self.0 & other.0 != 0
    }
    fn and(self, other: Parts) -> Parts {
        Parts(self.0 & other.0)
    }
    fn with(self, other: Parts) -> Parts {
        Parts(self.0 | other.0)
    }
    fn without(self, other: Parts) -> Parts {
        Parts(self.0 & !other.0)
    }
    fn of(lane: &SampleIdentity) -> Option<Parts> {
        let SampleIdentity::Standard { sound: Sound::Hit(role), .. } = lane else { return None };
        Self::SOUNDS.iter().find(|(sound, _)| sound == role).map(|(_, part)| *part)
    }
}

/// An object by its number in the file, and the part of the slider: 0 for a circle, a spinner's end
/// and a slider's start. Export adds lines to a file but no objects, so the number stays.
pub type Spot = (usize, usize);

/// A hit by the time its object starts, in ms, and the part of the slider. For a choice of the mapper,
/// which outlives a change of the file.
pub type Key = (i64, usize);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Change {
    parts: Parts,
    /// The parts that changed since the last Export; the others come from the Exports before it.
    fresh: Parts,
    /// A new object: it keeps its own sounds only where no hit lands on it.
    new: bool,
}

/// What the mapper changed in one difficulty since the last Export.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnChanges(BTreeMap<Spot, Change>);

/// One hit that Export leaves different from the open difficulty, to show.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptChange {
    pub key: Key,
    pub time: SongTime,
    pub place: Place,
    /// What the object plays now.
    pub lanes: Vec<SampleIdentity>,
    /// It keeps all its sounds, because one object cannot play the mapper's and the new ones together.
    pub whole: bool,
}

/// A difficulty read for comparing.
struct Read {
    hits: Hitsounds,
    objects: Vec<Object>,
    lines: ControlPoints,
}

struct Object {
    time: f64,
    kind: std::mem::Discriminant<ObjectKind>,
    at: (f32, f32),
    /// The part of its line that makes its sounds.
    sounds: String,
}

impl Read {
    fn new(file: &OsuFile, folder_files: &[String], cancel: &dyn Fn() -> bool) -> Option<Read> {
        let Decompiled::Done(hits) = decompile(file, folder_files, cancel, &mut |_, _| {}) else { return None };
        let offset = offset_for(file.format_version());
        let objects = file.hit_objects().into_iter().map(|object| {
            let line = file.line_text(object.line()).unwrap_or_default();
            // The curve, the slides and the length of a slider, and the end of a spinner, make no sound.
            let shape = match object.kind() {
                ObjectKind::Slider(_) => 5..8,
                ObjectKind::Circle => 5..5,
                _ => 5..6,
            };
            let fields = line.split(',').enumerate().filter(|(i, _)| *i >= 4 && !shape.contains(i));
            Object {
                time: object.time() + offset,
                kind: std::mem::discriminant(object.kind()),
                at: (object.x(), object.y()),
                sounds: fields.map(|(_, field)| field.trim()).collect::<Vec<_>>().join(","),
            }
        });
        Some(Read { hits, objects: objects.collect(), lines: ControlPoints::from_file(file) })
    }

    fn moments(&self, numbers: &HashMap<ObjectId, usize>) -> BTreeMap<Spot, &Moment> {
        self.hits.moments().iter().filter_map(|moment| Some((spot(numbers, moment.place())?, moment))).collect()
    }

    fn bodies(&self, numbers: &HashMap<ObjectId, usize>) -> HashMap<usize, &SliderBody> {
        self.hits.bodies().iter().filter_map(|body| Some((*numbers.get(&body.object())?, body))).collect()
    }
}

fn starts(file: &OsuFile) -> Vec<i64> {
    let offset = offset_for(file.format_version());
    file.hit_objects().iter().map(|object| (object.time() + offset).round() as i64).collect()
}

fn numbers(file: &OsuFile) -> HashMap<ObjectId, usize> {
    file.hit_objects().iter().enumerate().map(|(number, object)| (ObjectId(object.line()), number)).collect()
}

fn spot(numbers: &HashMap<ObjectId, usize>, place: Place) -> Option<Spot> {
    let (object, node) = match place {
        Place::Circle(object) | Place::SpinnerEnd(object) => (object, 0),
        Place::SliderNode { object, node } => (object, node),
        Place::NoObject => return None,
    };
    Some((*numbers.get(&object)?, node))
}

/// Which object of `last` each object of `now` was. An object without a partner is new.
fn pairs(last: &[Object], now: &[Object]) -> BTreeMap<usize, usize> {
    let mut paired = pairs_at(last, now, 0.0);
    if paired.len() * 2 < last.len().min(now.len()) {
        // Most objects moved: a new offset moves them all by the same time.
        let mut votes: HashMap<i64, usize> = HashMap::new();
        for new in now.iter().step_by(now.len().div_ceil(200)) {
            for old in last {
                *votes.entry((new.time - old.time).round() as i64).or_default() += 1;
            }
        }
        if let Some((shift, _)) = votes.into_iter().max_by_key(|(shift, votes)| (*votes, -shift.abs())) {
            let moved = pairs_at(last, now, shift as f64);
            if moved.len() > paired.len() {
                paired = moved;
            }
        }
    }
    // An object that moved in time alone keeps its place on the screen, between the same neighbours.
    let mut taken: BTreeSet<usize> = paired.values().copied().collect();
    let (mut before, mut open) = (None, Vec::new());
    for number in 0..now.len() {
        match paired.get(&number) {
            Some(old) => before = Some(*old),
            None => open.push((number, before.map_or(0, |old| old + 1))),
        }
    }
    for (number, from) in open {
        let same = |old: &Object| old.kind == now[number].kind && old.at == now[number].at;
        if let Some(old) = (from..last.len()).take_while(|old| !taken.contains(old)).find(|old| same(&last[*old])) {
            taken.insert(old);
            paired.insert(number, old);
        }
    }
    paired
}

/// The objects at the same time, `shift` later, and of the same kind. Of several at one time, the one
/// at the same place on the screen comes first.
fn pairs_at(last: &[Object], now: &[Object], shift: f64) -> BTreeMap<usize, usize> {
    let mut at: HashMap<i64, Vec<usize>> = HashMap::new();
    for (number, object) in last.iter().enumerate() {
        at.entry((object.time + shift).round() as i64).or_default().push(number);
    }
    let mut paired = BTreeMap::new();
    let mut taken = BTreeSet::new();
    for same_place in [true, false] {
        for (number, object) in now.iter().enumerate() {
            if paired.contains_key(&number) {
                continue;
            }
            let ms = object.time.round() as i64;
            let mut found = [ms, ms - 1, ms + 1].into_iter().filter_map(|ms| at.get(&ms)).flatten().copied();
            let fits = |old: &usize| !taken.contains(old) && last[*old].kind == object.kind && (!same_place || last[*old].at == object.at);
            if let Some(old) = found.find(fits) {
                taken.insert(old);
                paired.insert(number, old);
            }
        }
    }
    paired
}

fn plays(moment: &Moment, part: Parts) -> BTreeSet<&SampleIdentity> {
    moment.hits().filter(|lane| Parts::of(lane) == Some(part)).collect()
}

fn named_files(moment: &Moment) -> BTreeSet<&SampleIdentity> {
    moment.hits().filter(|lane| Parts::of(lane).is_none()).collect()
}

/// The sounds a mapper put on a hit: a whistle, finish, clap or sound file.
fn own_sounds(moment: &Moment) -> Parts {
    if !named_files(moment).is_empty() {
        return Parts::HIT;
    }
    moment.hits().filter_map(Parts::of).fold(Parts::default(), Parts::with).without(Parts::NORMAL)
}

fn changed_hit(old: &Moment, new: &Moment) -> Parts {
    if named_files(old) != named_files(new) {
        return Parts::HIT;
    }
    let sounds = Parts::SOUNDS.into_iter().map(|(_, part)| part).filter(|part| plays(old, *part) != plays(new, *part));
    let parts = sounds.fold(Parts::default(), Parts::with);
    if old.volume() == new.volume() { parts } else { parts.with(Parts::VOLUME) }
}

fn sounds_of(state: &BodyState) -> (Option<SampleSet>, bool, Option<SampleSet>, &SampleIdentity) {
    (state.set, state.whistle, state.whistle_set, &state.whistle_lane)
}

fn changed_body(old: &SliderBody, new: &SliderBody) -> Parts {
    let (old, new) = (old.state(), new.state());
    let parts = if sounds_of(&old) == sounds_of(&new) { Parts::default() } else { Parts::BODY_SOUNDS };
    if old.volume == new.volume { parts } else { parts.with(Parts::BODY_VOLUME) }
}

impl OwnChanges {
    /// What differs in `now` from `last`, with the changes `carried` from the Exports before, which
    /// name their objects by their number in `last`. `None` when cancelled or not a readable mode.
    pub fn since(last: &OsuFile, carried: &OwnChanges, now: &OsuFile, folder_files: &[String], cancel: &dyn Fn() -> bool) -> Option<OwnChanges> {
        if last.to_bytes() == now.to_bytes() {
            return Some(carried.clone());
        }
        let (old_numbers, new_numbers) = (numbers(last), numbers(now));
        let (last, now) = (Read::new(last, folder_files, cancel)?, Read::new(now, folder_files, cancel)?);
        let (before, after) = (last.moments(&old_numbers), now.moments(&new_numbers));
        let (bodies_before, bodies_after) = (last.bodies(&old_numbers), now.bodies(&new_numbers));
        let paired = pairs(&last.objects, &now.objects);
        let mut found = BTreeMap::new();
        for (spot, new) in after {
            let was = paired.get(&spot.0).copied();
            let Some((was, old)) = was.and_then(|was| Some((was, *before.get(&(was, spot.1))?))) else {
                let parts = own_sounds(new);
                found.insert(spot, Change { parts, fresh: parts, new: true });
                continue;
            };
            let (was_object, object) = (&last.objects[was], &now.objects[spot.0]);
            // An object at another time plays under another line, which is not a change of its sounds.
            let only_moved = (was_object.time - object.time).abs() > 1.5 && was_object.sounds == object.sounds;
            let mut fresh = if only_moved { Parts::default() } else { changed_hit(old, new) };
            let mut kept = carried.0.get(&(was, spot.1)).map(|change| change.parts).unwrap_or_default();
            match (bodies_before.get(&was), bodies_after.get(&spot.0)) {
                (Some(old), Some(new)) if spot.1 == 0 => {
                    if !only_moved {
                        fresh = fresh.with(changed_body(old, new));
                    }
                }
                _ => kept = kept.and(Parts::HIT),
            }
            found.insert(spot, Change { parts: kept.with(fresh), fresh, new: false });
        }
        found.retain(|_, change| !change.parts.is_empty());
        Some(OwnChanges(found))
    }

    /// Every object of `now` that has hitsounds of its own: a whistle, finish, clap or sound file, or a
    /// sample number, volume or set that its timing line does not have. For the first Export into a
    /// difficulty whose hitsounds the mapper keeps.
    pub fn all_hitsounds(now: &OsuFile, folder_files: &[String], cancel: &dyn Fn() -> bool) -> Option<OwnChanges> {
        let objects = now.hit_objects();
        let numbers = numbers(now);
        let now = Read::new(now, folder_files, cancel)?;
        let mut found = BTreeMap::new();
        for (spot, moment) in now.moments(&numbers) {
            // As Copy reads it: 5 ms later, so a line just after the hit counts.
            let line = state_at(&now.lines, moment.time().ms() + CONTROL_POINT_LENIENCY);
            let differs = |own: i32, line: i32| own > 0 && own != line;
            let own_line = objects[spot.0]
                .hit_sample()
                .is_some_and(|sample| differs(sample.index, i32::try_from(line.index).unwrap_or(0)) || differs(sample.volume, line.volume));
            let own_set = plays(moment, Parts::NORMAL).into_iter().any(|lane| matches!(lane, SampleIdentity::Standard { set, .. } if *set != line.set));
            if own_line || own_set || !own_sounds(moment).is_empty() {
                found.insert(spot, Change { parts: Parts::HIT, ..Change::default() });
            }
        }
        for (object, _) in now.bodies(&numbers).into_iter().filter(|(_, body)| body.whistle()) {
            let change = found.entry((object, 0)).or_default();
            change.parts = change.parts.with(Parts::BODY_SOUNDS);
        }
        Some(OwnChanges(found))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// How many hits have a change.
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// To save them beside the file that Export writes.
    pub fn entries(&self) -> impl Iterator<Item = (Spot, Parts)> + '_ {
        self.0.iter().map(|(spot, change)| (*spot, change.parts))
    }
    pub fn from_entries(entries: impl IntoIterator<Item = (Spot, Parts)>) -> OwnChanges {
        let entries = entries.into_iter().filter(|(_, parts)| !parts.is_empty());
        OwnChanges(entries.map(|(spot, parts)| (spot, Change { parts, ..Change::default() })).collect())
    }
    /// Lets the export have the hits `keys` of the difficulty `now`.
    pub fn forget(&mut self, now: &OsuFile, keys: &BTreeSet<Key>) {
        let starts = starts(now);
        self.0.retain(|(object, node), _| starts.get(*object).is_none_or(|start| !keys.contains(&(*start, *node))));
    }
    /// Without the volumes, for a difficulty whose volumes a curve sets.
    pub fn without_volumes(mut self) -> OwnChanges {
        for change in self.0.values_mut() {
            change.parts = change.parts.without(Parts::VOLUME.with(Parts::BODY_VOLUME));
            change.fresh = change.fresh.and(change.parts);
        }
        self.0.retain(|_, change| !change.parts.is_empty());
        self
    }
}

/// The changes of one target while it is planned.
pub(super) struct Own {
    numbers: HashMap<ObjectId, usize>,
    starts: Vec<i64>,
    changes: BTreeMap<Spot, Change>,
    /// The hits that stay different from the open difficulty, and whether all their sounds stay.
    shown: BTreeMap<Spot, bool>,
}

/// What a hit with a change of the mapper plays.
pub(super) struct Merged {
    pub(super) lanes: Vec<SampleIdentity>,
    pub(super) volume: i32,
    /// All its sounds are the mapper's.
    pub(super) whole: bool,
}

impl Own {
    pub(super) fn new(options: &CopyOptions, index: usize, target: &OsuFile) -> Own {
        let own = options.own_changes.get(index).filter(|own| !own.is_empty() && options.copy_hitsounds && options.mode == CopyMode::OverwriteEverything);
        let (numbers, starts, changes) = own.map(|own| (numbers(target), starts(target), own.0.clone())).unwrap_or_default();
        Own { numbers, starts, changes, shown: BTreeMap::new() }
    }

    fn change(&self, place: Place) -> Change {
        spot(&self.numbers, place).and_then(|spot| self.changes.get(&spot)).copied().unwrap_or_default()
    }

    /// Whether the hit at `place` has a change of the mapper. `lands` tells whether a hit of the open
    /// difficulty lands on it, which a new object takes over.
    pub(super) fn has_hit(&mut self, place: Place, lands: bool) -> bool {
        let change = self.change(place);
        if change.new && lands {
            self.set(place, Change::default());
            return false;
        }
        change.parts.has(Parts::HIT)
    }

    /// Whether the hit at `place` keeps a change of the mapper, once it is planned.
    pub(super) fn keeps_hit(&self, place: Place) -> bool {
        self.change(place).parts.has(Parts::HIT)
    }

    fn set(&mut self, place: Place, change: Change) {
        let Some(spot) = spot(&self.numbers, place) else { return };
        if change.parts.is_empty() {
            self.changes.remove(&spot)
        } else {
            self.changes.insert(spot, change)
        };
    }

    /// Drops the changes since the last Export that made `place` play what the export wants too. A
    /// change from before stays: the open difficulty may only be on its way to something else.
    fn agree(&mut self, place: Place, equal: Parts) {
        let change = self.change(place);
        self.set(place, Change { parts: change.parts.without(change.fresh.and(equal)), ..change });
    }

    fn show(&mut self, place: Place, whole: bool) {
        if let Some(spot) = spot(&self.numbers, place) {
            *self.shown.entry(spot).or_default() |= whole;
        }
    }

    /// What the changed hit `now` plays when Export wants `planned` there: each part from its owner. All
    /// its sounds stay when one object cannot play that, so a sound never ends up in a mix as another.
    pub(super) fn merge(&mut self, now: &Moment, planned: &[(SampleIdentity, i32)], keep_volume: bool) -> Merged {
        let place = now.place();
        let parts = self.change(place).parts;
        let mut volumes: Vec<i32> = planned.iter().map(|(_, volume)| *volume).collect();
        volumes.dedup();
        let wanted = if let ([volume], false) = (&volumes[..], keep_volume) { *volume } else { now.volume() };
        let named = planned.iter().any(|(lane, _)| Parts::of(lane).is_none()) || !named_files(now).is_empty();
        let (mut lanes, mut mine_plays, mut equal) = (Vec::new(), false, Parts::default());
        for (_, part) in Parts::SOUNDS {
            let new: BTreeSet<_> = planned.iter().map(|(lane, _)| lane).filter(|lane| Parts::of(lane) == Some(part)).collect();
            let mine = plays(now, part);
            if mine == new {
                equal = equal.with(part);
            }
            if parts.has(part) {
                mine_plays |= !mine.is_empty();
                lanes.extend(mine.into_iter().cloned());
            } else {
                lanes.extend(new.into_iter().cloned());
            }
        }
        if now.volume() == wanted {
            equal = equal.with(Parts::VOLUME);
        }
        let new: BTreeSet<_> = planned.iter().map(|(lane, _)| lane).collect();
        let mut whole = named || volumes.len() != 1 || lanes.is_empty() || (mine_plays && !is_one_hit(&lanes));
        if !parts.has(Parts::ALL_SOUNDS) && !new.is_empty() {
            // Only the volume is the mapper's, which goes with every sound.
            (whole, lanes) = (false, new.iter().map(|lane| (*lane).clone()).collect());
        }
        if whole {
            lanes = now.hits().cloned().collect();
        }
        let own_volume = parts.has(Parts::VOLUME);
        let volume = if own_volume { now.volume() } else { wanted };
        if volume != wanted || (own_volume && volumes.len() > 1) || lanes.iter().collect::<BTreeSet<_>>() != new {
            self.show(place, whole);
        }
        self.agree(place, equal);
        Merged { lanes, volume, whole }
    }

    /// Puts the mapper's slider bodies back after the copy.
    pub(super) fn keep_bodies(&mut self, to: &mut Hitsounds) {
        for index in 0..to.bodies().len() {
            let place = Place::SliderNode { object: to.bodies()[index].object(), node: 0 };
            let parts = self.change(place).parts;
            if !parts.has(Parts::BODY_SOUNDS.with(Parts::BODY_VOLUME)) {
                continue;
            }
            let (new, mine) = (to.bodies()[index].state(), to.bodies()[index].decompiled_state());
            let equal = if sounds_of(&new) == sounds_of(&mine) { Parts::BODY_SOUNDS } else { Parts::default() };
            let equal = if new.volume == mine.volume { equal.with(Parts::BODY_VOLUME) } else { equal };
            let sounds = if parts.has(Parts::BODY_SOUNDS) { &mine } else { &new };
            let volume = if parts.has(Parts::BODY_VOLUME) { mine.volume } else { new.volume };
            let kept = BodyState { volume, ..sounds.clone() };
            if kept != new {
                to.set_body_state(index, kept);
                self.show(place, false);
            }
            self.agree(place, equal);
        }
    }

    /// The changes for the next Export, and the hits to show. `before` holds the target's hits.
    pub(super) fn finish(self, before: &[Moment]) -> (OwnChanges, Vec<KeptChange>) {
        let shown = before.iter().filter_map(|moment| {
            let spot = spot(&self.numbers, moment.place())?;
            let whole = *self.shown.get(&spot)?;
            Some(KeptChange { key: (self.starts[spot.0], spot.1), time: moment.time(), place: moment.place(), lanes: moment.hits().cloned().collect(), whole })
        });
        let mut shown: Vec<_> = shown.collect();
        shown.sort_by(|a, b| a.time.ms().total_cmp(&b.time.ms()));
        (OwnChanges::from_entries(OwnChanges(self.changes).entries()), shown)
    }
}

/// Whether one object plays `lanes` without a mix: one hitnormal, one set for the other sounds, and one
/// sample number for all.
fn is_one_hit(lanes: &[SampleIdentity]) -> bool {
    let (mut normals, mut sets, mut indexes) = (0, BTreeSet::new(), BTreeSet::new());
    for lane in lanes {
        let SampleIdentity::Standard { set, sound, index } = lane else { return false };
        indexes.insert(index);
        if *sound == Sound::Hit(Hitsound::Normal) {
            normals += 1;
        } else {
            sets.insert(set);
        }
    }
    normals == 1 && sets.len() <= 1 && indexes.len() == 1
}

/// The sounds of `sources` as they land on a target whose timing line gives `set` and `index`.
pub(super) fn layers<'a>(sources: impl Iterator<Item = &'a Moment>, options: &CopyOptions, (set, index): (SampleSet, u32)) -> Vec<(SampleIdentity, i32)> {
    let mut layers = Vec::new();
    for moment in sources {
        let own: Vec<SampleIdentity> = moment.hits().cloned().collect();
        let volumes: Vec<i32> = own.iter().map(|lane| moment.hit_volume(lane)).collect();
        for layer in if options.copy_sample_sets { own } else { retarget(&own, set, index) }.into_iter().zip(volumes) {
            if !layers.contains(&layer) {
                layers.push(layer);
            }
        }
    }
    layers
}
