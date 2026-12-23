//! Follows what the last Save stored onto the map osu! saved since. A hit goes to the hit at the
//! same time and slider part that still plays what was recorded, and only when there is no other
//! it could be. Whatever is not certain stays as osu! saved it.

use super::{AuthoredMoment, Recovery, Revision, location};
use crate::Document;
use crate::document::sample_digest;
use crate::pending::Pending;
use crate::project::{HsCircleOwnership, circles_by_time, lane_identity, lane_key};
use dawsu_foundation::{SongTime, digest::sha256_hex};
use dawsu_hitsounding::{Hitsounds, LaneSource, hs::hs_group_time};
use dawsu_osu_format::{LineId, OsuFile};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// At most this many recorded points vote for how far osu! moved the map.
const VOTERS: usize = 200;
/// Fewer hits than this that moved alike prove nothing.
const MIN_VOTES: usize = 3;
/// No rhythm has two hits this close together, in ms: what sounds alike this near is the same hit.
const NEAR: u64 = 20;

/// What plays at a point: each lane and its volume.
pub(crate) type Plays = Vec<(String, i32)>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    /// A circle that HS mode made, whatever it plays.
    Circle,
    /// A circle, a spinner's end or one part of a slider, by its number.
    Hit(Option<usize>, Plays),
    SliderBody(Plays),
}

#[derive(Clone, Debug)]
pub(crate) struct Point {
    pub time: f64,
    /// The number of its object in the file.
    pub object: usize,
    pub key: Key,
}

impl Point {
    /// The number of its object and, on a slider, the part of it.
    fn place(&self) -> (usize, Option<usize>) {
        (self.object, if let Key::Hit(node, _) = self.key { node } else { None })
    }

    fn is_at(&self, time: f64) -> bool {
        (self.time - time).abs() < 1.0
    }
}

/// The number of each object of `file`.
pub(crate) fn numbers(file: &OsuFile) -> HashMap<LineId, usize> {
    file.hit_objects().iter().enumerate().map(|(number, object)| (object.line(), number)).collect()
}

/// The points of the opened map that a recorded hit can be.
pub(crate) fn hit_points(hits: &Hitsounds, numbers: &HashMap<LineId, usize>) -> Vec<Point> {
    let point = |moment: &dawsu_hitsounding::Moment| {
        let (line, node) = location(moment.place())?;
        let plays = moment.hits().map(|lane| (lane_key(lane), moment.hit_volume(lane))).collect();
        Some(Point { time: moment.time().ms(), object: *numbers.get(&line)?, key: Key::Hit(node, plays) })
    };
    hits.moments().iter().filter_map(point).collect()
}

/// What speaks for one distance.
#[derive(Default)]
struct Votes {
    /// The hits with an alike one there.
    alike: usize,
    /// Those of them that no other hit can be taken for: the map has no more alike ones than were
    /// recorded.
    unique: usize,
    /// The hits whose object, by its number, is there now, whatever it plays.
    by_number: usize,
    /// When those of them played at whose old time nothing plays now.
    emptied: Vec<f64>,
}

