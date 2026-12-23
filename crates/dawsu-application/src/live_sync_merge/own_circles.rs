//! The circles that Hitsounding mode made, found again in the version of the map that osu! saved.
//! A hit drawn where the map has no object stays loose in dawsu! after a Save: the circle that the
//! Save made for it is only in the file.

use super::Known;
use crate::Document;
use crate::gain_recovery::follow;
use crate::project::circles_by_time;
use dawsu_hitsounding::reanchor::{OwnCircle, match_moments_except};
use dawsu_hitsounding::{Hitsounds, Moment, Place, hs::hs_group_time};
use dawsu_osu_format::{LineId, OsuFile};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// A circle that a Save made for loose hits since the map was opened.
struct Made {
    /// Its number among the known moments.
    known: usize,
    /// The file time of the loose hits.
    group: i64,
    /// Where osu! has it, unless osu! deleted it.
    now: Option<OwnCircle>,
    stands_for: Option<Place>,
}

pub(super) struct OwnCircles {
    made: Vec<Made>,
    /// The circles in osu!'s version that dawsu! made.
    pub(super) lines: BTreeSet<LineId>,
    /// Which known moment each moment of osu!'s version is.
    pub(super) known_of: Vec<Option<usize>>,
    /// The circles of the open map that the last Save took out of the file: they had no hits. In
    /// another Undo step one can have some, and then the next Save makes its circle again.
    pub(super) taken_out: HashSet<Place>,
}

/// One circle to look for.
struct Wanted {
    line: LineId,
    time: i64,
    made: bool,
    /// No other circle in the middle of the screen plays at its time.
    alone: bool,
    /// The empty circle of the open map that it is, see [`OwnCircle::stands_for`].
    stands_for: Option<Place>,
    found: Option<(LineId, i64)>,
}

/// The number of each circle among the moments of `hits`.
fn circle_moments(hits: &Hitsounds) -> HashMap<LineId, usize> {
    let line = |(index, moment): (usize, &Moment)| match moment.place() {
        Place::Circle(id) => Some((id.line(), index)),
        _ => None,
    };
    hits.moments().iter().enumerate().filter_map(line).collect()
}

/// When each object of `file` is, in the whole ms that loose hits are grouped by.
fn group_times(file: &OsuFile) -> HashMap<LineId, i64> {
    file.hit_objects().iter().map(|object| (object.line(), object.time().round_ties_even() as i64)).collect()
}

/// The loose hits, by the time of the circle that a Save makes for them.
fn loose_hits<'a>(doc: &Document, hits: &'a Hitsounds) -> BTreeMap<i64, Vec<&'a Moment>> {
    let mut loose = BTreeMap::<_, Vec<_>>::new();
    for moment in hits.moments().iter().filter(|m| m.place() == Place::NoObject && m.hits().next().is_some()) {
        loose.entry(hs_group_time(&doc.compile_base, moment.time())).or_default().push(moment);
    }
    loose
}

/// The circles without hits.
fn empty_circles(hits: &Hitsounds) -> HashMap<LineId, Place> {
    let empty = hits.moments().iter().filter(|moment| moment.hits().next().is_none());
    empty.filter_map(|moment| Some((line_of(moment)?, moment.place()))).collect()
}

fn texts(file: &OsuFile) -> HashMap<LineId, &[u8]> {
    file.lines().map(|line| (line.id(), line.content())).collect()
}

/// `known` is the map as dawsu! last read or wrote it, `disk` osu!'s version with its `incoming`
/// hits.
pub(super) fn find(doc: &Document, known: &Known, disk: &OsuFile, incoming: &Hitsounds) -> OwnCircles {
    let (mut wanted, taken_out) = wanted(doc, known);
    if !wanted.is_empty() {
        let mut free = circles_by_time(disk);
        let (old, new) = (texts(&known.file), texts(disk));
        // Of two circles at one time only the same line can tell which one is dawsu!'s.
        let mut take = |circle: &Wanted, step: i64| {
            let lines = free.get_mut(&circle.time.saturating_add(step))?;
            let same = lines.iter().position(|line| new.get(line) == old.get(&circle.line));
            let at = same.or_else(|| (circle.alone && lines.len() == 1).then_some(0))?;
            Some((lines.remove(at), step))
        };
        for circle in &mut wanted {
            circle.found = take(circle, 0);
        }
        if wanted.iter().any(|circle| circle.found.is_none()) {
            let step = follow::step(&points(known), &follow::hit_points(incoming, &follow::numbers(disk)));
            for circle in wanted.iter_mut().filter(|circle| step != 0 && circle.found.is_none()) {
                circle.found = take(circle, step);
            }
        }
    }
    let (before, after) = (circle_moments(&known.hits), circle_moments(incoming));
    let group = group_times(&known.file);
    let made: Vec<_> = wanted
        .iter()
        .filter(|circle| circle.made)
        .filter_map(|circle| {
            let stands_for = circle.stands_for;
            let now = circle.found.and_then(|(line, step)| Some(OwnCircle { moment: *after.get(&line)?, step, stands_for }));
            Some(Made { known: *before.get(&circle.line)?, group: *group.get(&circle.line)?, now, stands_for })
        })
        .collect();
    let lines = wanted.iter().filter_map(|circle| Some(circle.found?.0)).collect();
    let known_of = known_of(&known.hits, incoming, &made);
    let mut own = OwnCircles { made, lines, known_of, taken_out };
    own.find_elsewhere(&loose_hits(doc, &own.in_the_map(doc.composer.hitsounds())), &known.hits, incoming);
    own
}

