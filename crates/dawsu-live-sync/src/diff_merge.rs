//! Undo-safe 3-way hitsound diff-merge (`sync_base` vs `current` vs `incoming` on-disk `.osu`).
//!
//! Automatically merges non-overlapping edits, preserves unsaved local hits (converting hits on
//! deleted objects into orphaned [`Place::NoObject`] moments instead of dropping them), and
//! surfaces same-moment conflicts with both snapshots so the UI can offer `"Keep dawsu! | Take osu!"`.

use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::reanchor::{PlaceKind, REANCHOR_TIME_TOLERANCE_MS, place_kind};
use dawsu_hitsounding::{Hitsounds, Moment, MomentId, Place};
use std::collections::BTreeMap;

/// Comparable snapshot of one moment's default volume and per-lane hit volumes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MomentHitsSnapshot {
    pub default_volume: i32,
    pub hits: BTreeMap<SampleIdentity, i32>,
}

impl MomentHitsSnapshot {
    pub fn from_moment(moment: &Moment) -> Self {
        let hits = moment.hits().map(|lane| (lane.clone(), moment.hit_volume(lane))).collect();
        Self { default_volume: moment.volume(), hits }
    }
}

/// One external hitsound edit to auto-apply onto an existing moment in `target`.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalMomentEdit {
    pub moment_id: MomentId,
    pub time_ms: f64,
    pub place_kind: PlaceKind,
    pub snapshot: MomentHitsSnapshot,
}

/// A moment modified on both sides (`osu!stable` and `dawsu!`) since the last shared disk state.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncConflict {
    pub moment_id: MomentId,
    pub time_ms: f64,
    pub place_kind: PlaceKind,
    pub summary: String,
    pub local_hits: MomentHitsSnapshot,
    pub incoming_hits: MomentHitsSnapshot,
}

/// Classification and merge plan returned by [`compute_three_way_merge`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThreeWayMergeResult {
    pub external_edits: Vec<ExternalMomentEdit>,
    pub deleted_clean_moments: Vec<MomentId>,
    pub orphaned_moments: Vec<MomentId>,
    pub conflicts: Vec<SyncConflict>,
    pub auto_applied_count: usize,
    pub local_preserved_count: usize,
    pub added_from_external_count: usize,
    pub orphaned_count: usize,
    pub bodies_changed: bool,
}

impl ThreeWayMergeResult {
    /// True when applying this plan changes hitsounds, objects, or slider bodies relative to `current`.
    pub fn has_external_changes(&self) -> bool {
        !self.external_edits.is_empty()
            || !self.deleted_clean_moments.is_empty()
            || self.added_from_external_count > 0
            || self.orphaned_count > 0
            || self.bodies_changed
    }

    pub fn has_conflicts(&self) -> bool {
        !self.conflicts.is_empty()
    }
}

