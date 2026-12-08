//! Remembers the loaded VST3 instruments and what was picked inside them (for example a
//! Kontakt patch), and loads each keysound track's instrument again when its map opens.
//!
//! The Drum VST3 already reloads from the map's session (`spawn_drum_vst_restore`). Here the
//! keysound tracks get the same: one background job loads only the saved plug-in files (no
//! library scan) and gives them their saved state. A failed load leaves the saved choice alone.
//! The result calls for an explicit keysound VST3 load live here too.

use crate::Application;
use crate::keysound_session;
use crate::vst3::{PluginRole, plugin_warnings};
use dawsu_audio_instruments::host::{HostSession, ProcessTransport, Vst3HostConfig};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// Focus can come back many times while a plug-in window is in use: read the state at most this often.
const FOCUS_CAPTURE_INTERVAL: Duration = Duration::from_secs(5);

/// One keysound track whose saved VST3 instrument should be loaded again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TrackRestore {
    pub(crate) track_id: u64,
    pub(crate) plugin_path: PathBuf,
    pub(crate) plugin_uid: Option<String>,
    pub(crate) state_b64: Option<String>,
}

struct RestoredTrack {
    generation: u64,
    track: TrackRestore,
    result: Result<(HostSession<ProcessTransport>, Option<String>), String>,
}

/// Background reload of the keysound tracks' VST3 instruments.
#[derive(Default)]
pub(crate) struct KeysoundVst3Restore {
    rx: Option<mpsc::Receiver<RestoredTrack>>,
    cancel: Arc<AtomicBool>,
    last_focus_capture: Option<Instant>,
    /// Focus came back inside the throttle window: remember the states once it has passed.
    focus_capture_pending: bool,
    /// Instance id -> the plug-in's own state right after it rejected the saved state. While
    /// the plug-in still reports exactly that, it is not written over the saved state.
    rejected_baselines: HashMap<String, String>,
    /// Set by the Drum VST3 load worker when the plug-in rejected the saved state:
    /// (load generation, state right after the rejection).
    drum_rejected: Arc<Mutex<Option<(u64, String)>>>,
}

impl KeysoundVst3Restore {
    pub(crate) fn is_active(&self) -> bool {
        self.rx.is_some() || self.focus_capture_pending
    }

    /// Slot the Drum VST3 load worker fills when the plug-in rejects its saved state.
    pub(crate) fn drum_rejected_slot(&self) -> Arc<Mutex<Option<(u64, String)>>> {
        self.drum_rejected.clone()
    }
}

/// True when the keysound track instrument path names a VST3 plug-in (not a SoundFont or SFZ).
fn is_vst3_path(raw: &str) -> bool {
    raw.trim_end_matches(['/', '\\']).to_ascii_lowercase().ends_with(".vst3")
}

/// The keysound tracks that saved a VST3 instrument and have no live instance yet.
pub(crate) fn restore_plan(app: &Application) -> Vec<TrackRestore> {
    app.keysounds
        .document
        .tracks
        .iter()
        .filter(|t| !app.keysound_history.track_instances.contains_key(&t.id))
        .filter_map(|t| {
            let path = t.instrument.soundfont_path.as_deref().filter(|p| is_vst3_path(p))?;
            Some(TrackRestore {
                track_id: t.id,
                plugin_path: PathBuf::from(path),
                plugin_uid: t.instrument.vst3_plugin_uid.clone(),
                state_b64: t.instrument.vst3_state_b64.clone().filter(|s| !s.is_empty()),
            })
        })
        .collect()
}

/// Gives a started plug-in its saved state. The result goes to `report` (which warns on a
/// rejection). Returns the plug-in's own state right after a rejection (its default sound),
/// so later captures do not write that default over the saved state.
pub(crate) fn send_saved_state<S, E>(
    session: &mut S,
    set_state: impl FnOnce(&mut S, &str) -> Result<(), E>,
    get_state: impl FnOnce(&mut S) -> Result<String, E>,
    state_b64: Option<&str>,
    report: impl FnOnce(Result<(), E>),
) -> Option<String> {
    let state = state_b64.filter(|s| !s.is_empty())?;
    let result = set_state(session, state);
    let rejected = result.is_err();
    report(result);
    if !rejected {
        return None;
    }
    get_state(session).ok().filter(|s| !s.is_empty())
}

