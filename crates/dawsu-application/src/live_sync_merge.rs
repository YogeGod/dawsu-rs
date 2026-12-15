//! Off-thread `.osu` parsing and undo-safe 3-way hitsound diff-merge for `osu!stable` Live Sync.

use crate::{Application, Document};
use dawsu_editor::tempo::{TempoMap, TimingSection};
use dawsu_foundation::SongTime;
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_live_sync::{
    LiveSyncStatus, OUTBOUND_PLAY_SUPPRESS_NS, SyncDirection, TosuClientKind, TosuSnapshot, TransportState, apply_merge_to_hitsounds, compute_three_way_merge,
};
use dawsu_osu_format::OsuFile;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const AUTO_PUSH_DEBOUNCE: Duration = Duration::from_millis(350);

pub(crate) struct ParsedDiskOsu {
    pub(crate) generation: u64,
    pub(crate) path: PathBuf,
    pub(crate) sha256: String,
    pub(crate) file: OsuFile,
    pub(crate) hits: Hitsounds,
    pub(crate) files: Vec<String>,
}

pub(crate) enum DiskParseOutcome {
    Unchanged,
    Parsed(Box<ParsedDiskOsu>),
    TransientError,
}

impl Application {
    /// Spawns a lightweight background read + SHA-256 check + `.osu` decompile for Live Sync.
    /// Transient file locks or mid-write partial `.osu` files return `TransientError` so the
    /// watcher retries cleanly on the next 250 ms tick without alarming the user.
    pub(crate) fn spawn_live_sync_disk_parse(&mut self) {
        if self.live_sync.parse_job.is_some() {
            return;
        }
        let Some(doc) = self.document.as_ref() else {
            return;
        };
        let generation = self.document_generation;
        let path = doc.path.clone();
        let last_sha = doc.last_synced_sha256.clone();
        let pending = doc.pending.clone();
        let (tx, rx) = mpsc::channel();
        self.live_sync.parse_job = Some(rx);
        std::thread::spawn(move || {
            let outcome = parse_disk_osu_worker(generation, path, &last_sha, &pending);
            let _ = tx.send(outcome);
        });
    }

    /// Polls any in-flight Live Sync `.osu` parse job; holds the result queued while busy or
    /// during an open tool/drag stroke so edits are never disrupted mid-gesture.
    pub(crate) fn poll_live_sync_disk_merge(&mut self) {
        if self.busy || self.is_stroke_open() {
            return;
        }
        let outcome = match self.live_sync.parse_job.as_ref().map(mpsc::Receiver::try_recv) {
            Some(Ok(outcome)) => {
                self.live_sync.parse_job = None;
                Some(outcome)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.live_sync.parse_job = None;
                self.osu_watch.invalidate_stamp();
                None
            }
            _ => None,
        };
        match outcome {
            Some(DiskParseOutcome::Unchanged) | None => {}
            Some(DiskParseOutcome::TransientError) => {
                self.osu_watch.invalidate_stamp();
            }
            Some(DiskParseOutcome::Parsed(parsed)) => {
                self.apply_live_sync_disk_merge(*parsed);
            }
        }
    }

