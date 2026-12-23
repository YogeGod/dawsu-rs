//! Reanchoring an in-memory [`Hitsounds`] document onto a newly parsed on-disk [`Hitsounds`].
//!
//! When an external editor saves a `.osu` file, hit objects may be inserted, deleted, or
//! reordered, shifting every [`LineId`](dawsu_osu_format::LineId) and therefore every [`ObjectId`].
//! [`Hitsounds::reanchor_to_disk`] remaps existing moments and slider bodies onto the new
//! on-disk object identities and baselines while preserving unsaved local hits and keeping all
//! [`MomentId`] indices (referenced by sound-set placements) valid.

use crate::model::{Hitsounds, Moment, MomentId, ObjectId, Place, with_set};
use dawsu_foundation::SampleIdentity;
use std::collections::BTreeMap;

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

/// Summary returned by [`Hitsounds::reanchor_to_disk`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReanchorReport {
    pub remapped_moments: usize,
    pub orphaned_moments: usize,
    pub added_moments: usize,
    pub remapped_bodies: usize,
    pub added_bodies: usize,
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
    pub fn reanchor_to_disk(&mut self, incoming: &Hitsounds) -> ReanchorReport {
        let mut report = ReanchorReport::default();

        // Refresh mapset folder files and lanes while keeping any local custom/virtual lanes.
        self.folder_files = incoming.folder_files.clone();
        self.object_xs = incoming.object_xs.clone();
        for lane in &incoming.lanes {
            if let Some(existing) = self.lanes.iter_mut().find(|l| l.identity == lane.identity) {
                existing.source = lane.source.clone();
            } else {
                let at = self.lanes.partition_point(|l| l.identity < lane.identity);
                self.lanes.insert(at, lane.clone());
            }
        }

        let mut matched_incoming = vec![false; incoming.moments.len()];
        let mut old_to_new_object: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();

        for moment in &mut self.moments {
            let kind = place_kind(moment.place);
            if kind == PlaceKind::NoObject {
                continue;
            }
            let target_ms = moment.time.ms();
            let best_idx = incoming
                .moments
                .iter()
                .enumerate()
                .filter(|(idx, inc)| !matched_incoming[*idx] && place_kind(inc.place) == kind)
                .filter_map(|(idx, inc)| {
                    let delta = (inc.time.ms() - target_ms).abs();
                    (delta <= REANCHOR_TIME_TOLERANCE_MS).then_some((idx, delta))
                })
                .min_by(|(ia, da), (ib, db)| da.total_cmp(db).then_with(|| ia.cmp(ib)))
                .map(|(idx, _)| idx);

            if let Some(inc_idx) = best_idx {
                matched_incoming[inc_idx] = true;
                let inc = &incoming.moments[inc_idx];
                if let (Some(old_id), Some(new_id)) = (object_of(moment.place), object_of(inc.place)) {
                    old_to_new_object.entry(old_id).or_insert(new_id);
                }
                if moment.place != inc.place || moment.time != inc.time || moment.baseline != inc.baseline {
                    moment.place = inc.place;
                    moment.time = inc.time;
                    moment.baseline = inc.baseline.clone();
                }
                report.remapped_moments += 1;
            } else {
                // Object was deleted on disk: convert to NoObject so unsaved hits are preserved.
                moment.place = Place::NoObject;
                moment.baseline = None;
                report.orphaned_moments += 1;
            }
        }

        // Append brand-new object-backed moments from incoming without shifting existing MomentIds.
        for (idx, inc) in incoming.moments.iter().enumerate() {
            if !matched_incoming[idx] && inc.place != Place::NoObject {
                self.moments.push(inc.clone());
                report.added_moments += 1;
            }
        }

        // Remap and refresh slider bodies while preserving local unsaved edits.
        let old_bodies = std::mem::take(&mut self.bodies);
        let mut used_old_body = vec![false; old_bodies.len()];
        let mut new_bodies = Vec::with_capacity(incoming.bodies.len());
        let mut lanes_to_ensure = Vec::new();

        for inc_body in &incoming.bodies {
            let matched_old = old_bodies
                .iter()
                .enumerate()
                .find(|(idx, old)| !used_old_body[*idx] && old_to_new_object.get(&old.object) == Some(&inc_body.object))
                .map(|(idx, _)| idx)
                .or_else(|| {
                    let target_ms = inc_body.start.ms();
                    old_bodies
                        .iter()
                        .enumerate()
                        .filter(|(idx, _)| !used_old_body[*idx])
                        .filter_map(|(idx, old)| {
                            let delta = (old.start.ms() - target_ms).abs();
                            (delta <= REANCHOR_TIME_TOLERANCE_MS).then_some((idx, delta))
                        })
                        .min_by(|(ia, da), (ib, db)| da.total_cmp(db).then_with(|| ia.cmp(ib)))
                        .map(|(idx, _)| idx)
                });

            let mut next = inc_body.clone();
            if let Some(old_idx) = matched_old {
                used_old_body[old_idx] = true;
                let old = &old_bodies[old_idx];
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
                    next.whistle_lane = old.whistle_lane.clone();
                }
                report.remapped_bodies += 1;
            } else {
                report.added_bodies += 1;
            }

            lanes_to_ensure.push(next.slide.clone());
            lanes_to_ensure.extend(next.tick_events().map(|(_, lane, _)| lane.clone()));
            if next.whistle {
                lanes_to_ensure.push(next.whistle_lane.clone());
            }
            new_bodies.push(next);
        }

        self.bodies = new_bodies;
        for lane in lanes_to_ensure {
            self.ensure_lane(&lane);
        }

        let moment_count = self.moments.len();
        self.placements.retain(|p| p.moment.0 < moment_count);

        report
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
            let cues = crate::cue_list(hits, crate::rules::ClientRules::Stable, &[], &[]);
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