/// Drum VST3 load worker: gives the plug-in its saved state and, when it rejects it, puts its
/// default into `slot` for this load `generation` (`adopt_drum_rejected_default` guards it).
pub(crate) fn send_saved_drum_state(
    session: &mut HostSession<ProcessTransport>,
    state_b64: Option<&str>,
    plugin_path: &std::path::Path,
    slot: &Mutex<Option<(u64, String)>>,
    generation: u64,
) {
    let default =
        send_saved_state(session, |s, state| s.set_state(state), |s| s.get_state(), state_b64, |result| plugin_warnings::apply_state(result, plugin_path));
    if let Some(default) = default
        && let Ok(mut slot) = slot.lock()
    {
        *slot = Some((generation, default));
    }
}

/// Starts the plug-in with `spawn`, then gives it the saved state (`send_saved_state`). A state
/// the plug-in rejects is reported through `rejected` and the instrument still loads (with its
/// default sound); its state at that moment comes back as the second value.
pub(crate) fn load_with_state<S, E: std::fmt::Display>(
    spawn: impl FnOnce() -> Result<S, E>,
    set_state: impl FnOnce(&mut S, &str) -> Result<(), E>,
    get_state: impl FnOnce(&mut S) -> Result<String, E>,
    state_b64: Option<&str>,
    rejected: impl FnOnce(Result<(), E>),
) -> Result<(S, Option<String>), String> {
    let mut session = spawn().map_err(|e| e.to_string())?;
    let default = send_saved_state(&mut session, set_state, get_state, state_b64, rejected);
    Ok((session, default))
}

/// Drops a read state that is still the default the plug-in fell back to after rejecting the
/// saved state. Once the plug-in reports something else (a patch was picked), the guard ends.
fn skip_rejected_default(baselines: &mut HashMap<String, String>, instance_id: &str, state: Option<String>) -> Option<String> {
    let state = state.filter(|s| !s.is_empty())?;
    match baselines.get(instance_id) {
        Some(default) if *default == state => None,
        Some(_) => {
            baselines.remove(instance_id);
            Some(state)
        }
        None => Some(state),
    }
}

/// Reads the current state of the live instance; `None` (keep the old saved state) when the
/// plug-in cannot answer, answers with nothing, or still has the default it fell back to.
fn read_state(app: &mut Application, instance_id: &str) -> Option<String> {
    let state = app.vst3.get_plugin_state(instance_id).ok();
    skip_rejected_default(&mut app.async_jobs.keysound_vst3_restore.rejected_baselines, instance_id, state)
}

impl Application {
    pub fn take_keysounds_vst3_load_result(&mut self) -> Option<Result<serde_json::Value, String>> {
        self.async_jobs.keysounds_vst3_load_result.take()
    }

    /// Finished Keysounds VST3 load result, or `None` while the background load runs.
    pub fn poll_keysounds_vst3_load(&mut self) -> Option<Result<serde_json::Value, String>> {
        if let Some(result) = self.async_jobs.keysounds_vst3_load_result.take() {
            return Some(result);
        }
        if self.async_jobs.keysounds_vst3_load.is_some() {
            return None;
        }
        Some(Err("Keysounds VST3 load was cancelled.".into()))
    }

