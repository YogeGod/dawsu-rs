//! "Keep my edits": which hits of dawsu! stay when osu! saved the map meanwhile. Only a hit that
//! differs from the last Save is an unsaved edit and wins over osu!. A saved one goes with its
//! object, and when osu! changed it, the mapper is asked.

use super::Known;
use super::own_circles::OwnCircles;
use crate::Document;
use dawsu_hitsounding::reanchor::{Reanchor, match_moments_except};
use dawsu_hitsounding::{BodyState, Hitsounds, Moment, MomentId, Place, hs::hs_group_time, place_kind};
use dawsu_live_sync::{ExternalMomentEdit, MomentHitsSnapshot, SyncConflict, ThreeWayMergeResult};
use std::collections::{HashMap, HashSet};

/// What the merge does, and what it says about it.
#[derive(Default)]
pub(super) struct Kept {
    pub(super) plan: ThreeWayMergeResult,
    /// The sound of each slider that differs, by its number in osu!'s version.
    pub(super) bodies: Vec<(usize, BodyState)>,
    /// osu!'s sound of the sliders to ask about.
    pub(super) body_conflicts: HashMap<usize, BodyState>,
    /// Changed here without a Save, and in osu!. The hits here stay.
    pub(super) both: usize,
    /// When the unsaved hits play whose object is gone. They stay without one.
    pub(super) loose: Vec<f64>,
    /// Where they were.
    pub(super) staying: HashSet<Place>,
    /// Hits saved here that went with an object that moved or is gone.
    pub(super) gone: usize,
    /// When the sliders start whose unsaved sound has no slider in osu!'s version.
    pub(super) lost_sliders: Vec<f64>,
}

fn by_place(hits: &Hitsounds) -> HashMap<Place, usize> {
    hits.moments().iter().enumerate().filter(|(_, m)| m.place() != Place::NoObject).map(|(index, m)| (m.place(), index)).collect()
}

/// `hits` are the drawn ones, see [`OwnCircles::in_the_map`].
pub(super) fn plan(doc: &Document, hits: &Hitsounds, known: &Known, incoming: &Hitsounds, reanchor: &Reanchor<'_>, own: &OwnCircles) -> Kept {
    let mut kept = Kept::default();
    let (then, saved) = (known.hits.moments(), by_place(&doc.written));
    let before = match_moments_except(hits.moments(), then, &own.known_moments());
    for (index, partner) in reanchor.moment_partners(hits).into_iter().enumerate() {
        let (id, moment) = (MomentId(index), &hits.moments()[index]);
        if moment.place() == Place::NoObject {
            continue;
        }
        let has_hits = moment.hits().next().is_some();
        let unsaved = saved.get(&moment.place()).map_or(has_hits, |saved| !doc.written.moments()[*saved].is_drawn_like(moment));
        // The map cannot say what is here: layers, or how hard a drum was hit.
        let layered = before[index].is_some_and(|known_at| !then[known_at].plays_like(moment)) || moment.has_strikes();
        let saved_here = layered || doc.delivery.noted.contains(&id);
        let Some(partner) = partner else {
            if unsaved && has_hits {
                kept.loose.push(moment.time().ms());
                kept.staying.insert(moment.place());
            } else if has_hits && saved_here {
                kept.gone += 1;
            }
            continue;
        };
        let theirs = &incoming.moments()[partner];
        if own.is_as_known(partner, &known.hits, incoming) || moment.plays_like(theirs) {
            continue;
        }
        let (time_ms, kind, snapshot) = (theirs.time().ms(), place_kind(theirs.place()), MomentHitsSnapshot::from_moment(theirs));
        if unsaved {
            kept.both += 1;
        } else if saved_here {
            kept.plan.conflicts.push(SyncConflict {
                moment_id: id,
                time_ms,
                place_kind: kind,
                summary: "osu! has another version of this saved hit.".into(),
                local_hits: MomentHitsSnapshot::from_moment(moment),
                incoming_hits: snapshot,
            });
        } else {
            kept.plan.external_edits.push(ExternalMomentEdit { moment_id: id, time_ms, place_kind: kind, snapshot });
        }
    }
    let (changed, without) = own.changed(doc, hits, &known.hits, incoming);
    kept.both += changed;
    kept.loose.extend(without);
    kept.loose.sort_by(f64::total_cmp);
    plan_bodies(doc, known, incoming, reanchor, &mut kept);
    kept
}

