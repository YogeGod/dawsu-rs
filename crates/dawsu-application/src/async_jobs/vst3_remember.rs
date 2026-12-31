//! Remembers the loaded VST3 instruments and what was picked inside them (for example a
//! Kontakt patch), and loads each keysound track's instrument again when its map opens.
//!
//! A failed load leaves the saved choice alone. The Drum VST3 reloads through
//! `spawn_drum_vst_restore`.

use crate::Application;
use crate::keysound_session;
use crate::preferences::LastVst3Instrument;
use crate::project::SessionSettings;
use crate::project_file::moved::Notice;
use crate::project_file::{LocalPlaces, find_missing};
use crate::vst3::{PluginRole, PluginWarningQueue};
use dawsu_audio_instruments::host::{HostSession, ProcessTransport, Vst3HostConfig};
use dawsu_audio_instruments::scanner::uids_equivalent;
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
    /// Set by a "Load last instrument" worker when the plug-in rejected the remembered state:
    /// track id -> state right after the rejection. The next capture guards that track's instance.
    last_load_rejected: Arc<Mutex<HashMap<u64, String>>>,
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
pub(crate) fn is_vst3_path(raw: &str) -> bool {
    raw.trim_end_matches(['/', '\\']).to_ascii_lowercase().ends_with(".vst3")
}