/// Computes a 3-way hitsound merge plan across `sync_base` (last shared disk snapshot),
/// `current` (in-memory dawsu! document), and `incoming` (newly parsed disk `.osu`).
pub fn compute_three_way_merge(sync_base: &Hitsounds, current: &Hitsounds, incoming: &Hitsounds) -> ThreeWayMergeResult {
    let mut result = ThreeWayMergeResult::default();
    let base_moments = sync_base.moments();
    let cur_moments = current.moments();
    let inc_moments = incoming.moments();

    let base_to_cur = match_object_moments_1to1(base_moments, cur_moments, REANCHOR_TIME_TOLERANCE_MS);
    let base_to_inc = match_object_moments_1to1(base_moments, inc_moments, REANCHOR_TIME_TOLERANCE_MS);

    let mut matched_inc = vec![false; inc_moments.len()];
    let mut matched_cur = vec![false; cur_moments.len()];

    for (base_idx, base_m) in base_moments.iter().enumerate() {
        let kind = place_kind(base_m.place());
        if kind == PlaceKind::NoObject {
            continue;
        }
        let base_snap = MomentHitsSnapshot::from_moment(base_m);

        match (base_to_cur[base_idx], base_to_inc[base_idx]) {
            (Some(cur_idx), Some(inc_idx)) => {
                matched_cur[cur_idx] = true;
                matched_inc[inc_idx] = true;
                let cur_snap = MomentHitsSnapshot::from_moment(&cur_moments[cur_idx]);
                let inc_snap = MomentHitsSnapshot::from_moment(&inc_moments[inc_idx]);
                let local_changed = cur_snap != base_snap;
                let ext_changed = inc_snap != base_snap;

                match (local_changed, ext_changed) {
                    (false, false) => {}
                    (false, true) => {
                        result.external_edits.push(ExternalMomentEdit {
                            moment_id: MomentId(cur_idx),
                            time_ms: inc_moments[inc_idx].time().ms(),
                            place_kind: kind,
                            snapshot: inc_snap,
                        });
                        result.auto_applied_count += 1;
                    }
                    (true, false) => {
                        result.local_preserved_count += 1;
                    }
                    (true, true) if cur_snap == inc_snap => {
                        // Both sides converged on the exact same hitsounds; refresh baseline cleanly.
                        result.external_edits.push(ExternalMomentEdit {
                            moment_id: MomentId(cur_idx),
                            time_ms: inc_moments[inc_idx].time().ms(),
                            place_kind: kind,
                            snapshot: inc_snap,
                        });
                        result.auto_applied_count += 1;
                    }
                    (true, true) => {
                        let time_ms = inc_moments[inc_idx].time().ms();
                        let summary = format!(
                            "{} edited in both osu! ({} hits) and dawsu! ({} hits)",
                            format_timestamp(time_ms),
                            inc_snap.hits.len(),
                            cur_snap.hits.len()
                        );
                        result.conflicts.push(SyncConflict {
                            moment_id: MomentId(cur_idx),
                            time_ms,
                            place_kind: kind,
                            summary,
                            local_hits: cur_snap,
                            incoming_hits: inc_snap,
                        });
                    }
                }
            }
            (Some(cur_idx), None) => {
                matched_cur[cur_idx] = true;
                let cur_snap = MomentHitsSnapshot::from_moment(&cur_moments[cur_idx]);
                if cur_snap != base_snap && !cur_snap.hits.is_empty() {
                    // Object was deleted in osu!stable while dawsu! had unsaved hits on it:
                    // preserve as Place::NoObject instead of silently dropping mapper work.
                    result.orphaned_moments.push(MomentId(cur_idx));
                    result.orphaned_count += 1;
                } else {
                    result.deleted_clean_moments.push(MomentId(cur_idx));
                }
            }
            (None, Some(inc_idx)) => {
                matched_inc[inc_idx] = true;
                result.added_from_external_count += 1;
            }
            (None, None) => {}
        }
    }

    // Count newly added external object-backed moments not present in sync_base.
    for (inc_idx, inc_m) in inc_moments.iter().enumerate() {
        if !matched_inc[inc_idx] && inc_m.place() != Place::NoObject {
            result.added_from_external_count += 1;
        }
    }

    // Count local-only moments (e.g. NoObject hits added in dawsu!).
    for (cur_idx, cur_m) in cur_moments.iter().enumerate() {
        if !matched_cur[cur_idx] && cur_m.hits().next().is_some() {
            result.local_preserved_count += 1;
        }
    }

    result.bodies_changed = bodies_differ(sync_base, incoming);
    result
}

/// Applies a [`ThreeWayMergeResult`] onto `target`:
/// 1. Reanchors `target` to `incoming` (remapping `ObjectId`s, refreshing baselines, appending
///    new incoming objects, remapping slider bodies while keeping local body edits, and
///    converting deleted objects to `Place::NoObject`).
/// 2. Auto-applies non-conflicting external edits (and clears unmodified deleted moments).
/// 3. Keeps dawsu!'s local version on conflicted moments and orphaned hits intact.
pub fn apply_merge_to_hitsounds(target: &mut Hitsounds, incoming: &Hitsounds, plan: &ThreeWayMergeResult) {
    target.reanchor_to_disk(incoming);

    for edit in &plan.external_edits {
        if edit.moment_id.0 < target.moments().len() {
            target.apply_external_moment_hits(edit.moment_id, edit.snapshot.default_volume, edit.snapshot.hits.iter().map(|(lane, vol)| (lane.clone(), *vol)));
        }
    }

    for &moment_id in &plan.deleted_clean_moments {
        if moment_id.0 < target.moments().len() {
            target.clear_moment_hits(moment_id);
        }
    }
}