/// By how many ms osu! moved the map, or a later part of it, since the points were recorded. 0
/// when that is not sure.
///
/// Hits whose object, by its number, is still at its old time are left out: they stayed. So has one
/// no vote that has an alike one at its old time. Each other hit votes for its distance to every
/// alike one and to the object that has its number now. More than half must agree on one of the two.
///
/// Up to [`NEAR`] that is enough. A rhythm repeats, so a longer step must be the one of the
/// numbers, no other may have as many alike hits, and it must leave old times empty that lie
/// further apart than the step: behind a deleted part, the next one gets its numbers. Where a short
/// and a long step both fit, only hits that nothing else can be taken for tell them apart.
pub(crate) fn step<'a>(recorded: &'a [Point], now: &'a [Point]) -> i64 {
    let places: HashMap<_, _> = now.iter().map(|now| (now.place(), now)).collect();
    let stayed = |then: &&Point| places.get(&then.place()).is_some_and(|now| now.is_at(then.time));
    let stayed: BTreeSet<_> = recorded.iter().filter(stayed).map(Point::place).collect();
    let left = |points: &'a [Point]| points.iter().filter(|point| !stayed.contains(&point.place()));
    let mut alike = BTreeMap::<&Key, (usize, Vec<&Point>)>::new();
    left(recorded).for_each(|then| alike.entry(&then.key).or_default().0 += 1);
    left(now).for_each(|now| alike.entry(&now.key).or_default().1.push(now));
    let moved: Vec<_> = left(recorded).filter(|then| !alike[&then.key].1.iter().any(|now| now.is_at(then.time))).collect();
    let voters: Vec<_> = moved.iter().step_by(moved.len().div_ceil(VOTERS).max(1)).collect();
    let enough = |votes: usize| votes >= MIN_VOTES && votes * 2 > voters.len();
    let mut votes = HashMap::<i64, Votes>::new();
    for then in &voters {
        let step = |now: &&Point| (now.time - then.time).round() as i64;
        let (count, alike) = &alike[&then.key];
        for step in alike.iter().map(step).collect::<BTreeSet<_>>() {
            let votes = votes.entry(step).or_default();
            votes.alike += 1;
            votes.unique += usize::from(alike.len() <= *count);
        }
        if let Some(now_there) = places.get(&then.place()) {
            let votes = votes.entry(step(now_there)).or_default();
            votes.by_number += 1;
            votes.emptied.extend((!now.iter().any(|now| now.is_at(then.time))).then_some(then.time));
        }
    }
    let near = votes.iter().filter(|(step, votes)| step.unsigned_abs() <= NEAR && enough(votes.alike));
    let near = near.max_by_key(|(step, votes)| (votes.alike, Reverse(step.unsigned_abs()), Reverse(**step)));
    // Each hit finds one object with its number, so only one step can have more than half of them.
    let Some((&step, sure)) = votes.iter().find(|(_, votes)| enough(votes.by_number)) else {
        return near.map_or(0, |(step, _)| *step);
    };
    if step.unsigned_abs() <= NEAR {
        return step;
    }
    let others = votes.iter().filter(|(other, _)| **other != step).map(|(_, votes)| votes.alike).max().unwrap_or(0);
    let emptied = || sure.emptied.iter().copied();
    let apart = emptied().fold(f64::MIN, f64::max) - emptied().fold(f64::MAX, f64::min);
    match near {
        Some((_, votes)) if !enough(votes.unique) => 0,
        Some((near, votes)) if votes.alike > sure.alike => *near,
        _ if sure.emptied.len() >= MIN_VOTES && sure.alike > others && apart > step.unsigned_abs() as f64 => step,
        _ => 0,
    }
}

/// Which point of `now` each recorded point is, on a map of which osu! moved all or a later part by
/// `step`. Both lists are in the order of the file. Alike points are told apart by that order, but
/// only when there are exactly as many as were recorded.
pub(crate) fn matched(recorded: &[Point], now: &[Point], step: i64) -> Vec<Option<usize>> {
    let mut by_ms = BTreeMap::<(&Key, i64), Vec<usize>>::new();
    for (index, point) in now.iter().enumerate() {
        by_ms.entry((&point.key, point.time.floor() as i64)).or_default().push(index);
    }
    let mut matches = vec![None; recorded.len()];
    let mut taken = vec![false; now.len()];
    // First those that did not move, by the number of their object: after a move by whole beats
    // others play at the old times. Last those that did not move but have another number now.
    let tries: &[(i64, bool)] = if step == 0 { &[(0, false)] } else { &[(0, true), (step, false), (0, false)] };
    for (by, same_number) in tries {
        let mut wanted = BTreeMap::<Vec<usize>, Vec<usize>>::new();
        let mut wishes = HashMap::<usize, usize>::new();
        for (index, then) in recorded.iter().enumerate().filter(|(index, _)| matches[*index].is_none()) {
            let time = then.time + *by as f64;
            let ms = time.floor() as i64;
            let mut found: Vec<_> = (ms.saturating_sub(1)..=ms.saturating_add(1))
                .filter_map(|ms| by_ms.get(&(&then.key, ms)))
                .flatten()
                .copied()
                .filter(|index| !taken[*index] && (now[*index].time - time).abs() <= 1.0 && (!same_number || now[*index].object == then.object))
                .collect();
            found.sort_unstable();
            found.iter().for_each(|index| *wishes.entry(*index).or_default() += 1);
            wanted.entry(found).or_default().push(index);
        }
        for (found, wanting) in wanted {
            if found.len() == wanting.len() && found.iter().all(|index| wishes[index] == wanting.len()) {
                for (recorded, now) in wanting.into_iter().zip(found) {
                    (matches[recorded], taken[now]) = (Some(now), true);
                }
            }
        }
    }
    matches
}