    /// Applies a parsed on-disk `.osu` update via 3-way hitsound diff-merge into `Composer::history`.
    ///
    /// Reanchors every snapshot in `EditHistory` BEFORE recording the `"Sync from osu!"` step so
    /// pressing Undo never restores stale `ObjectId(LineId)` values and Save compiles with zero
    /// `LineRefused` errors.
    pub(crate) fn apply_live_sync_disk_merge(&mut self, parsed: ParsedDiskOsu) {
        if parsed.generation != self.document_generation || !self.document.as_ref().is_some_and(|d| d.path == parsed.path) {
            return;
        }
        let (plan, path, changed_beat_divisor) = {
            let doc = self.document.as_mut().expect("verified open document");
            let changed_beat_divisor = crate::live_sync_ops::changed_osu_file_beat_divisor(&doc.file, &parsed.file);
            let plan = compute_three_way_merge(&doc.sync_base, doc.composer.hitsounds(), &parsed.hits);
            let was_clean = !doc.composer.history.is_dirty();

            // Reanchor every history snapshot first so Undo/Redo always target parsed.file's LineIds.
            doc.composer.history.update_external(|h| {
                h.reanchor_to_disk(&parsed.hits);
            });

            if plan.has_external_changes() || plan.has_conflicts() {
                let _ = doc.composer.history.apply("Sync from osu!", true, |h| {
                    apply_merge_to_hitsounds(h, &parsed.hits, &plan);
                    Ok::<_, std::convert::Infallible>(())
                });
            }
            if !plan.has_conflicts() {
                let matches_disk = doc.composer.hitsounds().moments().iter().all(|m| !m.is_changed())
                    && doc.composer.hitsounds().bodies().iter().all(|b| !b.is_changed());
                if was_clean || matches_disk {
                    doc.composer.history.mark_clean();
                }
            }

            for lane in doc.composer.history.document().lanes() {
                if !doc.composer.lanes.contains(&lane.identity) {
                    doc.composer.lanes.push(lane.identity.clone());
                }
            }

            let sections = parsed
                .file
                .timing_points()
                .iter()
                .filter(|p| p.uninherited() && p.beat_length() > 0.0)
                .map(|p| TimingSection {
                    start: SongTime::from_ms(p.time()),
                    beat_length_ms: p.beat_length(),
                    beats_per_bar: p.meter().unwrap_or(4).max(1) as u32,
                })
                .collect();
            doc.composer.tempo = TempoMap::new(sections);
            doc.editor_bars = crate::editor_meter::sections(&doc.composer.tempo, &doc.time_signatures);
            if !doc.bookmark_override {
                doc.bookmarks = crate::bookmarks::import(&parsed.file);
            }

            doc.file = parsed.file.clone();
            doc.compile_base = parsed.file;
            doc.written = parsed.hits.clone();
            doc.sync_base = parsed.hits;
            doc.last_synced_sha256 = parsed.sha256;
            doc.files = parsed.files;
            doc.owned_hs_circles.clear();
            doc.left_out.clear();

            (plan, doc.path.clone(), changed_beat_divisor)
        };

        self.document_generation += 1;
        self.export.clear();
        self.osu_watch.reset_for(&path);
        self.external_osu_changed = false;
        self.live_sync.last_observed_edit_version = self.document.as_ref().map(|d| d.composer.history.version());
        self.live_sync.auto_push_due = None;
        self.live_sync.pending_beat_divisor = None;
        self.live_sync.beat_divisor_push_due = None;
        self.live_sync.pending_live_hitsound_deltas.clear();
        self.live_sync.pending_live_selection = None;
        if let Some(div) = changed_beat_divisor {
            self.apply_live_beat_divisor(div);
        }
        self.live_sync.pending_conflicts = plan.conflicts;
        self.live_sync.last_orphaned_count = plan.orphaned_count;
        self.live_sync.bump_coarse_revision();

        self.status = if !self.live_sync.pending_conflicts.is_empty() {
            format!("Synced from osu! with {} conflict(s) (kept dawsu! by default).", self.live_sync.pending_conflicts.len())
        } else if plan.orphaned_count > 0 {
            format!("Synced from osu! ({} local hit moment(s) preserved as orphaned hits).", plan.orphaned_count)
        } else {
            "Synced changes from osu!".into()
        };

        self.sync_audio();
        self.bump_view_revision();
    }

    /// Debounced `dawsu! -> osu!stable` auto-push: ~700 ms after an edit settles while paused and
    /// synced in `Bidirectional` mode, saves `.osu` atomically (with backup) so `on_live_sync_save_finished`
    /// reloads `osu!stable` via `Ctrl+L` + `Enter` and restores focus back to `dawsu!`.
    pub(crate) fn poll_live_sync_auto_push(&mut self) {
        let can_auto_push = self.preferences.live_sync_enabled
            && self.live_sync.status == LiveSyncStatus::Synced
            && self.preferences.live_sync_direction == SyncDirection::Bidirectional
            && self.preferences.live_sync_auto_push_edits;

        let Some(doc) = self.document.as_ref() else {
            self.live_sync.last_observed_edit_version = None;
            self.live_sync.auto_push_due = None;
            self.live_sync.beat_divisor_push_due = None;
            return;
        };
        let version = doc.composer.history.version();
        let dirty = doc.composer.history.is_dirty();
        let is_practice = crate::practice::is_practice_mapset_path(&doc.path);

        if self.live_sync.last_observed_edit_version != Some(version) {
            self.live_sync.last_observed_edit_version = Some(version);
            if can_auto_push && dirty && !is_practice {
                self.live_sync.auto_push_due = Some((version, Instant::now()));
            } else {
                self.live_sync.auto_push_due = None;
            }
        }

        if !can_auto_push || is_practice {
            self.live_sync.auto_push_due = None;
            self.live_sync.beat_divisor_push_due = None;
            return;
        }
        let has_pending_divisor = self.live_sync.beat_divisor_push_due.is_some() && self.live_sync.pending_beat_divisor.is_some();
        if !dirty && !has_pending_divisor {
            self.live_sync.auto_push_due = None;
            return;
        }
        if self.busy
            || self.is_stroke_open()
            || self.is_playing()
            || self.live_sync.clock_lock.transport() == TransportState::Playing
            || self.live_sync.outbound_job.is_some()
            || self.live_sync.parse_job.is_some()
        {
            return;
        }
        let hits_due = dirty
            && self
                .live_sync
                .auto_push_due
                .is_some_and(|(due_version, since)| due_version == version && self.live_sync.auto_push_last_failed_version != Some(version) && since.elapsed() >= AUTO_PUSH_DEBOUNCE);
        let divisor_due = self
            .live_sync
            .beat_divisor_push_due
            .is_some_and(|(div, since)| self.live_sync.pending_beat_divisor == Some(div) && since.elapsed() >= AUTO_PUSH_DEBOUNCE);
        if !hits_due && !divisor_due {
            return;
        }
        self.live_sync.auto_push_due = None;
        self.live_sync.beat_divisor_push_due = None;
        self.save();
    }

