//! Off-thread `.osu` parsing and undo-safe 3-way hitsound diff-merge for `osu!stable` Live Sync.

use crate::app_save_io::Merged;
use crate::{Application, Document};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::reanchor::Reanchor;
use dawsu_hitsounding::{Decompiled, Hitsounds, MomentId, decompile};
use dawsu_live_sync::{LiveSyncStatus, SyncDirection, TosuClientKind, TosuSnapshot, apply_merge_edits, compute_three_way_merge};
use dawsu_osu_format::OsuFile;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

mod delivery;
mod keep_mine;
mod own_circles;
pub(crate) use delivery::Delivery;

const RELOAD_ECHO_NS: i64 = 900_000_000;
const RELOAD_SETTLE_NS: i64 = 300_000_000;
const AUTO_PUSH_DEBOUNCE: Duration = Duration::from_millis(350);

pub(crate) struct ParsedDiskOsu {
    pub(crate) generation: u64,
    pub(crate) path: PathBuf,
    pub(crate) sha256: String,
    pub(crate) file: OsuFile,
    pub(crate) hits: Hitsounds,
    pub(crate) recovery_order: crate::recovery::DiskOrder,
    pub(crate) files: Vec<String>,
    /// The map as dawsu! last read or wrote it.
    known: Option<Known>,
}

/// The map as dawsu! last read or wrote it, read back from those bytes. The hits in dawsu! can say
/// more than the map does, so only this tells what osu! changed.
struct Known {
    file: OsuFile,
    hits: Hitsounds,
}

impl Known {
    fn read(bytes: Vec<u8>, files: &[String]) -> Option<Self> {
        let file = OsuFile::from_bytes(bytes);
        match decompile(&file, files, &|| false, &mut |_, _| {}) {
            Decompiled::Done(hits) => Some(Self { file, hits }),
            _ => None,
        }
    }
}

pub(crate) enum DiskParseOutcome {
    Unchanged,
    Parsed(Box<ParsedDiskOsu>),
    TransientError,
}

/// The lanes a hit plays.
fn played(hits: &Hitsounds) -> BTreeSet<SampleIdentity> {
    hits.moments().iter().flat_map(|moment| moment.hits()).cloned().collect()
}

impl Application {
    /// Spawns a lightweight background read + SHA-256 check + `.osu` decompile for Live Sync.
    /// Transient file locks or mid-write partial `.osu` files return `TransientError` so the
    /// watcher retries cleanly on the next 250 ms tick without alarming the user.
    pub(crate) fn spawn_live_sync_disk_parse(&mut self) {
        if self.plugins.live_sync.parse_job.is_some() {
            return;
        }
        let Some(doc) = self.doc_session.document.as_ref() else {
            return;
        };
        let generation = self.doc_session.document_generation;
        let path = doc.path.clone();
        let last_sha = doc.last_synced_sha256.clone();
        let pending = doc.pending.clone();
        let known = doc.file.original_bytes().to_vec();
        let (tx, rx) = mpsc::channel();
        self.plugins.live_sync.parse_job = Some(rx);
        std::thread::spawn(move || {
            let root = path.parent().map(Path::to_path_buf).unwrap_or_default();
            let mut outcome = parse_disk_osu_worker(generation, path, &last_sha, &pending);
            if let DiskParseOutcome::Parsed(parsed) = &mut outcome {
                parsed.known = crate::pending::listing(&root, &pending).ok().and_then(|files| Known::read(known, &files));
            }
            let _ = tx.send(outcome);
        });
    }

