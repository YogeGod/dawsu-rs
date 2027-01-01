//! Your changes stay (owner, 2026-12-23): Export keeps what the mapper changed in a target since the
//! last Export, whatever program changed it, and copies everything else.
//!
//! Three versions decide: the target as the last Export wrote it, the target now, and the new hits.
//! A kept change is part of the file that Export writes, so the next Export cannot see it by comparing
//! files. That is why the list goes from one Export to the next ([`OwnChanges::entries`]).

mod alike;
mod landed;
mod one_map;
mod range;

pub use alike::alike;

use super::{CopyOptions, retarget, state_at};
use crate::compile::{ProblemKind, SaveProblem};
use crate::decompile::{Decompiled, decompile, lane_of};
use crate::lazer::control_points::{CONTROL_POINT_LENIENCY, ControlPoints, offset_for};
use crate::lazer::samples::LegacySample;
use crate::model::{BodyState, Hitsounds, Moment, ObjectId, Place, SliderBody};
use crate::rules::{part_samples, played_volume};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_osu_format::{HitObject, HitSample, ObjectKind, OsuFile};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

/// The parts of one object that are the mapper's own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Parts(u8);

impl Parts {
    /// The hitnormal, or the sound file that plays instead of it.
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
    /// Everything a hit plays, without the slide.
    const HIT: Parts = Parts(31);
    /// Whistle, finish and clap.
    const ADDITIONS: Parts = Parts(14);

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
    /// A sound file plays in the place of the hitnormal.
    fn of(lane: &SampleIdentity) -> Parts {
        let SampleIdentity::Standard { sound: Sound::Hit(role), .. } = lane else { return Self::NORMAL };
        Self::SOUNDS.iter().find(|(sound, _)| sound == role).map_or(Self::NORMAL, |(_, part)| *part)
    }
}

/// An object by its number in the file, and the part of the slider: 0 for a circle, a spinner's end
/// and a slider's start. Export adds lines to a file but no objects, so the number stays.
pub type Spot = (usize, usize);

/// A hit by the time its object starts, in ms, which of the objects at that time it is, and the part of
/// the slider. For a choice of the mapper, which outlives a change of the file.
pub type Key = (i64, usize, usize);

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
    /// It stays as it is, because one object cannot play the mapper's and the new sounds together.
    pub whole: bool,
}

/// A new object on which a hit of the open difficulty lands.
#[derive(Debug, Clone, PartialEq)]
pub struct GaveWay {
    pub time: SongTime,
    /// A sound of the object is gone, which is worth telling.
    pub lost: bool,
    place: Place,
    spot: Spot,
    parts: Parts,
}

impl GaveWay {
    /// The number of the object in the file.
    pub fn object(&self) -> usize {
        self.spot.0
    }
}

/// What a difficulty has of the mapper since the last Export into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Since {
    Changes(OwnChanges),
    /// Most of its objects are others now, as when a guest mapper sends a new version. What Export
    /// wrote then tells nothing about it.
    OtherObjects,
    /// Stopped, or a game mode without hitsounds to copy.
    NotRead,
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
    is_spinner: bool,
    at: (f32, f32),
    /// The samples of each part from the object's own line, before its timing line.
    parts: Vec<Vec<LegacySample>>,
    /// What makes the sounds of a slide.
    slide: (i32, Option<HitSample>),
}

impl Read {
    fn new(file: &OsuFile, folder_files: &[String], cancel: &dyn Fn() -> bool) -> Option<Read> {
        let Decompiled::Done(hits) = decompile(file, folder_files, cancel, &mut |_, _| {}) else { return None };
        let lines = ControlPoints::from_file(file);
        Some(Read { objects: objects(file, &lines), hits, lines })
    }

    fn moments(&self, numbers: &HashMap<ObjectId, usize>) -> BTreeMap<Spot, &Moment> {
        self.hits.moments().iter().filter_map(|moment| Some((spot(numbers, moment.place())?, moment))).collect()
    }