fn points(known: &Known) -> Vec<follow::Point> {
    follow::hit_points(&known.hits, &follow::numbers(&known.file))
}

/// The circles to look for, and [`OwnCircles::taken_out`].
fn wanted(doc: &Document, known: &Known) -> (Vec<Wanted>, HashSet<Place>) {
    // The line numbers of the opened file only count while no Save has changed it.
    let as_opened = doc.compile_base.original_bytes() == known.file.original_bytes();
    let mine = if as_opened {
        doc.owned_hs_circles.clone()
    } else {
        doc.saved_circles.as_ref().map(|circles| circles.verified_lines(&known.file)).unwrap_or_default()
    };
    let (mut wanted, mut taken_out) = (Vec::new(), HashSet::new());
    if mine.is_empty() && doc.owned_hs_circles.is_empty() {
        return (wanted, taken_out);
    }
    let times = group_times(&doc.compile_base);
    let state = |hits| (empty_circles(hits), loose_hits(doc, hits));
    let ((empty, loose), (was_empty, was_loose)) = (state(doc.composer.hitsounds()), state(&doc.written));
    let plays_at = |line: &LineId, loose: &BTreeMap<_, _>| times.get(line).is_some_and(|time| loose.contains_key(time));
    let mut opened = circles_by_time(&doc.compile_base);
    opened.values_mut().for_each(|lines| lines.retain(|line| doc.owned_hs_circles.contains(line)));
    for (time, lines) in circles_by_time(&known.file) {
        let alone = lines.len() == 1;
        let lines: Vec<_> = lines.into_iter().filter(|line| mine.contains(line)).collect();
        let mut own = opened.remove(&time).unwrap_or_default();
        // In Hitsounding mode a Save takes out the circles without hits, and puts the one that it
        // makes for the loose hits last. Outside of it nothing changes here.
        let made_one = own.first().is_some_and(|line| plays_at(line, &was_loose));
        if !as_opened && lines.len() < own.len() + usize::from(made_one) {
            taken_out.extend(own.iter().filter_map(|line| was_empty.get(line)));
            own.retain(|line| !was_empty.contains_key(line));
        }
        // Without such a circle the loose hits have the one that is empty here: two hits in one ms
        // are loose beside it after opening.
        let free = own.iter().rposition(|line| empty.contains_key(line) && plays_at(line, &loose)).filter(|_| lines.len() <= own.len());
        for (index, line) in lines.into_iter().enumerate() {
            let made = index >= own.len() || free == Some(index);
            let stands_for = own.get(index).and_then(|line| empty.get(line)).copied().filter(|_| made);
            wanted.push(Wanted { line, time, made, alone, stands_for, found: None });
        }
    }
    if !as_opened {
        // At these times no circle of dawsu! is left.
        taken_out.extend(opened.values().flatten().filter_map(|line| was_empty.get(line)));
    }
    (wanted, taken_out)
}

fn known_of(known: &Hitsounds, incoming: &Hitsounds, made: &[Made]) -> Vec<Option<usize>> {
    let mut known_of = vec![None; incoming.moments().len()];
    for circle in made {
        if let Some(now) = circle.now {
            known_of[now.moment] = Some(circle.known);
        }
    }
    let taken = made.iter().filter_map(|circle| Some(circle.now?.moment)).collect();
    let made: BTreeSet<_> = made.iter().map(|circle| circle.known).collect();
    let (numbers, others): (Vec<_>, Vec<_>) = known.moments().iter().cloned().enumerate().filter(|(index, _)| !made.contains(index)).unzip();
    for (index, found) in numbers.into_iter().zip(match_moments_except(&others, incoming.moments(), &taken)) {
        if let Some(found) = found {
            known_of[found] = Some(index);
        }
    }
    known_of
}

