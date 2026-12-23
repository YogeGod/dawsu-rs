//! Follows what the last Save stored onto the map osu! saved since. A hit goes to the hit at the
//! same time and slider part that still plays what was recorded, and only when there is no other
//! it could be. Whatever is not certain stays as osu! saved it.

use super::{AuthoredMoment, Recovery, Revision, location};
use crate::Document;
use crate::project::{HsCircleOwnership, circles_by_time, lane_key};
use dawsu_foundation::{SongTime, digest::sha256_hex};
use dawsu_hitsounding::{Hitsounds, hs::hs_group_time};
use dawsu_osu_format::{LineId, OsuFile};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// At most this many recorded points vote for how far the whole map moved.
const VOTERS: usize = 200;
/// Fewer hits than this that moved alike prove nothing.
const MIN_VOTES: usize = 3;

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
    pub key: Key,
}

/// The points of the opened map that a recorded hit can be, and the object of each one.
pub(crate) fn hit_points(hits: &Hitsounds) -> (Vec<Point>, Vec<LineId>) {
    let found = hits.moments().iter().filter_map(|moment| {
        let (line, node) = location(moment.place())?;
        let plays = moment.hits().map(|lane| (lane_key(lane), moment.hit_volume(lane))).collect();
        Some((Point { time: moment.time().ms(), key: Key::Hit(node, plays) }, line))
    });
    found.unzip()
}

/// By how many ms the whole map moved since the points were recorded: 0 when at least half of them
/// are still in place, or when too few moved alike to be sure.
pub(crate) fn step(recorded: &[Point], now: &[Point]) -> i64 {
    let mut times = BTreeMap::<&Key, Vec<f64>>::new();
    for point in now {
        times.entry(&point.key).or_default().push(point.time);
    }
    times.values_mut().for_each(|times| times.sort_by(f64::total_cmp));
    let voters: Vec<_> = recorded
        .iter()
        .step_by(recorded.len().div_ceil(VOTERS).max(1))
        .map(|point| (point.time, times.get(&point.key).map_or(&[][..], Vec::as_slice)))
        .collect();
    let in_place = voters.iter().filter(|(then, now)| now.iter().any(|now| (now - then).abs() < 1.0)).count();
    if in_place * 2 >= voters.len() {
        return 0;
    }
    let mut votes = HashMap::<i64, usize>::new();
    for (then, now) in &voters {
        // Sorted times give sorted steps, so each voter counts once for each step.
        let mut steps: Vec<_> = now.iter().map(|now| (now - then).round() as i64).collect();
        steps.dedup();
        steps.into_iter().for_each(|step| *votes.entry(step).or_default() += 1);
    }
    votes
        .into_iter()
        .filter(|(_, votes)| *votes >= MIN_VOTES && votes * 2 > voters.len())
        .max_by_key(|(step, votes)| (*votes, Reverse(step.unsigned_abs()), Reverse(*step)))
        .map_or(0, |(step, _)| step)
}

/// Which point of `now` each recorded point is, on a map that moved by `step`. Both lists are in
/// the order of the file. Alike points are told apart by that order, but only when there are
/// exactly as many as were recorded.
pub(crate) fn matched(recorded: &[Point], now: &[Point], step: i64) -> Vec<Option<usize>> {
    let mut by_ms = BTreeMap::<(&Key, i64), Vec<usize>>::new();
    for (index, point) in now.iter().enumerate() {
        by_ms.entry((&point.key, point.time.floor() as i64)).or_default().push(index);
    }
    let mut wanted = BTreeMap::<Vec<usize>, Vec<usize>>::new();
    let mut wishes = HashMap::<usize, usize>::new();
    for (index, point) in recorded.iter().enumerate() {
        let time = point.time + step as f64;
        let ms = time.floor() as i64;
        let mut found: Vec<_> = (ms.saturating_sub(1)..=ms.saturating_add(1))
            .filter_map(|ms| by_ms.get(&(&point.key, ms)))
            .flatten()
            .copied()
            .filter(|index| (now[*index].time - time).abs() <= 1.0)
            .collect();
        found.sort_unstable();
        found.iter().for_each(|index| *wishes.entry(*index).or_default() += 1);
        wanted.entry(found).or_default().push(index);
    }
    let mut matches = vec![None; recorded.len()];
    for (found, by) in wanted {
        if found.len() == by.len() && found.iter().all(|index| wishes[index] == by.len()) {
            by.into_iter().zip(found).for_each(|(recorded, now)| matches[recorded] = Some(now));
        }
    }
    matches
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
    pub(crate) fn follow(&mut self, document: &Document, step: i64) -> Result<Layers, String> {
        let bytes = document.file.original_bytes();
        let digest = sha256_hex(bytes);
        (self.followed, self.left_behind) = (None, false);
        if !self.is_elsewhere(&digest) {
            return Ok(Layers::default());
        }
        let (followed, layers) = match self.current.as_ref().filter(|revision| self.before.is_none() && !revision.moments.is_empty()) {
            Some(current) => current.follow(document, digest, step)?,
            // A Save was cut off before osu! saved. Nothing says which of its two sides osu! had.
            None => {
                let stored = self.current.iter().chain(&self.pending).find(|revision| !revision.moments.is_empty());
                let missed = stored.into_iter().flat_map(|revision| &revision.moments).map(|moment| moment.point().time).collect();
                (None, Layers { missed, ..Layers::default() })
            }
        };
        self.left_behind = !layers.missed.is_empty();
        self.followed = followed;
        Ok(layers)
    }

    /// True when the opened map has a record that was followed.
    pub(crate) fn has_followed(&self) -> bool {
        self.followed.is_some()
    }

    /// True when stored hits could not follow, so the next Save drops them.
    pub(crate) fn leaves_hits_behind(&self) -> bool {
        self.left_behind
    }
}

