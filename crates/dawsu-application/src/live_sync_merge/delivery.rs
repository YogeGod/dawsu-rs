use crate::Application;
use dawsu_foundation::{SampleIdentity, Sound};
use dawsu_hitsounding::reanchor::match_moments;
use dawsu_hitsounding::{BodyState, Hitsounds, MomentId};
use dawsu_live_sync::{MomentHitsSnapshot, SyncConflict, ThreeWayMergeResult};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Document-scoped evidence only. A disk write is never proof of a stable reload.
#[derive(Default)]
pub(crate) struct Delivery {
    pub(super) unconfirmed: bool,
    auto_request: bool,
    auto_confirm: bool,
    pending: Option<(u64, std::time::Instant)>,
    sending: Option<(u64, std::sync::Arc<()>)>,
    requested: bool,
    pub(crate) protected: HashSet<MomentId>,
    pub(crate) observed: HashMap<MomentId, MomentHitsSnapshot>,
    pub(crate) body_conflicts: HashMap<usize, dawsu_hitsounding::BodyState>,
    pub(crate) protected_bodies: HashSet<usize>,
    pub(crate) observed_bodies: HashMap<usize, dawsu_hitsounding::BodyState>,
    /// The hits and sliders that a Save changed since the map was opened, with Live Sync or not.
    pub(crate) noted: HashSet<MomentId>,
    pub(crate) noted_bodies: HashSet<usize>,
}

impl Delivery {
    /// Notes what a Save wrote: `next` where it differs from the Save before it, `previous`. `drawn`
    /// are the hits as they are now. With `live`, osu! may still hold an older version.
    pub(crate) fn saved(&mut self, previous: &Hitsounds, next: &Hitsounds, drawn: &Hitsounds, live: bool) {
        let bodies: Vec<_> = next
            .bodies()
            .iter()
            .enumerate()
            .filter(|(i, b)| previous.bodies().get(*i).is_none_or(|old| old.start() != b.start() || old.state() != b.state()))
            .map(|(i, _)| i)
            .collect();
        let before = match_moments(next.moments(), previous.moments());
        let moments: Vec<_> = match_moments(next.moments(), drawn.moments())
            .into_iter()
            .enumerate()
            .filter(|(i, _)| before[*i].is_none_or(|old| !previous.moments()[old].plays_like(&next.moments()[*i])))
            .filter_map(|(_, now)| now.map(MomentId))
            .collect();
        self.noted_bodies.extend(&bodies);
        self.noted.extend(&moments);
        if live {
            self.unconfirmed = true;
            self.requested = false;
            self.pending = None;
            self.sending = None;
            self.protected_bodies.extend(&bodies);
            self.protected.extend(&moments);
        }
    }

    /// As `body_report`, for a hit that osu! reports as `theirs`: the volumes, the numbers of the samples
    /// and the files stay as in the open question, `asked`.
    pub(crate) fn hit_report(theirs: MomentHitsSnapshot, asked: &MomentHitsSnapshot) -> MomentHitsSnapshot {
        let hit = |lane: &SampleIdentity| match lane {
            SampleIdentity::Standard { sound: Sound::Hit(role), .. } => Some(*role),
            _ => None,
        };
        let mut hits: BTreeMap<_, _> = asked.hits.iter().filter(|(lane, _)| hit(lane).is_none()).map(|(lane, volume)| (lane.clone(), *volume)).collect();
        for (mut lane, mut volume) in theirs.hits.into_iter().filter(|(lane, _)| hit(lane).is_some()) {
            if let Some((SampleIdentity::Standard { index: in_file, .. }, asked)) = asked.hits.iter().find(|(old, _)| hit(old) == hit(&lane))
                && let SampleIdentity::Standard { index, .. } = &mut lane
            {
                (*index, volume) = (*in_file, *asked);
            }
            hits.insert(lane, volume);
        }
        MomentHitsSnapshot { default_volume: asked.default_volume, hits }
    }

    /// osu! reports this slider as `theirs`, and here it is `now`. It reports neither the volume nor the
    /// number of the whistle's sample, so an open question keeps those of the file. The question ends
    /// when nothing differs.
    pub(crate) fn body_report(&mut self, body: usize, mut theirs: BodyState, now: &BodyState) {
        if let Some(asked) = self.body_conflicts.remove(&body) {
            theirs.volume = asked.volume;
            if let (SampleIdentity::Standard { index, .. }, SampleIdentity::Standard { index: in_file, .. }) = (&mut theirs.whistle_lane, asked.whistle_lane) {
                *index = in_file;
            }
        }
        if theirs != *now {
            self.body_conflicts.insert(body, theirs);
        }
    }

