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
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A circle that a Save made for loose hits since the map was opened.
struct Made {
    /// Its number among the known moments.
    known: usize,
    /// The file time of the loose hits.
    group: i64,
    /// Where osu! has it, unless osu! deleted it.
    now: Option<OwnCircle>,
}

pub(super) struct OwnCircles {
    made: Vec<Made>,
    /// The circles in osu!'s version that dawsu! made.
    pub(super) lines: BTreeSet<LineId>,
    /// Which known moment each moment of osu!'s version is.
    pub(super) known_of: Vec<Option<usize>>,
}

/// One circle to look for.
struct Wanted {
    line: LineId,
    time: i64,
    made: bool,
    /// No other circle in the middle of the screen plays at its time.
    alone: bool,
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

fn texts(file: &OsuFile) -> HashMap<LineId, &[u8]> {
    file.lines().map(|line| (line.id(), line.content())).collect()
}

/// `known` is the map as dawsu! last read or wrote it, `disk` osu!'s version with its `incoming`
/// hits.
pub(super) fn find(doc: &Document, known: &Known, disk: &OsuFile, incoming: &Hitsounds) -> OwnCircles {
    let mut wanted = wanted(doc, known);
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
    let group: HashMap<_, _> = known.file.hit_objects().iter().map(|object| (object.line(), object.time().round_ties_even() as i64)).collect();
    let made: Vec<_> = wanted
        .iter()
        .filter(|circle| circle.made)
        .filter_map(|circle| {
            let now = circle.found.and_then(|(line, step)| Some(OwnCircle { moment: *after.get(&line)?, step }));
            Some(Made { known: *before.get(&circle.line)?, group: *group.get(&circle.line)?, now })
        })
        .collect();
    let lines = wanted.iter().filter_map(|circle| Some(circle.found?.0)).collect();
    let known_of = known_of(&known.hits, incoming, &made);
    OwnCircles { made, lines, known_of }
}

fn points(known: &Known) -> Vec<follow::Point> {
    follow::hit_points(&known.hits, &follow::numbers(&known.file))
}

fn wanted(doc: &Document, known: &Known) -> Vec<Wanted> {
    // The line numbers of the opened file only count while no Save has changed it.
    let mine = if doc.compile_base.original_bytes() == known.file.original_bytes() {
        doc.owned_hs_circles.clone()
    } else {
        doc.saved_circles.as_ref().map(|circles| circles.verified_lines(&known.file)).unwrap_or_default()
    };
    if mine.is_empty() {
        return Vec::new();
    }
    let opened = circles_by_time(&doc.compile_base);
    let opened = |time: &i64| opened.get(time).map_or(0, |lines| lines.iter().filter(|line| doc.owned_hs_circles.contains(line)).count());
    let mut wanted = Vec::new();
    for (time, lines) in circles_by_time(&known.file) {
        let on_hits = opened(&time);
        let alone = lines.len() == 1;
        for (index, line) in lines.into_iter().filter(|line| mine.contains(line)).enumerate() {
            wanted.push(Wanted { line, time, made: index >= on_hits, alone, found: None });
        }
    }
    wanted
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
    /// For [`dawsu_hitsounding::reanchor::Reanchor::with_own_circles`].
    pub(super) fn anchors(&self) -> BTreeMap<i64, OwnCircle> {
        self.made.iter().filter_map(|circle| Some((circle.group, circle.now?))).collect()
    }

    /// The known moments that no hit in dawsu! sits on.
    pub(super) fn known_moments(&self) -> BTreeSet<usize> {
        self.made.iter().map(|circle| circle.known).collect()
    }

    /// The circles whose sound osu! changed while the loose hits in dawsu! say something else, and
    /// the times of the loose hits whose circle osu! deleted.
    pub(super) fn changed(&self, doc: &Document, known: &Hitsounds, incoming: &Hitsounds) -> (usize, Vec<f64>) {
        if self.made.is_empty() {
            return (0, Vec::new());
        }
        let mut loose = BTreeMap::<i64, Vec<&Moment>>::new();
        for moment in doc.composer.hitsounds().moments().iter().filter(|m| m.place() == Place::NoObject && m.hits().next().is_some()) {
            loose.entry(hs_group_time(&doc.compile_base, moment.time())).or_default().push(moment);
        }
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
