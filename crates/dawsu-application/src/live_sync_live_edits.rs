//! Stage 2B live unsaved hitsound & selection sync (`osu!stable -> dawsu!`).
//!
//! Applies incremental [`LiveObjectHitsoundDelta`] edits read directly from `osu!stable`'s editor
//! memory into `Composer::history` (`"Live edit from osu!"`) without requiring `Ctrl+S`, while
//! suppressing outbound auto-push and `Ctrl+L` reload echo loops and mirroring `osu!stable`
//! object selections cleanly.

use crate::Application;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::lazer::control_points::{CONTROL_POINT_LENIENCY, ControlPoints, offset_for};
use dawsu_hitsounding::{Hitsounds, MomentId, ObjectId, Place};
use dawsu_live_sync::{LiveObjectHitsoundDelta, LiveObjectKind, LiveSelectionSnapshot, LiveSyncStatus, MomentHitsSnapshot, SyncDirection};
use dawsu_osu_format::{LineId, OsuFile};
use std::collections::{BTreeSet, HashMap};

/// Timestamp matching tolerance (ms) between `osu!stable`'s `i32` object timestamps and `.osu` floats.
const LIVE_MATCH_TOLERANCE_MS: f64 = 1.5;

/// Cap on synchronous clip decodes per live edit so huge bulk edits never stall the 60 Hz UI thread.
const MAX_SYNC_LANE_CLIPS_PER_EDIT: usize = 16;

#[derive(Debug)]
struct PlannedBodyEdit {
    body_idx: usize,
    set: Option<SampleSet>,
    whistle: Option<bool>,
    whistle_set: Option<Option<SampleSet>>,
}

impl PlannedBodyEdit {
    /// osu! has the same slider body as dawsu!.
    fn is_empty(&self) -> bool {
        self.set.is_none() && self.whistle.is_none() && self.whistle_set.is_none()
    }

    fn apply(&self, hits: &mut Hitsounds) {
        if let Some(set) = self.set {
            hits.set_body_set(self.body_idx, set);
        }
        if let Some(set) = self.whistle_set {
            hits.set_body_whistle_set(self.body_idx, set);
        }
        if let Some(whistle) = self.whistle {
            hits.set_body_whistle(self.body_idx, whistle);
        }
    }
}

/// The sounds of one hit in osu!'s editor. It reports no volume, no file and no sample number:
/// `fallback_index` is the number for a hit that has no sound of osu! yet.
#[derive(Debug, Clone, Copy)]
struct HitReport {
    sound_type: i32,
    normal_set: SampleSet,
    add_set: SampleSet,
    fallback_index: CustomIndex,
}

impl HitReport {
    /// `hits` after this change in osu!.
    fn on(self, mut hits: MomentHitsSnapshot) -> MomentHitsSnapshot {
        let (removals, additions) = plan_node_hits(&hits, self);
        for lane in &removals {
            hits.hits.remove(lane);
        }
        hits.hits.extend(additions);
        hits
    }
}

#[derive(Debug)]
struct PlannedMomentEdit {
    moment_id: MomentId,
    report: HitReport,
    removals: Vec<SampleIdentity>,
    additions: Vec<(SampleIdentity, i32)>,
}

impl PlannedMomentEdit {
    fn new(hits: &Hitsounds, moment_id: MomentId, report: HitReport) -> Self {
        let (removals, additions) = plan_node_hits(&MomentHitsSnapshot::from_moment(hits.moment(moment_id)), report);
        Self { moment_id, report, removals, additions }
    }
}

fn osu_sample_set(raw: i32) -> Option<SampleSet> {
    match raw {
        1 => Some(SampleSet::Normal),
        2 => Some(SampleSet::Soft),
        3 => Some(SampleSet::Drum),
        _ => None,
    }
}

fn bank_name_to_sample_set(bank: &str) -> SampleSet {
    match bank {
        "soft" => SampleSet::Soft,
        "drum" => SampleSet::Drum,
        _ => SampleSet::Normal,
    }
}