    fn bodies(&self, numbers: &HashMap<ObjectId, usize>) -> HashMap<usize, &SliderBody> {
        self.hits.bodies().iter().filter_map(|body| Some((*numbers.get(&body.object())?, body))).collect()
    }

    /// What the part at `spot` would play at `ms`, under the timing lines of this file.
    fn heard_at(&self, spot: Spot, ms: f64) -> Option<Heard> {
        let point = self.lines.sample_point_at(ms + CONTROL_POINT_LENIENCY);
        let samples: Vec<_> = self.objects.get(spot.0)?.parts.get(spot.1)?.iter().map(|sample| sample.apply(point)).collect();
        Some(Heard { volume: samples.first()?.volume, lanes: samples.iter().map(lane_of).collect() })
    }
}

fn objects(file: &OsuFile, lines: &ControlPoints) -> Vec<Object> {
    let offset = offset_for(file.format_version());
    let object = |object: HitObject| Object {
        time: object.time() + offset,
        kind: std::mem::discriminant(object.kind()),
        is_spinner: matches!(object.kind(), ObjectKind::Spinner { .. } | ObjectKind::Hold { .. }),
        at: (object.x(), object.y()),
        parts: part_samples(&object, lines.client),
        slide: (object.hitsound(), object.hit_sample().cloned()),
    };
    file.hit_objects().into_iter().map(object).collect()
}

/// What a hit plays.
struct Heard {
    lanes: BTreeSet<SampleIdentity>,
    volume: i32,
}

impl Heard {
    fn of(moment: &Moment) -> Heard {
        Heard { lanes: moment.hits().cloned().collect(), volume: moment.volume() }
    }

    fn part(&self, part: Parts) -> impl Iterator<Item = &SampleIdentity> {
        self.lanes.iter().filter(move |lane| Parts::of(lane) == part)
    }
}