impl OwnCircles {
    /// `hits` with those loose whose circle the last Save took out of the file.
    pub(super) fn in_the_map(&self, hits: &Hitsounds) -> Hitsounds {
        let mut hits = hits.clone();
        hits.take_off(&self.taken_out);
        hits
    }

    /// osu! may have moved a circle on the screen, or by one ms. Then it is the one that is left
    /// near its time. Save may not take it out of the map there, so it must have one hit to hold.
    fn find_elsewhere(&mut self, loose: &BTreeMap<i64, Vec<&Moment>>, known: &Hitsounds, incoming: &Hitsounds) {
        let holds_one = |circle: &Made| circle.now.is_none() && loose.get(&circle.group).is_some_and(|hits| hits.len() == 1);
        let missing: Vec<_> = self.made.iter_mut().filter(|circle| holds_one(circle)).collect();
        let then: Vec<_> = missing.iter().map(|circle| known.moments()[circle.known].clone()).collect();
        let taken = self.known_of.iter().enumerate().filter_map(|(index, known)| known.map(|_| index)).collect();
        let found = match_moments_except(&then, incoming.moments(), &taken);
        for ((circle, then), found) in missing.into_iter().zip(&then).zip(found) {
            if let Some(moment) = found {
                let step = (incoming.moments()[moment].time().ms() - then.time().ms()).round() as i64;
                circle.now = Some(OwnCircle { moment, step, stands_for: circle.stands_for });
                self.known_of[moment] = Some(circle.known);
            }
        }
    }

    /// Whether osu! left its hit `moment` as dawsu! last read or wrote it. The drawn hits can say
    /// the same in another way: a circle with a clap also has a hitnormal.
    pub(super) fn is_as_known(&self, moment: usize, known: &Hitsounds, incoming: &Hitsounds) -> bool {
        self.known_of[moment].is_some_and(|at| known.moments()[at].plays_like(&incoming.moments()[moment]))
    }

    /// For [`dawsu_hitsounding::reanchor::Reanchor::with_own_circles`].
    pub(super) fn anchors(&self) -> BTreeMap<i64, OwnCircle> {
        self.made.iter().filter_map(|circle| Some((circle.group, circle.now?))).collect()
    }

    /// The file times of the hits whose circle osu! deleted: the map does not have them any more.
    pub(super) fn gone(&self) -> BTreeSet<i64> {
        self.made.iter().filter(|circle| circle.now.is_none()).map(|circle| circle.group).collect()
    }

    /// The known moments that no hit in dawsu! sits on.
    pub(super) fn known_moments(&self) -> BTreeSet<usize> {
        self.made.iter().map(|circle| circle.known).collect()
    }

    /// The circles whose sound osu! changed while the loose hits in dawsu! say something else, and
    /// the times of the loose hits whose circle osu! deleted.
    pub(super) fn changed(&self, doc: &Document, drawn: &Hitsounds, known: &Hitsounds, incoming: &Hitsounds) -> (usize, Vec<f64>) {
        if self.made.is_empty() {
            return (0, Vec::new());
        }
        let loose = loose_hits(doc, drawn);
        let (mut changed, mut without) = (0, Vec::new());
        for circle in &self.made {
            let hits = loose.get(&circle.group).map_or(&[][..], Vec::as_slice);
            match circle.now {
                Some(now) => {
                    let theirs = &incoming.moments()[now.moment];
                    let agree = matches!(hits, [only] if only.plays_like(theirs));
                    changed += usize::from(!agree && !known.moments()[circle.known].plays_like(theirs));
                }
                None => without.extend(hits.iter().map(|moment| moment.time().ms())),
            }
        }
        (changed, without)
    }

    /// Hits that now sit on a circle that a Save made in this session: they were saved here.
    pub(super) fn now_on_circles(&self, hits: &Hitsounds, incoming: &Hitsounds) -> Vec<dawsu_hitsounding::MomentId> {
        let places: BTreeSet<_> = self.made.iter().filter_map(|circle| line_of(&incoming.moments()[circle.now?.moment])).collect();
        let on_one = |moment: &Moment| line_of(moment).is_some_and(|line| places.contains(&line));
        hits.moments().iter().enumerate().filter(|(_, moment)| on_one(moment)).map(|(index, _)| dawsu_hitsounding::MomentId(index)).collect()
    }
}

fn line_of(moment: &Moment) -> Option<LineId> {
    match moment.place() {
        Place::Circle(id) => Some(id.line()),
        _ => None,
    }
}