    /// Loads the saved VST3 instrument of every keysound track again, in the background and
    /// without a library scan. Replaces any restore still running for an earlier map.
    pub(crate) fn spawn_keysound_vst3_restore(&mut self) {
        let jobs = &mut self.async_jobs.keysound_vst3_restore;
        jobs.cancel.store(true, Ordering::Relaxed);
        jobs.rx = None;
        let plan = restore_plan(self);
        if plan.is_empty() {
            self.bump_view_revision();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, recv) = mpsc::channel();
        self.async_jobs.keysound_vst3_restore.cancel = cancel.clone();
        self.async_jobs.keysound_vst3_restore.rx = Some(recv);
        let host_exe = self.vst3.host_executable().map_err(|e| e.to_string());
        let sr = self.live_sample_rate();
        let generation = self.document_generation;
        let pid = std::process::id();
        let shm_names: Vec<String> = plan.iter().map(|_| self.vst3.next_shm_name()).collect();
        self.bump_view_revision();
        std::thread::spawn(move || {
            for (track, shm_name) in plan.into_iter().zip(shm_names) {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let result = host_exe.clone().and_then(|host_executable| {
                    let config = Vst3HostConfig {
                        host_executable,
                        shm_name,
                        parent_pid: pid,
                        plugin_path: track.plugin_path.clone(),
                        plugin_uid: track.plugin_uid.clone(),
                        offline: false,
                        sample_rate_hz: if sr > 0 { sr } else { 44_100 },
                    };
                    load_with_state(
                        || HostSession::spawn(&config),
                        |session, state| session.set_state(state),
                        |session| session.get_state(),
                        track.state_b64.as_deref(),
                        |result| plugin_warnings::apply_state(result, &track.plugin_path),
                    )
                });
                if send.send(RestoredTrack { generation, track, result }).is_err() {
                    return;
                }
            }
        });
    }