    /// Polls any in-flight Live Sync `.osu` parse job; holds the result queued while busy or
    /// during an open tool/drag stroke so edits are never disrupted mid-gesture.
    pub(crate) fn poll_live_sync_disk_merge(&mut self) {
        if self.jobs.busy || self.is_stroke_open() || self.edit_disputed() {
            return;
        }
        let outcome = match self.plugins.live_sync.parse_job.as_ref().map(mpsc::Receiver::try_recv) {
            Some(Ok(outcome)) => {
                self.plugins.live_sync.parse_job = None;
                Some(outcome)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.plugins.live_sync.parse_job = None;
                Some(DiskParseOutcome::TransientError)
            }
            _ => None,
        };
        match outcome {
            None => {}
            Some(DiskParseOutcome::Unchanged) => self.osu_version_is_known(),
            Some(DiskParseOutcome::TransientError) => {
                // After "Keep my edits" the notice stays, and the mapper tries again.
                if !self.osu_version_is_unreadable() || self.live_sync_runs() {
                    self.doc_session.osu_watch.invalidate_stamp();
                }
            }
            Some(DiskParseOutcome::Parsed(parsed)) => {
                self.apply_live_sync_disk_merge(*parsed);
            }
        }
    }

    /// Applies a parsed on-disk `.osu` update via 3-way hitsound diff-merge into `Composer::history`,
    /// or after "Keep my edits" the way [`keep_mine`] says.
    ///
    /// Reanchors every snapshot in `EditHistory` BEFORE recording the merge as a step so
    /// pressing Undo never restores stale `ObjectId(LineId)` values and Save compiles with zero
    /// `LineRefused` errors.
    pub(crate) fn apply_live_sync_disk_merge(&mut self, parsed: ParsedDiskOsu) {
        if parsed.generation != self.doc_session.document_generation || !self.doc_session.document.as_ref().is_some_and(|d| d.path == parsed.path) {
            return;
        }
        let keep = self.keeping_my_edits();
        let given_up = self.given_up_sliders();
        let (plan, said, path, changed_beat_divisor) = {
            let doc = self.doc_session.document.as_mut().expect("verified open document");
            let changed_beat_divisor = crate::live_sync_ops::changed_osu_file_beat_divisor(&doc.file, &parsed.file);
            let known = parsed
                .known
                .or_else(|| Known::read(doc.file.original_bytes().to_vec(), &doc.files))
                .unwrap_or_else(|| Known { file: doc.file.clone(), hits: doc.sync_base.clone() });
            let own = own_circles::find(doc, &known, &parsed.file, &parsed.hits);
            let drawn = own.in_the_map(doc.composer.hitsounds());
            let mut reanchor = Reanchor::new(&parsed.hits).with_own_circles(&parsed.file, own.anchors());
            let partners = reanchor.body_partners(doc.composer.hitsounds());
            let mut local_tick_changes = crate::tick_sounds::unsaved_tick_changes(doc);
            let lost_ticks = crate::tick_sounds::retain_for_hits(&mut local_tick_changes, &parsed.hits);
            let mut said = Merged::default();
            // Loose hits whose circle osu! changed or does not have: the map still needs them.
            let mut unwritten = false;
            let (plan, bodies) = if keep {
                let kept = keep_mine::plan(doc, &drawn, &known, &parsed.hits, &reanchor, &own);
                let lost = keep_mine::lost_sliders(doc, &kept, &lost_ticks);
                if lost.iter().any(|time| !given_up.contains(time)) {
                    return self.ask_about_sliders(lost);
                }
                doc.delivery.move_bodies(&partners, Some(kept.body_conflicts));
                reanchor = reanchor.dropping(&doc.written, kept.staying);
                (said.both, said.loose, said.gone) = (kept.both, kept.loose, kept.gone);
                (kept.plan, kept.bodies)
            } else {
                let mut plan = compute_three_way_merge(&own.in_the_map(&doc.sync_base), &drawn, &parsed.hits);
                let theirs = reanchor.moment_partners(&drawn);
                let changed = |id: MomentId| theirs[id.0].is_none_or(|now| !own.is_as_known(now, &known.hits, &parsed.hits));
                plan.external_edits.retain(|edit| changed(edit.moment_id));
                plan.conflicts.retain(|conflict| changed(conflict.moment_id));
                let Some(retained) = doc.delivery.guard_bodies(doc.composer.hitsounds(), &parsed.hits) else {
                    return self.stop_merge();
                };
                doc.delivery.guard_disk(doc.composer.hitsounds(), &mut plan);
                doc.delivery.move_bodies(&partners, None);
                let (changed, without) = own.changed(doc, &drawn, &known.hits, &parsed.hits);
                said.both = changed;
                unwritten = changed > 0 || !without.is_empty();
                (plan, retained)
            };
            let was_clean = !doc.composer.history.is_dirty();
            let played_before = played(doc.composer.hitsounds());
            let hits = doc.composer.hitsounds();
            let shown: BTreeSet<_> = hits.lanes().iter().map(|lane| &lane.identity).filter(|lane| !hits.is_lane_hidden(lane)).cloned().collect();

            let reanchor = RefCell::new(reanchor);
            let written_rate = doc.written.samples_match_playback_rate();
            let disk_rate = parsed.hits.samples_match_playback_rate();
            doc.composer.history.update_external(|h| {
                // Adopt the disk value in states without a local edit, including saved undo states.
                let local = h.samples_match_playback_rate();
                h.rebase_sample_rate(disk_rate, if local == written_rate { disk_rate } else { local });
                h.take_off(&own.taken_out);
                reanchor.borrow_mut().apply(h);
            });
            keep_mine::move_written(&mut doc.written, &mut reanchor.borrow_mut(), &known, &parsed.hits, &own);
            doc.written.rebase_sample_rate(disk_rate, disk_rate);
            doc.composer.refresh_object_times();
            doc.recovery_order = parsed.recovery_order;

            if plan.has_external_changes() || plan.has_conflicts() || !bodies.is_empty() || unwritten {
                let _ = doc.composer.history.apply(if keep { "Keep my edits" } else { "Sync from osu!" }, true, |h| {
                    apply_merge_edits(h, &plan);
                    for (i, state) in bodies {
                        h.set_body_state(i, state);
                    }
                    Ok::<_, std::convert::Infallible>(())
                });
            }
            doc.delivery.noted.extend(own.now_on_circles(doc.composer.hitsounds(), &parsed.hits));
            if keep || unwritten {
                doc.composer.history.mark_unsaved();
            }
            if !plan.has_conflicts()
                && doc.delivery.body_conflicts.is_empty()
                && local_tick_changes.is_empty()
                && doc.composer.hitsounds().samples_match_playback_rate() == disk_rate
                && doc.composer.hitsounds().choke_rules() == doc.written.choke_rules()
            {
                let matches_disk =
                    doc.composer.hitsounds().moments().iter().all(|m| !m.is_changed()) && doc.composer.hitsounds().bodies().iter().all(|b| !b.is_changed());
                said.nothing_left = keep && said.loose.is_empty() && keep_mine::nothing_left_to_save(doc);
                if said.nothing_left || !keep && !unwritten && ((was_clean && plan.orphaned_count == 0) || matches_disk) {
                    doc.composer.history.mark_clean();
                    doc.unsaved_lanes.clear();
                }
            }

            // osu! plays mixes: they get no row. A hidden lane shows when osu! put its first hit there.
            let hits = doc.composer.hitsounds();
            let plays = played(hits);
            let hide: Vec<_> =
                doc.recovered_outputs.iter().filter(|lane| hits.lane(lane).is_some() && !shown.contains(*lane) && !plays.contains(*lane)).collect();
            let show: Vec<_> = plays.difference(&played_before).filter(|lane| hits.is_lane_hidden(lane)).collect();
            if !hide.is_empty() || !show.is_empty() {
                doc.composer.history.update_external(|h| {
                    hide.iter().for_each(|lane| h.set_lane_hidden(lane, true));
                    show.iter().for_each(|lane| h.set_lane_hidden(lane, false));
                });
            }
            for lane in doc.composer.history.document().lanes() {
                if !doc.composer.lanes.contains(&lane.identity) {
                    doc.composer.lanes.push(lane.identity.clone());
                }
            }

            doc.composer.tempo = crate::editor_meter::tempo_map(&parsed.file);
            doc.editor_bars = crate::editor_meter::sections(&doc.composer.tempo, &doc.time_signatures);
            if !doc.bookmark_override {
                doc.bookmarks = crate::bookmarks::import(&parsed.file);
            }

            doc.owned_hs_circles = own.lines;
            doc.saved_circles = None;
            // The hits have the volumes of an unsaved line. Written as a line, it would go over osu!'s.
            doc.volume_line_envelope = None;
            doc.file = parsed.file.clone();
            doc.compile_base = parsed.file;
            // Keep the existing Undo keys: this merge changes generation, not opens.
            crate::tick_sounds::replay(&mut doc.file, &local_tick_changes);
            crate::tick_sounds::replay(&mut doc.compile_base, &local_tick_changes);
            doc.sync_base = parsed.hits;
            doc.last_synced_sha256 = parsed.sha256;
            doc.files = parsed.files;
            doc.left_out.clear();

            (plan, said, doc.path.clone(), changed_beat_divisor)
        };

        self.drop_autosave();
        self.recovery.checkpoint =
            self.doc_session.document.as_ref().filter(|d| !crate::practice::is_practice_mapset_path(&d.path)).map(crate::recovery::Checkpoint::new);
        self.doc_session.document_generation += 1;
        self.editor_view.sample_editors_follow(parsed.generation, self.doc_session.document_generation);
        self.save_export.export.clear();
        self.doc_session.osu_watch.reset_for(&path);
        self.doc_session.external_osu_changed = false;
        self.plugins.live_sync.last_observed_edit_version = self.doc_session.document.as_ref().map(|d| d.composer.history.version());
        if let Some((_, since)) = self.plugins.live_sync.auto_push_due {
            self.plugins.live_sync.auto_push_due = self.plugins.live_sync.last_observed_edit_version.map(|v| (v, since));
        }
        self.plugins.live_sync.pending_beat_divisor = None;
        self.plugins.live_sync.beat_divisor_push_due = None;
        self.plugins.live_sync.pending_live_hitsound_deltas.clear();
        self.plugins.live_sync.pending_live_selection = None;
        if let Some(div) = changed_beat_divisor {
            self.apply_live_beat_divisor(div);
        }
        self.plugins.live_sync.pending_conflicts = plan.conflicts;
        self.plugins.live_sync.last_orphaned_count = if keep { said.loose.len() } else { plan.orphaned_count };
        self.plugins.live_sync.bump_coarse_revision();

        let done = if self.edit_disputed() {
            match self.dispute_count() {
                1 => "1 hit is different in osu! and dawsu!. Pick Take osu! or Keep dawsu! before you save.".into(),
                n => format!("{n} hits are different in osu! and dawsu!. Pick Take osu! or Keep dawsu! before you save."),
            }
        } else if keep {
            said.done().into()
        } else if plan.orphaned_count > 0 {
            format!("Synced from osu! ({} local hit moment(s) preserved as orphaned hits).", plan.orphaned_count)
        } else {
            "Synced changes from osu!".into()
        };
        self.shell.status = said.with_counts(done);

        self.sync_audio();
        self.bump_view_revision();
    }

