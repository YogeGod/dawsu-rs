use crate::drum_vst;
use crate::vst3::{LoadedPluginSummary, PluginRole, Vst3Error};
use crate::{Application, JobResult, project};
use dawsu_foundation::SampleIdentity;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

impl Application {
    pub fn set_vst3_always_on_top(&mut self, enabled: bool) {
        self.shell.preferences.vst3_always_on_top = enabled;
        self.plugins.vst3.set_always_on_top(enabled);
        self.save_preferences();
        self.bump_view_revision();
    }
    pub fn set_main_window_hwnd(&mut self, hwnd: u64) {
        self.plugins.vst3.set_owner_hwnd(hwnd);
    }
    pub fn on_window_focus_changed(&mut self, focused: bool) {
        self.plugins.vst3.on_app_focus_changed(focused);
        if focused {
            self.remember_vst3_instruments_on_focus();
        }
    }

    pub fn drum_vst_attached_id(&self) -> Option<&str> {
        self.plugins.drum_vst.as_ref().map(|v| v.instance_id.as_str())
    }

    pub fn cached_drum_vst_note_names(&self) -> &[(u8, String)] {
        self.plugins.drum_vst.as_ref().map_or(&[], drum_vst::DrumVstLiveHandle::cached_note_names)
    }

    pub fn cached_drum_vst_state_b64(&self) -> Option<&str> {
        self.plugins.drum_vst_state_b64.as_deref()
    }

    pub fn drum_vst_plugin_name(&self) -> Option<&str> {
        self.plugins.drum_vst.as_ref().map(|v| v.plugin_name.as_str())
    }

    pub fn saved_drum_map(&self) -> (Option<&str>, Option<bool>) {
        self.doc_session.document.as_ref().map_or((None, None), |d| (d.drum_map_json.as_deref(), d.drum_view_enabled))
    }

    pub fn set_saved_drum_map(&mut self, map_json: Option<String>, enabled: Option<bool>) {
        let Some(doc) = &mut self.doc_session.document else {
            return;
        };
        if doc.drum_map_json == map_json && doc.drum_view_enabled == enabled {
            return;
        }
        doc.drum_map_json = map_json;
        doc.drum_view_enabled = enabled;
        let _ = self.write_session(None, None, None, None);
    }

    /// Re-registers any `vst-drum-*` virtual lanes referenced by an already-saved `DrumMap` so
    /// reopening a saved unbounced `Vst3Kit` diff restores editable rows immediately.
    pub fn ensure_virtual_lanes_for_existing_rows(&mut self, kit: &dawsu_hitsounding::drums::DrumMap) {
        let Some(doc) = &mut self.doc_session.document else {
            return;
        };
        let mut added = false;
        for row in &kit.rows {
            let Some(key) = row.lane.as_deref() else {
                continue;
            };
            let Some(file) = key.strip_prefix("BeatmapFile|") else {
                continue;
            };
            if !file.starts_with(super::VST_DRUM_LANE_PREFIX) {
                continue;
            }
            let id = SampleIdentity::File(file.to_string());
            doc.composer.history.update_external(|hits| hits.ensure_virtual_lane(&id));
            if !doc.composer.lanes.contains(&id) {
                doc.composer.lanes.push(id);
            }
            added = true;
        }
        if added {
            self.bump_view_revision();
        }
    }

    /// Puts the Drum VST3 kit's rows on their default osu! hitsound lanes, with the notes of rows
    /// still on an old `vst-drum-*` lane ([`Application::move_drum_rows_to_osu_lanes`]).
    pub fn ensure_vst_kit_lanes(&mut self, kit: &mut dawsu_hitsounding::drums::DrumMap, assign_all_unassigned: bool) {
        if assign_all_unassigned {
            self.move_drum_rows_to_osu_lanes(kit, true);
        }
    }

    /// Gives the drum instrument of the audio output that ended to the new one.
    pub(crate) fn reattach_drum_vst_for_new_audio(&self) {
        if let Some(audio) = &self.playback.audio
            && let Some(source) = self.plugins.drum_vst.as_ref().and_then(drum_vst::DrumVstLiveHandle::reclaim_source)
        {
            audio.set_live_source(Some(Box::new(source)));
        }
    }