    /// The numbers of the sliders after a merge: `partners` has the old one of each. `kept` are the
    /// sliders to ask about after "Keep my edits".
    pub(super) fn move_bodies(&mut self, partners: &[Option<usize>], kept: Option<HashMap<usize, dawsu_hitsounding::BodyState>>) {
        let moved = |old: &HashSet<usize>| -> HashSet<usize> {
            partners.iter().enumerate().filter(|(_, partner)| partner.is_some_and(|index| old.contains(&index))).map(|(index, _)| index).collect()
        };
        self.noted_bodies = moved(&self.noted_bodies);
        // Live Sync has moved its own in `guard_bodies`.
        if let Some(conflicts) = kept {
            self.protected_bodies = moved(&self.protected_bodies);
            self.observed_bodies.clear();
            self.observed.clear();
            self.body_conflicts = conflicts;
        }
    }

    /// Reanchor uses incoming body order. Never guess which of two sliders
    /// should inherit a local change, or drop one that no longer has a target.
    pub(super) fn guard_bodies(&mut self, current: &Hitsounds, incoming: &Hitsounds) -> Option<Vec<(usize, dawsu_hitsounding::BodyState)>> {
        let mut by_start = HashMap::new();
        for (i, b) in incoming.bodies().iter().enumerate() {
            by_start.entry(b.start().ms().to_bits()).and_modify(|slot| *slot = None).or_insert(Some(i));
        }
        let mut retained = Vec::new();
        let mut protected = HashSet::new();
        let mut conflicts = HashMap::new();
        for (i, body) in current.bodies().iter().enumerate() {
            let saved = self.protected_bodies.contains(&i);
            if !saved && !body.is_changed() {
                continue;
            }
            let j = (*by_start.get(&body.start().ms().to_bits())?)?;
            let other = &incoming.bodies()[j];
            if saved {
                protected.insert(j);
            }
            if other.state() != body.state() && (saved || other.state() != body.decompiled_state()) {
                conflicts.insert(j, other.state());
                retained.push((j, body.state()));
            }
        }
        self.protected_bodies = protected;
        self.observed_bodies.clear();
        self.body_conflicts = conflicts;
        Some(retained)
    }

    pub(super) fn guard_disk(&mut self, current: &Hitsounds, plan: &mut ThreeWayMergeResult) {
        plan.external_edits.retain(|edit| {
            if !self.protected.contains(&edit.moment_id) {
                return true;
            }
            let local = MomentHitsSnapshot::from_moment(current.moment(edit.moment_id));
            if local == edit.snapshot {
                return true;
            }
            plan.conflicts.push(SyncConflict {
                moment_id: edit.moment_id,
                time_ms: edit.time_ms,
                place_kind: edit.place_kind,
                summary: "Stable may have saved an older version of this hit.".into(),
                local_hits: local,
                incoming_hits: edit.snapshot.clone(),
            });
            false
        });
        plan.deleted_clean_moments.retain(|id| {
            if !self.protected.contains(id) {
                return true;
            }
            plan.orphaned_moments.push(*id);
            plan.orphaned_count += 1;
            false
        });
        self.observed.clear();
    }
}

impl Application {
    /// Opt in only for this open difficulty. Never inherit consent from the old reminder.
    pub fn live_reload_on_return(&self) -> bool {
        self.doc_session.document.as_ref().is_some_and(|doc| doc.delivery.auto_request)
    }

    pub fn set_live_reload_on_return(&mut self, enabled: bool) {
        if let Some(doc) = self.doc_session.document.as_mut() {
            doc.delivery.auto_request = enabled;
            doc.delivery.auto_confirm = false;
            doc.delivery.pending = None;
            doc.delivery.sending = None;
            self.plugins.live_sync.bump_coarse_revision();
            self.bump_view_revision();
        }
    }

    pub fn live_confirm_reload(&self) -> bool {
        self.doc_session.document.as_ref().is_some_and(|doc| doc.delivery.auto_request && doc.delivery.auto_confirm)
    }
    pub fn set_live_confirm_reload(&mut self, enabled: bool) {
        if let Some(doc) = self.doc_session.document.as_mut() {
            doc.delivery.auto_confirm = enabled && doc.delivery.auto_request;
            if !enabled {
                doc.delivery.sending = None;
            }
            self.plugins.live_sync.bump_coarse_revision();
            self.bump_view_revision();
        }
    }

    fn same_stable_editor(&self) -> bool {
        self.shell.preferences.live_sync_enabled
            && self.shell.preferences.live_sync_auto_push_edits
            && self.shell.preferences.live_sync_direction == dawsu_live_sync::SyncDirection::Bidirectional
            && self.plugins.live_sync.status == dawsu_live_sync::LiveSyncStatus::Synced
            && self.plugins.live_sync.latest_snapshot.as_ref().is_some_and(|s| {
                s.in_editor
                    && s.client == dawsu_live_sync::TosuClientKind::Stable
                    && s.resolved_path.is_some()
                    && self.doc_session.document.as_ref().is_some_and(|doc| super::snapshot_matches_document(doc, s))
            })
    }