    /// Called when `JobResult::Save` finishes (from either auto-push or manual `Ctrl+S`):
    /// reloads `osu!stable` (`Ctrl+L` + `Enter` + focus return) when Live Sync is `Synced` +
    /// `Bidirectional`. Skips OS keystrokes in isolated test roots.
    pub(crate) fn on_live_sync_save_finished(&mut self, saved_path: &Path, ok: bool, version: u64) {
        if !ok {
            self.live_sync.auto_push_last_failed_version = Some(version);
            self.live_sync.auto_push_due = None;
            self.live_sync.beat_divisor_push_due = None;
            return;
        }
        self.live_sync.auto_push_last_failed_version = None;
        if let Some(doc) = self.document.as_ref() {
            self.live_sync.last_observed_edit_version = Some(doc.composer.history.version());
        }
        self.live_sync.auto_push_due = None;
        self.live_sync.beat_divisor_push_due = None;

        if !self.preferences.live_sync_enabled
            || self.live_sync.status != LiveSyncStatus::Synced
            || self.preferences.live_sync_direction != SyncDirection::Bidirectional
            || self.live_sync.outbound_job.is_some()
            || self.is_playing()
            || self.live_sync.clock_lock.transport() == TransportState::Playing
            || self.is_stroke_open()
        {
            return;
        }
        if self.is_isolated_live_sync_root() {
            return;
        }
        let Some(doc) = self.document.as_ref().filter(|d| d.path == saved_path) else {
            return;
        };
        let identity = crate::osu_link::SavedMapIdentity::from_document(doc);
        let path = saved_path.to_path_buf();
        let now_ns = dawsu_audio::monotonic_now_ns();
        self.live_sync.clock_lock.suppress_inbound(now_ns, OUTBOUND_PLAY_SUPPRESS_NS);
        // Suppress Stage 2B live diffs during `Ctrl+L` reload and re-prime the direct reader so
        // reloaded/mixed `.osu` state becomes the fresh baseline instead of echoing back.
        self.live_sync.reload_suppress_until_ns = Some(now_ns.saturating_add(1_800_000_000));
        self.live_sync.pending_live_hitsound_deltas.clear();
        self.live_sync.request_live_reprime();
        let (tx, rx) = mpsc::channel();
        self.live_sync.outbound_job = Some(rx);
        self.live_sync.outbound_job_is_reload = true;
        std::thread::spawn(move || {
            let res = crate::osu_link::reload_osu_editor_returning_focus(&path, &identity);
            let outcome = if res.status == "reloaded_stable" { Ok(()) } else { Err(res.message) };
            let _ = tx.send(outcome);
        });
    }

    pub(crate) fn is_isolated_live_sync_root(&self) -> bool {
        is_isolated_data_root(&self.data_root)
    }