/// Resolves osu!lazer's exact sample control point `(SampleSet, CustomIndex)` at `lookup_time`.
fn sample_point_at(cp: &ControlPoints, lookup_time: f64) -> (SampleSet, CustomIndex) {
    match cp.sample_point_at(lookup_time) {
        Some(sp) => (bank_name_to_sample_set(&sp.bank), CustomIndex::new(sp.custom_sample_bank.max(0) as u32)),
        None => (SampleSet::Normal, CustomIndex::new(0)),
    }
}

/// Collapses a batch of queued deltas using last-write-wins per `(start_time_ms, kind)` so rapid
/// toggles (`ON -> OFF`) or bank cycles (`Normal -> Soft -> Drum`) never conflict within one apply.
fn collapse_live_deltas(deltas: &[LiveObjectHitsoundDelta]) -> Vec<LiveObjectHitsoundDelta> {
    let mut latest_pos: HashMap<(i32, LiveObjectKind), usize> = HashMap::with_capacity(deltas.len());
    for (idx, delta) in deltas.iter().enumerate() {
        latest_pos.insert((delta.start_time_ms, delta.kind), idx);
    }
    let mut out = Vec::with_capacity(latest_pos.len());
    for (idx, delta) in deltas.iter().enumerate() {
        if latest_pos.get(&(delta.start_time_ms, delta.kind)) == Some(&idx) {
            out.push(delta.clone());
        }
    }
    out
}

/// Collects explicit per-object custom sample indices (`hit_sample().index > 0`) once per batch
/// so circle/spinner lookups stay `O(1)` during `Ctrl+A` bulk edits.
fn collect_explicit_indices(file: &OsuFile) -> HashMap<LineId, CustomIndex> {
    file.hit_objects_shared()
        .iter()
        .filter_map(|o| {
            let idx = o.hit_sample()?.index;
            (idx > 0).then(|| (o.line(), CustomIndex::new(idx as u32)))
        })
        .collect()
}

/// Plans minimal standard-hitsound removals and additions to make `moment` match `osu!stable`'s
/// live `report` while preserving custom `File` hits and volumes.
fn plan_node_hits(moment: &MomentHitsSnapshot, report: HitReport) -> (Vec<SampleIdentity>, Vec<(SampleIdentity, i32)>) {
    let HitReport { sound_type, normal_set, add_set, fallback_index } = report;
    let has_custom_file = moment.hits.keys().any(|lane| matches!(lane, SampleIdentity::File(_)));
    let has_any_standard_normal = moment.hits.keys().any(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }));

    let existing_normal_index = moment
        .hits
        .keys()
        .find_map(|lane| match lane {
            SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), index, .. } => Some(*index),
            _ => None,
        })
        .unwrap_or(fallback_index);
    let existing_add_index = moment
        .hits
        .keys()
        .find_map(|lane| match lane {
            SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap), index, .. } => Some(*index),
            _ => None,
        })
        .unwrap_or(existing_normal_index);

    let mut removals: Vec<SampleIdentity> = Vec::new();
    let mut additions: Vec<(SampleIdentity, i32)> = Vec::new();
    // osu! plays all sounds of a hit at one volume. Here each can have its own, and then nothing plays at the default.
    let mut volumes = moment.hits.values();
    let common = volumes.next().filter(|first| volumes.all(|volume| volume == *first));
    let default_vol = common.copied().unwrap_or(moment.default_volume);

    // 1. Base Normal hit: preserve custom `File`-backed circles/spinners (which replace Hit(Normal)
    //    in osu!) instead of synthesizing a duplicate `Standard { Hit(Normal) }`.
    if !(has_custom_file && !has_any_standard_normal) {
        let mut has_target_normal = false;
        let mut old_normal_vol: Option<i32> = None;
        for (lane, volume) in &moment.hits {
            if let SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), .. } = lane {
                if *set == normal_set && !has_target_normal {
                    has_target_normal = true;
                } else {
                    old_normal_vol.get_or_insert(*volume);
                    removals.push(lane.clone());
                }
            }
        }
        if !has_target_normal {
            let desired = SampleIdentity::Standard { set: normal_set, sound: Sound::Hit(Hitsound::Normal), index: existing_normal_index };
            additions.push((desired, old_normal_vol.unwrap_or(default_vol)));
        }
    }

    // 2. Whistle (bit 2), Finish (bit 4), Clap (bit 8).
    for (bit, hs) in [(2, Hitsound::Whistle), (4, Hitsound::Finish), (8, Hitsound::Clap)] {
        let want = (sound_type & bit) != 0;
        if want {
            let mut has_target = false;
            let mut old_vol: Option<i32> = None;
            for (lane, volume) in &moment.hits {
                if let SampleIdentity::Standard { set, sound: Sound::Hit(h), .. } = lane
                    && *h == hs
                {
                    if *set == add_set && !has_target {
                        has_target = true;
                    } else {
                        old_vol.get_or_insert(*volume);
                        removals.push(lane.clone());
                    }
                }
            }
            if !has_target {
                let desired = SampleIdentity::Standard { set: add_set, sound: Sound::Hit(hs), index: existing_add_index };
                additions.push((desired, old_vol.unwrap_or(default_vol)));
            }
        } else {
            for lane in moment.hits.keys() {
                if let SampleIdentity::Standard { sound: Sound::Hit(h), .. } = lane
                    && *h == hs
                {
                    removals.push(lane.clone());
                }
            }
        }
    }

    (removals, additions)
}