    /// A changed slider has no slider in osu!'s version, so Live Sync merges nothing.
    fn stop_merge(&mut self) {
        self.doc_session.external_osu_changed = true;
        self.plugins.live_sync.auto_push_due = None;
        self.shell.status = "A changed slider no longer matches the disk map. Local edits kept. Review before reopening.".into();
        self.bump_view_revision();
    }

    fn transport_busy_for_reload(&self) -> bool {
        let now = dawsu_audio::monotonic_now_ns();
        self.is_playing()
            || !self.confirmed_stable_pause(now)
            || self.doc_session.external_osu_changed
            || self.edit_disputed()
            || self.plugins.live_sync.clock_lock.leader_playing(now)
            || self.plugins.live_sync.clock_lock.is_suppressed(now)
            || self.plugins.live_sync.outbound_job.is_some()
            || self.plugins.live_sync.pending_outbound_uri.is_some()
            || self.plugins.live_sync.pending_play_toggle.is_some()
            || self.plugins.live_sync.last_outbound_uri_at.is_some_and(|sent| sent.elapsed() < AUTO_PUSH_DEBOUNCE)
    }

    // Keep transport commands out of the initial Ctrl+L transition.
    pub(crate) fn reload_settling(&self, now: i64) -> bool {
        self.plugins.live_sync.reload_suppress_until_ns.is_some_and(|end| now < end.saturating_sub(RELOAD_ECHO_NS - RELOAD_SETTLE_NS))
    }