fn plan_bodies(doc: &Document, known: &Known, incoming: &Hitsounds, reanchor: &Reanchor<'_>, kept: &mut Kept) {
    let hits = doc.composer.hitsounds();
    let saved: HashMap<_, _> = doc.written.bodies().iter().map(|body| (body.object(), body)).collect();
    let mut partners = vec![None; hits.bodies().len()];
    for (index, old) in reanchor.body_partners(hits).into_iter().enumerate() {
        if let Some(old) = old {
            partners[old] = Some(index);
        }
    }
    let known_of = reanchor.body_partners(&known.hits);
    for (index, body) in hits.bodies().iter().enumerate() {
        let mine = body.state();
        let unsaved = saved.get(&body.object()).map_or(body.is_changed(), |saved| saved.state() != mine);
        let Some(partner) = partners[index] else {
            if unsaved {
                kept.lost_sliders.push(body.start().ms());
            }
            continue;
        };
        let theirs = incoming.bodies()[partner].state();
        if theirs == mine {
            continue;
        }
        let then = known_of[partner].map(|known_at| known.hits.bodies()[known_at].state());
        let changed = then.as_ref() != Some(&theirs);
        let saved_here = then.as_ref() != Some(&mine) || doc.delivery.noted_bodies.contains(&index);
        if changed && !unsaved && !saved_here {
            kept.bodies.push((partner, theirs));
            continue;
        }
        kept.bodies.push((partner, mine));
        if changed && unsaved {
            kept.both += 1;
        } else if changed {
            kept.body_conflicts.insert(partner, theirs);
        }
    }
}

/// When the sliders start that lose an unsaved sound: their own, or that of a tick (`lost_ticks`).
pub(super) fn lost_sliders(doc: &Document, kept: &Kept, lost_ticks: &[f64]) -> Vec<f64> {
    let bodies = doc.composer.hitsounds().bodies();
    let start = |tick: &f64| bodies.iter().find(|body| (body.start().ms()..=body.end().ms()).contains(tick)).map_or(*tick, |body| body.start().ms());
    let mut times: Vec<_> = kept.lost_sliders.iter().copied().chain(lost_ticks.iter().map(start)).collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    times
}

/// Moves `written`, what counts as saved, onto osu!'s version. Only what osu! changed there is
/// taken over, so layers that are saved stay saved. `reanchor` has moved the drawn hits.
pub(super) fn move_written(written: &mut Hitsounds, reanchor: &mut Reanchor<'_>, known: &Known, incoming: &Hitsounds, own: &OwnCircles) {
    written.take_off(&own.taken_out);
    let gone = own.gone();
    for index in 0..written.moments().len() {
        let moment = &written.moments()[index];
        if moment.place() == Place::NoObject && gone.contains(&hs_group_time(&known.file, moment.time())) {
            written.clear_moment_hits(MomentId(index));
        }
    }
    let on_objects: Vec<_> = written.moments().iter().map(|m| m.place() != Place::NoObject).collect();
    let known_bodies = reanchor.body_partners(&known.hits);
    reanchor.apply(written);
    for (index, _) in on_objects.iter().enumerate().filter(|(_, on_object)| **on_object) {
        if written.moment(MomentId(index)).place() == Place::NoObject {
            written.clear_moment_hits(MomentId(index));
        }
    }
    let at = by_place(written);
    for (theirs, known_at) in incoming.moments().iter().zip(&own.known_of) {
        if known_at.is_some_and(|known_at| known.hits.moments()[known_at].plays_like(theirs)) {
            continue;
        }
        if let Some(index) = at.get(&theirs.place()).filter(|index| !written.moments()[**index].plays_like(theirs)) {
            written.set_moment_state(MomentId(*index), theirs.volume(), theirs.hits().map(|lane| (lane.clone(), theirs.hit_volume(lane))));
        }
    }
    for (index, (theirs, known_at)) in incoming.bodies().iter().zip(known_bodies).enumerate() {
        let theirs = theirs.state();
        if known_at.is_none_or(|known_at| known.hits.bodies()[known_at].state() != theirs) && written.bodies()[index].state() != theirs {
            written.set_body_state(index, theirs);
        }
    }
}

/// Whether osu!'s version holds everything that is drawn. Loose hits only count as saved in
/// Hitsounding mode, where the last Save made circles for them.
pub(super) fn nothing_left_to_save(doc: &Document) -> bool {
    let (drawn, written) = (doc.composer.hitsounds(), &doc.written);
    let at = by_place(written);
    let loose =
        |hits: &Hitsounds| -> Vec<Moment> { hits.moments().iter().filter(|m| m.place() == Place::NoObject && m.hits().next().is_some()).cloned().collect() };
    let (mine, saved) = (loose(drawn), loose(written));
    let mut on_objects = drawn.moments().iter().filter(|m| m.place() != Place::NoObject);
    on_objects.all(|m| at.get(&m.place()).is_some_and(|index| written.moments()[*index].is_drawn_like(m)))
        && mine.len() == saved.len()
        && mine.iter().zip(&saved).all(|(a, b)| a.time() == b.time() && a.is_drawn_like(b))
        && drawn.bodies().iter().map(|body| body.state()).eq(written.bodies().iter().map(|body| body.state()))
        && drawn.placements() == written.placements()
        && !doc.pending.has_overwrite()
}