/// Indexed moment/body lookup built once per `plan_live_deltas` batch so even `Ctrl+A` bulk edits
/// stay `O((M + D) log M)` on the 60 Hz UI thread.
struct LiveEditIndex {
    circles: Vec<(f64, MomentId)>,
    spinners: Vec<(f64, MomentId)>,
    slider_heads: Vec<(f64, ObjectId)>,
    slider_bodies: Vec<(f64, usize)>,
    slider_nodes: HashMap<(ObjectId, usize), MomentId>,
}

impl LiveEditIndex {
    fn build(hits: &Hitsounds) -> Self {
        let mut circles = Vec::new();
        let mut spinners = Vec::new();
        let mut slider_heads = Vec::new();
        let mut slider_nodes = HashMap::new();
        for (idx, m) in hits.moments().iter().enumerate() {
            let id = MomentId(idx);
            let t = m.time().ms();
            match m.place() {
                Place::Circle(_) => circles.push((t, id)),
                Place::SpinnerEnd(_) => spinners.push((t, id)),
                Place::SliderNode { object, node } => {
                    slider_nodes.insert((object, node), id);
                    if node == 0 {
                        slider_heads.push((t, object));
                    }
                }
                Place::NoObject => {}
            }
        }
        let mut slider_bodies: Vec<(f64, usize)> = hits.bodies().iter().enumerate().map(|(i, b)| (b.start().ms(), i)).collect();
        circles.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)));
        spinners.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)));
        slider_heads.sort_by(|a, b| a.0.total_cmp(&b.0));
        slider_bodies.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        Self { circles, spinners, slider_heads, slider_bodies, slider_nodes }
    }

    fn nearest<T: Copy>(sorted: &[(f64, T)], target_ms: f64) -> Option<T> {
        let lo = sorted.partition_point(|&(t, _)| t < target_ms - LIVE_MATCH_TOLERANCE_MS);
        let mut best: Option<(f64, T)> = None;
        let mut tied = false;
        for &(t, val) in &sorted[lo..] {
            if t > target_ms + LIVE_MATCH_TOLERANCE_MS {
                break;
            }
            let d = (t - target_ms).abs();
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, val));
                tied = false;
            } else if best.is_some_and(|(bd, _)| d == bd) {
                tied = true;
            }
        }
        if tied { None } else { best.map(|(_, v)| v) }
    }
}