    /// Save settled edits with backup while both editors are paused. Stable may have unsaved edits.
    pub(crate) fn poll_live_sync_auto_push(&mut self) {
        self.poll_saved_reload();
        let can_auto_push = self.shell.preferences.live_sync_enabled
            && self.plugins.live_sync.status == LiveSyncStatus::Synced
            && self.shell.preferences.live_sync_direction == SyncDirection::Bidirectional
            && self.shell.preferences.live_sync_auto_push_edits;

        let Some(doc) = self.doc_session.document.as_ref() else {
            self.plugins.live_sync.last_observed_edit_version = None;
            self.plugins.live_sync.auto_push_due = None;
            self.plugins.live_sync.beat_divisor_push_due = None;
            return;
        };
        let version = doc.composer.history.version();
        let dirty = doc.composer.history.is_dirty();
        let is_practice = crate::practice::is_practice_mapset_path(&doc.path);

        if self.plugins.live_sync.last_observed_edit_version != Some(version) {
            self.plugins.live_sync.last_observed_edit_version = Some(version);
            if can_auto_push && dirty && !is_practice {
                self.plugins.live_sync.auto_push_due = Some((version, Instant::now()));
            } else {
                self.plugins.live_sync.auto_push_due = None;
            }
        }

        if !can_auto_push || is_practice {
            self.plugins.live_sync.auto_push_due = None;
            self.plugins.live_sync.beat_divisor_push_due = None;
            return;
        }
        let has_pending_divisor = self.plugins.live_sync.beat_divisor_push_due.is_some() && self.plugins.live_sync.pending_beat_divisor.is_some();
        if !dirty && !has_pending_divisor {
            self.plugins.live_sync.auto_push_due = None;
            return;
        }
        if self.is_mapset_busy() || self.is_stroke_open() || self.transport_busy_for_reload() || self.plugins.live_sync.parse_job.is_some() {
            return;
        }
        let hits_due = dirty
            && self.plugins.live_sync.auto_push_due.is_some_and(|(due_version, since)| {
                due_version == version && self.plugins.live_sync.auto_push_last_failed_version != Some(version) && since.elapsed() >= AUTO_PUSH_DEBOUNCE
            });
        let divisor_due = self
            .plugins
            .live_sync
            .beat_divisor_push_due
            .is_some_and(|(div, since)| self.plugins.live_sync.pending_beat_divisor == Some(div) && since.elapsed() >= AUTO_PUSH_DEBOUNCE);
        if !hits_due && !divisor_due {
            return;
        }
        self.plugins.live_sync.auto_push_due = None;
        self.plugins.live_sync.beat_divisor_push_due = None;
        self.save_for_live_sync();
    }