    pub(crate) fn clear_live_drum_vst(&mut self) {
        self.jobs.async_jobs.vst3_pack_preview.unload_kit();
        if let Some(a) = &self.playback.audio {
            a.clear_live_source();
        }
        if let Some(vst) = self.plugins.drum_vst.take() {
            let _ = self.plugins.vst3.unload_plugin(&vst.instance_id);
        }
        self.plugins.drum_vst_state_b64 = None;
        self.bump_view_revision();
    }

    pub(crate) fn attach_drum_vst_instance(
        &mut self,
        summary: &LoadedPluginSummary,
        plugin_path: &Path,
        plugin_uid: Option<String>,
        enabled: bool,
        state_b64: Option<String>,
        note_names: Vec<(u8, String)>,
    ) -> Result<(), Vst3Error> {
        let shm = self.plugins.vst3.take_shm(&summary.id)?.ok_or_else(|| Vst3Error::Bounce("VST3 shared-memory audio channel unavailable".to_string()))?;
        // Detach any outgoing instrument only after the replacement loads so a failure
        // leaves both the live setup and the saved per-map session intact.
        self.clear_live_drum_vst();
        let (mut handle, source) = drum_vst::DrumVstLiveHandle::new(
            summary.id.clone(),
            summary.name.clone(),
            plugin_path.to_string_lossy().into_owned(),
            plugin_uid,
            enabled,
            Box::new(shm),
        );
        handle.set_cached_note_names(note_names);
        // Seed skin lane defaults immediately until drum_view supplies explicit drum-map rows.
        if let Some(d) = &self.doc_session.document {
            let mut notes = HashMap::new();
            for lane in &d.composer.lanes {
                if let Some(note) = drum_vst::default_skin_midi_note(lane) {
                    notes.insert(lane.clone(), note);
                }
            }
            handle.set_routed_notes(notes);
        }
        if let Some(a) = &self.playback.audio {
            a.set_live_source(Some(Box::new(source)));
        }
        self.plugins.drum_vst = Some(handle);
        self.plugins.drum_vst_state_b64 = state_b64;
        self.bump_view_revision();
        Ok(())
    }

    pub(crate) fn clear_drum_vst_loading_status(&mut self) {
        if self.shell.status.contains(" (Loading drum kit…)") {
            self.shell.status = self.shell.status.replace(" (Loading drum kit…)", "");
        } else if self.shell.status == "Loading drum kit…" {
            self.shell.status = "Difficulty loaded".into();
        }
        self.bump_view_revision();
    }

    pub(crate) fn set_drum_vst_unavailable_status(&mut self, err: &str) {
        let note = format!("Drum VST3 unavailable: {err}");
        if self.shell.status.contains(" (Loading drum kit…)") {
            self.shell.status = self.shell.status.replace(" (Loading drum kit…)", &format!(" ({note})"));
        } else if self.shell.status == "Loading drum kit…" || self.shell.status == "Difficulty loaded" {
            self.shell.status = format!("Difficulty loaded ({note})");
        } else {
            self.shell.status = note;
        }
        self.bump_view_revision();
    }

    pub(crate) fn spawn_drum_vst_restore(&mut self, saved: project::DrumVstSession) {
        self.spawn_drum_vst_load_inner(saved, false);
    }

    pub fn spawn_load_drum_vst(&mut self, plugin_path: PathBuf, plugin_uid: Option<String>) -> u64 {
        let saved = project::DrumVstSession { plugin_path: plugin_path.to_string_lossy().into_owned(), plugin_uid, enabled: true, state_b64: None };
        self.spawn_drum_vst_load_inner(saved, true);
        self.plugins.drum_vst_generation
    }