fn plan_live_deltas(file: &OsuFile, hits: &Hitsounds, deltas: &[LiveObjectHitsoundDelta]) -> (Vec<PlannedBodyEdit>, Vec<PlannedMomentEdit>) {
    let collapsed = collapse_live_deltas(deltas);
    if collapsed.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let cp = ControlPoints::from_file(file);
    let explicit_indices = collect_explicit_indices(file);
    let index = LiveEditIndex::build(hits);
    let mut body_edits = Vec::new();
    let mut moment_edits = Vec::new();

    for delta in &collapsed {
        match delta.kind {
            LiveObjectKind::Circle => {
                if let Some(id) = LiveEditIndex::nearest(&index.circles, f64::from(delta.start_time_ms)) {
                    let moment = hits.moment(id);
                    // `moment.time()` already includes `offset_for(format_version)` from decompile.
                    let (tp_set, tp_index) = sample_point_at(&cp, moment.time().ms() + CONTROL_POINT_LENIENCY);
                    let fallback_index = match moment.place() {
                        Place::Circle(obj) => explicit_indices.get(&obj.line()).copied().unwrap_or(tp_index),
                        _ => tp_index,
                    };
                    let normal_set = osu_sample_set(delta.sample_set).unwrap_or(tp_set);
                    let add_set = osu_sample_set(delta.addition_set).unwrap_or(normal_set);
                    let report = HitReport { sound_type: delta.sound_type, normal_set, add_set, fallback_index };
                    moment_edits.push(PlannedMomentEdit::new(hits, id, report));
                }
            }
            LiveObjectKind::Spinner => {
                if let Some(id) = LiveEditIndex::nearest(&index.spinners, f64::from(delta.end_time_ms)) {
                    let moment = hits.moment(id);
                    let (tp_set, tp_index) = sample_point_at(&cp, moment.time().ms() + CONTROL_POINT_LENIENCY);
                    let fallback_index = match moment.place() {
                        Place::SpinnerEnd(obj) => explicit_indices.get(&obj.line()).copied().unwrap_or(tp_index),
                        _ => tp_index,
                    };
                    let normal_set = osu_sample_set(delta.sample_set).unwrap_or(tp_set);
                    let add_set = osu_sample_set(delta.addition_set).unwrap_or(normal_set);
                    let report = HitReport { sound_type: delta.sound_type, normal_set, add_set, fallback_index };
                    moment_edits.push(PlannedMomentEdit::new(hits, id, report));
                }
            }
            LiveObjectKind::Slider => {
                let start_ms = f64::from(delta.start_time_ms);
                let matched_body_idx = LiveEditIndex::nearest(&index.slider_bodies, start_ms);
                if let Some(body_idx) = matched_body_idx {
                    let body = &hits.bodies()[body_idx];
                    // `body.start()` already includes `offset_for(format_version)`; slider body
                    // samples query at `start + CONTROL_POINT_LENIENCY + 1.0`.
                    let (tp_set, _) = sample_point_at(&cp, body.start().ms() + CONTROL_POINT_LENIENCY + 1.0);
                    let want_set = osu_sample_set(delta.sample_set).unwrap_or(tp_set);
                    let want_whistle = (delta.sound_type & 2) != 0;
                    let want_whistle_set = osu_sample_set(delta.addition_set);
                    let set_change = (body.set() != Some(want_set)).then_some(want_set);
                    let whistle_change = (body.whistle() != want_whistle).then_some(want_whistle);
                    // When the body's slide set changes while whistle_set is Auto (`None`), explicitly
                    // re-apply `None` after `set_body_set` so `whistle_lane` tracks the new slide set.
                    let whistle_set_change = if body.whistle_set() != want_whistle_set || (set_change.is_some() && want_whistle_set.is_none()) {
                        Some(want_whistle_set)
                    } else {
                        None
                    };
                    body_edits.push(PlannedBodyEdit { body_idx, set: set_change, whistle: whistle_change, whistle_set: whistle_set_change });
                }
                if !delta.edge_sounds.is_empty()
                    && let Some(object) = matched_body_idx.map(|i| hits.bodies()[i].object()).or_else(|| LiveEditIndex::nearest(&index.slider_heads, start_ms))
                {
                    for (node_idx, edge) in delta.edge_sounds.iter().enumerate() {
                        let Some(&id) = index.slider_nodes.get(&(object, node_idx)) else {
                            continue;
                        };
                        let moment = hits.moment(id);
                        let (tp_set, tp_index) = sample_point_at(&cp, moment.time().ms() + CONTROL_POINT_LENIENCY);
                        // Per osu!lazer / `dawsu-hitsounding::decompile`, explicit slider edge sets
                        // (`0:0`) resolve `Auto (0)` directly from the timing point (NOT slider body set),
                        // and edge addition `0` inherits the edge's resolved normal set.
                        let normal_set = osu_sample_set(edge.sample_set).unwrap_or(tp_set);
                        let add_set = osu_sample_set(edge.addition_set).unwrap_or(normal_set);
                        let report = HitReport { sound_type: edge.sound_type, normal_set, add_set, fallback_index: tp_index };
                        moment_edits.push(PlannedMomentEdit::new(hits, id, report));
                    }
                }
            }
        }
    }

    (body_edits, moment_edits)
}