    /// Called when `JobResult::Save` finishes (from either auto-push or manual `Ctrl+S`):
    /// Disk success may queue a request. Only stable can confirm delivery.
    pub(crate) fn on_live_sync_save_finished(&mut self, saved_path: &Path, ok: bool, version: u64) {
        if !ok {
            self.plugins.live_sync.auto_push_last_failed_version = Some(version);
            self.plugins.live_sync.auto_push_due = None;
            self.plugins.live_sync.beat_divisor_push_due = None;
            return;
        }
        self.plugins.live_sync.auto_push_last_failed_version = None;
        if let Some(doc) = self.doc_session.document.as_ref() {
            self.plugins.live_sync.last_observed_edit_version = Some(doc.composer.history.version());
        }
        self.plugins.live_sync.auto_push_due = None;
        self.plugins.live_sync.beat_divisor_push_due = None;

        if self.doc_session.document.as_ref().is_some_and(|doc| doc.path == saved_path && doc.delivery.unconfirmed) {
            self.arm_saved_reload();
            self.plugins.live_sync.bump_coarse_revision();
            self.bump_view_revision();
        }
    }

    pub(crate) fn is_isolated_live_sync_root(&self) -> bool {
        is_isolated_data_root(&self.shell.data_root)
    }

    pub(crate) fn poll_live_sync_outbound(&mut self) {
        let was_reload = self.plugins.live_sync.outbound_job_is_reload;
        let result = match self.plugins.live_sync.outbound_job.as_ref().map(mpsc::Receiver::try_recv) {
            Some(Ok(res)) => {
                self.plugins.live_sync.outbound_job = None;
                self.plugins.live_sync.outbound_job_is_reload = false;
                Some(res)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.plugins.live_sync.outbound_job = None;
                self.plugins.live_sync.clock_lock.clear_play_expectation();
                if self.plugins.live_sync.seek_landing.take().is_some() && self.plugins.live_sync.pending_play_toggle == Some(true) {
                    self.plugins.live_sync.pending_play_toggle = None;
                }
                self.plugins.live_sync.outbound_job_is_reload = false;
                None
            }
            _ => None,
        };
        if was_reload && self.plugins.live_sync.outbound_job.is_none() {
            self.finish_saved_reload(matches!(result, Some(Ok(()))));
        }
        if let Some(res) = result {
            #[cfg(feature = "sync-diagnostics")]
            self.plugins.live_sync.trace.outbound_result(was_reload, res.is_ok());
            #[cfg(feature = "sync-diagnostics")]
            if let Err(message) = &res {
                // Never include window titles, paths or raw OS errors.
                let reason = if message.contains("did not respond") {
                    "unresponsive"
                } else if message.contains("dragging") {
                    "drag"
                } else if message.contains("focus") || message.contains("foreground") || message.contains("another app") {
                    "focus"
                } else if message.contains("window") || message.contains("another map") {
                    "window"
                } else {
                    "other"
                };
                self.plugins.live_sync.trace.record(format!("outbound_failure reload={was_reload} reason={reason}"));
            }
            if was_reload && res.is_ok() {
                let now_ns = dawsu_audio::monotonic_now_ns();
                self.plugins.live_sync.reload_suppress_until_ns = Some(now_ns.saturating_add(RELOAD_ECHO_NS));
                // Keep the reader running. The user can decline the prompt.
            }
            match res {
                Ok(()) => {
                    if self.plugins.live_sync.last_error.take().is_some() {
                        self.plugins.live_sync.bump_coarse_revision();
                        self.bump_view_revision();
                    }
                }
                Err(err) => {
                    self.plugins.live_sync.clock_lock.clear_play_expectation();
                    if self.plugins.live_sync.seek_landing.take().is_some() && self.plugins.live_sync.pending_play_toggle == Some(true) {
                        self.plugins.live_sync.pending_play_toggle = None;
                    }
                    self.shell.status = err.clone();
                    self.plugins.live_sync.last_error = Some(err);
                    self.plugins.live_sync.bump_coarse_revision();
                    self.bump_view_revision();
                }
            }
        }
    }