/// The start of each object, and how many objects before it start at the same time.
fn starts(file: &OsuFile) -> Vec<(i64, usize)> {
    let offset = offset_for(file.format_version());
    let mut seen: HashMap<i64, usize> = HashMap::new();
    let start = |object: &HitObject| {
        let ms = (object.time() + offset).round() as i64;
        let before = seen.entry(ms).or_default();
        *before += 1;
        (ms, *before - 1)
    };
    file.hit_objects().iter().map(start).collect()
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

/// Whether two objects can be the same one, apart from their time.
type Alike = fn(&Object, &Object) -> bool;

fn same_place(a: &Object, b: &Object) -> bool {
    a.kind == b.kind && a.at == b.at
}

fn same_kind(a: &Object, b: &Object) -> bool {
    a.kind == b.kind
}

/// Which object of `last` each object of `now` was. An object without a partner is new.
fn pairs(last: &[Object], now: &[Object]) -> BTreeMap<usize, usize> {
    let (all_last, all_now) = (0..last.len(), 0..now.len());
    let (mut paired, mut offset) = (Pairs::default(), 0.0);
    paired.at_one_time(last, all_last.clone(), now, all_now.clone(), offset, same_place);
    if paired.was.len() * 2 < last.len().min(now.len())
        && let Some(moved) = moved_together(last, all_last.clone(), now, all_now.clone(), offset, &BTreeSet::new())
    {
        (paired, offset) = moved;
    }
    // A part of the map that moves by whole beats lands on the times of other objects, so its own shift
    // comes before the time alone.
    let mut end = 0;
    while let Some(start) = (end..now.len()).find(|number| !paired.was.contains_key(number)) {
        end = (start..now.len()).find(|number| paired.was.contains_key(number)).unwrap_or(now.len());
        let old = paired.between(start..end, last.len());
        if let Some((moved, _)) = moved_together(last, old, now, start..end, offset, &paired.taken) {
            paired.was.extend(moved.was);
            paired.taken.extend(moved.taken);
        }
    }
    // An object that moved on the screen, and a circle that became a slider in its place.
    let same_spot: Alike = |a, b| a.at == b.at && !a.is_spinner && !b.is_spinner;
    for alike in [same_kind, same_spot] {
        paired.at_one_time(last, all_last.clone(), now, all_now.clone(), offset, alike);
    }
    // An object that moved in time alone keeps its place on the screen, between the same neighbours.
    let neighbours = paired.clone();
    for number in all_now.filter(|number| !neighbours.was.contains_key(number)) {
        let found = neighbours.between(number..number + 1, last.len()).find(|old| !paired.taken.contains(old) && same_place(&last[*old], &now[number]));
        if let Some(old) = found {
            paired.add(number, old);
        }
    }
    paired.was
}

/// The objects numbered `new` that moved together from those numbered `old`, and by how many ms. Jumps
/// that swap places look like that too, but there the times alone, `offset` later, pair more.
fn moved_together(last: &[Object], old: Range<usize>, now: &[Object], new: Range<usize>, offset: f64, taken: &BTreeSet<usize>) -> Option<(Pairs, f64)> {
    let shift = common_shift(&last[old.clone()], &now[new.clone()])?;
    let run = |shift: f64, alike: Alike| {
        let mut run = Pairs { was: BTreeMap::new(), taken: taken.range(old.clone()).copied().collect() };
        run.at_one_time(last, old.clone(), now, new.clone(), shift, alike);
        run
    };
    let moved = run(shift, same_place);
    (moved.was.len() >= run(offset, same_kind).was.len()).then_some((moved, shift))
}

/// By how many ms most objects moved together, when none of them moved on the screen: a new offset
/// does that.
fn common_shift(last: &[Object], now: &[Object]) -> Option<f64> {
    let step = now.len().div_ceil(200).max(1);
    let mut votes: HashMap<i64, usize> = HashMap::new();
    for new in now.iter().step_by(step) {
        for old in last.iter().filter(|old| same_place(old, new)) {
            *votes.entry((new.time - old.time).round() as i64).or_default() += 1;
        }
    }
    let (shift, votes) = votes.into_iter().max_by_key(|(shift, votes)| (*votes, -shift.abs(), *shift))?;
    (votes * step * 2 > last.len().min(now.len())).then_some(shift as f64)
}

#[derive(Clone, Default)]
struct Pairs {
    /// The new object, and the old one it was.
    was: BTreeMap<usize, usize>,
    taken: BTreeSet<usize>,
}

impl Pairs {
    fn add(&mut self, new: usize, old: usize) {
        self.was.insert(new, old);
        self.taken.insert(old);
    }

    /// Pairs the objects numbered `new` with those numbered `old` that are `alike` and at the same time,
    /// `shift` later.
    fn at_one_time(&mut self, last: &[Object], old: Range<usize>, now: &[Object], new: Range<usize>, shift: f64, alike: Alike) {
        let mut at: HashMap<i64, Vec<usize>> = HashMap::new();
        for number in old {
            at.entry((last[number].time + shift).round() as i64).or_default().push(number);
        }
        for number in new.filter(|number| !self.was.contains_key(number)).collect::<Vec<_>>() {
            let ms = now[number].time.round() as i64;
            let mut found = [ms, ms - 1, ms + 1].into_iter().filter_map(|ms| at.get(&ms)).flatten().copied();
            if let Some(old) = found.find(|old| !self.taken.contains(old) && alike(&last[*old], &now[number])) {
                self.add(number, old);
            }
        }
    }

    /// The old objects between the partners of the neighbours of `new`.
    fn between(&self, new: Range<usize>, last: usize) -> Range<usize> {
        let from = self.was.range(..new.start).next_back().map_or(0, |(_, old)| old + 1);
        let to = self.was.range(new.end..).next().map_or(last, |(_, old)| *old);
        from..to.max(from)
    }
}

/// The sounds a mapper put on a hit: a whistle, finish, clap or sound file.
pub(super) fn own_sounds<'a>(lanes: impl Iterator<Item = &'a SampleIdentity>) -> Parts {
    let is_own = |lane: &&SampleIdentity| matches!(lane, SampleIdentity::File(_)) || Parts::of(lane) != Parts::NORMAL;
    lanes.filter(is_own).map(Parts::of).fold(Parts::default(), Parts::with)
}