fn osu_file_object_kind(obj: &dawsu_osu_format::HitObject) -> LiveObjectKind {
    if obj.slider().is_some() {
        LiveObjectKind::Slider
    } else if obj.spinner_end().is_some() {
        LiveObjectKind::Spinner
    } else {
        LiveObjectKind::Circle
    }
}

/// Maps `osu!stable`'s live selected `(start_time_ms, kind)` list 1-to-1 onto `OsuFile::hit_objects()`
/// indices in `O((N + S) log N)` time without cloning `HitObject`s.
fn map_live_selection_indices(file: &OsuFile, sel: &LiveSelectionSnapshot) -> BTreeSet<usize> {
    if sel.selected.is_empty() {
        return BTreeSet::new();
    }
    let objects = file.hit_objects_shared();
    if objects.is_empty() {
        return BTreeSet::new();
    }
    let version_offset = offset_for(file.format_version());
    let mut by_time: Vec<(f64, usize, LiveObjectKind)> =
        objects.iter().enumerate().map(|(idx, obj)| (obj.time() + version_offset, idx, osu_file_object_kind(obj))).collect();
    by_time.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

    let mut used = vec![false; objects.len()];
    let mut out = BTreeSet::new();
    for &(time_ms, kind) in &sel.selected {
        let target = f64::from(time_ms);
        let lo = by_time.partition_point(|&(t, _, _)| t < target - LIVE_MATCH_TOLERANCE_MS);
        let mut best: Option<(usize, f64)> = None;
        for &(t, idx, obj_kind) in &by_time[lo..] {
            if t > target + LIVE_MATCH_TOLERANCE_MS {
                break;
            }
            if used[idx] || obj_kind != kind {
                continue;
            }
            let delta = (t - target).abs();
            if best.is_none_or(|(bi, bd)| delta < bd || (delta == bd && idx < bi)) {
                best = Some((idx, delta));
            }
        }
        if let Some((idx, _)) = best {
            used[idx] = true;
            out.insert(idx);
        }
    }
    out
}

impl Application {
    /// Flushes any queued Stage 2B live unsaved hitsound deltas and `osu! -> dawsu!` object
    /// selection transitions once idle and not mid-drag.
    pub(crate) fn flush_live_sync_editor_diffs(&mut self, now_ns: i64) {
        if self.plugins.live_sync.status != LiveSyncStatus::Synced {
            self.plugins.live_sync.pending_live_hitsound_deltas.clear();
            self.plugins.live_sync.pending_live_selection = None;
            return;
        }
        if self.jobs.busy || self.is_stroke_open() {
            return;
        }

        if self.plugins.live_sync.outbound_job.is_some() && self.plugins.live_sync.outbound_job_is_reload {
            return;
        }
        // A request can be cancelled in stable. Reconcile every incoming edit.
        if !self.plugins.live_sync.pending_live_hitsound_deltas.is_empty() {
            let deltas = std::mem::take(&mut self.plugins.live_sync.pending_live_hitsound_deltas);
            self.apply_live_osu_hitsound_deltas(&deltas);
        }

        if let Some(sel) = self.plugins.live_sync.pending_live_selection.take() {
            if self.shell.preferences.live_sync_direction == SyncDirection::EditsOnly {
                return;
            }
            // Suppress inbound selection mirrors while an outbound `dawsu! -> osu!` URI is in flight
            // or inside its echo-suppression window so local clicks never flicker back.
            let outbound_busy = self.plugins.live_sync.outbound_job.is_some()
                || self.plugins.live_sync.pending_outbound_uri.is_some()
                || self.plugins.live_sync.clock_lock.is_suppressed(now_ns);
            if !outbound_busy {
                self.apply_live_osu_selection(&sel);
            }
        }
    }

