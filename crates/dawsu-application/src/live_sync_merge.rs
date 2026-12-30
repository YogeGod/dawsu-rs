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
        if !self.shell.preferences.live_sync_auto_switch_diff || self.is_dirty() || self.take_waits() || self.is_busy() {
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
mod tests {
    use crate::live_sync_live_edits::tests::circle_delta;
    use crate::tests::wait;
    use crate::{Application, save_document};
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
    use dawsu_hitsounding::{Decompiled, MomentId, decompile};
    use dawsu_live_sync::{MomentHitsSnapshot, SyncAudioRouting};
    use dawsu_osu_format::OsuFile;
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    const BASE_MAP: &str = "\
osu file format v14

[General]
Mode: 0
SampleSet: Normal

[Metadata]
Title: LiveSyncTest
Artist: Tester
Creator: Mapper
Version: Hard

[Difficulty]
SliderMultiplier: 1.4
SliderTickRate: 1

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,0:0:0:0:
256,192,2000,1,0,0:0:0:0:
";

    /// [`BASE_MAP`] with one circle more and a whistle on the last one.
    fn external_updated_map() -> String {
        let header = BASE_MAP.split_once("256,192,").unwrap().0;
        format!("{header}256,192,500,1,0,0:0:0:0:\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,2,0:0:0:0:\n")
    }

    /// Reads the map from the disk and takes over what changed there.
    #[track_caller]
    fn merge_from_disk(app: &mut Application) {
        let doc = app.document().unwrap();
        let super::DiskParseOutcome::Parsed(parsed) =
            super::parse_disk_osu_worker(app.document_generation(), doc.path.clone(), &doc.last_synced_sha256, &doc.pending)
        else {
            panic!("expected the new disk map");
        };
        app.apply_live_sync_disk_merge(*parsed);
    }

    #[test]
    fn review406_r4_external_speed_change_cannot_mark_local_cutoffs_saved() {
        external_change_with_local_cutoff(false);
    }

    #[test]
    fn review406_r4_keep_my_edits_keeps_the_local_cutoff_dirty() {
        external_change_with_local_cutoff(true);
    }

    fn external_change_with_local_cutoff(keep: bool) {
        use dawsu_foundation::digest::sha256_hex;
        use dawsu_hitsounding::choke::{Rule, Rules};
        let scratch = Scratch::new("sync-retain-rule");
        let bytes = dawsu_test_support::wav16(48_000, 1, &[8192; 24_000]);
        std::fs::write(scratch.path("open.wav"), &bytes).unwrap();
        std::fs::write(scratch.path("pedal.wav"), &bytes).unwrap();
        let map = crate::tests::sample_osu("Hats", &["256,192,1000,1,0,0:0:0:65:open.wav", "256,192,1100,1,0,0:0:0:85:pedal.wav"]);
        let (mut app, path) = crate::tests::open_text(&scratch, "hat.osu", &map);
        let triggers = [SampleIdentity::File("pedal.wav".into())].into();
        let rules = Rules::from([("open.wav".into(), Rule { digest: sha256_hex(&bytes), triggers })]);
        assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules.clone()));
        app.refresh_recovery_edit();
        std::fs::write(&path, map.replace("Mode: 0", "Mode: 0\nSamplesMatchPlaybackRate: 1")).unwrap();
        if keep {
            app.doc_session.external_osu_changed = true;
            let generation = app.document_generation();
            app.keep_my_edits();
            crate::tests::until(&mut app, "keep my edits", |a| a.document_generation() != generation);
        } else {
            merge_from_disk(&mut app);
        }
        assert!(app.samples_match_playback_rate());
        assert!(app.has_dirty_beatmap(), "local rule marked clean");
        if !keep {
            app.command("undo");
            assert!(app.samples_match_playback_rate() && !app.is_dirty());
            app.command("redo");
            assert!(app.has_dirty_beatmap());
        }
        let offer = app.write_recovery_copy().unwrap().unwrap();
        drop(app);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.restore_recovery(&offer.id).unwrap();
        wait(&mut app);
        assert_eq!(app.document().unwrap().composer.hitsounds().choke_rules(), &rules);
        assert!(app.samples_match_playback_rate() && app.has_dirty_beatmap());
        app.save_with_backups(scratch.path("backups"));
        wait(&mut app);
        if app.save_review_pending() {
            app.answer_save_review(true);
            wait(&mut app);
        }
        assert!(!app.is_dirty(), "{:?}", app.error());
        drop(app);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        crate::tests::open(&mut app, path);
        assert_eq!(app.document().unwrap().composer.hitsounds().choke_rules(), &rules);
        assert!(app.samples_match_playback_rate() && !app.is_dirty());
    }

    #[test]
    fn sample_rate_matching_sync_adopts_disk_and_keeps_a_local_edit() {
        let scratch = Scratch::new("match-samples-live");
        let map = scratch.path("Hard.osu");
        std::fs::write(&map, BASE_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        crate::tests::open(&mut app, &map);
        let incoming = BASE_MAP.replace("Mode: 0", "Mode: 0\nSamplesMatchPlaybackRate: 1");
        std::fs::write(&map, &incoming).unwrap();
        merge_from_disk(&mut app);
        assert!(app.samples_match_playback_rate() && !app.is_dirty());
        app.set_samples_match_playback_rate(false);
        std::fs::write(&map, incoming.replace("Title: LiveSyncTest", "Title: External")).unwrap();
        merge_from_disk(&mut app);
        assert!(!app.samples_match_playback_rate() && app.is_dirty());
        app.command("undo");
        assert!(app.samples_match_playback_rate() && !app.is_dirty());
        app.command("redo");
        assert!(!app.samples_match_playback_rate() && app.is_dirty());
    }

    fn hit(sound: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
    }

    fn review_conflict(during_review: bool) {
        let scratch = Scratch::new("review-conflict");
        let mut app = pending_fixture(&scratch);
        app.shell.preferences.live_sync_auto_push_edits = false;
        let target = scratch.path("song.dawsuks");
        app.keysound.keysound_history.project_path = Some(target.clone());
        crate::keysound_session::handle(&mut app, &serde_json::json!({"kind":"add_track","name":"Piano"})).unwrap();
        if during_review {
            app.review_save();
            wait(&mut app);
            assert!(app.save_review_pending(), "{:?}", app.shell.error);
        }
        app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 2, 0)]);
        assert!(app.edit_disputed());
        if during_review {
            app.answer_save_review(true);
        } else {
            app.review_save();
        }
        wait(&mut app);
        assert_eq!(std::fs::read_to_string(&app.document().unwrap().path).unwrap(), BASE_MAP);
        assert!(!target.exists() && app.has_dirty_keysounds());
        assert!(!app.save_review_pending() && app.error().is_some_and(|e| e.contains("Pick Take osu! or Keep dawsu!")));
    }

    #[test]
    fn beta21_conflict_before_review() {
        review_conflict(false);
    }

    #[test]
    fn beta21_conflict_during_review() {
        review_conflict(true);
    }

    #[test]
    fn t12_sync_bounds_editor_tempo_without_retiming_playback() {
        let scratch = Scratch::new("sync-extreme-tempo");
        let map = scratch.path("tempo.osu");
        std::fs::write(&map, BASE_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait(&mut app);
        let schedule = |app: &Application| {
            let hits = app.document().unwrap().composer.hitsounds();
            let clip = std::sync::Arc::new(dawsu_audio::AudioClip { samples: vec![0.5], channels: 1, sample_rate: 44100 });
            let (sounds, _) = crate::app_playback::cue_schedule::build_cues(app, hits, &[], |_| Some(clip.clone()));
            sounds.into_iter().map(|cue| (cue.at_ms, cue.end_ms, cue.gain)).collect::<Vec<_>>()
        };
        let before = schedule(&app);
        assert!(!before.is_empty());
        let text = BASE_MAP.replace("0,500,4", "0,1e-13,4");
        std::fs::write(&map, &text).unwrap();
        merge_from_disk(&mut app);
        assert_eq!(schedule(&app), before);
        let doc = app.document().unwrap();
        assert_eq!(doc.file.to_bytes(), text.as_bytes());
        assert!(crate::presentation::musical_position_text(&app, 2_000_000_000.).unwrap().contains("10000.0 BPM"));
        let bpm = 60_000. / doc.composer.tempo.sections()[0].beat_length_ms;
        let bytes = crate::midi_import::export_hitsounds_to_midi_bytes(&doc.composer, bpm, None);
        assert_eq!(bytes, crate::midi_import::export_hitsounds_to_midi_bytes(&doc.composer, 10_000., None));
    }

    fn merged_slider(scratch: &Scratch) -> Application {
        let map = scratch.path("slider.osu");
        let text = BASE_MAP.replace("256,192,2000,1,0,0:0:0:0:", "100,100,2000,2,0,L|660:100,1,560,0|0,0:0|0:0,0:0:0:0:");
        std::fs::write(&map, &text).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait(&mut app);
        app.set_slider_tick_override(0, 2500., Some((SampleSet::Soft, 3))).unwrap();
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.owned_hs_circles.insert(doc.compile_base.hit_objects()[0].line());
        doc.pending.add("pending.wav", b"sample").unwrap();
        std::fs::write(&map, text.replace("[HitObjects]", "\n[HitObjects]")).unwrap();
        merge_from_disk(&mut app);
        app
    }

    #[test]
    fn beta21_merge_keeps_tick_until_undo() {
        let scratch = Scratch::new("merge-tick");
        let mut app = merged_slider(&scratch);
        assert_eq!(app.slider_tick_override_at(2500.), Some((SampleSet::Soft, 3)));
        assert!(app.is_dirty());
        assert_eq!(crate::tick_sounds::tick_changes(app.document().unwrap()).len(), 1);
        app.command("undo");
        assert_eq!(app.slider_tick_override_at(2500.), None);
        assert!(!app.is_dirty());
        app.command("redo");
        assert_eq!(app.slider_tick_override_at(2500.), Some((SampleSet::Soft, 3)));
    }

    fn saved_slider(scratch: &Scratch) -> (std::path::PathBuf, String, Application) {
        let map = scratch.path("slider.osu");
        let text = BASE_MAP.replace("256,192,2000,1,0,0:0:0:0:", "100,100,2000,2,0,L|660:100,1,560,0|0,0:0|0:0,0:0:0:0:");
        std::fs::write(&map, &text).unwrap();
        std::fs::write(scratch.path("soft-slidertick3.wav"), dawsu_test_support::wav16(48_000, 1, &[0x4000])).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait(&mut app);
        app.set_slider_tick_override(0, 2500., Some((SampleSet::Soft, 3))).unwrap();
        app.save();
        wait(&mut app);
        assert!(app.error().is_none() && !app.is_dirty(), "{:?}", app.error());
        (map, text, app)
    }

    #[test]
    fn beta21_merge_does_not_replay_already_saved_tick_or_dirty_clean_session() {
        let scratch = Scratch::new("merge-saved-tick");
        let (map, text, mut app) = saved_slider(&scratch);
        std::fs::write(&map, text.replace("256,192,1000,1,0,0:0:0:0:", "256,192,1000,1,2,0:0:0:0:")).unwrap();
        merge_from_disk(&mut app);
        assert!(!app.is_dirty());
        assert_eq!(app.slider_tick_override_at(2500.), None);
    }

    #[test]
    fn beta21_merge_keeps_unsaved_clear_of_saved_tick_across_as_written() {
        let scratch = Scratch::new("merge-clear-tick");
        let (map, _, mut app) = saved_slider(&scratch);
        app.set_slider_tick_override(0, 2500., None).unwrap();
        assert!(app.is_dirty());
        let saved = std::fs::read_to_string(&map).unwrap();
        std::fs::write(&map, saved.replace("256,192,1000,1,0,0:0:0:0:", "256,192,1000,1,2,0:0:0:0:")).unwrap();
        merge_from_disk(&mut app);
        assert!(app.is_dirty());
        assert_eq!(app.slider_tick_override_at(2500.), None);
    }

    #[test]
    fn beta21_merge_reanchors_owned_circle() {
        let scratch = Scratch::new("merge-circle");
        let app = merged_slider(&scratch);
        let doc = app.document().unwrap();
        assert_eq!(doc.owned_hs_circles, [doc.compile_base.hit_objects()[0].line()].into_iter().collect());
    }

    #[test]
    fn beta21_merge_keeps_pending_out_of_disk_files() {
        let scratch = Scratch::new("merge-files");
        let app = merged_slider(&scratch);
        let doc = app.document().unwrap();
        assert!(doc.pending.get("pending.wav").is_some());
        assert!(!doc.files.iter().any(|name| name == "pending.wav"));
    }

    #[test]
    fn disk_merge_refreshes_object_snaps_after_insert_move_and_delete() {
        let scratch = Scratch::new("live-sync-snap-refresh");
        let mut app = merge_fixture(&scratch, &external_updated_map().replace("2000,1,2", "2300,1,2").replace("256,192,1000,1,0,0:0:0:0:\n", ""));
        let times = |c: &dawsu_editor_composer::Composer| c.object_times().iter().map(|t| t.ms()).collect::<Vec<_>>();
        assert_eq!(times(&app.document().unwrap().composer), [500.0, 2300.0]);
        app.command("undo");
        assert_eq!(times(&app.document().unwrap().composer), [500.0, 2300.0]);
    }

    fn merge_fixture(scratch: &Scratch, external: &str) -> Application {
        let map = scratch.path("Sync.osu");
        std::fs::write(&map, BASE_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait(&mut app);
        app.doc_session.document.as_mut().unwrap().composer.add(1000.0, hit(Hitsound::Clap), 100, 1.0);
        app.autosave_recovery_now();
        assert!(app.recovery.autosave_id.is_some());
        std::fs::write(&map, external).unwrap();
        merge_from_disk(&mut app);
        assert!(app.recovery.autosave_id.is_none(), "the old disk revision must not be offered for recovery");
        app
    }

    fn assert_merge_recovers(app: &mut Application, scratch: &Scratch) -> Application {
        app.autosave_recovery_now();
        let id = app.recovery.autosave_id.clone().expect("merged edits must be autosaved");
        let mut reopened = Application::headless_with_projects(scratch.path("data"));
        reopened.restore_recovery(&id).unwrap();
        wait(&mut reopened);
        assert!(reopened.error().is_none(), "{:?}", reopened.error());
        let moments = reopened.document().unwrap().composer.hitsounds().moments();
        assert!(moments.iter().any(|m| m.time().ms() == 1000.0 && m.has_hit(&hit(Hitsound::Clap))));
        assert!(moments.iter().any(|m| m.time().ms() == 500.0 && m.place() != dawsu_hitsounding::Place::NoObject));
        reopened
    }

    #[test]
    fn disk_merge_recovers_orphan_and_sound_set_placement_after_deletion() {
        let scratch = Scratch::new("live-sync-restore-orphan");
        let mut app = merge_fixture(&scratch, &external_updated_map().replace("256,192,1000,1,0,0:0:0:0:\n", ""));
        app.doc_session.document.as_mut().unwrap().composer.apply("Place set", |hits| {
            assert_eq!(hits.moment(MomentId(0)).place(), dawsu_hitsounding::Place::NoObject);
            hits.place_sound_set(MomentId(0), "set", "digest", 100, &[("member".into(), hit(Hitsound::Clap), 100)]).unwrap();
        });
        let reopened = assert_merge_recovers(&mut app, &scratch);
        let hits = reopened.document().unwrap().composer.hitsounds();
        let placed = hits.moment(hits.placements()[0].moment);
        assert_eq!(placed.time().ms(), 1000.0);
        assert_eq!(placed.place(), dawsu_hitsounding::Place::NoObject);
    }

    #[test]
    fn disk_merge_recovers_unsaved_edits_against_new_disk_bytes() {
        let scratch = Scratch::new("live-sync-restore-before-save");
        let mut app = merge_fixture(&scratch, &external_updated_map());
        assert_merge_recovers(&mut app, &scratch);
    }

    #[test]
    fn disk_merge_recovers_after_save_and_another_edit() {
        let scratch = Scratch::new("live-sync-restore-after-save");
        let mut app = merge_fixture(&scratch, &external_updated_map());
        app.save();
        wait(&mut app);
        assert!(app.error().is_none() && !app.has_dirty_beatmap(), "{:?}", app.error());
        app.doc_session.document.as_mut().unwrap().composer.add(500.0, hit(Hitsound::Finish), 100, 1.0);
        let reopened = assert_merge_recovers(&mut app, &scratch);
        assert!(reopened.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit(&hit(Hitsound::Finish)));
    }

    #[test]
    fn live_sync_three_way_merge_preserves_local_adopts_external_undoes_and_saves_cleanly() {
        let scratch = Scratch::new("live-sync-merge-undo-save");
        let map = scratch.path("Tester - LiveSyncTest (Mapper) [Hard].osu");
        std::fs::write(&map, BASE_MAP).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait(&mut app);
        assert!(app.error().is_none(), "{:?}", app.error());

        // Make a local unsaved hitsound edit at moment A (1000 ms -> Clap).
        let clap = hit(Hitsound::Clap);
        let whistle = hit(Hitsound::Whistle);
        app.doc_session.document.as_mut().unwrap().composer.add(1000.0, clap.clone(), 100, 1.0);
        assert!(app.has_dirty_beatmap());

        // Externally write a new circle at 500 ms (shifting LineIds!) + add Whistle at moment B (2000 ms).
        std::thread::sleep(Duration::from_millis(35));
        std::fs::write(&map, external_updated_map()).unwrap();
        let gen_before = app.document_generation();

        // Trigger off-thread Live Sync disk parse and poll until the 3-way merge commits.
        app.spawn_live_sync_disk_parse();
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.document_generation() == gen_before {
            app.poll();
            assert!(Instant::now() < deadline, "timed out waiting for live sync merge");
            std::thread::sleep(Duration::from_millis(2));
        }

        // Verify BOTH moment A (local Clap at 1000 ms) and moment B (external Whistle at 2000 ms)
        // plus the newly inserted 500 ms circle are present with zero conflicts.
        assert_eq!(app.live_sync_view().pending_conflict_count, 0);
        {
            let hits = app.document().unwrap().composer.hitsounds();
            assert_eq!(hits.moments().len(), 3);
            let m_a = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
            let m_b = hits.moments().iter().find(|m| (m.time().ms() - 2000.0).abs() < 1.0).unwrap();
            assert!(m_a.has_hit(&clap), "local unsaved Clap at 1000 ms must survive merge");
            assert!(m_b.has_hit(&whistle), "external Whistle at 2000 ms must be adopted");
        }

        // Press Undo ("Sync from osu!"): reverts external Whistle at 2000 ms while keeping local Clap at 1000 ms.
        app.command("undo");
        {
            let hits = app.document().unwrap().composer.hitsounds();
            let m_a = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
            let m_b = hits.moments().iter().find(|m| (m.time().ms() - 2000.0).abs() < 1.0).unwrap();
            assert!(m_a.has_hit(&clap), "local Clap at 1000 ms must remain after undoing Sync from osu!");
            assert!(!m_b.has_hit(&whistle), "external Whistle at 2000 ms should undo cleanly");
            assert_eq!(hits.moment(MomentId(0)).time().ms(), 1000.0);
        }

        // Save (`compile`) onto disk: must succeed with ZERO LineRefused / SaveProblem errors and Clap intact!
        let report = save_document(app.document().unwrap(), scratch.path("backups")).expect("save after undo must compile cleanly");
        assert!(report.problems.is_empty(), "expected zero save problems after reanchored undo, got {:?}", report.problems);
        let saved_file = OsuFile::read(std::fs::read(&map).unwrap()).file;
        let Decompiled::Done(saved_hits) = decompile(&saved_file, &[], &|| false, &mut |_, _| {}) else {
            panic!("saved file failed to decompile");
        };
        assert_eq!(saved_hits.moments().len(), 3, "new 500 ms circle remains in saved file");
        let saved_a = saved_hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
        assert!(saved_a.has_hit(&clap), "saved .osu must retain local Clap at 1000 ms");
    }

    #[test]
    fn live_sync_audio_routing_auto_mute_and_pause_bypasses_return_on_stop() {
        let scratch = Scratch::new("live-sync-routing-pause");
        let map = scratch.path("Tester - LiveSyncTest (Mapper) [Hard].osu");
        std::fs::write(&map, BASE_MAP).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map);
        wait(&mut app);

        let user_song_gain = app.preferences().song_gain;
        assert!(user_song_gain > 0.0);

        // Engage Live Sync state (without spawning background sockets) and mark synced + playing.
        app.shell.preferences.live_sync_enabled = true;
        app.plugins.live_sync.set_test_synced(true);
        app.set_simulated_playing_for_tests(Some(true));

        // 1. SongInOsu (default): song bus muted non-destructively, hitsounds full, user pref untouched.
        app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::SongInOsu;
        assert_eq!(app.playback_song_gain(), 0.0);
        assert!((app.playback_hitsound_gain() - app.preferences().hitsound_gain).abs() < 1e-6);
        assert_eq!(app.preferences().song_gain, user_song_gain);

        // 2. AllInDawsu: song bus plays at full user gain.
        app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::AllInDawsu;
        assert!((app.playback_song_gain() - user_song_gain).abs() < 1e-6);
        assert!((app.playback_hitsound_gain() - app.preferences().hitsound_gain).abs() < 1e-6);

        // 3. VisualOnly: both buses muted and start_for_live_sync stays silent while moving playhead.
        app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::VisualOnly;
        assert_eq!(app.playback_song_gain(), 0.0);
        assert_eq!(app.playback_hitsound_gain(), 0.0);
        app.start_for_live_sync(1500.0, 1.0);
        assert!(!app.is_playing(), "VisualOnly must not keep dawsu! audio playing");
        assert!((app.position_ms() - 1500.0).abs() < 1e-3);

        // 4. pause_for_live_sync bypasses preferences.return_on_stop = true.
        app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::SongInOsu;
        app.shell.preferences.return_on_stop = true;
        app.start_for_live_sync(1000.0, 1.0);
        assert!(app.is_playing());
        app.pause_for_live_sync(1750.0);
        assert!(!app.is_playing());
        assert!((app.position_ms() - 1750.0).abs() < 1e-3, "pause_for_live_sync must land at exact 1750 ms, not return_position 1000 ms");

        // 5. Large positive offset (> HARD_SEEK_MS = 40 ms) applied once, never doubled into a HardSeek thrash loop.
        app.set_live_sync_offset_ms(60.0);
        let offset_ms = f64::from(app.shell.preferences.live_sync_offset_ms);
        app.plugins.live_sync.clock_lock.reset();
        for k in 0..4i64 {
            let step = app.plugins.live_sync.clock_lock.ingest_sample(k * 20_000_000, 3_000.0 + (k as f64) * 20.0);
            for action in step.actions {
                app.apply_live_sync_action(action, offset_ms);
            }
        }
        // StartPlayback landed at 3040 + 60 = 3100 ms; after the 80 ms seek cooldown (t = 140 ms,
        // leader = 3140, target = 3200), evaluating drift against audible = 3000 ms triggers ONE HardSeek
        // to 3200 ms (NOT 3260 ms!).
        let action = app.plugins.live_sync.clock_lock.evaluate_drift(140_000_000, 3_000.0, offset_ms, true);
        app.apply_live_sync_action(action, 0.0);
        assert!((app.position_ms() - 3_200.0).abs() < 1.0, "offset must be applied once (expected ~3200 ms, got {})", app.position_ms());
        let follow = app.plugins.live_sync.clock_lock.evaluate_drift(140_000_000, app.position_ms(), offset_ms, true);
        assert_eq!(follow, dawsu_live_sync::SyncAction::SetRateRatio(1.0), "next frame at settled position must sit in deadband, never re-seek");
    }

    fn pending_fixture(scratch: &Scratch) -> Application {
        let map = scratch.path("Pending.osu");
        std::fs::write(&map, BASE_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map);
        wait(&mut app);
        app.shell.preferences.live_sync_enabled = true;
        app.shell.preferences.live_sync_direction = dawsu_live_sync::SyncDirection::Bidirectional;
        app.shell.preferences.live_sync_auto_push_edits = true;
        app.plugins.live_sync.set_test_synced(false);
        app.doc_session.document.as_mut().unwrap().composer.add(1000., hit(Hitsound::Clap), 100, 1.);
        app.poll_live_sync_auto_push();
        app
    }

    #[test]
    fn pending_confirmed_clap_can_be_removed_in_stable() {
        let scratch = Scratch::new("pending-ack");
        let mut app = pending_fixture(&scratch);
        app.save();
        wait(&mut app);
        app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 8, 0)]);
        assert!(app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 0, 0)]));
        assert!(app.plugins.live_sync.pending_conflicts.is_empty());
    }

    #[test]
    fn pending_clap_survives_stale_disk_save() {
        let scratch = Scratch::new("pending-clap");
        let mut app = pending_fixture(&scratch);
        app.save();
        wait(&mut app);
        assert!(!app.is_dirty(), "{:?}", app.error());
        std::fs::write(&app.document().unwrap().path, external_updated_map()).unwrap();
        merge_from_disk(&mut app);
        let hits = app.document().unwrap().composer.hitsounds();
        assert!(hits.moments().iter().any(|m| m.time().ms() == 1000. && m.has_hit(&hit(Hitsound::Clap))));
        assert!(hits.moments().iter().any(|m| m.time().ms() == 2000. && m.has_hit(&hit(Hitsound::Whistle))));
        assert!(app.is_dirty());
    }

    #[test]
    fn pending_clap_survives_live_changes_and_conflicts_block_save() {
        let scratch = Scratch::new("pending-live");
        let mut app = pending_fixture(&scratch);
        assert!(app.apply_live_osu_hitsound_deltas(&[circle_delta(2000, 2, 0)]));
        assert!(app.plugins.live_sync.auto_push_due.is_some());
        app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 2, 0)]);
        assert!(app.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit(&hit(Hitsound::Clap)));
        assert_eq!(app.plugins.live_sync.pending_conflicts.len(), 1);
        app.save();
        assert!(!app.is_busy());
    }

    /// [`pending_fixture`] after a Save, and the question about its first circle: osu! saved `circle` there.
    fn question_from_disk(scratch: &Scratch, circle: &str) -> Application {
        let mut app = pending_fixture(scratch);
        app.save();
        wait(&mut app);
        std::fs::write(&app.document().unwrap().path, BASE_MAP.replace("256,192,1000,1,0,0:0:0:0:", circle)).unwrap();
        merge_from_disk(&mut app);
        assert_eq!(app.plugins.live_sync.pending_conflicts.len(), 1);
        app
    }

    fn first_hit(app: &Application) -> MomentHitsSnapshot {
        MomentHitsSnapshot::from_moment(app.document().unwrap().composer.hitsounds().moment(MomentId(0)))
    }

    /// Takes osu!'s version, saves, and gives the first hit of the file.
    fn first_hit_saved_after_take_osu(app: &mut Application) -> MomentHitsSnapshot {
        app.resolve_live_sync_conflicts(true);
        app.save();
        wait(app);
        assert!(!app.is_dirty(), "{:?}", app.error());
        let file = OsuFile::read(std::fs::read(&app.document().unwrap().path).unwrap()).file;
        let Decompiled::Done(hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!("decompile") };
        MomentHitsSnapshot::from_moment(hits.moment(MomentId(0)))
    }

    #[test]
    fn a_report_from_osu_changes_only_the_open_question() {
        let scratch = Scratch::new("question-first");
        let mut app = question_from_disk(&scratch, "256,192,1000,1,8,2:0:0:35:");
        let ours = first_hit(&app);
        // First the sounds that dawsu! has, at 35 % and not at 100 %, then others.
        for sample_set in [1, 3] {
            app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 8, sample_set)]);
            assert_eq!(first_hit(&app), ours, "sample set {sample_set}");
        }
        let saved = first_hit_saved_after_take_osu(&mut app);
        let drum = |sound| SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(sound), index: CustomIndex::new(0) };
        let hits = [(drum(Hitsound::Normal), 35), (drum(Hitsound::Clap), 35)].into();
        assert_eq!(first_hit(&app), MomentHitsSnapshot { default_volume: 35, hits });
        assert_eq!(saved, first_hit(&app));
    }

    #[test]
    fn a_report_from_osu_starts_from_what_osu_saved() {
        let scratch = Scratch::new("question-file");
        let mut app = question_from_disk(&scratch, "256,192,1000,1,0,0:0:5:85:kick-layer.wav");
        // The file plays instead of the hitnormal. The whistle gets the volume and the number of the circle.
        app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 2, 0)]);
        let saved = first_hit_saved_after_take_osu(&mut app);
        let whistle = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(5) };
        let hits = [(SampleIdentity::File("kick-layer.wav".into()), 85), (whistle, 85)].into();
        assert_eq!(first_hit(&app), MomentHitsSnapshot { default_volume: 85, hits });
        assert_eq!(saved, first_hit(&app));
    }

    #[test]
    fn live_sync_auto_push_saves_debounced_edits_to_disk() {
        let scratch = Scratch::new("live-sync-auto-push");
        let map = scratch.path("Tester - LiveSyncTest (Mapper) [Hard].osu");
        std::fs::write(&map, BASE_MAP).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait(&mut app);

        app.shell.preferences.live_sync_enabled = true;
        app.shell.preferences.live_sync_direction = dawsu_live_sync::SyncDirection::Bidirectional;
        app.shell.preferences.live_sync_auto_push_edits = true;
        app.set_live_sync_synced_for_tests(true, false);
        app.poll_live_sync_auto_push();

        let clap = hit(Hitsound::Clap);
        app.doc_session.document.as_mut().unwrap().composer.add(1000.0, clap.clone(), 100, 1.0);
        assert!(app.is_dirty());

        // First poll arms debounce timer without saving immediately.
        app.poll_live_sync_auto_push();
        assert!(app.plugins.live_sync.auto_push_due.is_some());
        assert!(!app.is_busy(), "auto-push must wait for the 350 ms debounce");

        // Fast-forward debounce timer and verify save runs and writes Clap onto disk.
        let version = app.document().unwrap().composer.history.version();
        app.plugins.live_sync.auto_push_due = Some((version, Instant::now() - Duration::from_secs(2)));
        app.notify_outbound_seek(1100.);
        app.poll_live_sync_auto_push();
        assert!(!app.is_busy(), "a seek still landing must not race a reload");
        assert!(app.plugins.live_sync.auto_push_due.is_some());
        app.plugins.live_sync.seek_landing = None;
        app.plugins.live_sync.clock_lock.reset();
        app.plugins.live_sync.last_outbound_uri_at = None;
        app.poll_live_sync_auto_push();
        assert!(!app.is_busy(), "silence cannot confirm pause");
        let now = dawsu_audio::monotonic_now_ns();
        app.plugins.live_sync.clock_lock.ingest_sample(now - 200_000_000, 1100.);
        app.plugins.live_sync.clock_lock.ingest_sample(now - 10_000_000, 1100.);
        app.poll_live_sync_auto_push();
        assert!(app.is_busy(), "auto-push should trigger background save once debounce elapses");
        wait(&mut app);
        assert!(!app.is_dirty(), "document should be clean after auto-push save");
        assert!(app.plugins.live_sync.outbound_job.is_none());
        assert!(app.live_sync_view().delivery_status.unwrap().contains("Reload"));
        let saved = app.document().unwrap().path.clone();
        assert!(!app.live_reload_on_return());
        app.set_live_reload_on_return(true);
        assert!(!app.live_confirm_reload());
        app.set_live_confirm_reload(true);
        assert!(app.live_confirm_reload());
        app.set_live_reload_on_return(false);
        assert!(!app.live_confirm_reload());
        app.set_live_reload_on_return(true);
        app.plugins.live_sync.latest_snapshot = Some(super::TosuSnapshot { client: super::TosuClientKind::Stable, in_editor: true, ..Default::default() });
        app.on_live_sync_save_finished(&saved, true, version);
        assert!(!app.delivery_status().unwrap().contains("Switch"), "title alone cannot arm reload");
        app.plugins.live_sync.latest_snapshot.as_mut().unwrap().resolved_path = Some(map.clone());
        app.on_live_sync_save_finished(&saved, true, version);
        assert!(app.delivery_status().unwrap().contains("Switch"));
        app.plugins.live_sync.latest_snapshot.as_mut().unwrap().resolved_path = Some(scratch.path("other.osu"));
        app.poll_live_sync_auto_push();
        assert!(!app.delivery_status().unwrap().contains("Switch"));
        app.plugins.live_sync.latest_snapshot.as_mut().unwrap().resolved_path = Some(map.clone());
        app.on_live_sync_save_finished(&saved, true, version);
        assert!(app.delivery_status().unwrap().contains("Switch"));
        app.set_live_sync_auto_push_edits(false);
        assert!(!app.live_reload_on_return());
        assert!(!app.delivery_status().unwrap().contains("Switch"));

        let saved_file = OsuFile::read(std::fs::read(&map).unwrap()).file;
        let Decompiled::Done(saved_hits) = decompile(&saved_file, &[], &|| false, &mut |_, _| {}) else {
            panic!("saved file failed to decompile");
        };
        let m_a = saved_hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
        assert!(m_a.has_hit(&clap), "auto-push save must persist Clap to .osu on disk");
    }
}