impl Revision {
    fn follow(&self, document: &Document, digest: String, step: i64) -> Result<(Option<Self>, Layers), String> {
        let (file, hits) = (&document.file, document.composer.hitsounds());
        let objects = file.hit_objects();
        let ordinals: HashMap<_, _> = objects.iter().enumerate().map(|(ordinal, object)| (object.line(), ordinal)).collect();
        // Of the circles HS mode could have made, those with no other one in their ms.
        let centered: HashMap<_, _> =
            circles_by_time(file).into_values().flat_map(|lines| lines.iter().map(|line| (*line, lines.len() == 1)).collect::<Vec<_>>()).collect();
        let (now, places) = hit_points(hits);
        let recorded: Vec<_> = self.moments.iter().map(AuthoredMoment::point).collect();
        let (mut moments, mut layers, mut split) = (Vec::new(), Layers::default(), BTreeSet::new());
        for ((saved, point), found) in self.moments.iter().zip(&recorded).zip(matched(&recorded, &now, step)) {
            let followed = found.and_then(|found| {
                let line = places[found];
                let ordinal = *ordinals.get(&line)?;
                let alone = centered.get(&line).copied();
                Some((saved.moved_to(ordinal, now[found].time, alone, file)?, line))
            });
            let Some((moment, line)) = followed else {
                if saved.lost_its_sound(document) && now.iter().any(|now| saved.is_beside(now, step)) {
                    return Err("An original sample is missing".into());
                }
                layers.missed.push(point.time + step as f64);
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
            return Ok((None, Layers { missed: recorded.iter().map(|point| point.time + step as f64).collect(), ..Layers::default() }));
        }
        let split_ownership = HsCircleOwnership::capture(file, file.original_bytes(), &split);
        let followed = Self { map_digest: digest, moments, split_loose: self.split_loose.clone(), split_ownership };
        Ok(((!followed.moments.is_empty()).then_some(followed), layers))
    }
}

impl AuthoredMoment {
    fn point(&self) -> Point {
        let plays = self.output.iter().map(|voice| (voice.lane.clone(), voice.volume)).collect();
        Point { time: f64::from_bits(self.time_bits), key: Key::Hit(self.node, plays) }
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

    /// Whether the hit played a file of its own name that is gone. It then plays something else
    /// although osu! did not change it.
    fn lost_its_sound(&self, document: &Document) -> bool {
        let is_there = |name: &str| document.files.iter().any(|file| file.eq_ignore_ascii_case(name)) || document.pending.get(name).is_some();
        self.output.iter().filter_map(|voice| voice.lane.strip_prefix("File|")).any(|name| !is_there(name))
    }

    fn is_beside(&self, now: &Point, step: i64) -> bool {
        matches!(&now.key, Key::Hit(node, _) if *node == self.node) && (now.time - f64::from_bits(self.time_bits) - step as f64).abs() <= 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circles(times: impl IntoIterator<Item = i64>) -> Vec<Point> {
        times.into_iter().map(|time| Point { time: time as f64, key: Key::Circle }).collect()
    }

    fn hit(time: f64, volume: i32) -> Point {
        Point { time, key: Key::Hit(None, vec![("Standard|soft-hitclap2.wav".into(), volume)]) }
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
            let now = [moved(&times, steps[0]), moved(&times, steps[1])].concat();
            assert_eq!(step(&circles(times), &now), wins, "{steps:?}");
        }
        assert_eq!(step(&circles([0, 1000, 2100, 3300]), &[moved(&[0, 1000], 0), moved(&times, 40)].concat()), 0, "half did not move");
        // Two circles stacked at one time are no second vote.
        assert_eq!(step(&circles([0, 1000]), &circles([6, 6, 1006, 1006])), 0);
        assert_eq!(step(&[], &circles([1])), 0);
    }

    #[test]
    fn a_hit_is_matched_only_when_nothing_else_could_be_it() {
        let recorded = [hit(1000., 70), hit(2466.67, 70)];
        assert_eq!(matched(&recorded, &[hit(1000., 70), hit(2467.3, 70)], 0), [Some(0), Some(1)], "osu! rounds a slider's length");
        assert_eq!(matched(&recorded, &[hit(1000., 71), hit(2468., 70)], 0), [None, None], "another volume, another time");
        assert_eq!(matched(&recorded, &[hit(1006., 70), hit(1000., 70), hit(2472.67, 70)], 6), [Some(0), Some(2)]);
        assert_eq!(matched(&recorded[..1], &[hit(1000., 70), hit(1000., 70)], 0), [None], "one recorded, two there");
        let twice = [hit(1000., 70), hit(1000., 70)];
        assert_eq!(matched(&twice, &twice, 0), [Some(0), Some(1)], "as many as were recorded, in the order of the file");
        assert_eq!(matched(&twice, &twice[..1], 0), [None, None], "one of two is gone");
        assert_eq!(matched(&[hit(1000., 70), hit(1002., 70)], &[hit(1001., 70)], 0), [None, None], "both want the same one");
    }
}
