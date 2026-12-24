//! Hits that come from another version of the same difficulty, as in Export to osu!. They are matched
//! by their time alone, so after a change in the map one can land on an object that it was never for.

use super::super::{hitnormal, state_at};
use super::{Change, Parts, Read, Spot, own_sounds};
use crate::lazer::control_points::CONTROL_POINT_LENIENCY;
use crate::model::Moment;
use std::collections::{BTreeMap, BTreeSet};

/// How far from its time, in ms, a hit still lands on an object: the leniency of `CopyOptions`.
const LANDS: f64 = 5.0;

type Moments<'a> = BTreeMap<Spot, &'a Moment>;

/// Adds to `found` what new objects play, and all of the objects at a time where other ones were
/// before: one of two circles at one time was deleted or added, or a pattern moved there.
pub(super) fn keep_sounds(
    found: &mut BTreeMap<Spot, Change>,
    (last, now): (&Read, &Read),
    (before, after): (&Moments, &Moments),
    paired: &BTreeMap<usize, usize>,
) {
    // The end of a slider or spinner that got longer or shorter is a new hit, unless its time is the same.
    let partner = |spot: Spot| {
        let was = (*paired.get(&spot.0)?, spot.1);
        let moved = after.get(&spot)?.time().ms() - before.get(&was)?.time().ms();
        let object_moved = now.objects.get(spot.0)?.time - last.objects.get(was.0)?.time;
        (moved.abs() <= LANDS || (moved - object_moved).abs() <= LANDS).then_some(was)
    };
    let (times_before, times_after) = (by_time(before), by_time(after));
    for (&spot, &moment) in after {
        let ms = moment.time().ms();
        let (was, is) = (near(&times_before, ms), near(&times_after, ms));
        let partners: BTreeSet<Spot> = is.iter().filter_map(|(_, spot)| partner(*spot)).collect();
        let same = if partners.is_empty() { was.len() == is.len() } else { was.len() == is.len() && was.iter().all(|(_, spot)| partners.contains(spot)) };
        if !was.is_empty() && !same {
            let parts = if spot.1 == 0 { Parts::HIT.with(Parts::BODY_SOUNDS).with(Parts::BODY_VOLUME) } else { Parts::HIT };
            // Not fresh: that the project plays one of these sounds too does not make the hit its own.
            found.insert(spot, Change { parts, ..Change::default() });
        } else if partner(spot).is_none() {
            // With a sound of its own the mapper chose all of them, so none of the project's joins it.
            let own = own_sounds(moment.hits());
            let own = if own.is_empty() { own } else { own.with(Parts::ADDITIONS) };
            let sounds = found.get(&spot).map(|change| change.parts).unwrap_or_default().with(own);
            let parts = sounds.with(unlike_the_line(last, spot, moment));
            found.insert(spot, Change { parts, fresh: parts, new: false });
        }
    }
}

/// The number, set and volume of a new hit that the timing lines of `last` do not give it.
fn unlike_the_line(last: &Read, spot: Spot, moment: &Moment) -> Parts {
    let line = state_at(&last.lines, moment.time().ms() + CONTROL_POINT_LENIENCY);
    let plain = hitnormal(line.set, line.index);
    let mut parts = Parts::default();
    if moment.hits().any(|lane| Parts::of(lane) == Parts::NORMAL && *lane != plain) {
        parts = parts.with(if spot.1 == 0 { Parts::NORMAL.with(Parts::BODY_SOUNDS) } else { Parts::NORMAL });
    }
    if moment.volume() != line.volume {
        parts = parts.with(if spot.1 == 0 { Parts::VOLUME.with(Parts::BODY_VOLUME) } else { Parts::VOLUME });
    }
    parts
}

fn by_time(moments: &Moments) -> Vec<(f64, Spot)> {
    let mut times: Vec<_> = moments.iter().map(|(spot, moment)| (moment.time().ms(), *spot)).collect();
    times.sort_by(|a, b| a.0.total_cmp(&b.0));
    times
}

/// Those of `times` where a hit at `ms` lands.
fn near(times: &[(f64, Spot)], ms: f64) -> &[(f64, Spot)] {
    let from = times.partition_point(|(time, _)| *time < ms - LANDS);
    let to = times.partition_point(|(time, _)| *time <= ms + LANDS);
    &times[from..to]
}