    /// Applies live unsaved hitsound deltas from `osu!stable` in one undoable `"Live edit from osu!"`
    /// step without arming `auto_push_edits` back into `osu!stable`.
    pub(crate) fn apply_live_osu_hitsound_deltas(&mut self, deltas: &[LiveObjectHitsoundDelta]) -> bool {
        if deltas.is_empty() {
            return false;
        }
        let (mut body_edits, mut moment_edits) = {
            let Some(doc) = self.doc_session.document.as_ref() else {
                return false;
            };
            plan_live_deltas(&doc.file, doc.composer.hitsounds(), deltas)
        };
        let before = self.dispute_count();
        let doc = self.doc_session.document.as_mut().unwrap();
        let hits = doc.composer.hitsounds();
        let pending_local = self.plugins.live_sync.auto_push_due.is_some()
            || (doc.composer.history.is_dirty() && self.plugins.live_sync.last_observed_edit_version != Some(doc.composer.history.version()));
        // Materialize the alternative only for contested bodies. Use the same setters
        // as a real edit so inherited whistle samples are resolved identically.
        let mut alternative = None;
        let mut observed = false;
        // An open question takes every report of its slider or hit, so it always has osu!'s version.
        // `had` is what osu! had until this report.
        body_edits.retain(|edit| {
            let i = edit.body_idx;
            let body = &hits.bodies()[i];
            let had = doc.delivery.observed_bodies.remove(&i).is_some_and(|had| had == body.state());
            let protected = doc.delivery.protected_bodies.contains(&i);
            if edit.is_empty() {
                doc.delivery.body_report(i, body.state(), &body.state());
                if (protected || had) && !doc.delivery.body_conflicts.contains_key(&i) {
                    doc.delivery.observed_bodies.insert(i, body.state());
                    observed = true;
                }
                return false;
            }
            if !doc.delivery.body_conflicts.contains_key(&i) && (had || !protected && !body.is_changed()) {
                return true;
            }
            let shadow = alternative.get_or_insert_with(|| hits.clone());
            edit.apply(shadow);
            doc.delivery.body_report(i, shadow.bodies()[i].state(), &body.state());
            false
        });
        let conflicts = &mut self.plugins.live_sync.pending_conflicts;
        moment_edits.retain(|edit| {
            let id = edit.moment_id;
            let moment = hits.moment(id);
            let local = MomentHitsSnapshot::from_moment(moment);
            let had = doc.delivery.observed.remove(&id).is_some_and(|had| had == local);
            let protected = doc.delivery.protected.contains(&id);
            if let Some(asked) = conflicts.iter().position(|c| c.moment_id == id) {
                let theirs = edit.report.on(conflicts[asked].incoming_hits.clone());
                if theirs != local {
                    conflicts[asked].incoming_hits = theirs;
                    return false;
                }
                conflicts.remove(asked);
            }
            if edit.removals.is_empty() && edit.additions.is_empty() {
                // A fresh object reading only proves the standard sound flags/banks.
                if protected || had {
                    doc.delivery.observed.insert(id, local);
                    observed = true;
                }
                return false;
            }
            if had || !(protected || moment.is_changed() && doc.composer.history.is_dirty()) {
                return true;
            }
            conflicts.push(dawsu_live_sync::SyncConflict {
                moment_id: id,
                time_ms: moment.time().ms(),
                place_kind: dawsu_hitsounding::reanchor::place_kind(moment.place()),
                summary: "Both editors changed this hit.".into(),
                incoming_hits: edit.report.on(local.clone()),
                local_hits: local,
            });
            false
        });
        if observed || before != self.dispute_count() {
            self.plugins.live_sync.bump_coarse_revision();
            self.bump_view_revision();
        }
        if body_edits.is_empty() && moment_edits.is_empty() {
            return false;
        }

        const LABEL: &str = "Live edit from osu!";
        let lane_step = self.begin_lane_step();
        let (new_version, newly_touched_lanes) = {
            let Some(doc) = self.doc_session.document.as_mut() else {
                return false;
            };
            let mut touched: BTreeSet<SampleIdentity> = BTreeSet::new();
            let _ = doc.composer.history.apply(LABEL, true, |hits| {
                for edit in &body_edits {
                    if edit.body_idx < hits.bodies().len() {
                        edit.apply(hits);
                        let body = &hits.bodies()[edit.body_idx];
                        touched.extend(body.playable_lanes());
                    }
                }
                for edit in &moment_edits {
                    if edit.moment_id.0 < hits.moments().len() {
                        for lane in &edit.removals {
                            hits.remove_hit(edit.moment_id, lane);
                        }
                        for (lane, vol) in &edit.additions {
                            hits.add_hit_with_volume(edit.moment_id, lane.clone(), *vol);
                            touched.insert(lane.clone());
                        }
                    }
                }
                Ok::<_, std::convert::Infallible>(())
            });
            for lane in doc.composer.history.document().lanes() {
                if !doc.composer.lanes.contains(&lane.identity) {
                    doc.composer.lanes.push(lane.identity.clone());
                }
            }
            for edit in &body_edits {
                let now = doc.composer.hitsounds().bodies()[edit.body_idx].state();
                doc.delivery.observed_bodies.insert(edit.body_idx, now);
            }
            for edit in &moment_edits {
                let snapshot = MomentHitsSnapshot::from_moment(doc.composer.hitsounds().moment(edit.moment_id));
                doc.delivery.observed.insert(edit.moment_id, snapshot);
            }
            (doc.composer.history.version(), touched)
        };

        // Ensure newly activated uncached lanes (e.g. slider whistle/slide or custom index) have
        // decoded clips without burning the per-edit budget on lanes already cached in `self.samples`.
        let mut decoded_uncached = 0usize;
        for lane in newly_touched_lanes {
            let already_cached = self
                .doc_session
                .document
                .as_ref()
                .and_then(|d| d.composer.hitsounds().lane(&lane))
                .map(|l| l.plays_as())
                .is_some_and(|src| self.playback.samples.contains_key(&src));
            if already_cached {
                continue;
            }
            if decoded_uncached >= MAX_SYNC_LANE_CLIPS_PER_EDIT {
                break;
            }
            let _ = self.ensure_slider_lane_clip(&lane, true);
            decoded_uncached += 1;
        }
        if let Some(lane_step) = lane_step {
            self.finish_lane_step(LABEL, lane_step);
        }

        // Never echo an edit that originated in `osu!stable` back through auto-push (`Ctrl+L`).
        self.plugins.live_sync.last_observed_edit_version = Some(new_version);
        self.plugins.live_sync.auto_push_due = if pending_local
            && self.shell.preferences.live_sync_auto_push_edits
            && self.shell.preferences.live_sync_direction == SyncDirection::Bidirectional
        {
            Some((new_version, self.plugins.live_sync.auto_push_due.map_or_else(std::time::Instant::now, |(_, since)| since)))
        } else {
            None
        };
        self.sync_audio();
        self.refresh_recovery_edit();
        self.bump_view_revision();
        true
    }

    /// Mirrors `osu!stable`'s live selected object(s) to `dawsu!`'s Song Object selection silently
    /// (zero outbound URI echo and zero playhead jump).
    pub(crate) fn apply_live_osu_selection(&mut self, sel: &LiveSelectionSnapshot) -> bool {
        let Some(indices) = self.doc_session.document.as_ref().map(|d| map_live_selection_indices(&d.file, sel)) else {
            return false;
        };
        self.replace_song_object_selection_silent(indices)
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/live_sync_live_edits.rs"]
pub(crate) mod tests;