/// When each recorded point plays now. One without a match moved as the last one before it that
/// has one.
pub(crate) fn times_now(recorded: &[Point], now: &[Point], matches: &[Option<usize>], step: i64) -> Vec<f64> {
    let by = |(then, found): (&Point, &Option<usize>)| found.map(|found| if now[found].is_at(then.time) { 0.0 } else { step as f64 });
    let mut last = recorded.iter().zip(matches).find_map(by).unwrap_or(step as f64);
    let time = |(then, found)| {
        last = by((then, found)).unwrap_or(last);
        then.time + last
    };
    recorded.iter().zip(matches).map(time).collect()
}

/// What became of the layered hits on a map that osu! saved since they were stored.
#[derive(Debug, Default)]
pub(crate) struct Layers {
    /// When the hits that could not be followed play.
    pub missed: Vec<f64>,
    /// The circles of the followed hits that only dawsu! can have made.
    pub owned: BTreeSet<LineId>,
}

impl Recovery {
    /// Where the stored hits were, to tell how far the map moved.
    pub(crate) fn points(&self) -> Vec<Point> {
        self.current.iter().flat_map(|revision| &revision.moments).map(AuthoredMoment::point).collect()
    }

    /// True when hits are stored, but for other contents than `digest`. The hits of a Save that was
    /// cut off before it wrote `digest` anew do not count: that map never had them.
    pub(crate) fn is_elsewhere(&self, digest: &str) -> bool {
        let staged = self.pending.as_ref().filter(|_| self.before.as_deref() != Some(digest));
        self.stored(digest).is_none() && self.current.iter().chain(staged).any(|revision| !revision.moments.is_empty())
    }

    /// Makes the record of the opened map out of the stored one, in memory only: what is stored
    /// stays until the next Save. `document` holds the hits as the map plays them.
    pub(crate) fn follow(&mut self, document: &Document, step: i64) -> Layers {
        let bytes = document.file.original_bytes();
        let digest = sha256_hex(bytes);
        (self.followed, self.left_behind) = (None, false);
        if !self.is_elsewhere(&digest) {
            return Layers::default();
        }
        let (followed, layers) = match self.current.as_ref().filter(|revision| self.before.is_none() && !revision.moments.is_empty()) {
            Some(current) => current.follow(document, digest, step),
            // A Save was cut off before osu! saved. Nothing says which of its two sides osu! had.
            None => {
                let stored = self.current.iter().chain(&self.pending).find(|revision| !revision.moments.is_empty());
                let missed = stored.into_iter().flat_map(|revision| &revision.moments).map(|moment| moment.point().time).collect();
                (None, Layers { missed, ..Layers::default() })
            }
        };
        self.left_behind = !layers.missed.is_empty();
        self.followed = followed;
        layers
    }

    /// True when the opened map has a record that was followed.
    pub(crate) fn has_followed(&self) -> bool {
        self.followed.is_some()
    }

    /// True when stored hits could not follow, so the next Save drops them.
    pub(crate) fn leaves_hits_behind(&self) -> bool {
        self.left_behind
    }

    /// The files that the stored hits were layered from, as far as they are still the same, with
    /// their checksums. A copy of those hits is worth little without them.
    pub(crate) fn sounds(&self, hits: &Hitsounds, root: &Path, pending: &Pending) -> BTreeMap<PathBuf, String> {
        let moments = self.current.iter().chain(&self.pending).flat_map(|revision| &revision.moments);
        let voices = moments.flat_map(|moment| moment.sources.iter().chain(moment.source_moments.iter().flat_map(|group| &group.voices)));
        let wanted: BTreeSet<_> = voices.map(|voice| (&voice.lane, &voice.digest)).collect();
        let file = |(lane, digest): (&String, &String)| {
            let lane = hits.lane(&lane_identity(lane)?).filter(|lane| matches!(lane.source, LaneSource::File(_)))?;
            let path = crate::sample_path(lane, root, pending, Path::new(""), &[]).ok()?;
            (sample_digest(&path).as_ref() == Ok(digest)).then(|| (path, digest.clone()))
        };
        wanted.into_iter().filter_map(file).collect()
    }
}