/// The parts of `now` that are like none of `before`.
fn changed_hit(before: &[Heard], now: &Heard) -> Parts {
    let sounds = Parts::SOUNDS.into_iter().map(|(_, part)| part).filter(|part| !before.iter().any(|old| old.part(*part).eq(now.part(*part))));
    let parts = sounds.fold(Parts::default(), Parts::with);
    if before.iter().any(|old| old.volume == now.volume) { parts } else { parts.with(Parts::VOLUME) }
}

fn sounds_of(state: &BodyState) -> (Option<SampleSet>, bool, Option<SampleSet>, &SampleIdentity) {
    (state.set, state.whistle, state.whistle_set, &state.whistle_lane)
}

/// What changed of the slide of an object that was `was` in `last` and is `is` in `now`.
fn changed_body((last, was, old): (&Read, usize, &SliderBody), (now, is, new): (&Read, usize, &SliderBody)) -> Parts {
    let (was, is) = (&last.objects[was], &now.objects[is]);
    let (old, new) = (old.state(), new.state());
    // At another time a slide plays under another line, which is no change of the mapper. It has only
    // its own whistle and sets, never a number or volume of its own.
    let moved = (was.time - is.time).abs() > SAME_TIME;
    let line = |read: &Read| read.lines.sample_point_at(is.time + CONTROL_POINT_LENIENCY + 1.0).map(|p| (p.bank.clone(), p.custom_sample_bank, p.volume));
    let (line_before, line_now) = (line(last), line(now));
    let same_line = line_before.as_ref().map(|line| (&line.0, line.1)) == line_now.as_ref().map(|line| (&line.0, line.1));
    let same_sounds = sounds_of(&old) == sounds_of(&new) || (moved && was.slide == is.slide && same_line);
    let same_volume = old.volume == new.volume || (moved && line_before.is_some_and(|line| line.2 == new.volume));
    let parts = if same_sounds { Parts::default() } else { Parts::BODY_SOUNDS };
    if same_volume { parts } else { parts.with(Parts::BODY_VOLUME) }
}

/// Parts at most this far apart, in ms, are at the same time: programs round it.
const SAME_TIME: f64 = 1.5;

impl OwnChanges {
    /// What differs in `now` from `last`, with the changes `carried` from the Exports before, which
    /// name their objects by their number in `last`.
    pub fn since(last: &OsuFile, carried: &OwnChanges, now: &OsuFile, folder_files: &[String], cancel: &dyn Fn() -> bool) -> Since {
        Self::compare(last, carried, now, folder_files, false, cancel)
    }

    /// The same when the hits come from another version of this difficulty: a new object with a sound of
    /// its own gets no other one, and objects where a hit would land that belongs to another one stay whole.
    pub fn since_in_one_map(last: &OsuFile, carried: &OwnChanges, now: &OsuFile, folder_files: &[String], cancel: &dyn Fn() -> bool) -> Since {
        Self::compare(last, carried, now, folder_files, true, cancel)
    }