    pub(crate) fn poll_live_sync_outbound(&mut self) {
        let was_reload = self.live_sync.outbound_job_is_reload;
        let result = match self.live_sync.outbound_job.as_ref().map(mpsc::Receiver::try_recv) {
            Some(Ok(res)) => {
                self.live_sync.outbound_job = None;
                self.live_sync.outbound_job_is_reload = false;
                Some(res)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.live_sync.outbound_job = None;
                self.live_sync.outbound_job_is_reload = false;
                None
            }
            _ => None,
        };
        if let Some(res) = result {
            if was_reload {
                let now_ns = dawsu_audio::monotonic_now_ns();
                self.live_sync.reload_suppress_until_ns = Some(now_ns.saturating_add(900_000_000));
                self.live_sync.pending_live_hitsound_deltas.clear();
                self.live_sync.request_live_reprime();
            }
            match res {
                Ok(()) => {
                    if self.live_sync.last_error.take().is_some() {
                        self.live_sync.bump_coarse_revision();
                        self.bump_view_revision();
                    }
                }
                Err(err) => {
                    self.status = err.clone();
                    self.live_sync.last_error = Some(err);
                    self.live_sync.bump_coarse_revision();
                    self.bump_view_revision();
                }
            }
        }
    }

    pub(crate) fn maybe_auto_switch_live_sync_diff(&mut self) {
        if !self.preferences.live_sync_auto_switch_diff || self.is_dirty() || self.is_busy() {
            return;
        }
        let LiveSyncStatus::MapMismatch { active_osu_path, .. } = &self.live_sync.status else {
            return;
        };
        if active_osu_path.as_os_str().is_empty() || self.live_sync.last_auto_switch_path.as_ref() == Some(active_osu_path) {
            return;
        }
        let target = active_osu_path.clone();
        self.live_sync.last_auto_switch_path = Some(target.clone());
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
    let Ok(files) = crate::pending::listing(root, pending) else {
        return DiskParseOutcome::TransientError;
    };
    let hits = match decompile(&read.file, &files, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        _ => return DiskParseOutcome::TransientError,
    };
    DiskParseOutcome::Parsed(Box::new(ParsedDiskOsu { generation, path, sha256, file: read.file, hits, files }))
}

#[cfg(test)]
mod tests {
    use crate::{Application, save_document};
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
    use dawsu_hitsounding::{Decompiled, MomentId, decompile};
    use dawsu_live_sync::SyncAudioRouting;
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

    const EXTERNAL_UPDATED_MAP: &str = "\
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
256,192,500,1,0,0:0:0:0:
256,192,1000,1,0,0:0:0:0:
256,192,2000,1,2,0:0:0:0:
";

    fn hit(sound: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
    }