impl Revision {
    fn follow(&self, document: &Document, digest: String, step: i64) -> (Option<Self>, Layers) {
        let file = &document.file;
        let objects = file.hit_objects();
        // Of the circles HS mode could have made, those with no other one in their ms.
        let centered: HashMap<_, _> =
            circles_by_time(file).into_values().flat_map(|lines| lines.iter().map(|line| (*line, lines.len() == 1)).collect::<Vec<_>>()).collect();
        let now = hit_points(document.composer.hitsounds(), &numbers(file));
        let recorded: Vec<_> = self.moments.iter().map(AuthoredMoment::point).collect();
        let matches = matched(&recorded, &now, step);
        let times = times_now(&recorded, &now, &matches, step);
        let (mut moments, mut layers, mut split) = (Vec::new(), Layers::default(), BTreeSet::new());
        for ((saved, time), found) in self.moments.iter().zip(&times).zip(matches) {
            let followed = found.and_then(|found| {
                let line = objects[now[found].object].line();
                let alone = centered.get(&line).copied();
                Some((saved.moved_to(now[found].object, now[found].time, alone, file)?, line))
            });
            let Some((moment, line)) = followed else {
                layers.missed.push(*time);
                continue;
            };
            if moment.authored_time_bits.is_some() {
                layers.owned.insert(line);
            }
            if !saved.source_moments.is_empty() {
                split.insert(line);
            }
            moments.push(moment);
        }
        // Hits inside one ms are stored as a whole with the loose hits beside them: all or none.
        if self.moments.iter().filter(|moment| !moment.source_moments.is_empty()).count() != split.len() {
            return (None, Layers { missed: times, ..Layers::default() });
        }
        let split_ownership = HsCircleOwnership::capture(file, file.original_bytes(), &split);
        let followed = Self { map_digest: digest, moments, split_loose: self.split_loose.clone(), split_ownership };
        ((!followed.moments.is_empty()).then_some(followed), layers)
    }
}

impl AuthoredMoment {
    fn point(&self) -> Point {
        let plays = self.output.iter().map(|voice| (voice.lane.clone(), voice.volume)).collect();
        Point { time: f64::from_bits(self.time_bits), object: self.object, key: Key::Hit(self.node, plays) }
    }