    pub(crate) fn maybe_auto_switch_live_sync_diff(&mut self) {
        if !self.shell.preferences.live_sync_auto_switch_diff
            || self.is_dirty()
            || self.take_waits()
            || self.is_busy()
            || self.has_pending_open()
            || self.project_question().is_some()
            || self.moved_question().is_some()
        {
            return;
        }
        let LiveSyncStatus::MapMismatch { active_osu_path, .. } = &self.plugins.live_sync.status else {
            return;
        };
        if active_osu_path.as_os_str().is_empty() || self.plugins.live_sync.last_auto_switch_path.as_ref() == Some(active_osu_path) {
            return;
        }
        let target = active_osu_path.clone();
        self.plugins.live_sync.last_auto_switch_path = Some(target.clone());
        self.request_open(target);
    }
}

pub(crate) fn is_isolated_data_root(data_root: &Path) -> bool {
    let key = dawsu_media_pool::normalize_root_key(data_root);
    cfg!(test)
        || (key != dawsu_media_pool::normalize_root_key(&crate::data_folder()) && key != dawsu_media_pool::normalize_root_key(&crate::base_data_folder()))
}

pub(crate) fn compute_status(
    enabled: bool,
    connected_v2: bool,
    connected_precise: bool,
    snapshot: Option<&TosuSnapshot>,
    doc: Option<&Document>,
) -> LiveSyncStatus {
    if !enabled {
        return LiveSyncStatus::Off;
    }
    if !connected_v2 && !connected_precise {
        return LiveSyncStatus::WaitingForTosu;
    }
    let Some(snap) = snapshot else {
        return LiveSyncStatus::WaitingForTosu;
    };
    if snap.client == TosuClientKind::Lazer {
        return LiveSyncStatus::LazerUnsupported;
    }
    if !snap.in_editor {
        return LiveSyncStatus::NotInEditor;
    }
    if let Some(doc) = doc {
        if snapshot_matches_document(doc, snap) {
            return LiveSyncStatus::Synced;
        }
        return LiveSyncStatus::MapMismatch { active_osu_path: snap.resolved_path.clone().unwrap_or_default(), display_name: snap.display_name() };
    }
    if let Some(path) = snap.resolved_path.clone() {
        return LiveSyncStatus::MapMismatch { active_osu_path: path, display_name: snap.display_name() };
    }
    LiveSyncStatus::WaitingForTosu
}