/// Resolves a list of [`SyncConflict`]s after user choice (`"Keep dawsu!"` vs `"Take osu!"`).
///
/// When `take_osu` is `false`, returns `0` (dawsu!'s local hits are already kept by default).
/// When `take_osu` is `true`, adopts `incoming_hits` on every resolved moment and returns the
/// number of moments updated.
pub fn apply_conflict_resolution(target: &mut Hitsounds, conflicts: &[SyncConflict], take_osu: bool) -> usize {
    if !take_osu {
        return 0;
    }
    let mut updated = 0usize;
    for conflict in conflicts {
        let resolved_id = if conflict.moment_id.0 < target.moments().len()
            && (target.moment(conflict.moment_id).time().ms() - conflict.time_ms).abs() <= REANCHOR_TIME_TOLERANCE_MS
        {
            Some(conflict.moment_id)
        } else {
            target.find_moment_by_time_and_kind(conflict.time_ms, conflict.place_kind, REANCHOR_TIME_TOLERANCE_MS)
        };

        if let Some(id) = resolved_id {
            target.apply_external_moment_hits(
                id,
                conflict.incoming_hits.default_volume,
                conflict.incoming_hits.hits.iter().map(|(lane, vol)| (lane.clone(), *vol)),
            );
            updated += 1;
        }
    }
    updated
}

fn match_object_moments_1to1(src: &[Moment], dst: &[Moment], tolerance_ms: f64) -> Vec<Option<usize>> {
    let mut used_dst = vec![false; dst.len()];
    let mut mapping = vec![None; src.len()];

    for (src_idx, src_m) in src.iter().enumerate() {
        let kind = place_kind(src_m.place());
        if kind == PlaceKind::NoObject {
            continue;
        }
        let target_ms = src_m.time().ms();
        let best = dst
            .iter()
            .enumerate()
            .filter(|(dst_idx, dst_m)| !used_dst[*dst_idx] && place_kind(dst_m.place()) == kind)
            .filter_map(|(dst_idx, dst_m)| {
                let delta = (dst_m.time().ms() - target_ms).abs();
                (delta <= tolerance_ms).then_some((dst_idx, delta))
            })
            .min_by(|(ia, da), (ib, db)| da.total_cmp(db).then_with(|| ia.cmp(ib)))
            .map(|(dst_idx, _)| dst_idx);

        if let Some(dst_idx) = best {
            used_dst[dst_idx] = true;
            mapping[src_idx] = Some(dst_idx);
        }
    }
    mapping
}

fn bodies_differ(a: &Hitsounds, b: &Hitsounds) -> bool {
    let (ba, bb) = (a.bodies(), b.bodies());
    if ba.len() != bb.len() {
        return true;
    }
    ba.iter().zip(bb).any(|(x, y)| {
        (x.start().ms() - y.start().ms()).abs() > REANCHOR_TIME_TOLERANCE_MS
            || (x.end().ms() - y.end().ms()).abs() > REANCHOR_TIME_TOLERANCE_MS
            || x.state() != y.state()
            || x.ticks().len() != y.ticks().len()
    })
}