    fn spawn_drum_vst_load_inner(&mut self, saved: project::DrumVstSession, write_session_on_attach: bool) {
        self.plugins.drum_vst_cancel.store(true, Ordering::Relaxed);
        self.plugins.drum_vst_generation = self.plugins.drum_vst_generation.wrapping_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.plugins.drum_vst_cancel = cancel.clone();
        let (send, receive) = mpsc::channel();
        self.plugins.drum_vst_job = Some(receive);
        self.plugins.drum_vst_loading = true;
        self.jobs.async_jobs.drum_vst_load_result = None;
        self.jobs.async_jobs.drum_vst_write_session_on_attach = write_session_on_attach;
        self.bump_view_revision();
        let generation = self.plugins.drum_vst_generation;
        let host_exe = self.plugins.vst3.host_executable();
        let shm_name = self.plugins.vst3.next_shm_name();
        let pid = std::process::id();
        let drum_rejected = self.jobs.async_jobs.keysound_vst3_restore.drum_rejected_slot();
        let warnings = self.plugins.vst3.warnings().clone();
        #[cfg(test)]
        let hold = self.plugins.drum_vst_restore_hold.clone();
        let live_sr = self.live_sample_rate();
        std::thread::spawn(move || {
            #[cfg(test)]
            if let Some(hold) = hold {
                while hold.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            if cancel.load(Ordering::Relaxed) {
                let _ = send.send(JobResult::DrumVstReady { generation, saved, note_names: Vec::new(), result: Err("cancelled".into()) });
                return;
            }
            type LoadedDrumSession = (dawsu_audio_instruments::HostSession<dawsu_audio_instruments::ProcessTransport>, Vec<(u8, String)>);
            let result = (|| -> Result<LoadedDrumSession, String> {
                let host_executable = host_exe.map_err(|e| e.to_string())?;
                let config = dawsu_audio_instruments::Vst3HostConfig {
                    host_executable,
                    shm_name,
                    parent_pid: pid,
                    plugin_path: PathBuf::from(&saved.plugin_path),
                    plugin_uid: saved.plugin_uid.clone(),
                    offline: false,
                    sample_rate_hz: live_sr,
                };
                let mut session = dawsu_audio_instruments::HostSession::spawn(&config).map_err(|e| e.to_string())?;
                if cancel.load(Ordering::Relaxed) {
                    let _ = session.quit();
                    return Err("cancelled".into());
                }
                crate::async_jobs::vst3_remember::send_saved_drum_state(
                    &mut session,
                    saved.state_b64.as_deref(),
                    &config.plugin_path,
                    &drum_rejected,
                    generation,
                    &warnings,
                );
                let note_names = session.note_names().unwrap_or_default();
                Ok((session, note_names))
            })();
            if cancel.load(Ordering::Relaxed) {
                if let Ok((mut session, _)) = result {
                    let _ = session.quit();
                }
                return;
            }
            let (note_names, session_result) = match result {
                Ok((session, note_names)) => (note_names, Ok(session)),
                Err(err) => (Vec::new(), Err(err)),
            };
            let _ = send.send(JobResult::DrumVstReady { generation, saved, note_names, result: session_result });
        });
    }

    pub(crate) fn apply_drum_vst_job_result(&mut self, result: JobResult) {
        let JobResult::DrumVstReady { generation, saved, note_names, result } = result else {
            return;
        };
        if generation != self.plugins.drum_vst_generation || self.doc_session.document.is_none() {
            if let Ok(mut session) = result {
                let _ = session.quit();
            }
            if generation == self.plugins.drum_vst_generation {
                self.plugins.drum_vst_loading = false;
                self.jobs.async_jobs.drum_vst_load_result = Some(Err("Difficulty closed before Drum VST3 finished loading.".into()));
                self.bump_view_revision();
            }
            return;
        }
        self.plugins.drum_vst_loading = false;
        self.bump_view_revision();
        // An explicit load (`spawn_load_drum_vst`) writes the session once attached and, like
        // `load_drum_vst`, leaves the saved session alone when it fails; a restore keeps it.
        let explicit = std::mem::take(&mut self.jobs.async_jobs.drum_vst_write_session_on_attach);
        match result {
            Ok(session) => {
                let plugin_path = PathBuf::from(&saved.plugin_path);
                let summary = self.plugins.vst3.insert_loaded_session(&plugin_path, saved.plugin_uid.clone(), PluginRole::Instrument, session);
                self.adopt_drum_rejected_default(generation, &summary.id);
                let warnings = self.plugins.vst3.warnings().clone();
                let state_b64 = saved
                    .state_b64
                    .clone()
                    .filter(|s| !s.is_empty())
                    .or_else(|| warnings.state_or_warn(self.plugins.vst3.get_plugin_state(&summary.id), &plugin_path));
                match self.attach_drum_vst_instance(&summary, &plugin_path, saved.plugin_uid.clone(), saved.enabled, state_b64, note_names) {
                    Ok(()) => {
                        self.plugins.drum_vst_saved = None;
                        self.sync_audio();
                        self.clear_drum_vst_loading_status();
                        self.apply_plugin_warnings();
                        if explicit {
                            let _ = self.write_session(None, None, None, None);
                        }
                        self.jobs.async_jobs.drum_vst_load_result = Some(Ok(()));
                    }
                    Err(err) => {
                        let _ = self.plugins.vst3.unload_plugin(&summary.id);
                        if !explicit {
                            self.plugins.drum_vst_saved = Some(saved);
                        }
                        let msg = err.to_string();
                        self.set_drum_vst_unavailable_status(&msg);
                        self.jobs.async_jobs.drum_vst_load_result = Some(Err(msg));
                    }
                }
            }
            Err(err) => {
                if !explicit {
                    self.plugins.drum_vst_saved = Some(saved);
                }
                self.set_drum_vst_unavailable_status(&err);
                self.jobs.async_jobs.drum_vst_load_result = Some(Err(err));
            }
        }
    }

    /// Loads a VST3 drum instrument into an isolated sidecar and attaches it to live audio playback.
    pub fn load_drum_vst(&mut self, plugin_path: PathBuf, plugin_uid: Option<String>) -> Result<LoadedPluginSummary, Vst3Error> {
        let sr = self.live_sample_rate();
        let summary = self.plugins.vst3.load_instrument_at_rate(plugin_path.clone(), plugin_uid.clone(), sr)?;
        let warnings = self.plugins.vst3.warnings().clone();
        let state_b64 = warnings.state_or_warn(self.plugins.vst3.get_plugin_state(&summary.id), &plugin_path);
        let note_names = self.plugins.vst3.note_names(&summary.id).unwrap_or_default();
        if let Err(err) = self.attach_drum_vst_instance(&summary, &plugin_path, plugin_uid, true, state_b64, note_names) {
            let _ = self.plugins.vst3.unload_plugin(&summary.id);
            return Err(err);
        }
        self.plugins.drum_vst_cancel.store(true, Ordering::Relaxed);
        self.plugins.drum_vst_job = None;
        self.plugins.drum_vst_loading = false;
        self.plugins.drum_vst_generation = self.plugins.drum_vst_generation.wrapping_add(1);
        self.jobs.async_jobs.drum_vst_load_result = None;
        self.plugins.drum_vst_saved = None;
        self.sync_audio();
        let _ = self.write_session(None, None, None, None);
        self.apply_plugin_warnings();
        self.bump_view_revision();
        Ok(summary)
    }

    /// Instant ON/OFF toggle for live VST3 drum routing (keeps plugin loaded in memory).
    pub fn set_drum_vst_enabled(&mut self, enabled: bool) {
        if let Some(vst) = &self.plugins.drum_vst {
            vst.set_enabled(enabled);
        }
        self.sync_audio();
        let _ = self.write_session(None, None, None, None);
        self.bump_view_revision();
    }

    pub fn drum_vst_search_dirs(&self) -> &[PathBuf] {
        self.plugins.vst3.search_dirs()
    }

    pub fn set_drum_vst_search_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.plugins.vst3.set_search_dirs(dirs);
        self.bump_view_revision();
    }