/// The keysound tracks that saved a VST3 instrument and have no live instance yet.
pub(crate) fn restore_plan(app: &Application) -> Vec<TrackRestore> {
    app.keysound
        .keysounds
        .document
        .tracks
        .iter()
        .filter(|t| !app.keysound.keysound_history.track_instances.contains_key(&t.id))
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
    warnings: &PluginWarningQueue,
) {
    let default = send_saved_state(session, |s, state| s.set_state(state), |s| s.get_state(), state_b64, |result| warnings.apply_state(result, plugin_path));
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

/// The state a freshly loaded keysound instrument saves on its track. With a state to give
/// (`given`), the track keeps it even when the plug-in rejected it: the rejection default goes to
/// `on_rejected` (so captures skip it) and never replaces the remembered state. Without one, the
/// plug-in's own state is read.
fn loaded_track_state(
    given: Option<String>,
    rejected_default: Option<String>,
    on_rejected: impl FnOnce(String),
    read_now: impl FnOnce() -> Option<String>,
) -> Option<String> {
    match given.filter(|s| !s.is_empty()) {
        Some(state) => {
            if let Some(default) = rejected_default {
                on_rejected(default);
            }
            Some(state)
        }
        None => read_now(),
    }
}

fn record_rejected(slot: &Mutex<HashMap<u64, String>>, track_id: u64, default: String) {
    if let Ok(mut map) = slot.lock() {
        map.insert(track_id, default);
    }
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
    let state = app.plugins.vst3.get_plugin_state(instance_id).ok();
    skip_rejected_default(&mut app.jobs.async_jobs.keysound_vst3_restore.rejected_baselines, instance_id, state)
}

impl Application {
    /// Finished Keysounds VST3 load result, or `None` while the background load runs.
    pub fn poll_keysounds_vst3_load(&mut self) -> Option<Result<serde_json::Value, String>> {
        if let Some(result) = self.jobs.async_jobs.keysounds_vst3_load_result.take() {
            return Some(result);
        }
        if self.jobs.async_jobs.keysounds_vst3_load.is_some() {
            return None;
        }
        Some(Err("Keysounds VST3 load was cancelled.".into()))
    }

    /// Undo while a picked plug-in loads: the pick was the last thing the mapper did, so it does not
    /// come any more. False when nothing loads, or when they did something else since.
    pub(crate) fn stop_picked_vst3(&mut self) -> bool {
        let jobs = &mut self.jobs.async_jobs;
        if jobs.keysounds_vst3_load.is_none() || self.keysound.keysound_history.cursor > jobs.keysounds_vst3_pick.1 {
            return false;
        }
        jobs.keysounds_vst3_load = None;
        // Nothing else on the screen changes, and the status line can show hints.
        let body = format!("Stopped loading {}.", jobs.keysounds_vst3_pick.0);
        self.shell.notices.push(Notice { title: "Undo".into(), body, stays: false });
        // Whoever waits for the plug-in gets the tracks as they are, and no error.
        let tracks = keysound_session::summary(self);
        self.jobs.async_jobs.keysounds_vst3_load_result = Some(Ok(tracks));
        self.bump_view_revision();
        true
    }

    /// Puts the plug-ins that were scanned here in the keysound tracks that only name one, because it
    /// was not here when they came out of a file. This is no change of the mapper: a Save keeps it,
    /// and until then each open finds them again. True when there was one.
    pub(crate) fn find_keysound_plugins(&mut self) -> bool {
        let is_name = |path: &str| is_vst3_path(path) && !std::path::Path::new(path).is_absolute();
        let mut tracks = self.keysound.keysounds.document.tracks.iter();
        if !tracks.any(|track| track.instrument.soundfont_path.as_deref().is_some_and(is_name)) {
            return false;
        }
        let here = LocalPlaces { plugins: self.plugins.vst3.scanned_plugins(), files: None };
        let mut found = self.keysound.keysounds.clone();
        find_missing(&mut SessionSettings::default(), &mut found, here);
        if found == self.keysound.keysounds {
            return false;
        }
        self.keysound.keysounds = found;
        let history = &mut self.keysound.keysound_history;
        history.revision = history.revision.saturating_add(1);
        self.bump_view_revision();
        true
    }

    /// Loads the saved VST3 instrument of every keysound track again, in the background and
    /// without a library scan. Replaces any restore still running for an earlier map.
    pub(crate) fn spawn_keysound_vst3_restore(&mut self) {
        self.find_keysound_plugins();
        let jobs = &mut self.jobs.async_jobs.keysound_vst3_restore;
        jobs.cancel.store(true, Ordering::Relaxed);
        jobs.rx = None;
        let plan = restore_plan(self);
        if plan.is_empty() {
            self.bump_view_revision();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, recv) = mpsc::channel();
        self.jobs.async_jobs.keysound_vst3_restore.cancel = cancel.clone();
        self.jobs.async_jobs.keysound_vst3_restore.rx = Some(recv);
        let host_exe = self.plugins.vst3.host_executable().map_err(|e| e.to_string());
        let sr = self.live_sample_rate();
        let pid = std::process::id();
        let warnings = self.plugins.vst3.warnings().clone();
        let shm_names: Vec<String> = plan.iter().map(|_| self.plugins.vst3.next_shm_name()).collect();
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
                        |result| warnings.apply_state(result, &track.plugin_path),
                    )
                });
                if send.send(RestoredTrack { track, result }).is_err() {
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
        while let Some(rx) = self.jobs.async_jobs.keysound_vst3_restore.rx.as_ref() {
            let done = match rx.try_recv() {
                Ok(done) => done,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.jobs.async_jobs.keysound_vst3_restore.rx = None;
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
            self.shell.status = message;
            self.bump_view_revision();
        }
        if received {
            self.apply_plugin_warnings();
        }
    }

    /// Takes the Drum VST3 load worker's rejected-state default for this load and guards the
    /// attached instance with it (see `skip_rejected_default`).
    pub(crate) fn adopt_drum_rejected_default(&mut self, generation: u64, instance_id: &str) {
        let jobs = &mut self.jobs.async_jobs.keysound_vst3_restore;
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
        let RestoredTrack { track, result } = done;
        let current = self.keysound.keysounds.document.tracks.iter().find(|t| t.id == track.track_id);
        // A load for other tracks never gets here: the next restore ends it.
        let still_wanted = !self.keysound.keysound_history.track_instances.contains_key(&track.track_id)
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
                let loaded = self.plugins.vst3.insert_loaded_session(&track.plugin_path, track.plugin_uid.clone(), PluginRole::Instrument, session);
                if let Some(default) = rejected_default {
                    self.jobs.async_jobs.keysound_vst3_restore.rejected_baselines.insert(loaded.id.clone(), default);
                }
                self.keysound.keysound_history.track_instances.insert(track.track_id, loaded.id.clone());
                self.attach_keysound_vst3_slot(track.track_id, &loaded.id);
                self.keysound.keysound_history.revision = self.keysound.keysound_history.revision.saturating_add(1);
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
        let instances: Vec<(u64, String)> = self.keysound.keysound_history.track_instances.iter().map(|(t, i)| (*t, i.clone())).collect();
        let mut changed_tracks = Vec::new();
        for (track_id, instance_id) in instances {
            self.adopt_last_load_rejected_default(track_id, &instance_id);
            let Some(state) = read_state(self, &instance_id) else {
                continue;
            };
            if let Some(track) = self.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == track_id)
                && track.instrument.vst3_state_b64.as_deref() != Some(state.as_str())
            {
                track.instrument.vst3_state_b64 = Some(state);
                changed_tracks.push(track_id);
            }
        }
        for track_id in &changed_tracks {
            self.remember_last_vst3_instrument(*track_id, None);
        }
        !changed_tracks.is_empty()
    }

    /// Moves a "Load last instrument" rejection default for `track_id` onto its live instance.
    fn adopt_last_load_rejected_default(&mut self, track_id: u64, instance_id: &str) {
        let jobs = &mut self.jobs.async_jobs.keysound_vst3_restore;
        let taken = jobs.last_load_rejected.lock().map(|mut map| map.remove(&track_id)).unwrap_or(None);
        if let Some(default) = taken {
            jobs.rejected_baselines.insert(instance_id.to_string(), default);
        }
    }

    /// Remembers `track_id`'s VST3 instrument and its state as the last used one (preferences),
    /// so a track without an instrument can offer it. Writes the file only on a change.
    pub(crate) fn remember_last_vst3_instrument(&mut self, track_id: u64, plugin_name: Option<&str>) {
        let Some(track) = self.keysound.keysounds.document.tracks.iter().find(|t| t.id == track_id) else {
            return;
        };
        let Some(path) = track.instrument.soundfont_path.as_deref().filter(|p| is_vst3_path(p)) else {
            return;
        };
        let plugin_path = PathBuf::from(path);
        let previous = self.shell.preferences.last_vst3_instrument.as_ref();
        let plugin_name = plugin_name
            .map(str::to_string)
            .or_else(|| previous.filter(|p| p.plugin_path == plugin_path).map(|p| p.plugin_name.clone()))
            .unwrap_or_else(|| plugin_path.file_stem().map_or_else(|| "VST3".to_string(), |s| s.to_string_lossy().into_owned()));
        let last = LastVst3Instrument {
            plugin_uid: track.instrument.vst3_plugin_uid.clone(),
            state_b64: track.instrument.vst3_state_b64.clone().filter(|s| !s.is_empty()),
            plugin_path,
            plugin_name,
        };
        if previous != Some(&last) {
            self.shell.preferences.last_vst3_instrument = Some(last);
            self.save_preferences();
        }
    }

    /// The name of the last used VST3 instrument when `track_id` can offer it: the track has
    /// no instrument saved and none loaded, and no instrument load runs. Never loads anything.
    pub fn last_vst3_instrument_offer(&self, track_id: u64) -> Option<&str> {
        let last = self.shell.preferences.last_vst3_instrument.as_ref()?;
        let track = self.keysound.keysounds.document.tracks.iter().find(|t| t.id == track_id)?;
        let empty = track.instrument.soundfont_path.as_deref().is_none_or(|p| p.trim().is_empty());
        let free = !self.keysound.keysound_history.track_instances.contains_key(&track_id) && self.jobs.async_jobs.keysounds_vst3_load.is_none();
        (empty && free).then_some(last.plugin_name.as_str())
    }

    /// "Load last instrument": loads only the remembered plug-in (no library scan) onto
    /// `track_id` and gives it the remembered state. Returns the plug-in name; the result comes
    /// through `poll_keysounds_vst3_load` like a picked VST3. A failed load keeps the memory.
    pub fn spawn_keysounds_load_last_vst3(&mut self, track_id: u64) -> Result<String, String> {
        if self.last_vst3_instrument_offer(track_id).is_none() {
            return Err("This track has no last instrument to load.".into());
        }
        let last = self.shell.preferences.last_vst3_instrument.clone().ok_or("No last instrument remembered.")?;
        self.spawn_keysounds_vst3_load_with_state(track_id, last.plugin_path, last.plugin_uid, last.plugin_name.clone(), last.state_b64)?;
        Ok(last.plugin_name)
    }

    /// The sound that the track keeps for this plug-in while nothing plays it, as after opening a
    /// file whose plug-in was not found.
    pub(super) fn waiting_vst3_sound(&self, track_id: u64, plugin_uid: Option<&str>) -> Option<String> {
        if self.keysound.keysound_history.track_instances.contains_key(&track_id) {
            return None;
        }
        let instrument = &self.keysound.keysounds.document.tracks.iter().find(|t| t.id == track_id)?.instrument;
        let same = instrument.vst3_plugin_uid.as_deref().zip(plugin_uid).is_some_and(|(a, b)| uids_equivalent(a, b));
        instrument.vst3_state_b64.clone().filter(|state| same && !state.is_empty())
    }

    /// Loads one keysound VST3 instrument on a worker. With `state_b64`, the plug-in gets that
    /// state; a rejection is reported and the track keeps `state_b64` (not the plug-in default).
    pub(crate) fn spawn_keysounds_vst3_load_with_state(
        &mut self,
        track_id: u64,
        plugin_path: PathBuf,
        plugin_uid: Option<String>,
        plugin_name: String,
        state_b64: Option<String>,
    ) -> Result<(), String> {
        if self.jobs.async_jobs.keysounds_vst3_load.is_some() {
            return Err("Wait for the current VST3 instrument to finish loading.".into());
        }
        if !self.keysound.keysounds.document.tracks.iter().any(|t| t.id == track_id) {
            return Err("Keysound track not found".into());
        }
        let host_executable = self.plugins.vst3.host_executable().map_err(|e| e.to_string())?;
        let shm_name = self.plugins.vst3.next_shm_name();
        let sr = self.live_sample_rate();
        let pid = std::process::id();
        let warnings = self.plugins.vst3.warnings().clone();
        let rejected_slot = self.jobs.async_jobs.keysound_vst3_restore.last_load_rejected.clone();
        let (send, recv) = mpsc::channel();
        self.jobs.async_jobs.keysounds_vst3_load = Some(recv);
        self.jobs.async_jobs.keysounds_vst3_load_result = None;
        self.jobs.async_jobs.keysounds_vst3_pick = (plugin_name.clone(), self.keysound.keysound_history.cursor);
        self.bump_view_revision();

        std::thread::spawn(move || {
            let config = Vst3HostConfig {
                host_executable,
                shm_name,
                parent_pid: pid,
                plugin_path: plugin_path.clone(),
                plugin_uid: plugin_uid.clone(),
                offline: false,
                sample_rate_hz: if sr > 0 { sr } else { 44_100 },
            };
            let result = load_with_state(
                || HostSession::spawn(&config),
                |session, state| session.set_state(state),
                |session| session.get_state(),
                state_b64.as_deref(),
                |result| warnings.apply_state(result, &plugin_path),
            )
            .map(|(mut session, rejected_default)| {
                let state =
                    loaded_track_state(state_b64, rejected_default, |default| record_rejected(&rejected_slot, track_id, default), || session.get_state().ok());
                (session, state)
            });
            let _ = send.send(super::KeysoundsVst3WorkerOutput { track_id, plugin_path, plugin_uid, plugin_name, result });
        });
        Ok(())
    }

    /// Saves what is picked inside the loaded VST3 plug-ins: the Drum VST3 state and the settings
    /// of the Mixer's effects go into the map's session, the keysound track states into the
    /// Keysound project. Call before the map is saved, closed or switched, and when a plug-in
    /// window may have closed.
    pub fn remember_vst3_instruments(&mut self) {
        let mut session_changed = self.plugins.mixer_fx.keep_open_window_settings(&mut self.plugins.vst3);
        if let Some(instance_id) = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone())
            && let Some(state) = read_state(self, &instance_id)
            && self.plugins.drum_vst_state_b64.as_deref() != Some(state.as_str())
        {
            self.plugins.drum_vst_state_b64 = Some(state);
            session_changed = true;
        }
        if session_changed && let Err(err) = self.write_session(None, None, None, None) {
            self.shell.status = err;
        }
        if self.capture_keysound_vst3_states() {
            let history = &mut self.keysound.keysound_history;
            history.revision = history.revision.saturating_add(1);
            // A clean project that was saved before is saved again at once, like the Drum VST3
            // session. Otherwise the next Save writes it.
            if history.dirty || history.project_path.is_none() || keysound_session::save_dawsuks_to(self, None, false).is_err() {
                self.keysound.keysound_history.dirty = true;
            }
        }
        self.bump_view_revision();
    }

    /// The main window got focus back, often because a plug-in window was closed: remember
    /// the instruments' state when a plug-in window was opened.
    pub(crate) fn remember_vst3_instruments_on_focus(&mut self) {
        let drum = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone());
        let any_window =
            drum.iter().chain(self.keysound.keysound_history.track_instances.values()).any(|id| self.plugins.vst3.instance_editor_open(id) == Some(true));
        if !any_window {
            return;
        }
        let now = Instant::now();
        let jobs = &mut self.jobs.async_jobs.keysound_vst3_restore;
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
        let jobs = &mut self.jobs.async_jobs.keysound_vst3_restore;
        if !jobs.focus_capture_pending || jobs.last_focus_capture.is_some_and(|at| at.elapsed() < FOCUS_CAPTURE_INTERVAL) {
            return;
        }
        jobs.focus_capture_pending = false;
        jobs.last_focus_capture = Some(Instant::now());
        self.remember_vst3_instruments();
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/async_jobs/vst3_remember.rs"]
mod tests;