fn format_timestamp(ms: f64) -> String {
    let total = if ms.is_finite() && ms > 0.0 { ms.round() as u64 } else { 0 };
    let mins = total / 60_000;
    let secs = (total / 1_000) % 60;
    let millis = total % 1_000;
    format!("{mins:02}:{secs:02}:{millis:03}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_hitsounding::{Decompiled, decompile};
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
    fn non_overlapping_edits_merge_automatically_without_conflicts() {
        let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
        let sync_base = dec(&base_file);
        let mut current = sync_base.clone();

        // Local dawsu! edit at 1000 ms (adds Clap).
        let clap = hit(SampleSet::Normal, Hitsound::Clap);
        current.add_hit(MomentId(0), clap.clone());

        // External osu!stable edit at 2000 ms (adds Whistle = bit 2) + adds a new circle at 3000 ms.
        let incoming_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,2,0:0:0:0:\r\n256,192,3000,1,4,0:0:0:0:\r\n");
        let incoming = dec(&incoming_file);

        let plan = compute_three_way_merge(&sync_base, &current, &incoming);
        assert!(!plan.has_conflicts());
        assert_eq!(plan.auto_applied_count, 1);
        assert_eq!(plan.local_preserved_count, 1);
        assert_eq!(plan.added_from_external_count, 1);
        assert_eq!(plan.orphaned_count, 0);

        apply_merge_to_hitsounds(&mut current, &incoming, &plan);
        let whistle = hit(SampleSet::Normal, Hitsound::Whistle);
        let finish = hit(SampleSet::Normal, Hitsound::Finish);

        // Local clap at 1000 ms preserved and still dirty.
        assert!(current.moment(MomentId(0)).has_hit(&clap));
        assert!(current.moment(MomentId(0)).is_changed());
        // External whistle at 2000 ms adopted and clean against new disk baseline.
        assert!(current.moment(MomentId(1)).has_hit(&whistle));
        assert!(!current.moment(MomentId(1)).is_changed());
        // Brand-new 3000 ms circle appended.
        assert_eq!(current.moments().len(), 3);
        assert!(current.moment(MomentId(2)).has_hit(&finish));
    }

    #[test]
    fn same_moment_conflict_keeps_dawsu_by_default_and_supports_take_osu() {
        let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n");
        let sync_base = dec(&base_file);
        let mut current = sync_base.clone();

        let clap = hit(SampleSet::Normal, Hitsound::Clap);
        let whistle = hit(SampleSet::Normal, Hitsound::Whistle);
        current.add_hit(MomentId(0), clap.clone());

        // External osu!stable edited the SAME 1000 ms circle (added Whistle).
        let incoming_file = make_file("256,192,1000,1,2,0:0:0:0:\r\n");
        let incoming = dec(&incoming_file);

        let plan = compute_three_way_merge(&sync_base, &current, &incoming);
        assert_eq!(plan.conflicts.len(), 1);
        assert_eq!(plan.conflicts[0].moment_id, MomentId(0));

        apply_merge_to_hitsounds(&mut current, &incoming, &plan);
        // Default keeps dawsu!'s local Clap.
        assert!(current.moment(MomentId(0)).has_hit(&clap));
        assert!(!current.moment(MomentId(0)).has_hit(&whistle));

        // Choosing "Keep dawsu!" changes nothing.
        assert_eq!(apply_conflict_resolution(&mut current, &plan.conflicts, false), 0);
        assert!(current.moment(MomentId(0)).has_hit(&clap));

        // Choosing "Take osu!" adopts osu!'s Whistle and clears dirty flag against disk.
        assert_eq!(apply_conflict_resolution(&mut current, &plan.conflicts, true), 1);
        assert!(current.moment(MomentId(0)).has_hit(&whistle));
        assert!(!current.moment(MomentId(0)).has_hit(&clap));
        assert!(!current.moment(MomentId(0)).is_changed());
    }

    #[test]
    fn deleted_objects_preserve_unsaved_local_hits_as_orphans_and_clear_clean_ones() {
        let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");
        let sync_base = dec(&base_file);
        let mut current = sync_base.clone();

        // Unsaved local edit on 2000 ms (MomentId 1); 3000 ms (MomentId 2) stays untouched.
        let clap = hit(SampleSet::Normal, Hitsound::Clap);
        current.add_hit(MomentId(1), clap.clone());

        // osu!stable deletes BOTH 2000 ms and 3000 ms circles.
        let incoming_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n");
        let incoming = dec(&incoming_file);

        let plan = compute_three_way_merge(&sync_base, &current, &incoming);
        assert_eq!(plan.orphaned_count, 1);
        assert_eq!(plan.orphaned_moments, vec![MomentId(1)]);
        assert_eq!(plan.deleted_clean_moments, vec![MomentId(2)]);

        apply_merge_to_hitsounds(&mut current, &incoming, &plan);
        // 2000 ms becomes Place::NoObject with unsaved Clap preserved!
        assert_eq!(current.moment(MomentId(1)).place(), Place::NoObject);
        assert!(current.moment(MomentId(1)).has_hit(&clap));
        assert!(current.moment(MomentId(1)).is_changed());

        // 3000 ms (unmodified deleted object) is cleared so it stays clean and inert.
        assert_eq!(current.moment(MomentId(2)).place(), Place::NoObject);
        assert!(current.moment(MomentId(2)).hits().next().is_none());
        assert!(!current.moment(MomentId(2)).is_changed());
    }
}