    fn compare(last: &OsuFile, carried: &OwnChanges, now: &OsuFile, folder_files: &[String], one_map: bool, cancel: &dyn Fn() -> bool) -> Since {
        if last.to_bytes() == now.to_bytes() {
            return Since::Changes(carried.clone());
        }
        let (old_numbers, new_numbers) = (numbers(last), numbers(now));
        let (Some(last), Some(now)) = (Read::new(last, folder_files, cancel), Read::new(now, folder_files, cancel)) else { return Since::NotRead };
        let (before, after) = (last.moments(&old_numbers), now.moments(&new_numbers));
        let (bodies_before, bodies_after) = (last.bodies(&old_numbers), now.bodies(&new_numbers));
        let paired = pairs(&last.objects, &now.objects);
        if paired.len() * 2 < last.objects.len() {
            return Since::OtherObjects;
        }
        let mut found = BTreeMap::new();
        for (&spot, &new) in &after {
            let body = bodies_after.get(&spot.0).filter(|_| spot.1 == 0);
            let was = paired.get(&spot.0).map(|was| (*was, spot.1));
            let Some((was, old)) = was.and_then(|was| Some((was, *before.get(&was)?))) else {
                let parts = own_sounds(new.hits());
                let parts = if body.is_some_and(|body| body.whistle()) { parts.with(Parts::BODY_SOUNDS) } else { parts };
                found.insert(spot, Change { parts, fresh: parts, new: true });
                continue;
            };
            // What it played before, and at another time also what it would play there without a change.
            let mut heard = vec![Heard::of(old)];
            if (old.time().ms() - new.time().ms()).abs() > SAME_TIME {
                heard.extend(last.heard_at(was, new.time().ms()));
            }
            let mut fresh = changed_hit(&heard, &Heard::of(new));
            let mut kept = carried.0.get(&was).map(|change| change.parts).unwrap_or_default();
            match (bodies_before.get(&was.0), body) {
                (Some(old), Some(new)) => fresh = fresh.with(changed_body((&last, was.0, old), (&now, spot.0, new))),
                (before, body) => {
                    kept = kept.and(Parts::HIT);
                    if before.is_none() && body.is_some_and(|body| body.whistle()) {
                        fresh = fresh.with(Parts::BODY_SOUNDS);
                    }
                }
            }
            found.insert(spot, Change { parts: kept.with(fresh), fresh, new: false });
        }
        if one_map {
            one_map::keep_sounds(&mut found, (&last, &now), (&before, &after), &paired);
        }
        found.retain(|_, change| !change.parts.is_empty());
        Since::Changes(OwnChanges(found))
    }

    /// Every hit of `now` that differs from a plain one, for the first Export into a difficulty whose
    /// hitsounds the mapper keeps. A whistle, finish, clap or sound file counts, and so does a sample
    /// number, volume or set of its own: on the object, or from a green line that differs from the
    /// lines most hits play under.
    pub fn all_hitsounds(now: &OsuFile, folder_files: &[String], cancel: &dyn Fn() -> bool) -> OwnChanges {
        let objects = now.hit_objects();
        let numbers = numbers(now);
        let Some(now) = Read::new(now, folder_files, cancel) else { return OwnChanges::default() };
        let line_of = |moment: &Moment| {
            // As Copy reads it: 5 ms later, so a line just after the hit counts.
            let line = state_at(&now.lines, moment.time().ms() + CONTROL_POINT_LENIENCY);
            (line.set, line.index, line.volume)
        };
        let mut lines: HashMap<_, usize> = HashMap::new();
        for moment in now.hits.moments() {
            *lines.entry(line_of(moment)).or_default() += 1;
        }
        let Some((most, _)) = lines.into_iter().max_by_key(|(line, hits)| (*hits, *line)) else { return OwnChanges::default() };
        let mut found = BTreeMap::new();
        for (spot, moment) in now.moments(&numbers) {
            let line = line_of(moment);
            let differs = |own: i32, line: i32| own > 0 && own != line;
            let own_line =
                objects[spot.0].hit_sample().is_some_and(|sample| differs(sample.index, i32::try_from(line.1).unwrap_or(0)) || differs(sample.volume, line.2));
            let own_set = moment.hits().any(|lane| matches!(lane, SampleIdentity::Standard { set, .. } if Parts::of(lane) == Parts::NORMAL && *set != line.0));
            let mut parts = Parts::default();
            if own_line || own_set || !own_sounds(moment.hits()).is_empty() {
                parts = Parts::HIT;
            }
            if (line.0, line.1) != (most.0, most.1) {
                parts = parts.with(Parts::NORMAL);
            }
            if line.2 != most.2 {
                parts = parts.with(Parts::VOLUME);
            }
            found.insert(spot, parts);
        }
        for (object, body) in now.bodies(&numbers) {
            // The slide belongs to the start of its slider.
            let head = found.entry((object, 0)).or_default();
            if body.whistle() || head.has(Parts::NORMAL) {
                *head = head.with(Parts::BODY_SOUNDS);
            }
            if head.has(Parts::VOLUME) {
                *head = head.with(Parts::BODY_VOLUME);
            }
        }
        OwnChanges::from_entries(found)
    }