    pub fn drum_vst_note_names(&mut self) -> Result<Vec<(u8, String)>, String> {
        let id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        self.plugins.vst3.note_names(&id).map_err(|e| e.to_string())
    }

    pub fn drum_vst_state_b64(&mut self) -> Result<String, String> {
        let id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let b64 = self.plugins.vst3.get_plugin_state(&id).map_err(|e| e.to_string())?;
        self.plugins.drum_vst_state_b64 = Some(b64.clone());
        Ok(b64)
    }

    pub fn open_drum_vst_editor(&mut self) -> Result<(), String> {
        let id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        self.plugins.vst3.open_editor(&id).map_err(|e| e.to_string())?;
        self.bump_view_revision();
        Ok(())
    }

    pub fn close_drum_vst_editor(&mut self) -> Result<(), String> {
        let id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        self.plugins.vst3.close_editor(&id).map_err(|e| e.to_string())?;
        let _ = self.save_drum_vst_session_state();
        self.bump_view_revision();
        Ok(())
    }

    /// Updates the lane -> MIDI note routing map (from `DrumView` + skin defaults).
    pub fn set_drum_vst_routing(&mut self, notes: HashMap<SampleIdentity, u8>) {
        let changed = self.plugins.drum_vst.as_ref().is_some_and(|vst| vst.routed_notes() != &notes);
        if let Some(vst) = &mut self.plugins.drum_vst {
            vst.set_routed_notes(notes);
        }
        if changed {
            self.sync_audio();
            self.bump_view_revision();
        }
    }