    pub(super) fn arm_saved_reload(&mut self) {
        if self.live_reload_on_return()
            && self.same_stable_editor()
            && let Some(doc) = self.doc_session.document.as_mut()
            && !crate::practice::is_practice_mapset_path(&doc.path)
        {
            doc.delivery.pending = Some((doc.composer.history.version(), std::time::Instant::now()));
        }
    }

    pub(super) fn finish_saved_reload(&mut self, success: bool) {
        if let Some(doc) = self.doc_session.document.as_mut()
            && doc.delivery.sending.take().is_some()
        {
            doc.delivery.requested = success;
            self.plugins.live_sync.bump_coarse_revision();
            self.bump_view_revision();
        }
    }

    pub(super) fn poll_saved_reload(&mut self) {
        let Some(doc) = self.doc_session.document.as_ref() else { return };
        if let Some((version, _)) = &doc.delivery.sending {
            if !self.same_stable_editor()
                || *version != doc.composer.history.version()
                || self.is_playing()
                || !self.confirmed_stable_pause(dawsu_audio::monotonic_now_ns())
                || self.doc_session.external_osu_changed
                || self.is_stroke_open()
                || self.plugins.live_sync.pending_play_toggle.is_some()
                || self.plugins.live_sync.pending_outbound_uri.is_some()
                || !self.plugins.live_sync.pending_live_hitsound_deltas.is_empty()
            {
                self.finish_saved_reload(false);
            }
            return;
        }
        let Some((version, start)) = doc.delivery.pending else { return };
        if !self.same_stable_editor()
            || version != doc.composer.history.version()
            || doc.composer.history.is_dirty()
            || start.elapsed().as_secs() >= 60
            || self.edit_disputed()
            || self.doc_session.external_osu_changed
            || !self.plugins.live_sync.pending_live_hitsound_deltas.is_empty()
        {
            self.doc_session.document.as_mut().unwrap().delivery.pending = None;
            self.plugins.live_sync.bump_coarse_revision();
            self.bump_view_revision();
            return;
        }
        if self.jobs.busy
            || self.is_stroke_open()
            || self.plugins.live_sync.parse_job.is_some()
            || self.transport_busy_for_reload()
            || self.is_isolated_live_sync_root()
        {
            return;
        }
        let Some(hwnd) = crate::osu_link::focused_editor(&doc.path) else { return };
        let id = crate::osu_link::SavedMapIdentity::from_document(doc);
        let path = doc.path.clone();
        let hash = doc.last_synced_sha256.clone();
        let token = std::sync::Arc::new(());
        let weak = std::sync::Arc::downgrade(&token);
        let delivery = &mut self.doc_session.document.as_mut().unwrap().delivery;
        let auto_confirm = delivery.auto_confirm;
        delivery.sending = Some((version, token));
        delivery.pending = None;
        let (tx, rx) = std::sync::mpsc::channel();
        self.plugins.live_sync.outbound_job = Some(rx);
        self.plugins.live_sync.outbound_job_is_reload = true;
        self.plugins.live_sync.bump_coarse_revision();
        self.bump_view_revision();
        std::thread::spawn(move || {
            let _ = tx.send(crate::osu_link::request_saved_reload(&path, &hash, &id, hwnd, &weak, auto_confirm));
        });
    }

    pub(crate) fn delivery_status(&self) -> Option<&'static str> {
        let doc = self.doc_session.document.as_ref()?;
        if self.edit_disputed() {
            Some("Some hits are different in osu! and dawsu!. Pick Take osu! or Keep dawsu! first.")
        } else if self.plugins.live_sync.auto_push_due.is_some() {
            Some("Save pending. Waiting for both editors to pause.")
        } else if doc.delivery.pending.is_some() {
            Some("Saved. Switch to the paused stable editor to request reload.")
        } else if doc.delivery.sending.is_some() {
            Some("Requesting reload in stable…")
        } else if doc.delivery.unconfirmed && !doc.delivery.observed.is_empty() {
            Some("Stable reported sound flags. Other fields remain unverified.")
        } else if doc.delivery.requested && doc.delivery.auto_confirm {
            Some("Confirmation sent. Waiting for sound flags from stable.")
        } else if doc.delivery.requested {
            Some("Reload requested. Check stable for a prompt. Loading unconfirmed.")
        } else if doc.delivery.unconfirmed {
            Some("Saved to disk. Reload manually in stable after checking unsaved work.")
        } else {
            None
        }
    }

    pub(crate) fn edit_disputed(&self) -> bool {
        self.dispute_count() != 0
    }

    pub(crate) fn dispute_count(&self) -> usize {
        self.plugins.live_sync.pending_conflicts.len() + self.doc_session.document.as_ref().map_or(0, |d| d.delivery.body_conflicts.len())
    }
}