    /// How many objects have a change.
    pub fn objects(&self) -> usize {
        self.0.keys().map(|(object, _)| object).collect::<BTreeSet<_>>().len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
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
        self.0.retain(|(object, node), _| starts.get(*object).is_none_or(|(start, nth)| !keys.contains(&(*start, *nth, *node))));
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
    starts: Vec<(i64, usize)>,
    changes: BTreeMap<Spot, Change>,
    /// Those outside `CopyOptions::range`, which this Export leaves alone.
    outside: OwnChanges,
    /// The hits that stay different from the open difficulty, and whether they stay as they are.
    shown: BTreeMap<Spot, bool>,
    /// New objects that a hit lands on, with the sounds they had.
    gave_way: BTreeMap<Spot, Parts>,
}

/// What a hit with a change of the mapper plays.
pub(super) enum Merged {
    /// What it plays now.
    Stays,
    Plays(Vec<SampleIdentity>, i32),
    /// Only sounds of the export, which need a mix.
    Mix(Vec<(SampleIdentity, i32)>),
}

/// The changes after planning.
pub(super) struct Finished {
    /// For the next Export.
    pub(super) changes: OwnChanges,
    pub(super) kept: Vec<KeptChange>,
    pub(super) gave_way: Vec<GaveWay>,
}

/// The objects of `left_out` keep all they play, because their hit does not fit: there is nothing to
/// choose, and a new object keeps its own sounds for the next Export too.
pub(super) fn leave_out(changes: &mut OwnChanges, kept: &mut Vec<KeptChange>, gave_way: &mut Vec<GaveWay>, left_out: &[SaveProblem]) {
    let is_left_out = |place: Place| left_out.iter().any(|problem| problem.place == place);
    kept.retain(|change| !is_left_out(change.place));
    for new in gave_way.extract_if(.., |new| is_left_out(new.place)) {
        changes.add(new.spot, Change { parts: new.parts, ..Change::default() });
    }
}

impl Own {
    pub(super) fn new(options: &CopyOptions, index: usize, target: &OsuFile) -> Own {
        let own = options.own_changes.get(index).filter(|own| !own.is_empty());
        let (numbers, starts, own) = own.map(|own| (numbers(target), starts(target), own.clone())).unwrap_or_default();
        let (OwnChanges(changes), outside) = match options.range {
            Some(range) => own.split_range(target, range),
            None => (own, OwnChanges::default()),
        };
        Own { numbers, starts, changes, outside, shown: BTreeMap::new(), gave_way: BTreeMap::new() }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.changes.is_empty()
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
            self.gave_way.extend(spot(&self.numbers, place).map(|spot| (spot, change.parts)));
            return false;
        }
        change.parts.has(Parts::HIT)
    }

    /// Whether the hit at `place` keeps a change of the mapper, once it is planned.
    pub(super) fn keeps_hit(&self, place: Place) -> bool {
        self.change(place).parts.has(Parts::HIT)
    }