    /// Updates lock-free MIDI choke groups (e.g. Hi-Hat Closed/Pedal/Open) on the live drum VST3.
    pub fn set_drum_vst_choke_groups(&self, groups: HashMap<u8, u8>) {
        if let Some(vst) = &self.plugins.drum_vst {
            vst.set_choke_groups(groups);
        }
    }

    /// Toggles per-lane VST3 routing on/off; bypassed lanes fall back to sample playback.
    /// In Drums view, applies the toggle uniformly across all merged identical-audio members.
    pub fn toggle_drum_vst_lane(&mut self, row: usize) -> Result<bool, String> {
        let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let primary = doc.composer.lanes.get(row).cloned().ok_or("That lane does not exist.")?;
        let members: Vec<SampleIdentity> = self
            .editor_view
            .drum_row_groups
            .as_ref()
            .and_then(|g| g.members_for_row(row))
            .map(|rows| rows.iter().filter_map(|&r| doc.composer.lanes.get(r).cloned()).collect::<Vec<_>>())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec![primary.clone()]);
        let vst = self.plugins.drum_vst.as_mut().ok_or("Load a Drum VST3 instrument first.")?;
        let routed = if members.len() > 1 {
            let target_muted = !vst.is_lane_vst_muted(&primary);
            for m in &members {
                vst.set_lane_vst_muted(m, target_muted);
            }
            !target_muted
        } else {
            vst.toggle_lane_vst(&primary)
        };
        self.sync_audio();
        self.bump_view_revision();
        Ok(routed)
    }

    /// Detaches and unloads the active live VST3 drum instrument and clears it from the saved session.
    pub fn unload_drum_vst(&mut self) {
        self.plugins.drum_vst_cancel.store(true, Ordering::Relaxed);
        self.plugins.drum_vst_job = None;
        self.plugins.drum_vst_loading = false;
        self.plugins.drum_vst_generation = self.plugins.drum_vst_generation.wrapping_add(1);
        self.jobs.async_jobs.drum_vst_load_result = None;
        self.plugins.drum_vst_saved = None;
        self.clear_live_drum_vst();
        self.sync_audio();
        let _ = self.write_session(None, None, None, Some(None));
        self.bump_view_revision();
    }

    /// Refreshes the cached VST3 component state chunk and saves it into the map's session.
    pub fn save_drum_vst_session_state(&mut self) -> Result<String, Vst3Error> {
        let id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or_else(|| Vst3Error::PluginNotFound("No Drum VST3 loaded".into()))?;
        let b64 = self.plugins.vst3.get_plugin_state(&id)?;
        self.plugins.drum_vst_state_b64 = Some(b64.clone());
        let _ = self.write_session(None, None, None, None);
        Ok(b64)
    }

    /// Restores a base64 state chunk into the active Drum VST3 and saves it into the map's session.
    pub fn restore_drum_vst_state_b64(&mut self, state_b64: &str) -> Result<(), Vst3Error> {
        let id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or_else(|| Vst3Error::PluginNotFound("No Drum VST3 loaded".into()))?;
        self.plugins.vst3.set_plugin_state(&id, state_b64)?;
        self.plugins.drum_vst_state_b64 = Some(state_b64.to_string());
        let _ = self.write_session(None, None, None, None);
        Ok(())
    }
}