    /// This hit at `time` on object number `object`. `alone` is set for a circle that HS mode could
    /// have made, the only kind with exact times of its own: whether no other one is in its ms.
    /// With another one there, a single hit plays at the time of the circle.
    fn moved_to(&self, object: usize, time: f64, alone: Option<bool>, file: &OsuFile) -> Option<Self> {
        let by = time - f64::from_bits(self.time_bits);
        let exact = |bits: u64| {
            let exact = f64::from_bits(bits) + by;
            let same_ms = || hs_group_time(file, SongTime::from_ms(exact)) == hs_group_time(file, SongTime::from_ms(time));
            (exact.is_finite() && (exact - time).abs() <= 0.5 && same_ms()).then(|| exact.to_bits())
        };
        let mut moved = self.clone();
        (moved.object, moved.time_bits) = (object, time.to_bits());
        moved.authored_time_bits = self.authored_time_bits.filter(|_| alone == Some(true)).and_then(exact);
        if alone.is_none() && !self.source_moments.is_empty() {
            return None;
        }
        for source in &mut moved.source_moments {
            source.time_bits = exact(source.time_bits)?;
        }
        Some(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Circles that HS mode made, in a map without other objects.
    fn circles(times: impl IntoIterator<Item = i64>) -> Vec<Point> {
        times.into_iter().enumerate().map(|(object, time)| Point { time: time as f64, object, key: Key::Circle }).collect()
    }

    fn hit(time: f64, volume: i32) -> Point {
        Point { time, object: 0, key: Key::Hit(None, vec![("Standard|soft-hitclap2.wav".into(), volume)]) }
    }

    /// The ends of sliders that all sound alike, each with the number of its slider.
    fn ends(sliders: impl IntoIterator<Item = (usize, i64)>) -> Vec<Point> {
        let key = Key::Hit(Some(1), vec![("Skin|normal-hitnormal".into(), 70)]);
        sliders.into_iter().map(|(object, time)| Point { time: time as f64, object, key: key.clone() }).collect()
    }

    /// 250 circles in a rhythm that does not repeat.
    fn rhythm() -> Vec<i64> {
        (0..250).map(|n| n * 250 + (n * n) % 7 * 31).collect()
    }

    #[test]
    fn many_circles_agree_on_one_step() {
        let recorded = circles(rhythm());
        for by in [6, -6, 1, 1500] {
            assert_eq!(step(&recorded, &circles(rhythm().iter().map(|time| time + by))), by, "{by} ms");
        }
        assert_eq!(step(&recorded, &recorded), 0);
        // The same in a steady rhythm, where a step to the next circle has nearly as many votes.
        let steady: Vec<_> = (0..250).map(|n| n * 250).collect();
        for by in [6, -6] {
            assert_eq!(step(&circles(steady.clone()), &circles(steady.iter().map(|time| time + by))), by, "{by} ms");
        }
    }

    #[test]
    fn a_step_needs_three_votes_and_more_than_half_and_a_tie_goes_to_the_smallest() {
        let moved = |times: &[i64], by: i64| circles(times.iter().map(|time| time + by));
        assert_eq!(step(&circles([0, 1000]), &circles([6, 1006])), 0, "two votes");
        assert_eq!(step(&circles([0, 1000, 2100]), &circles([6, 1006, 2106])), 6);
        assert_eq!(step(&circles([0, 1000, 2100, 3300, 4700, 5900]), &circles([6, 1006, 2106])), 0, "half is not more than half");
        let times = [0, 1000, 2100, 3300];
        for (steps, wins) in [([5, -10], 5), ([-5, 10], -5), ([8, -8], -8)] {
            let mut now = [moved(&times, steps[0]), moved(&times, steps[1])].concat();
            // New objects before them: the numbers say nothing.
            now.iter_mut().for_each(|point| point.object += 10);
            assert_eq!(step(&circles(times), &now), wins, "{steps:?}");
        }
        assert_eq!(step(&circles([0, 1000, 2100, 3300]), &[moved(&[0, 1000], 0), moved(&times, 40)].concat()), 0, "half did not move");
        // Two circles stacked at one time are no second vote.
        assert_eq!(step(&circles([0, 1000]), &circles([6, 6, 1006, 1006])), 0);
        assert_eq!(step(&[], &circles([1])), 0);
    }

    /// Alike sliders end every second from 1.5 s on. This is the hard case: each hit has alike ones
    /// at every distance.
    fn steady(sliders: impl IntoIterator<Item = usize>, by: i64, added_before: usize) -> Vec<Point> {
        ends(sliders.into_iter().map(|n| (n + added_before, 1500 + 1000 * n as i64 + by)))
    }

    #[test]
    fn a_new_offset_in_a_steady_rhythm_is_only_believed_when_nothing_else_fits_as_well() {
        for (by, added_before, sure) in [
            (6, 0, 6),
            (-20, 0, -20),
            (300, 0, 300),
            (700, 0, 700),
            (-700, 0, -700),
            (1006, 0, 1006),
            // The numbers now say one slider earlier, which fits all hits but the first.
            (6, 1, 6),
            (-20, 1, -20),
            (300, 1, 0),
            (700, 1, 0),
        ] {
            assert_eq!(step(&steady(0..14, 0, 0), &steady(0..14, by, added_before)), sure, "all recorded: {by} ms, {added_before} added");
        }
        // Between the recorded sliders are others that sound the same.
        let some = steady([1, 3, 5, 7, 9], 0, 0);
        for (by, added_before, sure) in [(6, 0, 6), (6, 1, 0), (300, 0, 0), (300, 1, 0), (700, 0, 0), (700, 1, 0), (1006, 0, 0)] {
            assert_eq!(step(&some, &steady(0..14, by, added_before)), sure, "some recorded: {by} ms, {added_before} added");
        }
        // A small step stays sure when osu! also changed one of them.
        let mut now = steady(0..14, 6, 0);
        now[5].key = Key::Circle;
        assert_eq!(step(&some, &now), 6);
    }

    #[test]
    fn a_new_offset_is_followed_past_new_objects_in_a_rhythm_that_does_not_repeat() {
        let recorded = circles(rhythm());
        let moved = |by: i64, added_before: usize| -> Vec<Point> {
            circles(rhythm()).into_iter().map(|point| Point { time: point.time + by as f64, object: point.object + added_before, ..point }).collect()
        };
        assert_eq!(step(&recorded, &moved(6, 3)), 6);
        assert_eq!(step(&recorded, &moved(700, 0)), 700);
        assert_eq!(step(&recorded, &moved(700, 3)), 0, "a big step needs the numbers");
        let half_way: Vec<_> = moved(700, 0).into_iter().map(|point| Point { object: point.object + usize::from(point.object > 150), ..point }).collect();
        assert_eq!(step(&recorded, &half_way), 700, "most objects have their number");
    }

    /// 200 circles in the rhythm of a song: one, two, five, two and one half beats apart.
    fn song() -> Vec<i64> {
        let gaps = [250, 500, 1250, 500, 250].into_iter().cycle();
        gaps.scan(1000, |next, gap| Some(std::mem::replace(next, *next + gap))).take(200).collect()
    }

    #[test]
    fn a_later_part_that_moved_is_followed_and_the_rest_is_found_where_it_was() {
        let recorded = circles(song());
        // Moved by whole beats, most circles play where another one played before.
        for (from, by) in [(0, 500), (0, -500), (40, 10), (120, 10), (120, -10), (120, 300), (120, 500), (190, 500)] {
            let now = circles(song().into_iter().enumerate().map(|(n, time)| if n < from { time } else { time + by }));
            assert_eq!(step(&recorded, &now), by, "from circle {from} by {by} ms");
            assert!(matched(&recorded, &now, by).into_iter().eq((0..200).map(Some)), "from circle {from} by {by} ms");
        }
        // The same with one circle on every half beat, as in many hitsound difficulties.
        let steady = |by: i64| circles((0..200).map(|n| 250 * n + if n < 120 { 0 } else { by }));
        for by in [10, 62, 255, 300] {
            assert_eq!(step(&steady(0), &steady(by)), by);
            assert!(matched(&steady(0), &steady(by), by).into_iter().eq((0..200).map(Some)), "{by} ms");
        }
    }

    #[test]
    fn hits_that_stayed_are_found_when_a_few_moved_and_the_objects_behind_those_got_other_numbers() {
        let layered = |n: usize| Key::Hit(None, vec![(format!("Standard|soft-hitclap{}.wav", n + 30), 70)]);
        let recorded: Vec<_> = (0..12).map(|n| Point { time: 1000. * n as f64, object: n, key: layered(n) }).collect();
        let by = |n: usize| if (3..6).contains(&n) { 100. } else { 0. };
        let hits =
            |numbers: fn(usize) -> usize| recorded.iter().enumerate().map(move |(n, hit)| Point { time: hit.time + by(n), object: numbers(n), ..hit.clone() });
        // osu! deleted the one behind the three it moved, or added one there.
        let deleted: Vec<_> = hits(|n| n - usize::from(n > 6)).enumerate().filter(|(n, _)| *n != 6).map(|(_, hit)| hit).collect();
        let mut added: Vec<_> = hits(|n| n + usize::from(n > 5)).collect();
        added.insert(6, Point { time: 5500., object: 6, key: Key::Circle });
        assert_eq!((step(&recorded, &deleted), step(&recorded, &added)), (100, 100));
        let found = |now: &[Point]| matched(&recorded, now, 100).into_iter().map(|found| found.map(|found| now[found].key.clone())).collect::<Vec<_>>();
        let all = |but: Option<usize>| (0..12).map(|n| (Some(n) != but).then(|| layered(n))).collect::<Vec<_>>();
        assert_eq!(found(&deleted), all(Some(6)));
        assert_eq!(found(&added), all(None));
    }

    #[test]
    fn a_short_and_a_long_move_that_both_fit_are_not_told_apart_by_alike_hits() {
        let recorded = steady([3, 5, 7, 9], 0, 0);
        // A long one ends 6 ms behind the next slider, or a slider was added before a short one.
        // One of the recorded hits changed as well.
        for (by, added_before) in [(1006, 0), (6, 1)] {
            let mut now = steady(0..14, by, added_before);
            now[9].key = Key::Hit(Some(1), vec![("Skin|normal-hitfinish".into(), 70)]);
            assert_eq!(step(&recorded, &now), 0, "{by} ms, {added_before} added");
        }
    }

    #[test]
    fn alike_hits_further_on_are_no_move_when_osu_changed_or_deleted_the_recorded_ones() {
        let recorded = steady([1, 3, 5], 0, 0);
        let layered = [hit(20_000., 70), hit(21_300., 60)];
        // Another sound on all three or on two. The object before them is still there, or it is not
        // and the next slider has the number of the changed one.
        for changed in [&[1, 3, 5][..], &[1, 3]] {
            for deleted in [0, 1] {
                let mut now = steady(0..7, 0, 0);
                changed.iter().for_each(|n| now[*n].key = Key::Hit(Some(1), vec![("Skin|normal-hitfinish".into(), 70)]));
                let now: Vec<_> = now.into_iter().skip(deleted).map(|point| Point { object: point.object - deleted, ..point }).collect();
                assert_eq!(step(&recorded, &now), 0, "{changed:?}, {deleted} deleted");
                // Two layered hits that did not change say nothing else.
                assert_eq!(step(&[&recorded[..], &layered].concat(), &[&now[..], &layered].concat()), 0, "{changed:?}, {deleted} deleted");
            }
        }
        // The part they were in is gone, and the next one is the same, in this rhythm and in another.
        assert_eq!(step(&recorded, &steady(0..7, 7000, 0)), 0);
        let part = [(1, 2500), (3, 4100), (5, 6500)];
        assert_eq!(step(&ends(part), &ends(part.map(|(object, time)| (object, time + 7000)))), 0);
    }

    #[test]
    fn circles_of_the_mapper_are_not_taken_for_deleted_ones_of_dawsu() {
        // dawsu!'s four circles come before the mapper's, and osu! deleted three of them.
        assert_eq!(step(&circles([1000, 1500, 2000, 2500]), &circles([2500, 3000, 3500, 4000, 4500])), 0);
        // They take turns, and osu! deleted three of dawsu!'s five.
        let all = circles((0..10).map(|n| 1000 + 500 * n));
        let made: Vec<_> = all.iter().step_by(2).cloned().collect();
        let left = all.iter().map(|point| point.time as i64).filter(|time| ![1000, 3000, 5000].contains(time));
        assert_eq!(step(&made, &circles(left)), 0);
    }

    #[test]
    fn a_hit_is_matched_only_when_nothing_else_could_be_it() {
        let recorded = [hit(1000., 70), hit(2466.67, 70)];
        assert_eq!(matched(&recorded, &[hit(1000., 70), hit(2467.3, 70)], 0), [Some(0), Some(1)], "osu! rounds a slider's length");
        assert_eq!(matched(&recorded, &[hit(1000., 71), hit(2468., 70)], 0), [None, None], "another volume, another time");
        let another = Point { object: 5, ..hit(1000., 70) };
        assert_eq!(matched(&recorded, &[hit(1006., 70), another, hit(2472.67, 70)], 6), [Some(0), Some(2)]);
        assert_eq!(matched(&recorded[..1], &[hit(1000., 70), hit(1000., 70)], 0), [None], "one recorded, two there");
        let twice = [hit(1000., 70), hit(1000., 70)];
        assert_eq!(matched(&twice, &twice, 0), [Some(0), Some(1)], "as many as were recorded, in the order of the file");
        assert_eq!(matched(&twice, &twice[..1], 0), [None, None], "one of two is gone");
        assert_eq!(matched(&[hit(1000., 70), hit(1002., 70)], &[hit(1001., 70)], 0), [None, None], "both want the same one");
    }
}