    fn wait_idle(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline, "timed out waiting for app job");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn live_sync_three_way_merge_preserves_local_adopts_external_undoes_and_saves_cleanly() {
        let scratch = Scratch::new("live-sync-merge-undo-save");
        let map = scratch.path("Tester - LiveSyncTest (Mapper) [Hard].osu");
        std::fs::write(&map, BASE_MAP).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait_idle(&mut app);
        assert!(app.error().is_none(), "{:?}", app.error());

        // Make a local unsaved hitsound edit at moment A (1000 ms -> Clap).
        let clap = hit(Hitsound::Clap);
        let whistle = hit(Hitsound::Whistle);
        app.document.as_mut().unwrap().composer.add(1000.0, clap.clone(), 100, 1.0);
        assert!(app.has_dirty_beatmap());

        // Externally write a new circle at 500 ms (shifting LineIds!) + add Whistle at moment B (2000 ms).
        std::thread::sleep(Duration::from_millis(35));
        std::fs::write(&map, EXTERNAL_UPDATED_MAP).unwrap();
        let gen_before = app.document_generation();

        // Trigger off-thread Live Sync disk parse and poll until the 3-way merge commits.
        app.spawn_live_sync_disk_parse();
        let deadline = Instant::now() + Duration::from_secs(10);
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
        wait_idle(&mut app);

        let user_song_gain = app.preferences().song_gain;
        assert!(user_song_gain > 0.0);

        // Engage Live Sync state (without spawning background sockets) and mark synced + playing.
        app.preferences.live_sync_enabled = true;
        app.live_sync.set_test_synced(true);
        app.set_simulated_playing_for_tests(Some(true));

        // 1. SongInOsu (default): song bus muted non-destructively, hitsounds full, user pref untouched.
        app.preferences.live_sync_audio_routing = SyncAudioRouting::SongInOsu;
        assert_eq!(app.playback_song_gain(), 0.0);
        assert!((app.playback_hitsound_gain() - app.preferences().hitsound_gain).abs() < 1e-6);
        assert_eq!(app.preferences().song_gain, user_song_gain);

        // 2. AllInDawsu: song bus plays at full user gain.
        app.preferences.live_sync_audio_routing = SyncAudioRouting::AllInDawsu;
        assert!((app.playback_song_gain() - user_song_gain).abs() < 1e-6);
        assert!((app.playback_hitsound_gain() - app.preferences().hitsound_gain).abs() < 1e-6);

        // 3. VisualOnly: both buses muted and start_for_live_sync stays silent while moving playhead.
        app.preferences.live_sync_audio_routing = SyncAudioRouting::VisualOnly;
        assert_eq!(app.playback_song_gain(), 0.0);
        assert_eq!(app.playback_hitsound_gain(), 0.0);
        app.start_for_live_sync(1500.0, 1.0);
        assert!(!app.is_playing(), "VisualOnly must not keep dawsu! audio playing");
        assert!((app.position_ms() - 1500.0).abs() < 1e-3);

        // 4. pause_for_live_sync bypasses preferences.return_on_stop = true.
        app.preferences.live_sync_audio_routing = SyncAudioRouting::SongInOsu;
        app.preferences.return_on_stop = true;
        app.start_for_live_sync(1000.0, 1.0);
        assert!(app.is_playing());
        app.pause_for_live_sync(1750.0);
        assert!(!app.is_playing());
        assert!((app.position_ms() - 1750.0).abs() < 1e-3, "pause_for_live_sync must land at exact 1750 ms, not return_position 1000 ms");

        // 5. Large positive offset (> HARD_SEEK_MS = 40 ms) applied once, never doubled into a HardSeek thrash loop.
        app.set_live_sync_offset_ms(60.0);
        let offset_ms = f64::from(app.preferences.live_sync_offset_ms);
        app.live_sync.clock_lock.reset();
        for k in 0..4i64 {
            let step = app.live_sync.clock_lock.ingest_sample(k * 20_000_000, 3_000.0 + (k as f64) * 20.0);
            for action in step.actions {
                app.apply_live_sync_action(action, offset_ms);
            }
        }
        // StartPlayback landed at 3040 + 60 = 3100 ms; after the 80 ms seek cooldown (t = 140 ms,
        // leader = 3140, target = 3200), evaluating drift against audible = 3000 ms triggers ONE HardSeek
        // to 3200 ms (NOT 3260 ms!).
        let action = app.live_sync.clock_lock.evaluate_drift(140_000_000, 3_000.0, offset_ms, true);
        app.apply_live_sync_action(action, 0.0);
        assert!((app.position_ms() - 3_200.0).abs() < 1.0, "offset must be applied once (expected ~3200 ms, got {})", app.position_ms());
        let follow = app.live_sync.clock_lock.evaluate_drift(140_000_000, app.position_ms(), offset_ms, true);
        assert_eq!(follow, dawsu_live_sync::SyncAction::SetRateRatio(1.0), "next frame at settled position must sit in deadband, never re-seek");
    }

    #[test]
    fn live_sync_auto_push_saves_debounced_edits_to_disk() {
        let scratch = Scratch::new("live-sync-auto-push");
        let map = scratch.path("Tester - LiveSyncTest (Mapper) [Hard].osu");
        std::fs::write(&map, BASE_MAP).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait_idle(&mut app);

        app.preferences.live_sync_enabled = true;
        app.preferences.live_sync_direction = dawsu_live_sync::SyncDirection::Bidirectional;
        app.preferences.live_sync_auto_push_edits = true;
        app.live_sync.set_test_synced(false);
        app.poll_live_sync_auto_push();

        let clap = hit(Hitsound::Clap);
        app.document.as_mut().unwrap().composer.add(1000.0, clap.clone(), 100, 1.0);
        assert!(app.is_dirty());

        // First poll arms debounce timer without saving immediately.
        app.poll_live_sync_auto_push();
        assert!(app.live_sync.auto_push_due.is_some());
        assert!(!app.is_busy(), "auto-push must wait for the 700 ms debounce");

        // Fast-forward debounce timer and verify save runs and writes Clap onto disk.
        let version = app.document().unwrap().composer.history.version();
        app.live_sync.auto_push_due = Some((version, Instant::now() - Duration::from_secs(2)));
        app.poll_live_sync_auto_push();
        assert!(app.is_busy(), "auto-push should trigger background save once debounce elapses");
        wait_idle(&mut app);
        assert!(!app.is_dirty(), "document should be clean after auto-push save");

        let saved_file = OsuFile::read(std::fs::read(&map).unwrap()).file;
        let Decompiled::Done(saved_hits) = decompile(&saved_file, &[], &|| false, &mut |_, _| {}) else {
            panic!("saved file failed to decompile");
        };
        let m_a = saved_hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
        assert!(m_a.has_hit(&clap), "auto-push save must persist Clap to .osu on disk");
    }
}
