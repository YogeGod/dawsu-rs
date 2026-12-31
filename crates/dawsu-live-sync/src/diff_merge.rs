//! Undo-safe 3-way hitsound diff-merge (`sync_base` vs `current` vs `incoming` on-disk `.osu`).
//!
//! Automatically merges non-overlapping edits, preserves unsaved local hits (converting hits on
//! deleted objects into orphaned [`Place::NoObject`] moments instead of dropping them), and
//! surfaces same-moment conflicts with both snapshots so the UI can offer `"Keep dawsu! | Take osu!"`.

use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::reanchor::{PlaceKind, REANCHOR_TIME_TOLERANCE_MS, match_moments, place_kind};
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

    let base_to_cur = match_moments(base_moments, cur_moments);
    let base_to_inc = match_moments(base_moments, inc_moments);

    let mut matched_inc = vec![false; inc_moments.len()];

    for (base_idx, base_m) in base_moments.iter().enumerate() {
        let kind = place_kind(base_m.place());
        if kind == PlaceKind::NoObject {
            continue;
        }
        let base_snap = MomentHitsSnapshot::from_moment(base_m);

        match (base_to_cur[base_idx], base_to_inc[base_idx]) {
            (Some(cur_idx), Some(inc_idx)) => {
                matched_inc[inc_idx] = true;
                let cur_snap = MomentHitsSnapshot::from_moment(&cur_moments[cur_idx]);
                let inc_snap = MomentHitsSnapshot::from_moment(&inc_moments[inc_idx]);
                let local_changed = cur_snap != base_snap;
                let ext_changed = inc_snap != base_snap;

                match (local_changed, ext_changed) {
                    // Nothing new from osu!: a local edit stays as it is.
                    (_, false) => {}
                    (false, true) => {
                        result.external_edits.push(ExternalMomentEdit {
                            moment_id: MomentId(cur_idx),
                            time_ms: inc_moments[inc_idx].time().ms(),
                            place_kind: kind,
                            snapshot: inc_snap,
                        });
                    }
                    (true, true) if cur_snap == inc_snap => {
                        // Both sides converged on the exact same hitsounds; refresh baseline cleanly.
                        result.external_edits.push(ExternalMomentEdit {
                            moment_id: MomentId(cur_idx),
                            time_ms: inc_moments[inc_idx].time().ms(),
                            place_kind: kind,
                            snapshot: inc_snap,
                        });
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

    result.bodies_changed = bodies_differ(sync_base, incoming);
    result
}

/// Applies a [`ThreeWayMergeResult`] onto `target`, which a
/// [`Reanchor`](dawsu_hitsounding::reanchor::Reanchor) has moved onto `incoming` already:
/// auto-applies non-conflicting external edits (and clears unmodified deleted moments), and keeps
/// dawsu!'s local version on conflicted moments and orphaned hits intact.
pub fn apply_merge_edits(target: &mut Hitsounds, plan: &ThreeWayMergeResult) {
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
            // osu! may not have saved this version. Where the file has another one, the next Save writes it.
            target.set_moment_state(id, conflict.incoming_hits.default_volume, conflict.incoming_hits.hits.iter().map(|(lane, vol)| (lane.clone(), *vol)));
            updated += 1;
        }
    }
    updated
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
#[path = "../../../tests/crates/dawsu-live-sync/unit/diff_merge.rs"]
mod tests;