    /// Whether a whistle, finish, clap or sound file that `now` plays is the mapper's.
    pub(super) fn plays_own_sound(&self, now: &Moment) -> bool {
        !self.change(now.place()).parts.and(own_sounds(now.hits())).is_empty()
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

    /// Without hits to copy, an object with a change of the mapper stays as it is, and so does the change.
    pub(super) fn stays(&mut self, place: Place) -> bool {
        let stays = self.keeps_hit(place);
        if stays {
            self.show(place, false);
        }
        stays
    }

    fn show(&mut self, place: Place, whole: bool) {
        if let Some(spot) = spot(&self.numbers, place) {
            *self.shown.entry(spot).or_default() |= whole;
        }
    }

    /// What the changed hit `now` plays when Export wants `planned` there: each part from its owner. It
    /// stays as it is when that would need a mix with a sound or volume of the mapper: in a mix a sound
    /// can end up as another one, and the volume is inside the file.
    pub(super) fn merge(&mut self, now: &Moment, planned: &[(SampleIdentity, i32)], keep_volume: bool) -> Merged {
        let (place, heard) = (now.place(), Heard::of(now));
        let parts = self.change(place).parts;
        let own_volume = parts.has(Parts::VOLUME);
        let (mut mine, mut theirs, mut equal) = (Vec::new(), Vec::new(), Parts::default());
        for (_, part) in Parts::SOUNDS {
            let new: Vec<_> = planned.iter().filter(|(lane, _)| Parts::of(lane) == part).cloned().collect();
            if heard.part(part).eq(new.iter().map(|(lane, _)| lane).collect::<BTreeSet<_>>()) {
                equal = equal.with(part);
            }
            if parts.has(part) { mine.extend(heard.part(part).cloned()) } else { theirs.extend(new) }
        }
        let volumes = |hits: &[(SampleIdentity, i32)]| hits.iter().map(|(_, volume)| *volume).collect::<BTreeSet<_>>();
        let wanted = volumes(if theirs.is_empty() { planned } else { &theirs });
        if !keep_volume && wanted.iter().eq([&heard.volume]) {
            equal = equal.with(Parts::VOLUME);
        }
        self.agree(place, equal);

        let lanes: BTreeSet<_> = mine.iter().chain(theirs.iter().map(|(lane, _)| lane)).cloned().collect();
        let repeated = lanes.len() < mine.len() + theirs.len();
        let mut merged = if lanes.is_empty() {
            Merged::Stays
        } else if mine.is_empty() && !own_volume && !keep_volume && (repeated || wanted.len() > 1) {
            Merged::Mix(theirs)
        } else {
            let one_volume = keep_volume || wanted.len() == 1;
            let in_a_mix = Parts::SOUNDS.iter().any(|(_, part)| lanes.iter().filter(|lane| Parts::of(lane) == *part).count() > 1);
            let fits = lanes == heard.lanes || mine.is_empty() || is_one_hit(&lanes);
            if repeated || !one_volume || !fits || (own_volume && in_a_mix) {
                Merged::Stays
            } else {
                let volume = if own_volume || keep_volume { heard.volume } else { *wanted.first().unwrap_or(&heard.volume) };
                Merged::Plays(lanes.iter().cloned().collect(), volume)
            }
        };
        let as_planned = |lanes: &BTreeSet<SampleIdentity>, volume: i32| {
            planned.iter().map(|(lane, _)| lane).collect::<BTreeSet<_>>() == lanes.iter().collect() && (keep_volume || volumes(planned).iter().eq([&volume]))
        };
        match &merged {
            // Nothing of the mapper is left in it, or it plays both.
            Merged::Plays(_, volume) if as_planned(&lanes, *volume) => {}
            Merged::Mix(theirs) if theirs.len() == planned.len() => {}
            Merged::Stays if as_planned(&heard.lanes, heard.volume) => {}
            Merged::Stays => self.show(place, true),
            _ => self.show(place, false),
        }
        if let Merged::Plays(lanes, volume) = &merged
            && *volume == heard.volume
            && lanes.iter().eq(&heard.lanes)
        {
            merged = Merged::Stays;
        }
        merged
    }

    /// Puts the mapper's slider bodies back after the copy. `copied`: the sliders that got the slide of a
    /// slider in the open difficulty. Elsewhere nothing asks for a slide of its own, so both sides agree
    /// only on one that is as its start.
    pub(super) fn keep_bodies(&mut self, to: &mut Hitsounds, copied: &HashSet<ObjectId>, copy_volumes: bool) {
        let normal_set = |moment: &Moment| {
            moment.hits().find_map(|lane| match lane {
                SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), .. } => Some(*set),
                _ => None,
            })
        };
        let start = |moment: &Moment| match moment.place() {
            Place::SliderNode { object, node: 0 } => Some((object, (normal_set(moment), moment.volume()))),
            _ => None,
        };
        let starts: HashMap<_, _> = to.moments().iter().filter_map(start).collect();
        for index in 0..to.bodies().len() {
            let object = to.bodies()[index].object();
            let place = Place::SliderNode { object, node: 0 };
            let parts = self.change(place).parts;
            if !parts.has(Parts::BODY_SOUNDS.with(Parts::BODY_VOLUME)) {
                continue;
            }
            let (new, mine) = (to.bodies()[index].state(), to.bodies()[index].decompiled_state());
            let (set, volume) = starts.get(&object).copied().unwrap_or((None, new.volume));
            let as_start = !mine.whistle && mine.whistle_set.is_none() && mine.set == set;
            let same_sounds = (as_start || copied.contains(&object)) && sounds_of(&new) == sounds_of(&mine);
            let equal = if same_sounds { Parts::BODY_SOUNDS } else { Parts::default() };
            let equal = if copy_volumes && mine.volume == volume { equal.with(Parts::BODY_VOLUME) } else { equal };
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

    /// `before` holds the target's hits, and `to` the planned ones, without those in `pile_ups`.
    pub(super) fn finish(self, before: &[Moment], to: &Hitsounds, pile_ups: &[SaveProblem]) -> Finished {
        let (mut kept, mut gave_way) = (Vec::new(), Vec::new());
        for (moment, planned) in before.iter().zip(to.moments()) {
            let Some(spot) = spot(&self.numbers, moment.place()) else { continue };
            if let Some(whole) = self.shown.get(&spot) {
                let (start, nth) = self.starts[spot.0];
                kept.push(KeptChange {
                    key: (start, nth, spot.1),
                    time: moment.time(),
                    place: moment.place(),
                    lanes: moment.hits().cloned().collect(),
                    whole: *whole,
                });
            }
            if let Some(&parts) = self.gave_way.get(&spot) {
                let gets = match pile_ups.iter().find(|problem| problem.place == moment.place()).map(|problem| &problem.kind) {
                    Some(ProblemKind::NeedsSampleMix(layers)) => own_sounds(layers.iter().map(|(lane, _)| lane)),
                    _ => own_sounds(planned.hits()),
                };
                let lost = !parts.and(Parts::HIT).without(gets).is_empty();
                gave_way.push(GaveWay { time: moment.time(), lost, place: moment.place(), spot, parts });
            }
        }
        let mut changes = OwnChanges(self.changes);
        changes.merge_outside(self.outside);
        Finished { changes: OwnChanges::from_entries(changes.entries()), kept, gave_way }
    }
}

/// Whether one object plays `lanes` without a mix: one hitnormal, one set for the other sounds, and one
/// sample number for all.
fn is_one_hit(lanes: &BTreeSet<SampleIdentity>) -> bool {
    let (mut normals, mut sets, mut indexes) = (0, BTreeSet::new(), BTreeSet::new());
    for lane in lanes {
        let SampleIdentity::Standard { set, index, .. } = lane else { return false };
        indexes.insert(index);
        if Parts::of(lane) == Parts::NORMAL {
            normals += 1;
        } else {
            sets.insert(set);
        }
    }
    normals == 1 && sets.len() <= 1 && indexes.len() == 1
}

/// The sounds of `sources` as they land on a target whose timing line gives `set` and `index`, as Copy
/// plans them: hits at one time pile up, and hits near each other become one of each.
pub(super) fn layers<'a>(sources: impl Iterator<Item = &'a Moment>, options: &CopyOptions, (set, index): (SampleSet, u32)) -> Vec<(SampleIdentity, i32)> {
    let sources: Vec<&Moment> = sources.collect();
    let same_time = sources.iter().all(|moment| moment.time() == sources[0].time());
    let mut layers = Vec::new();
    for moment in &sources {
        let own: Vec<SampleIdentity> = moment.hits().cloned().collect();
        let volumes: Vec<i32> = own.iter().map(|lane| moment.hit_volume(lane)).collect();
        for (lane, volume) in if options.copy_sample_sets { own } else { retarget(&own, set, index) }.into_iter().zip(volumes) {
            let layer = (lane, if sources.len() > 1 { played_volume(volume) } else { volume });
            if same_time || !layers.contains(&layer) {
                layers.push(layer);
            }
        }
    }
    layers
}