    /// Attaches the keysound instruments the restore job finished loading.
    pub(crate) fn poll_keysound_vst3_restore(&mut self) {
        self.run_pending_focus_capture();
        let mut failures = Vec::new();
        let mut received = false;
        while let Some(rx) = self.async_jobs.keysound_vst3_restore.rx.as_ref() {
            let done = match rx.try_recv() {
                Ok(done) => done,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.async_jobs.keysound_vst3_restore.rx = None;
                    self.bump_view_revision();
                    break;
                }
            };
            received = true;
            if let Some(message) = self.attach_restored_keysound_vst3(done) {
                failures.push(message);
            }
        }
        if let Some(message) = failures.pop() {
            self.status = message;
            self.bump_view_revision();
        }
        if received {
            self.apply_plugin_warnings();
        }
    }

    /// Takes the Drum VST3 load worker's rejected-state default for this load and guards the
    /// attached instance with it (see `skip_rejected_default`).
    pub(crate) fn adopt_drum_rejected_default(&mut self, generation: u64, instance_id: &str) {
        let jobs = &mut self.async_jobs.keysound_vst3_restore;
        let taken = jobs.drum_rejected.lock().map(|mut slot| slot.take()).unwrap_or(None);
        if let Some((done_generation, default)) = taken
            && done_generation == generation
        {
            jobs.rejected_baselines.insert(instance_id.to_string(), default);
        }
    }

    /// Attaches one restored instrument. Returns the message for a failed load; the track keeps
    /// its saved plug-in and state either way.
    fn attach_restored_keysound_vst3(&mut self, done: RestoredTrack) -> Option<String> {
        let RestoredTrack { generation, track, result } = done;
        let current = self.keysounds.document.tracks.iter().find(|t| t.id == track.track_id);
        let still_wanted = generation == self.document_generation
            && !self.keysound_history.track_instances.contains_key(&track.track_id)
            && current.is_some_and(|t| {
                t.instrument.soundfont_path.as_deref().map(PathBuf::from).as_deref() == Some(track.plugin_path.as_path())
                    && t.instrument.vst3_plugin_uid == track.plugin_uid
            });
        let track_name = current.map(|t| t.name.clone()).unwrap_or_default();
        match result {
            Ok((mut session, _)) if !still_wanted => {
                let _ = session.quit();
                None
            }
            Ok((session, rejected_default)) => {
                let loaded = self.vst3.insert_loaded_session(&track.plugin_path, track.plugin_uid.clone(), PluginRole::Instrument, session);
                if let Some(default) = rejected_default {
                    self.async_jobs.keysound_vst3_restore.rejected_baselines.insert(loaded.id.clone(), default);
                }
                self.keysound_history.track_instances.insert(track.track_id, loaded.id);
                self.keysound_history.revision = self.keysound_history.revision.saturating_add(1);
                self.bump_view_revision();
                None
            }
            Err(_) if !still_wanted => None,
            Err(err) => Some(format!(
                "Keysound track \"{track_name}\": its VST3 instrument did not load ({err}). The saved instrument stays on the track. Load it again from the track."
            )),
        }
    }

    /// Reads the state of each live keysound instrument into its track. Returns whether any
    /// track changed. A plug-in that cannot answer keeps its last saved state.
    pub(crate) fn capture_keysound_vst3_states(&mut self) -> bool {
        let instances: Vec<(u64, String)> = self.keysound_history.track_instances.iter().map(|(t, i)| (*t, i.clone())).collect();
        let mut changed = false;
        for (track_id, instance_id) in instances {
            let Some(state) = read_state(self, &instance_id) else {
                continue;
            };
            if let Some(track) = self.keysounds.document.tracks.iter_mut().find(|t| t.id == track_id)
                && track.instrument.vst3_state_b64.as_deref() != Some(state.as_str())
            {
                track.instrument.vst3_state_b64 = Some(state);
                changed = true;
            }
        }
        changed
    }

    /// Saves what is picked inside the loaded VST3 instruments: the Drum VST3 state goes into
    /// the map's session, the keysound track states into the Keysound project. Call before the
    /// map is saved, closed or switched, and when a plug-in window may have closed.
    pub fn remember_vst3_instruments(&mut self) {
        if let Some(instance_id) = self.drum_vst.as_ref().map(|v| v.instance_id.clone())
            && let Some(state) = read_state(self, &instance_id)
            && self.drum_vst_state_b64.as_deref() != Some(state.as_str())
        {
            self.drum_vst_state_b64 = Some(state);
            if let Err(err) = self.write_session(None, None, None, None) {
                self.status = err;
            }
        }
        if self.capture_keysound_vst3_states() {
            let history = &mut self.keysound_history;
            history.revision = history.revision.saturating_add(1);
            // A clean project that was saved before is saved again at once, like the Drum VST3
            // session. Otherwise the next Save writes it.
            if history.dirty || history.project_path.is_none() || keysound_session::save_dawsuks_to(self, None, false).is_err() {
                self.keysound_history.dirty = true;
            }
        }
        self.bump_view_revision();
    }

    /// The main window got focus back, often because a plug-in window was closed: remember
    /// the instruments' state when a plug-in window was opened.
    pub(crate) fn remember_vst3_instruments_on_focus(&mut self) {
        let drum = self.drum_vst.as_ref().map(|v| v.instance_id.clone());
        let any_window = drum.iter().chain(self.keysound_history.track_instances.values()).any(|id| self.vst3.instance_editor_open(id) == Some(true));
        if !any_window {
            return;
        }
        let now = Instant::now();
        let jobs = &mut self.async_jobs.keysound_vst3_restore;
        if jobs.last_focus_capture.is_some_and(|at| now.duration_since(at) < FOCUS_CAPTURE_INTERVAL) {
            // Too soon after the last read: the poll reads once the interval has passed.
            jobs.focus_capture_pending = true;
            self.bump_view_revision();
            return;
        }
        jobs.focus_capture_pending = false;
        jobs.last_focus_capture = Some(now);
        self.remember_vst3_instruments();
    }

    /// Runs a focus capture that came inside the throttle window, once the window has passed.
    fn run_pending_focus_capture(&mut self) {
        let jobs = &mut self.async_jobs.keysound_vst3_restore;
        if !jobs.focus_capture_pending || jobs.last_focus_capture.is_some_and(|at| at.elapsed() < FOCUS_CAPTURE_INTERVAL) {
            return;
        }
        jobs.focus_capture_pending = false;
        jobs.last_focus_capture = Some(Instant::now());
        self.remember_vst3_instruments();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn app_with_tracks(scratch: &Scratch) -> Application {
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let a = app.keysounds.document.add_track("Piano", 0, false);
        let b = app.keysounds.document.add_track("Pad", 1, false);
        let c = app.keysounds.document.add_track("Strings", 2, false);
        for t in &mut app.keysounds.document.tracks {
            if t.id == a {
                t.instrument.soundfont_path = Some("C:/VST3/Kontakt 7.vst3".into());
                t.instrument.vst3_plugin_uid = Some("UID-K7".into());
                t.instrument.vst3_state_b64 = Some("S0FUQ0g=".into());
            } else if t.id == b {
                t.instrument.soundfont_path = Some("C:/sf/pad.sf2".into());
            } else if t.id == c {
                t.instrument.soundfont_path = Some("C:/VST3/Synth.VST3/".into());
            }
        }
        app
    }

    #[test]
    fn restore_plan_lists_only_vst3_tracks_with_their_saved_state() {
        let scratch = Scratch::new("ks-vst3-restore-plan");
        let mut app = app_with_tracks(&scratch);
        let ids: Vec<u64> = app.keysounds.document.tracks.iter().map(|t| t.id).collect();
        let plan = restore_plan(&app);
        assert_eq!(plan.len(), 2, "{plan:?}");
        assert_eq!(plan[0].track_id, ids[0]);
        assert_eq!(plan[0].plugin_path, PathBuf::from("C:/VST3/Kontakt 7.vst3"));
        assert_eq!(plan[0].plugin_uid.as_deref(), Some("UID-K7"));
        assert_eq!(plan[0].state_b64.as_deref(), Some("S0FUQ0g="));
        assert_eq!(plan[1].track_id, ids[2]);
        assert_eq!(plan[1].state_b64, None);
        // A track whose instrument already runs is not loaded twice.
        app.keysound_history.track_instances.insert(ids[0], "vst3-9".into());
        assert_eq!(restore_plan(&app).len(), 1);
    }

    #[test]
    fn the_saved_state_goes_to_the_reloaded_plugin() {
        struct FakePlugin {
            received: Vec<String>,
        }
        let mut rejected_called = false;
        let (loaded, default) = load_with_state(
            || Ok::<_, String>(FakePlugin { received: Vec::new() }),
            |p, s| {
                p.received.push(s.to_string());
                Ok(())
            },
            |_| panic!("an accepted state needs no default read"),
            Some("S0FUQ0g="),
            |r| {
                rejected_called = true;
                assert!(r.is_ok());
            },
        )
        .unwrap();
        assert_eq!(loaded.received, vec!["S0FUQ0g=".to_string()]);
        assert!(rejected_called);
        assert_eq!(default, None);

        // No saved state: nothing is sent, and a failed start is an error message.
        let (fresh, _) = load_with_state(
            || Ok::<_, String>(FakePlugin { received: Vec::new() }),
            |_, _| Err("no".into()),
            |_| Ok(String::new()),
            None,
            |_| panic!("no state"),
        )
        .unwrap();
        assert!(fresh.received.is_empty());
        let failed = load_with_state(|| Err::<FakePlugin, _>("plug-in not found".to_string()), |_, _| Ok(()), |_| Ok(String::new()), Some("x"), |_| ());
        assert_eq!(failed.err().as_deref(), Some("plug-in not found"));
    }

    #[test]
    fn a_rejected_state_is_not_overwritten_by_the_plugin_default() {
        // The plug-in rejects the saved patch and falls back to its default sound.
        let mut plugin = String::from("DEFAULT");
        let mut warned = false;
        let default = send_saved_state(&mut plugin, |_, _| Err("bad state"), |p| Ok(p.clone()), Some("S0FUQ0g="), |r| warned = r.is_err());
        assert!(warned, "the rejection is reported");
        assert_eq!(default.as_deref(), Some("DEFAULT"));

        // Captures that read the default keep the saved state; a picked patch ends the guard.
        let mut baselines = HashMap::new();
        baselines.insert("vst3-4".to_string(), "DEFAULT".to_string());
        let mut reader = |state: &str| skip_rejected_default(&mut baselines, "vst3-4", Some(state.to_string()));
        assert_eq!(reader("DEFAULT"), None);
        assert_eq!(reader("DEFAULT"), None);
        assert_eq!(reader("NEW-PATCH").as_deref(), Some("NEW-PATCH"));
        assert_eq!(reader("DEFAULT").as_deref(), Some("DEFAULT"), "after a real change every state counts");
        // Other instances and empty reads are not affected / never saved.
        let mut baselines = HashMap::new();
        baselines.insert("vst3-4".to_string(), "DEFAULT".to_string());
        assert_eq!(skip_rejected_default(&mut baselines, "vst3-5", Some("DEFAULT".into())).as_deref(), Some("DEFAULT"));
        assert_eq!(skip_rejected_default(&mut baselines, "vst3-5", Some(String::new())), None);
    }

    #[test]
    fn the_drum_rejected_default_is_adopted_only_for_its_own_load() {
        let scratch = Scratch::new("drum-vst3-rejected-default");
        let mut app = app_with_tracks(&scratch);
        let slot = app.async_jobs.keysound_vst3_restore.drum_rejected_slot();
        *slot.lock().unwrap() = Some((4, "DEFAULT".into()));
        app.adopt_drum_rejected_default(5, "vst3-1");
        assert!(app.async_jobs.keysound_vst3_restore.rejected_baselines.is_empty(), "an older load's default is dropped");
        assert!(slot.lock().unwrap().is_none());
        *slot.lock().unwrap() = Some((6, "DEFAULT".into()));
        app.adopt_drum_rejected_default(6, "vst3-2");
        assert_eq!(app.async_jobs.keysound_vst3_restore.rejected_baselines.get("vst3-2").map(String::as_str), Some("DEFAULT"));
    }

    #[test]
    fn a_throttled_focus_capture_runs_later_from_the_poll() {
        let scratch = Scratch::new("ks-vst3-focus-pending");
        let mut app = app_with_tracks(&scratch);
        let jobs = &mut app.async_jobs.keysound_vst3_restore;
        jobs.focus_capture_pending = true;
        jobs.last_focus_capture = Some(Instant::now());
        app.poll_keysound_vst3_restore();
        assert!(app.async_jobs.keysound_vst3_restore.focus_capture_pending, "still inside the interval");
        assert!(app.async_jobs.is_active(), "a pending capture keeps the poll running");
        let past = Instant::now().checked_sub(FOCUS_CAPTURE_INTERVAL + Duration::from_millis(10));
        app.async_jobs.keysound_vst3_restore.last_focus_capture = past;
        app.poll_keysound_vst3_restore();
        assert!(!app.async_jobs.keysound_vst3_restore.focus_capture_pending);
        assert!(app.async_jobs.keysound_vst3_restore.last_focus_capture.is_some_and(|at| at.elapsed() < FOCUS_CAPTURE_INTERVAL));
    }

    #[test]
    fn a_failed_restore_shows_a_message_and_keeps_the_saved_instrument() {
        let scratch = Scratch::new("ks-vst3-restore-fail");
        let mut app = app_with_tracks(&scratch);
        app.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("missing-dawsu-vst3-host.exe"));
        let before = app.keysounds.document.clone();
        app.spawn_keysound_vst3_restore();
        assert!(app.async_jobs.is_active());
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.async_jobs.keysound_vst3_restore.is_active() {
            app.poll_keysound_vst3_restore();
            assert!(Instant::now() < deadline, "restore job timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(app.status.contains("did not load"), "{}", app.status);
        assert!(app.status.contains("saved instrument stays"), "{}", app.status);
        assert_eq!(app.keysounds.document, before, "the saved plug-in and state are kept");
        assert!(app.keysound_history.track_instances.is_empty());
        assert!(!app.keysound_history.dirty);
    }

    #[test]
    fn a_restore_for_an_earlier_map_is_dropped() {
        let scratch = Scratch::new("ks-vst3-restore-stale");
        let mut app = app_with_tracks(&scratch);
        let track = restore_plan(&app).remove(0);
        app.document_generation = 3;
        let stale = RestoredTrack { generation: 2, track, result: Err("no host".into()) };
        assert_eq!(app.attach_restored_keysound_vst3(stale), None);
    }

    #[test]
    fn remembering_without_live_plugins_changes_nothing() {
        let scratch = Scratch::new("ks-vst3-remember-none");
        let mut app = app_with_tracks(&scratch);
        // A dead instance id: the plug-in cannot answer, so the saved state is kept.
        let id = app.keysounds.document.tracks[0].id;
        app.keysound_history.track_instances.insert(id, "vst3-gone".into());
        let before = app.keysounds.document.clone();
        app.remember_vst3_instruments();
        assert_eq!(app.keysounds.document, before);
        assert!(!app.keysound_history.dirty);
        app.remember_vst3_instruments_on_focus();
        assert_eq!(app.keysounds.document, before);
    }
}