fn snapshot_matches_document(doc: &Document, snap: &TosuSnapshot) -> bool {
    if let Some(resolved) = snap.resolved_path.as_deref() {
        let a = dawsu_foundation::path::plain_os_path(&doc.path);
        let b = dawsu_foundation::path::plain_os_path(resolved);
        return if cfg!(windows) { a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) } else { a == b };
    }
    let (Some(sa), Some(st), Some(sv)) = (snap.artist.as_deref(), snap.title.as_deref(), snap.version.as_deref()) else {
        return false;
    };
    let da = doc.file.value("Metadata", "Artist").unwrap_or_default();
    let dt = doc.file.value("Metadata", "Title").unwrap_or_default();
    let dv = doc.file.value("Metadata", "Version").unwrap_or_default();
    !sa.is_empty()
        && !st.is_empty()
        && !sv.is_empty()
        && sa.trim().eq_ignore_ascii_case(da.trim())
        && st.trim().eq_ignore_ascii_case(dt.trim())
        && sv.trim().eq_ignore_ascii_case(dv.trim())
}

pub(crate) fn expected_window_title_for_doc(doc: &Document) -> String {
    let title = doc.map_title();
    let version = doc.version();
    match (title.trim().is_empty(), version.trim().is_empty()) {
        (false, false) => format!("{} [{}]", title.trim(), version.trim()),
        (false, true) => title.trim().to_owned(),
        (true, false) => format!("[{}]", version.trim()),
        (true, true) => String::new(),
    }
}

#[allow(clippy::disallowed_methods)] // Keeps doc.files strictly on-disk while decompiling with pending samples.
fn parse_disk_osu_worker(generation: u64, path: PathBuf, last_sha: &str, pending: &crate::pending::Pending) -> DiskParseOutcome {
    let Ok(bytes) = std::fs::read(&path) else {
        return DiskParseOutcome::TransientError;
    };
    let sha256 = dawsu_foundation::digest::sha256_hex(&bytes);
    if sha256 == last_sha {
        return DiskParseOutcome::Unchanged;
    }
    let read = OsuFile::read(bytes);
    if read.file.format_version().is_none() {
        return DiskParseOutcome::TransientError;
    }
    let Some(root) = path.parent() else {
        return DiskParseOutcome::TransientError;
    };
    let Ok(disk_files) = dawsu_osu_format::list_folder(root) else {
        return DiskParseOutcome::TransientError;
    };
    let Ok(decompile_files) = crate::pending::listing(root, pending) else {
        return DiskParseOutcome::TransientError;
    };
    let hits = match decompile(&read.file, &decompile_files, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        _ => return DiskParseOutcome::TransientError,
    };
    let recovery_order = std::sync::Arc::new(hits.moments().iter().enumerate().map(|(i, m)| (m.place(), i)).collect());
    DiskParseOutcome::Parsed(Box::new(ParsedDiskOsu { generation, path, sha256, file: read.file, hits, recovery_order, files: disk_files, known: None }))
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/live_sync_merge.rs"]
mod tests;
