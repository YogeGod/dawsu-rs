use crate::drum_vst;

impl Application {
    pub fn set_vst3_always_on_top(&mut self, enabled: bool) {
        self.preferences.vst3_always_on_top = enabled;
        self.vst3.set_always_on_top(enabled);
        self.save_preferences();
        self.bump_view_revision();
    }
    pub fn set_main_window_hwnd(&mut self, hwnd: u64) {
        self.vst3.set_owner_hwnd(hwnd);
    }
    pub fn on_window_focus_changed(&mut self, focused: bool) {
        self.vst3.on_app_focus_changed(focused);
        if focused {
            self.remember_vst3_instruments_on_focus();
        }
    }
}
use crate::vst3::{
    self, BounceOutput, LoadedPluginSummary, PluginRole, VelocityExportMode, Vst3DrumExportPlan, Vst3DrumHit, Vst3Error, Vst3Manager, plan_vst3_drum_export,
};
use crate::{Application, DrumVstSource, JobResult, bounce_plan, lane_name, mixes, pending, project};
use dawsu_audio::AudioClip;
use dawsu_foundation::SampleIdentity;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

/// Filename prefix for editable virtual VST3 drum kit lanes (not written to disk until Bounce).
pub const VST_DRUM_LANE_PREFIX: &str = "vst-drum-";
type DrumVstNamedPlan = (Vst3DrumExportPlan, Vec<DrumVstSource>, Vec<bounce_plan::DrumBounceName>);

fn clean_vst_drum_hit_name(raw: &str) -> String {
    let stem = raw.strip_suffix(".wav").or_else(|| raw.strip_suffix(".ogg")).or_else(|| raw.strip_suffix(".mp3")).unwrap_or(raw);
    if let Some(rest) = stem.strip_prefix(VST_DRUM_LANE_PREFIX) {
        // Strip `NNN-` note prefix (`vst-drum-024-kick` -> `kick`).
        let stripped = rest
            .split_once('-')
            .filter(|(digits, tail)| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) && !tail.is_empty())
            .map_or(rest, |(_, tail)| tail);
        return stripped.to_string();
    }
    raw.to_string()
}

fn vst_drum_slug(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() { "piece".to_string() } else { trimmed.to_string() }
}

impl Application {
    pub fn drum_vst_attached_id(&self) -> Option<&str> {
        self.drum_vst.as_ref().map(|v| v.instance_id.as_str())
    }

    pub fn cached_drum_vst_note_names(&self) -> &[(u8, String)] {
        self.drum_vst.as_ref().map_or(&[], drum_vst::DrumVstLiveHandle::cached_note_names)
    }

    pub fn drum_vst_plugin_name(&self) -> Option<&str> {
        self.drum_vst.as_ref().map(|v| v.plugin_name.as_str())
    }

    pub fn saved_drum_map(&self) -> (Option<&str>, Option<bool>) {
        self.document.as_ref().map_or((None, None), |d| (d.drum_map_json.as_deref(), d.drum_view_enabled))
    }

    pub fn set_saved_drum_map(&mut self, map_json: Option<String>, enabled: Option<bool>) {
        let Some(doc) = &mut self.document else {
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
        let Some(doc) = &mut self.document else {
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
            if !file.starts_with(VST_DRUM_LANE_PREFIX) {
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

    /// Creates editable virtual backing lanes (`vst-drum-NNN-slug.wav`) for unassigned VST3 kit
    /// rows so mappers can draw, record, or import hits immediately on a fresh HS diff without
    /// writing placeholder files to disk. On rebuild, hides 0-hit obsolete virtual lanes while
    /// preserving any virtual lane that already holds hits.
    pub fn ensure_vst_kit_lanes(&mut self, kit: &mut dawsu_hitsounding::drums::DrumMap, assign_all_unassigned: bool) {
        let Some(doc) = &mut self.document else {
            return;
        };
        if !assign_all_unassigned {
            return;
        }
        let mut used_names: HashSet<String> = HashSet::new();
        for row in &kit.rows {
            if let Some(key) = row.lane.as_deref()
                && let Some(file) = key.strip_prefix("BeatmapFile|")
            {
                used_names.insert(file.to_ascii_lowercase());
            }
        }
        let mut active_virtual: HashSet<SampleIdentity> = HashSet::new();
        for row in &mut kit.rows {
            let Some(note) = row.midi_note else {
                continue;
            };
            if let Some(key) = row.lane.as_deref() {
                if let Some(file) = key.strip_prefix("BeatmapFile|")
                    && file.starts_with(VST_DRUM_LANE_PREFIX)
                {
                    let id = SampleIdentity::File(file.to_string());
                    doc.composer.history.update_external(|hits| hits.ensure_virtual_lane(&id));
                    if !doc.composer.lanes.contains(&id) {
                        doc.composer.lanes.push(id.clone());
                    }
                    active_virtual.insert(id);
                }
                continue;
            }
            let slug = vst_drum_slug(&row.name);
            let mut candidate = format!("{VST_DRUM_LANE_PREFIX}{note:03}-{slug}.wav");
            let mut suffix = 2usize;
            while !used_names.insert(candidate.to_ascii_lowercase()) {
                candidate = format!("{VST_DRUM_LANE_PREFIX}{note:03}-{slug}-{suffix}.wav");
                suffix += 1;
            }
            let id = SampleIdentity::File(candidate.clone());
            doc.composer.history.update_external(|hits| hits.ensure_virtual_lane(&id));
            if !doc.composer.lanes.contains(&id) {
                doc.composer.lanes.push(id.clone());
            }
            active_virtual.insert(id);
            row.lane = Some(format!("BeatmapFile|{candidate}"));
        }
        // Hide obsolete 0-hit virtual lanes from a previous kit while keeping any lane that holds hits.
        let lanes_with_hits: HashSet<SampleIdentity> = doc.composer.hitsounds().moments().iter().flat_map(|m| m.hits()).cloned().collect();
        let obsolete: Vec<SampleIdentity> = doc
            .composer
            .hitsounds()
            .lanes()
            .iter()
            .filter_map(|lane| match &lane.identity {
                SampleIdentity::File(name)
                    if name.starts_with(VST_DRUM_LANE_PREFIX) && !active_virtual.contains(&lane.identity) && !lanes_with_hits.contains(&lane.identity) =>
                {
                    Some(lane.identity.clone())
                }
                _ => None,
            })
            .collect();
        if !obsolete.is_empty() {
            doc.composer.history.update_external(|hits| {
                for id in &obsolete {
                    hits.set_lane_hidden(id, true);
                }
            });
        }
        self.bump_view_revision();
    }
    pub(crate) fn clear_live_drum_vst(&mut self) {
        if let Some(a) = &self.audio {
            a.clear_live_source();
        }
        if let Some(vst) = self.drum_vst.take() {
            let _ = self.vst3.unload_plugin(&vst.instance_id);
        }
        self.drum_vst_state_b64 = None;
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
        let shm = self.vst3.take_shm(&summary.id)?.ok_or_else(|| Vst3Error::Bounce("VST3 shared-memory audio channel unavailable".to_string()))?;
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
        if let Some(d) = &self.document {
            let mut notes = HashMap::new();
            for lane in &d.composer.lanes {
                if let Some(note) = drum_vst::default_skin_midi_note(lane) {
                    notes.insert(lane.clone(), note);
                }
            }
            handle.set_routed_notes(notes);
        }
        if let Some(a) = &self.audio {
            a.set_live_source(Some(Box::new(source)));
        }
        self.drum_vst = Some(handle);
        self.drum_vst_state_b64 = state_b64;
        self.bump_view_revision();
        Ok(())
    }

    pub(crate) fn clear_drum_vst_loading_status(&mut self) {
        if self.status.contains(" (Loading drum kit…)") {
            self.status = self.status.replace(" (Loading drum kit…)", "");
        } else if self.status == "Loading drum kit…" {
            self.status = "Difficulty loaded".into();
        }
        self.bump_view_revision();
    }

    pub(crate) fn set_drum_vst_unavailable_status(&mut self, err: &str) {
        let note = format!("Drum VST3 unavailable: {err}");
        if self.status.contains(" (Loading drum kit…)") {
            self.status = self.status.replace(" (Loading drum kit…)", &format!(" ({note})"));
        } else if self.status == "Loading drum kit…" || self.status == "Difficulty loaded" {
            self.status = format!("Difficulty loaded ({note})");
        } else {
            self.status = note;
        }
        self.bump_view_revision();
    }

    pub(crate) fn spawn_drum_vst_restore(&mut self, saved: project::DrumVstSession) {
        self.spawn_drum_vst_load_inner(saved, false);
    }

    pub fn spawn_load_drum_vst(&mut self, plugin_path: PathBuf, plugin_uid: Option<String>) -> u64 {
        let saved = project::DrumVstSession { plugin_path: plugin_path.to_string_lossy().into_owned(), plugin_uid, enabled: true, state_b64: None };
        self.spawn_drum_vst_load_inner(saved, true);
        self.drum_vst_generation
    }

    fn spawn_drum_vst_load_inner(&mut self, saved: project::DrumVstSession, write_session_on_attach: bool) {
        self.drum_vst_cancel.store(true, Ordering::Relaxed);
        self.drum_vst_generation = self.drum_vst_generation.wrapping_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.drum_vst_cancel = cancel.clone();
        let (send, receive) = mpsc::channel();
        self.drum_vst_job = Some(receive);
        self.drum_vst_loading = true;
        self.async_jobs.drum_vst_load_result = None;
        self.async_jobs.drum_vst_write_session_on_attach = write_session_on_attach;
        self.bump_view_revision();
        let generation = self.drum_vst_generation;
        let host_exe = self.vst3.host_executable();
        let shm_name = self.vst3.next_shm_name();
        let pid = std::process::id();
        let drum_rejected = self.async_jobs.keysound_vst3_restore.drum_rejected_slot();
        #[cfg(test)]
        let hold = self.drum_vst_restore_hold.clone();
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
        if generation != self.drum_vst_generation || self.document.is_none() {
            if let Ok(mut session) = result {
                let _ = session.quit();
            }
            if generation == self.drum_vst_generation {
                self.drum_vst_loading = false;
                self.async_jobs.drum_vst_load_result = Some(Err("Difficulty closed before Drum VST3 finished loading.".into()));
                self.bump_view_revision();
            }
            return;
        }
        self.drum_vst_loading = false;
        self.bump_view_revision();
        // An explicit load (`spawn_load_drum_vst`) writes the session once attached and, like
        // `load_drum_vst`, leaves the saved session alone when it fails; a restore keeps it.
        let explicit = std::mem::take(&mut self.async_jobs.drum_vst_write_session_on_attach);
        match result {
            Ok(session) => {
                let plugin_path = PathBuf::from(&saved.plugin_path);
                let summary = self.vst3.insert_loaded_session(&plugin_path, saved.plugin_uid.clone(), PluginRole::Instrument, session);
                self.adopt_drum_rejected_default(generation, &summary.id);
                let state_b64 = saved
                    .state_b64
                    .clone()
                    .filter(|s| !s.is_empty())
                    .or_else(|| vst3::plugin_warnings::state_or_warn(self.vst3.get_plugin_state(&summary.id), &plugin_path));
                match self.attach_drum_vst_instance(&summary, &plugin_path, saved.plugin_uid.clone(), saved.enabled, state_b64, note_names) {
                    Ok(()) => {
                        self.drum_vst_saved = None;
                        self.sync_audio();
                        self.clear_drum_vst_loading_status();
                        self.apply_plugin_warnings();
                        if explicit {
                            let _ = self.write_session(None, None, None, None);
                        }
                        self.async_jobs.drum_vst_load_result = Some(Ok(()));
                    }
                    Err(err) => {
                        let _ = self.vst3.unload_plugin(&summary.id);
                        if !explicit {
                            self.drum_vst_saved = Some(saved);
                        }
                        let msg = err.to_string();
                        self.set_drum_vst_unavailable_status(&msg);
                        self.async_jobs.drum_vst_load_result = Some(Err(msg));
                    }
                }
            }
            Err(err) => {
                if !explicit {
                    self.drum_vst_saved = Some(saved);
                }
                self.set_drum_vst_unavailable_status(&err);
                self.async_jobs.drum_vst_load_result = Some(Err(err));
            }
        }
    }

    /// Loads a VST3 drum instrument into an isolated sidecar and attaches it to live audio playback.
    pub fn load_drum_vst(&mut self, plugin_path: PathBuf, plugin_uid: Option<String>) -> Result<LoadedPluginSummary, Vst3Error> {
        let sr = self.live_sample_rate();
        let summary = self.vst3.load_instrument_at_rate(plugin_path.clone(), plugin_uid.clone(), sr)?;
        let state_b64 = vst3::plugin_warnings::state_or_warn(self.vst3.get_plugin_state(&summary.id), &plugin_path);
        let note_names = self.vst3.note_names(&summary.id).unwrap_or_default();
        if let Err(err) = self.attach_drum_vst_instance(&summary, &plugin_path, plugin_uid, true, state_b64, note_names) {
            let _ = self.vst3.unload_plugin(&summary.id);
            return Err(err);
        }
        self.drum_vst_cancel.store(true, Ordering::Relaxed);
        self.drum_vst_job = None;
        self.drum_vst_loading = false;
        self.drum_vst_generation = self.drum_vst_generation.wrapping_add(1);
        self.async_jobs.drum_vst_load_result = None;
        self.drum_vst_saved = None;
        self.sync_audio();
        let _ = self.write_session(None, None, None, None);
        self.apply_plugin_warnings();
        self.bump_view_revision();
        Ok(summary)
    }
    /// Instant ON/OFF toggle for live VST3 drum routing (keeps plugin loaded in memory).
    pub fn set_drum_vst_enabled(&mut self, enabled: bool) {
        if let Some(vst) = &self.drum_vst {
            vst.set_enabled(enabled);
        }
        self.sync_audio();
        let _ = self.write_session(None, None, None, None);
        self.bump_view_revision();
    }

    pub fn drum_vst_search_dirs(&self) -> &[PathBuf] {
        self.vst3.search_dirs()
    }

    pub fn set_drum_vst_search_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.vst3.set_search_dirs(dirs);
        self.bump_view_revision();
    }

    pub fn drum_vst_note_names(&mut self) -> Result<Vec<(u8, String)>, String> {
        let id = self.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        self.vst3.note_names(&id).map_err(|e| e.to_string())
    }

    pub fn open_drum_vst_editor(&mut self) -> Result<(), String> {
        let id = self.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        self.vst3.open_editor(&id).map_err(|e| e.to_string())?;
        self.bump_view_revision();
        Ok(())
    }

    pub fn close_drum_vst_editor(&mut self) -> Result<(), String> {
        let id = self.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        self.vst3.close_editor(&id).map_err(|e| e.to_string())?;
        let _ = self.save_drum_vst_session_state();
        self.bump_view_revision();
        Ok(())
    }

    /// Updates the lane -> MIDI note routing map (from `DrumView` + skin defaults).
    pub fn set_drum_vst_routing(&mut self, notes: HashMap<SampleIdentity, u8>) {
        let changed = self.drum_vst.as_ref().is_some_and(|vst| vst.routed_notes() != &notes);
        if let Some(vst) = &mut self.drum_vst {
            vst.set_routed_notes(notes);
        }
        if changed {
            self.sync_audio();
            self.bump_view_revision();
        }
    }

    /// Updates lock-free MIDI choke groups (e.g. Hi-Hat Closed/Pedal/Open) on the live drum VST3.
    pub fn set_drum_vst_choke_groups(&self, groups: HashMap<u8, u8>) {
        if let Some(vst) = &self.drum_vst {
            vst.set_choke_groups(groups);
        }
    }

    /// Toggles per-lane VST3 routing on/off; bypassed lanes fall back to sample playback.
    /// In Drums view, applies the toggle uniformly across all merged identical-audio members.
    pub fn toggle_drum_vst_lane(&mut self, row: usize) -> Result<bool, String> {
        let doc = self.document.as_ref().ok_or("Open a difficulty first.")?;
        let primary = doc.composer.lanes.get(row).cloned().ok_or("That lane does not exist.")?;
        let members: Vec<SampleIdentity> = self
            .drum_row_groups
            .as_ref()
            .and_then(|g| g.members_for_row(row))
            .map(|rows| rows.iter().filter_map(|&r| doc.composer.lanes.get(r).cloned()).collect::<Vec<_>>())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec![primary.clone()]);
        let vst = self.drum_vst.as_mut().ok_or("Load a Drum VST3 instrument first.")?;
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
        self.drum_vst_cancel.store(true, Ordering::Relaxed);
        self.drum_vst_job = None;
        self.drum_vst_loading = false;
        self.drum_vst_generation = self.drum_vst_generation.wrapping_add(1);
        self.async_jobs.drum_vst_load_result = None;
        self.drum_vst_saved = None;
        self.clear_live_drum_vst();
        self.sync_audio();
        let _ = self.write_session(None, None, None, Some(None));
        self.bump_view_revision();
    }

    /// Refreshes the cached VST3 component state chunk and saves it into the map's session.
    pub fn save_drum_vst_session_state(&mut self) -> Result<String, Vst3Error> {
        let id = self.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or_else(|| Vst3Error::PluginNotFound("No Drum VST3 loaded".into()))?;
        let b64 = self.vst3.get_plugin_state(&id)?;
        self.drum_vst_state_b64 = Some(b64.clone());
        let _ = self.write_session(None, None, None, None);
        Ok(b64)
    }

    /// Restores a base64 state chunk into the active Drum VST3 and saves it into the map's session.
    pub fn restore_drum_vst_state_b64(&mut self, state_b64: &str) -> Result<(), Vst3Error> {
        let id = self.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or_else(|| Vst3Error::PluginNotFound("No Drum VST3 loaded".into()))?;
        self.vst3.set_plugin_state(&id, state_b64)?;
        self.drum_vst_state_b64 = Some(state_b64.to_string());
        let _ = self.write_session(None, None, None, None);
        Ok(())
    }

    /// Plans a "Render drums to WAVs…" bake over all hits on currently routed VST3 drum lanes,
    /// picking free filenames that do not collide with existing mapset or pending files.
    pub fn plan_drum_vst_render(&self, mode: VelocityExportMode) -> Result<Vst3DrumExportPlan, String> {
        let (plan, _) = self.plan_drum_vst_render_with_sources(mode)?;
        Ok(plan)
    }

    pub(crate) fn plan_drum_vst_render_with_sources(&self, mode: VelocityExportMode) -> Result<(Vst3DrumExportPlan, Vec<DrumVstSource>), String> {
        self.plan_drum_vst_render_named(mode).map(|(plan, sources, _)| (plan, sources))
    }

    /// Files on an osu! hitsound lane are named after it (`bounce_plan::plan_osu_named_drum_export`).
    pub(crate) fn plan_drum_vst_render_named(&self, mode: VelocityExportMode) -> Result<DrumVstNamedPlan, String> {
        let d =self.document.as_ref().ok_or("Open a difficulty first.")?;
        let vst = self.drum_vst.as_ref().ok_or("Load a Drum VST3 instrument first.")?;
        let routed = vst.routed_notes();
        let mut hits = Vec::new();
        let mut sources = Vec::new();
        for (moment_idx, moment) in d.composer.hitsounds().moments().iter().enumerate() {
            for lane in moment.hits() {
                if let Some(&pitch) = routed.get(lane).filter(|_| !vst.is_lane_vst_muted(lane)) {
                    let orig_vol = moment.hit_volume(lane);
                    let volume = orig_vol.clamp(5, 100) as u8;
                    hits.push(Vst3DrumHit { time_ms: moment.time().ms(), name: clean_vst_drum_hit_name(&lane_name(lane)), pitch, volume });
                    sources.push((moment_idx, lane.clone(), orig_vol));
                }
            }
        }
        if hits.is_empty() {
            return Ok((plan_vst3_drum_export(&hits, mode), sources, Vec::new()));
        }
        let root = d.path.parent().ok_or("Map folder unavailable.")?;
        let mut taken = mixes::reserved_mix_names(root, &[], &d.pending)?;
        let lanes: Vec<SampleIdentity> = sources.iter().map(|s| s.1.clone()).collect();
        let occupied: HashSet<SampleIdentity> = d.composer.hitsounds().moments().iter().flat_map(|m| m.hits().cloned()).collect();
        let (plan, names) = bounce_plan::plan_osu_named_drum_export(&hits, &lanes, mode, &mut taken, &occupied)?;
        Ok((plan, sources, names))
    }

    /// Executes "Render drums to WAVs…" into dawsu!'s render staging folder, registers the WAVs
    /// as pending samples, and switches routed hits onto those WAV lanes in one Undo step.
    pub fn render_drum_vst_to_wavs(&mut self, mode: VelocityExportMode) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String> {
        self.render_drum_vst_with_options(mode, bounce_plan::BounceAudioFormat::Wav16, false, true)
    }

    /// Renders routed VST3 drum hits with optional uniform batch peak normalisation, `-60 dBFS`
    /// auto-trim, cooperative cancellation, and Ogg Vorbis or 16-bit WAV output, staging them as
    /// pending mapset samples in one Undo step.
    pub fn render_drum_vst_with_options(
        &mut self,
        mode: VelocityExportMode,
        format: bounce_plan::BounceAudioFormat,
        normalize: bool,
        auto_trim: bool,
    ) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String> {
        self.bounce_cancel.reset();
        let cancel = self.bounce_cancel.clone();
        self.render_drum_vst_to_wavs_formatted(mode, format, normalize, move |vst3, instance_id, plan, staging_dir| {
            vst3.execute_vst3_drum_export_with_options(instance_id, plan, staging_dir, 44_100, auto_trim, Some(&cancel)).map_err(|e| e.to_string())
        })
    }

    /// Renders a non-destructive preview of the planned VST3 drum bounce and returns real measured
    /// duration, sample peak (dBFS), usage count, silence flag, and encoded byte size per sample
    /// without mutating the open difficulty or staging pending samples.
    pub fn preview_drum_vst_render_with_options(
        &mut self,
        mode: VelocityExportMode,
        format: bounce_plan::BounceAudioFormat,
        normalize: bool,
        auto_trim: bool,
    ) -> Result<serde_json::Value, String> {
        self.bounce_cancel.reset();
        let cancel = self.bounce_cancel.clone();
        self.preview_drum_vst_render_with(mode, format, normalize, move |vst3, instance_id, plan, staging_dir| {
            vst3.execute_vst3_drum_export_with_options(instance_id, plan, staging_dir, 44_100, auto_trim, Some(&cancel)).map_err(|e| e.to_string())
        })
    }

    pub(crate) fn preview_drum_vst_render_with<F>(
        &mut self,
        mode: VelocityExportMode,
        format: bounce_plan::BounceAudioFormat,
        normalize: bool,
        render_export: F,
    ) -> Result<serde_json::Value, String>
    where
        F: FnOnce(&mut Vst3Manager, &str, &Vst3DrumExportPlan, &Path) -> Result<Vec<BounceOutput>, String>,
    {
        let (plan, _) = self.plan_drum_vst_render_with_sources(mode)?;
        let mapset_root = self.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf)).ok_or("Map folder unavailable.")?;
        let base_bytes: u64 = std::fs::read_dir(&mapset_root)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| std::fs::metadata(e.path()).ok())
            .map(|m| m.len())
            .fold(0u64, u64::saturating_add);
        if plan.jobs.is_empty() {
            return Ok(serde_json::json!({
                "baseBytes": base_bytes,
                "bouncedBytes": 0u64,
                "samples": [],
            }));
        }
        let instance_id = self.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let preview_dir = self.data_root.join("renders").join(format!("preview-{}", std::process::id()));
        let mut outputs = render_export(&mut self.vst3, &instance_id, &plan, &preview_dir)?;
        self.apply_plugin_warnings();
        let mut plan_out = plan;
        let samples = decode_and_process_drum_outputs(&mut outputs, &mut plan_out, format, normalize, Some(&preview_dir), Some(&self.bounce_cancel))?;
        Ok(build_drum_vst_preview_json(&plan_out, base_bytes, &samples))
    }

    #[cfg(test)]
    pub(crate) fn render_drum_vst_to_wavs_with<F>(
        &mut self,
        mode: VelocityExportMode,
        render_export: F,
    ) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String>
    where
        F: FnOnce(&mut Vst3Manager, &str, &Vst3DrumExportPlan, &Path) -> Result<Vec<BounceOutput>, String>,
    {
        self.render_drum_vst_to_wavs_formatted(mode, bounce_plan::BounceAudioFormat::Wav16, false, render_export)
    }
}

#[derive(Debug, Clone)]
pub enum DrumVstBounceOutcome {
    Preview(serde_json::Value),
    Rendered { plan: Vst3DrumExportPlan, outputs: Vec<BounceOutput> },
}

pub(crate) struct DrumVstProcessedSample {
    pub(crate) name: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) clip: Arc<AudioClip>,
}

pub(crate) fn decode_and_process_drum_outputs(
    outputs: &mut [BounceOutput],
    plan: &mut Vst3DrumExportPlan,
    format: bounce_plan::BounceAudioFormat,
    normalize: bool,
    remove_dir: Option<&Path>,
    cancel: Option<&bounce_plan::BounceCancelToken>,
) -> Result<Vec<DrumVstProcessedSample>, String> {
    let mut staged_samples = Vec::with_capacity(outputs.len());
    let read_result = (|| -> Result<(), String> {
        for output in outputs.iter() {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                return Err("Render cancelled.".into());
            }
            let name =
                output.path.file_name().and_then(|n| n.to_str()).ok_or_else(|| format!("Invalid rendered WAV path: {}", output.path.display()))?.to_string();
            let bytes = std::fs::read(&output.path).map_err(|e| format!("Reading rendered WAV {name}: {e}"))?;
            let clip = dawsu_audio::decode(&output.path)?;
            staged_samples.push(DrumVstProcessedSample { name, bytes, clip });
        }
        Ok(())
    })();
    for output in outputs.iter() {
        let _ = std::fs::remove_file(&output.path);
    }
    if let Some(dir) = remove_dir {
        let _ = std::fs::remove_dir_all(dir);
    }
    read_result?;

    let want_ogg = matches!(format, bounce_plan::BounceAudioFormat::OggVorbis);
    if normalize || want_ogg {
        let mut buffers: Vec<Vec<f32>> = staged_samples
            .iter()
            .map(|sample| {
                if sample.clip.channels == 1 {
                    let mut stereo = Vec::with_capacity(sample.clip.samples.len() * 2);
                    for &s in &sample.clip.samples {
                        stereo.push(s);
                        stereo.push(s);
                    }
                    stereo
                } else {
                    sample.clip.samples.clone()
                }
            })
            .collect();
        if normalize {
            let _ = bounce_plan::uniform_batch_normalize(&mut buffers, format.target_peak_dbfs());
        }
        let mut rename_map: HashMap<String, String> = HashMap::new();
        for (idx, (sample, stereo)) in staged_samples.iter_mut().zip(buffers).enumerate() {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                return Err("Render cancelled.".into());
            }
            let sr = sample.clip.sample_rate.max(8_000);
            if want_ogg {
                let ogg_bytes = bounce_plan::encode_vorbis_ogg(&stereo, sr)?;
                let new_name = match sample.name.rsplit_once('.') {
                    Some((stem, _)) => format!("{stem}.ogg"),
                    None => format!("{}.ogg", sample.name),
                };
                rename_map.insert(sample.name.clone(), new_name.clone());
                sample.name = new_name.clone();
                sample.bytes = ogg_bytes;
                if let Some(out) = outputs.get_mut(idx) {
                    out.path = out.path.with_file_name(&new_name);
                }
            } else {
                let data_bytes = (stereo.len() * 2) as u32;
                let mut wav = Vec::with_capacity(44 + data_bytes as usize);
                wav.extend_from_slice(b"RIFF");
                wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
                wav.extend_from_slice(b"WAVEfmt ");
                wav.extend_from_slice(&16u32.to_le_bytes());
                wav.extend_from_slice(&1u16.to_le_bytes());
                wav.extend_from_slice(&2u16.to_le_bytes());
                wav.extend_from_slice(&sr.to_le_bytes());
                wav.extend_from_slice(&(sr * 4).to_le_bytes());
                wav.extend_from_slice(&4u16.to_le_bytes());
                wav.extend_from_slice(&16u16.to_le_bytes());
                wav.extend_from_slice(b"data");
                wav.extend_from_slice(&data_bytes.to_le_bytes());
                for &s in &stereo {
                    let pcm = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                    wav.extend_from_slice(&pcm.to_le_bytes());
                }
                sample.bytes = wav;
            }
            sample.clip = Arc::new(AudioClip { samples: stereo, channels: 2, sample_rate: sr });
        }
        if !rename_map.is_empty() {
            for job in &mut plan.jobs {
                if let Some(next) = rename_map.get(&job.filename) {
                    job.filename = next.clone();
                }
            }
            for assignment in &mut plan.assignments {
                if let Some(next) = rename_map.get(&assignment.filename) {
                    assignment.filename = next.clone();
                }
            }
        }
    }
    Ok(staged_samples)
}

pub(crate) fn build_drum_vst_preview_json(plan: &Vst3DrumExportPlan, base_bytes: u64, samples: &[DrumVstProcessedSample]) -> serde_json::Value {
    let mut bounced_bytes = 0u64;
    let mut samples_json = Vec::with_capacity(plan.jobs.len());
    for (idx, sample) in samples.iter().enumerate() {
        let sr = sample.clip.sample_rate.max(8_000);
        let frames = sample.clip.samples.len() / sample.clip.channels.max(1);
        let duration_ms = ((frames as f64 / f64::from(sr)) * 1000.0).round() as u32;
        let peak = sample.clip.samples.iter().copied().filter(|s| s.is_finite()).fold(0.0f32, |acc, s| acc.max(s.abs()));
        let silent = peak < bounce_plan::SILENT_PEAK_THRESHOLD;
        let peak_dbfs = if silent { -120.0 } else { 20.0 * peak.log10() };
        let bytes = sample.bytes.len() as u64;
        bounced_bytes = bounced_bytes.saturating_add(bytes);
        let job = plan.jobs.get(idx);
        samples_json.push(serde_json::json!({
            "filename": sample.name,
            "durationMs": duration_ms,
            "peakDbfs": peak_dbfs,
            "usageCount": job.map_or(1, |j| j.hit_count),
            "silent": silent,
            "bytes": bytes,
            "pitch": job.map_or(36, |j| j.pitch),
            "velocity": job.map_or(100, |j| j.midi_velocity),
        }));
    }
    serde_json::json!({
        "baseBytes": base_bytes,
        "bouncedBytes": bounced_bytes,
        "samples": samples_json,
    })
}

impl Application {
    pub(crate) fn finish_rendered_drum_vst_samples(
        &mut self,
        plan: Vst3DrumExportPlan,
        outputs: Vec<BounceOutput>,
        hit_sources: Vec<DrumVstSource>,
        staged_samples: Vec<DrumVstProcessedSample>,
    ) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String> {
        let mut added_names: Vec<String> = Vec::with_capacity(staged_samples.len());
        let mut additions = Vec::with_capacity(staged_samples.len());
        {
            let d = self.document.as_mut().ok_or("Open a difficulty first.")?;
            for sample in staged_samples {
                if let Err(err) = d.pending.add(&sample.name, &sample.bytes) {
                    for added in &added_names {
                        d.pending.release(added);
                    }
                    return Err(err);
                }
                added_names.push(sample.name.clone());
                additions.push((sample.name, sample.clip));
            }
        }
        self.register_samples(additions, false);

        {
            let doc = self.document.as_mut().expect("open document");
            let composer = &mut doc.composer;
            let mut selected = composer.selected.items().iter().cloned().collect::<Vec<_>>();
            composer.history.begin("Render VST3 drums");
            let _ = composer.history.edit(true, |hits| {
                let mut touched_virtual: HashSet<SampleIdentity> = HashSet::new();
                for assignment in &plan.assignments {
                    let (moment_idx, source_lane, orig_vol) = &hit_sources[assignment.hit_index];
                    let moment_id = dawsu_hitsounding::MomentId(*moment_idx);
                    // A file named after an osu! hitsound is played by its own custom index.
                    let target_lane = dawsu_hitsounding::rules::read_sample_file_name(&assignment.filename)
                        .filter(|_| matches!(source_lane, SampleIdentity::Standard { .. }))
                        .unwrap_or_else(|| SampleIdentity::File(assignment.filename.clone()));
                    if source_lane != &target_lane {
                        let orig_color = hits.hit_color(moment_id, source_lane).map(str::to_owned);
                        hits.remove_hit(moment_id, source_lane);
                        hits.add_hit_with_volume_and_color(moment_id, target_lane.clone(), *orig_vol, orig_color.as_deref());
                        if matches!(source_lane, SampleIdentity::File(name) if name.starts_with(VST_DRUM_LANE_PREFIX)) {
                            touched_virtual.insert(source_lane.clone());
                        }
                        for sel in &mut selected {
                            if sel.moment == *moment_idx && &sel.lane == source_lane {
                                sel.lane = target_lane.clone();
                            }
                        }
                    }
                }
                // Hide virtual VST3 lanes that now have 0 hits inside the same Undo transaction.
                for vlane in touched_virtual {
                    let still_used = hits.moments().iter().any(|m| m.has_hit(&vlane));
                    if !still_used {
                        hits.set_lane_hidden(&vlane, true);
                    }
                }
                Ok::<_, std::convert::Infallible>(())
            });
            composer.history.commit();
            composer.selected.replace(selected);
        }

        self.sync_audio();
        self.status = format!(
            "Staged {} VST3 drum WAV {} and switched {} mapped {} onto lanes (written to mapset on Save).",
            outputs.len(),
            if outputs.len() == 1 { "file" } else { "files" },
            plan.assignments.len(),
            if plan.assignments.len() == 1 { "hit" } else { "hits" },
        );
        let layers = bounce_plan::drum_bounce_layer_summary(&plan);
        if !layers.is_empty() {
            self.status.push_str(&format!(" Files: {layers}."));
        }
        self.bump_view_revision();
        Ok((plan, outputs))
    }

    pub(crate) fn render_drum_vst_to_wavs_formatted<F>(
        &mut self,
        mode: VelocityExportMode,
        format: bounce_plan::BounceAudioFormat,
        normalize: bool,
        render_export: F,
    ) -> Result<(Vst3DrumExportPlan, Vec<BounceOutput>), String>
    where
        F: FnOnce(&mut Vst3Manager, &str, &Vst3DrumExportPlan, &Path) -> Result<Vec<BounceOutput>, String>,
    {
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current operation before rendering drums.".into());
        }
        let (mut plan, hit_sources) = self.plan_drum_vst_render_with_sources(mode)?;
        if plan.jobs.is_empty() {
            return Err("No hits found on mapped VST3 drum lanes.".into());
        }
        let instance_id = self.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let mapset_root = self.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf)).ok_or("Map folder unavailable.")?;
        let staging_dir = self.data_root.join("renders").join(pending::mapset_key(&mapset_root));
        let mut outputs = render_export(&mut self.vst3, &instance_id, &plan, &staging_dir)?;
        let staged_samples = decode_and_process_drum_outputs(&mut outputs, &mut plan, format, normalize, None, None)?;
        self.finish_rendered_drum_vst_samples(plan, outputs, hit_sources, staged_samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drum_view::DrumRowGroups;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_hitsounding::MomentId;
    use dawsu_hitsounding::drums::{DrumMap, DrumRow};
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    struct NullProcessor;
    impl drum_vst::DrumBlockProcessor for NullProcessor {
        fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_audio_instruments::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            left.fill(0.0);
            right.fill(0.0);
            true
        }
    }

    const MAP: &[u8] =
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n";

    fn normal() -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) }
    }

    fn open_map(scratch: &Scratch) -> (Application, PathBuf) {
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(&mapset).unwrap();
        let osu = mapset.join("Map.osu");
        std::fs::write(&osu, MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(osu.clone());
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline, "open job timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
        (app, mapset)
    }

    fn attach_mock(app: &mut Application, routed: HashMap<SampleIdentity, u8>) {
        let (mut handle, _source) =
            drum_vst::DrumVstLiveHandle::new("vst-mock".into(), "Mock Kit".into(), "mock.vst3".into(), None, true, Box::new(NullProcessor));
        handle.set_routed_notes(routed);
        handle.set_cached_note_names(vec![(36, "Kick".into())]);
        app.drum_vst = Some(handle);
    }

    /// Moves both map hits from the hitnormal onto `lane` at volume 73.
    fn hits_on(app: &mut Application, lane: &SampleIdentity) {
        let doc = app.document.as_mut().unwrap();
        doc.composer.apply("Use lane", |hits| {
            for m in [MomentId(0), MomentId(1)] {
                hits.remove_hit(m, &normal());
                hits.add_hit_with_volume(m, lane.clone(), 73);
            }
        });
    }

    fn fake_render(plan: &Vst3DrumExportPlan, dir: &Path) -> Result<Vec<BounceOutput>, String> {
        vst3::execute_vst3_drum_export_with(plan, dir, 44_100, |_events, raw_path, _opts| {
            let mut raw = Vec::new();
            for sample in [0.5_f32, -0.5, 0.25, -0.25] {
                raw.extend_from_slice(&sample.to_le_bytes());
            }
            std::fs::write(raw_path, raw).unwrap();
            Ok(false)
        })
        .map_err(|e| e.to_string())
    }

    fn row(name: &str, lane: Option<&str>, note: Option<u8>) -> DrumRow {
        DrumRow {
            id: name.into(),
            name: name.into(),
            lane: lane.map(str::to_owned),
            slot: None,
            midi_note: note,
            choke_group: None,
            input_note: None,
            midi_channel: None,
            snap_divisor: None,
            muted: false,
        }
    }

    fn kit(rows: Vec<DrumRow>) -> DrumMap {
        DrumMap { id: "kit".into(), name: "Kit".into(), rows, audio: Vec::new() }
    }

    #[test]
    fn hit_names_and_slugs_are_cleaned() {
        assert_eq!(clean_vst_drum_hit_name("vst-drum-024-kick.wav"), "kick");
        assert_eq!(clean_vst_drum_hit_name("vst-drum-snare.ogg"), "snare");
        assert_eq!(clean_vst_drum_hit_name("vst-drum-ride-bell.mp3"), "ride-bell");
        assert_eq!(clean_vst_drum_hit_name("vst-drum-024-"), "024-");
        assert_eq!(clean_vst_drum_hit_name("kick.wav"), "kick.wav");
        assert_eq!(vst_drum_slug("Hi-Hat  (Open)!"), "hi-hat-open");
        assert_eq!(vst_drum_slug("???"), "piece");
        assert!(vst_drum_slug(&"tom ".repeat(30)).len() <= 40);
    }

    #[test]
    fn calls_without_document_or_instrument_fail_cleanly() {
        let scratch = Scratch::new("drum-vst-no-doc");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        assert_eq!(app.saved_drum_map(), (None, None));
        app.set_saved_drum_map(Some("{}".into()), Some(true));
        assert_eq!(app.saved_drum_map(), (None, None));
        app.ensure_vst_kit_lanes(&mut kit(vec![row("Kick", None, Some(36))]), true);
        app.ensure_virtual_lanes_for_existing_rows(&kit(Vec::new()));
        assert!(app.drum_vst_attached_id().is_none());
        assert!(app.drum_vst_plugin_name().is_none());
        assert!(app.cached_drum_vst_note_names().is_empty());
        assert_eq!(app.toggle_drum_vst_lane(0).unwrap_err(), "Open a difficulty first.");
        assert_eq!(app.drum_vst_note_names().unwrap_err(), "Load a Drum VST3 instrument first.");
        assert!(app.open_drum_vst_editor().is_err());
        assert!(app.close_drum_vst_editor().is_err());
        assert!(app.save_drum_vst_session_state().is_err());
        assert!(app.restore_drum_vst_state_b64("AAAA").is_err());
        assert_eq!(app.plan_drum_vst_render(VelocityExportMode::default()).unwrap_err(), "Open a difficulty first.");

        // No instrument: routing and choke updates are no-ops; ON/OFF still saves quietly.
        let rev = app.view_revision;
        app.set_drum_vst_routing(HashMap::from([(normal(), 36)]));
        assert_eq!(app.view_revision, rev);
        app.set_drum_vst_choke_groups(HashMap::from([(42, 1)]));
        app.set_drum_vst_enabled(false);
        app.set_drum_vst_search_dirs(vec![scratch.path("plugins")]);
        assert_eq!(app.drum_vst_search_dirs(), [scratch.path("plugins")]);
        app.set_vst3_always_on_top(true);
        assert!(app.preferences.vst3_always_on_top);
        app.set_main_window_hwnd(0);
        app.on_window_focus_changed(true);
    }

    #[test]
    fn loading_status_text_is_cleared_or_replaced_with_the_error() {
        let scratch = Scratch::new("drum-vst-status");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.status = "Opened map (Loading drum kit…)".into();
        app.clear_drum_vst_loading_status();
        assert_eq!(app.status, "Opened map");
        app.status = "Loading drum kit…".into();
        app.clear_drum_vst_loading_status();
        assert_eq!(app.status, "Difficulty loaded");

        app.status = "Opened map (Loading drum kit…)".into();
        app.set_drum_vst_unavailable_status("boom");
        assert_eq!(app.status, "Opened map (Drum VST3 unavailable: boom)");
        app.status = "Loading drum kit…".into();
        app.set_drum_vst_unavailable_status("boom");
        assert_eq!(app.status, "Difficulty loaded (Drum VST3 unavailable: boom)");
        app.status = "Saved".into();
        app.set_drum_vst_unavailable_status("boom");
        assert_eq!(app.status, "Drum VST3 unavailable: boom");
    }

    #[test]
    fn failed_load_results_keep_restore_session_but_not_explicit_load() {
        let scratch = Scratch::new("drum-vst-job-result");
        let (mut app, _) = open_map(&scratch);
        let saved = project::DrumVstSession { plugin_path: "missing.vst3".into(), plugin_uid: None, enabled: true, state_b64: None };
        let failed = |generation, saved: &project::DrumVstSession| JobResult::DrumVstReady {
            generation,
            saved: saved.clone(),
            note_names: Vec::new(),
            result: Err("no host".into()),
        };

        // Restore (not explicit): the saved session is kept for a retry.
        app.drum_vst_generation = 7;
        app.drum_vst_loading = true;
        app.apply_drum_vst_job_result(failed(7, &saved));
        assert!(!app.drum_vst_loading);
        assert_eq!(app.drum_vst_saved.as_ref().map(|s| s.plugin_path.as_str()), Some("missing.vst3"));
        assert!(app.status.contains("Drum VST3 unavailable: no host"), "{}", app.status);
        assert_eq!(app.async_jobs.drum_vst_load_result, Some(Err("no host".into())));

        // Explicit load: the saved session is left alone.
        app.drum_vst_saved = None;
        app.async_jobs.drum_vst_write_session_on_attach = true;
        app.apply_drum_vst_job_result(failed(7, &saved));
        assert!(app.drum_vst_saved.is_none());
        assert!(!app.async_jobs.drum_vst_write_session_on_attach);

        // A stale generation changes nothing.
        app.async_jobs.drum_vst_load_result = None;
        app.apply_drum_vst_job_result(failed(6, &saved));
        assert!(app.async_jobs.drum_vst_load_result.is_none());

        // The difficulty closed before the job finished.
        app.document = None;
        app.drum_vst_loading = true;
        app.apply_drum_vst_job_result(failed(7, &saved));
        assert!(!app.drum_vst_loading);
        assert_eq!(app.async_jobs.drum_vst_load_result, Some(Err("Difficulty closed before Drum VST3 finished loading.".into())));
    }

    #[test]
    fn cancelled_background_load_reports_cancelled_without_a_plugin_host() {
        let scratch = Scratch::new("drum-vst-spawn-cancel");
        let (mut app, _) = open_map(&scratch);
        let hold = Arc::new(AtomicBool::new(true));
        app.drum_vst_restore_hold = Some(hold.clone());
        let generation = app.spawn_load_drum_vst(PathBuf::from("missing.vst3"), None);
        assert!(app.drum_vst_loading);
        assert!(app.async_jobs.drum_vst_write_session_on_attach);
        // A restore supersedes the explicit load: the first job is cancelled.
        app.spawn_drum_vst_restore(project::DrumVstSession { plugin_path: "missing.vst3".into(), plugin_uid: None, enabled: true, state_b64: None });
        assert_eq!(app.drum_vst_generation, generation.wrapping_add(1));
        app.drum_vst_cancel.store(true, Ordering::Relaxed);
        let result = app.drum_vst_job.take().unwrap().recv_timeout(Duration::from_secs(10)).expect("cancelled job still reports");
        let JobResult::DrumVstReady { generation: got, result: ref r, .. } = result else {
            panic!("expected a drum VST result");
        };
        assert_eq!(got, app.drum_vst_generation);
        assert_eq!(r.as_ref().err().map(String::as_str), Some("cancelled"));
        app.apply_drum_vst_job_result(result);
        assert!(app.drum_vst_saved.is_some(), "a failed restore keeps the session");
        assert!(app.drum_vst.is_none());
    }

    #[test]
    fn mock_instrument_routing_lane_toggles_and_unload() {
        let scratch = Scratch::new("drum-vst-mock-routing");
        let (mut app, _) = open_map(&scratch);
        attach_mock(&mut app, HashMap::new());
        assert_eq!(app.drum_vst_attached_id(), Some("vst-mock"));
        assert_eq!(app.drum_vst_plugin_name(), Some("Mock Kit"));
        assert_eq!(app.cached_drum_vst_note_names(), [(36, "Kick".to_string())]);

        let rev = app.view_revision;
        app.set_drum_vst_routing(HashMap::from([(normal(), 36)]));
        assert!(app.view_revision > rev);
        let rev = app.view_revision;
        app.set_drum_vst_routing(HashMap::from([(normal(), 36)]));
        assert_eq!(app.view_revision, rev, "unchanged routing does not bump the view");
        app.set_drum_vst_choke_groups(HashMap::from([(42, 1), (46, 1)]));
        app.set_drum_vst_enabled(false);
        app.set_drum_vst_enabled(true);

        // Single lane toggles on its own; a merged drum row toggles all members together.
        let lanes = app.document().unwrap().composer.lanes.clone();
        assert!(lanes.len() >= 2);
        assert!(!app.toggle_drum_vst_lane(0).unwrap());
        assert!(app.toggle_drum_vst_lane(0).unwrap());
        app.drum_row_groups = Some(DrumRowGroups { groups: vec![vec![0, 1]], group_of_lane: HashMap::from([(0, 0), (1, 0)]) });
        assert!(!app.toggle_drum_vst_lane(1).unwrap());
        let vst = app.drum_vst.as_ref().unwrap();
        assert!(vst.is_lane_vst_muted(&lanes[0]) && vst.is_lane_vst_muted(&lanes[1]));
        assert!(app.toggle_drum_vst_lane(0).unwrap());
        assert_eq!(app.toggle_drum_vst_lane(lanes.len() + 5).unwrap_err(), "That lane does not exist.");

        // The mock id is not a hosted plugin: host calls fail without panicking.
        assert!(app.drum_vst_note_names().is_err());
        assert!(app.open_drum_vst_editor().is_err());
        assert!(app.close_drum_vst_editor().is_err());
        assert!(app.save_drum_vst_session_state().is_err());
        assert!(app.restore_drum_vst_state_b64("AAAA").is_err());

        let generation = app.drum_vst_generation;
        app.unload_drum_vst();
        assert!(app.drum_vst.is_none());
        assert!(app.drum_vst_saved.is_none());
        assert!(!app.drum_vst_loading);
        assert_eq!(app.drum_vst_generation, generation.wrapping_add(1));
        assert_eq!(app.toggle_drum_vst_lane(0).unwrap_err(), "Load a Drum VST3 instrument first.");
    }

    #[test]
    fn kit_lanes_are_created_deduplicated_and_obsolete_ones_hidden() {
        let scratch = Scratch::new("drum-vst-kit-lanes");
        let (mut app, _) = open_map(&scratch);
        app.set_saved_drum_map(Some("{\"rows\":[]}".into()), Some(true));
        assert_eq!(app.saved_drum_map(), (Some("{\"rows\":[]}"), Some(true)));
        app.set_saved_drum_map(Some("{\"rows\":[]}".into()), Some(true));

        let mut map = kit(vec![
            row("Kick", None, Some(36)),
            row("Kick", None, Some(36)),
            row("Snare", Some("BeatmapFile|vst-drum-038-snare.wav"), Some(38)),
            row("Clap", Some("BeatmapFile|clap.wav"), Some(39)),
            row("Silent", None, None),
        ]);
        app.ensure_vst_kit_lanes(&mut map, false);
        assert!(map.rows[0].lane.is_none(), "nothing is assigned unless asked");

        app.ensure_vst_kit_lanes(&mut map, true);
        assert_eq!(map.rows[0].lane.as_deref(), Some("BeatmapFile|vst-drum-036-kick.wav"));
        assert_eq!(map.rows[1].lane.as_deref(), Some("BeatmapFile|vst-drum-036-kick-2.wav"));
        assert!(map.rows[4].lane.is_none());
        let kick2 = SampleIdentity::File("vst-drum-036-kick-2.wav".into());
        let snare = SampleIdentity::File("vst-drum-038-snare.wav".into());
        {
            let lanes = &app.document().unwrap().composer.lanes;
            assert!(lanes.contains(&kick2) && lanes.contains(&snare));
        }

        // A rebuilt kit without the second kick hides its empty lane.
        let mut smaller = kit(vec![row("Kick", Some("BeatmapFile|vst-drum-036-kick.wav"), Some(36))]);
        app.ensure_vst_kit_lanes(&mut smaller, true);
        let hits = app.document().unwrap().composer.hitsounds();
        assert!(hits.is_lane_hidden(&kick2));
        assert!(!hits.is_lane_hidden(&SampleIdentity::File("vst-drum-036-kick.wav".into())));

        // Reopening a saved map re-registers only virtual BeatmapFile lanes.
        let tom = SampleIdentity::File("vst-drum-045-tom.wav".into());
        app.ensure_virtual_lanes_for_existing_rows(&kit(vec![
            row("Tom", Some("BeatmapFile|vst-drum-045-tom.wav"), Some(45)),
            row("Clap", Some("BeatmapFile|clap.wav"), Some(39)),
            row("Std", Some("Standard|normal"), Some(40)),
            row("None", None, Some(41)),
        ]));
        let lanes = &app.document().unwrap().composer.lanes;
        assert!(lanes.contains(&tom));
        assert!(!lanes.contains(&SampleIdentity::File("clap.wav".into())));
    }

    #[test]
    fn render_preview_and_bake_with_a_stub_renderer() {
        let scratch = Scratch::new("drum-vst-render");
        let (mut app, _) = open_map(&scratch);
        let kick = SampleIdentity::File("vst-drum-036-kick.wav".into());

        // Not routed yet: the plan is empty, the preview reports nothing, the bake refuses.
        attach_mock(&mut app, HashMap::new());
        let empty = app
            .preview_drum_vst_render_with(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::Wav16, false, |_, _, _, _| panic!("nothing to render"))
            .unwrap();
        assert_eq!(empty["samples"].as_array().map(Vec::len), Some(0));
        assert_eq!(
            app.render_drum_vst_to_wavs_with(VelocityExportMode::default(), |_, _, _, _| unreachable!()).unwrap_err(),
            "No hits found on mapped VST3 drum lanes."
        );

        hits_on(&mut app, &kick);
        attach_mock(&mut app, HashMap::from([(kick.clone(), 36)]));
        let plan = app.plan_drum_vst_render(VelocityExportMode::default()).unwrap();
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(plan.assignments.len(), 2);

        // Preview: Ogg + normalise; nothing is staged and the preview folder is removed.
        let preview = app
            .preview_drum_vst_render_with(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::OggVorbis, true, |_, _, plan, dir| {
                fake_render(plan, dir)
            })
            .unwrap();
        let samples = preview["samples"].as_array().unwrap();
        assert_eq!(samples.len(), 1);
        assert!(samples[0]["filename"].as_str().unwrap().ends_with(".ogg"));
        assert_eq!(samples[0]["usageCount"], 2);
        assert!(preview["bouncedBytes"].as_u64().unwrap() > 0);
        assert!(app.document().unwrap().pending.get(samples[0]["filename"].as_str().unwrap()).is_none());
        assert!(!app.data_root.join("renders").join(format!("preview-{}", std::process::id())).exists());

        // A busy app refuses to bake.
        app.busy = true;
        assert!(app.render_drum_vst_to_wavs_with(VelocityExportMode::default(), |_, _, _, _| unreachable!()).is_err());
        app.busy = false;

        // Bake: WAV + normalise, hits switch lanes in one Undo step and the virtual lane hides.
        let before = app.document().unwrap().composer.history.position();
        let (plan, outputs) = app
            .render_drum_vst_to_wavs_formatted(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::Wav16, true, |_, _, plan, dir| {
                fake_render(plan, dir)
            })
            .unwrap();
        assert_eq!(outputs.len(), 1);
        let baked = SampleIdentity::File(plan.jobs[0].filename.clone());
        {
            let doc = app.document().unwrap();
            assert!(doc.pending.get(&plan.jobs[0].filename).is_some());
            assert_eq!(doc.composer.history.position(), before + 1);
            let m0 = doc.composer.hitsounds().moment(MomentId(0));
            assert!(m0.has_hit(&baked) && !m0.has_hit(&kick));
            assert_eq!(m0.hit_volume(&baked), 73);
            assert!(doc.composer.hitsounds().is_lane_hidden(&kick));
        }
        assert!(app.status.starts_with("Staged 1 VST3 drum WAV file and switched 2 mapped hits"));
        assert!(app.document.as_mut().unwrap().composer.history.undo());
        assert!(app.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit(&kick));
    }

    #[test]
    fn processing_rendered_outputs_handles_errors_cancel_and_preview_json() {
        let scratch = Scratch::new("drum-vst-process");
        let mut plan = plan_vst3_drum_export(&[], VelocityExportMode::default());
        // Missing file: the read error is reported.
        let mut missing = vec![BounceOutput { path: scratch.path("gone.wav"), frames: 0, sample_rate: 44_100, peak: 0.0, truncated: false }];
        let err = decode_and_process_drum_outputs(&mut missing, &mut plan, bounce_plan::BounceAudioFormat::Wav16, false, None, None).err().unwrap();
        assert!(err.contains("Reading rendered WAV gone.wav"), "{err}");

        // A cancelled token stops before reading.
        let cancel = bounce_plan::BounceCancelToken::new();
        cancel.cancel();
        let err =
            decode_and_process_drum_outputs(&mut missing, &mut plan, bounce_plan::BounceAudioFormat::Wav16, false, Some(&scratch.path("nodir")), Some(&cancel))
                .err()
                .unwrap();
        assert_eq!(err, "Render cancelled.");

        // Preview JSON falls back to defaults for samples without a plan job and flags silence.
        let silent = DrumVstProcessedSample {
            name: "quiet.wav".into(),
            bytes: vec![0; 10],
            clip: Arc::new(AudioClip { samples: vec![0.0; 88_200], channels: 2, sample_rate: 44_100 }),
        };
        let json = build_drum_vst_preview_json(&plan, 5, &[silent]);
        assert_eq!(json["baseBytes"], 5);
        assert_eq!(json["bouncedBytes"], 10);
        let s = &json["samples"][0];
        assert_eq!(s["durationMs"], 1000);
        assert_eq!(s["silent"], true);
        assert_eq!(s["peakDbfs"], -120.0);
        assert_eq!(s["usageCount"], 1);
        assert_eq!(s["pitch"], 36);
        assert_eq!(s["velocity"], 100);
    }
}

#[cfg(test)]
mod osu_name_tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_hitsounding::MomentId;
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    struct NullProcessor;
    impl drum_vst::DrumBlockProcessor for NullProcessor {
        fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_audio_instruments::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            left.fill(0.0);
            right.fill(0.0);
            true
        }
    }

    const MAP: &[u8] =
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";

    fn lane(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    fn wait(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline, "job timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
    }

    fn open(scratch: &Scratch, map: &Path) -> Application {
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.to_path_buf());
        wait(&mut app);
        app
    }

    /// Opens a copied map whose three notes are Kick (drum-hitnormal, volumes 40 and 90 when
    /// `layered`, else 40 and 40) and Kick + Snare (soft-hitclap), with a mock Drum VST3 routed to both.
    fn kick_and_snare(scratch: &Scratch, layered: bool, existing: &[(&str, &[u8])]) -> (Application, PathBuf) {
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(&mapset).unwrap();
        std::fs::write(mapset.join("Map.osu"), MAP).unwrap();
        for (name, bytes) in existing {
            std::fs::write(mapset.join(name), bytes).unwrap();
        }
        let mut app = open(scratch, &mapset.join("Map.osu"));
        let normal = lane(SampleSet::Normal, Hitsound::Normal, 0);
        let kick = lane(SampleSet::Drum, Hitsound::Normal, 0);
        let snare = lane(SampleSet::Soft, Hitsound::Clap, 0);
        let doc = app.document.as_mut().unwrap();
        doc.composer.apply("Drum rows", |hits| {
            for (m, target, volume) in [(0, &kick, 40), (1, &kick, if layered { 90 } else { 40 }), (2, &kick, 40), (2, &snare, 40)] {
                hits.remove_hit(MomentId(m), &normal);
                hits.add_hit_with_volume(MomentId(m), target.clone(), volume);
            }
        });
        let (mut handle, _source) =
            drum_vst::DrumVstLiveHandle::new("vst-mock".into(), "Mock Kit".into(), "mock.vst3".into(), None, true, Box::new(NullProcessor));
        handle.set_routed_notes(HashMap::from([(kick, 36), (snare, 38)]));
        app.drum_vst = Some(handle);
        (app, mapset)
    }

    fn bounce(app: &mut Application) -> Vst3DrumExportPlan {
        let mode = VelocityExportMode::Tiered { max_interval: 20 };
        let (plan, _) = app
            .render_drum_vst_to_wavs_with(mode, |_, _, plan, dir| {
                vst3::execute_vst3_drum_export_with(plan, dir, 44_100, |_events, raw_path, _opts| {
                    let raw: Vec<u8> = [0.5_f32, -0.5, 0.25, -0.25].iter().flat_map(|s| s.to_le_bytes()).collect();
                    std::fs::write(raw_path, raw).unwrap();
                    Ok(false)
                })
                .map_err(|e| e.to_string())
            })
            .unwrap();
        plan
    }

    fn save(app: &mut Application, backups: PathBuf) {
        app.save_with_backups(backups);
        wait(app);
        if app.save_problem_review() {
            app.answer_save_review(true);
            wait(app);
        }
        assert!(app.error.is_none(), "{:?}", app.error);
    }

    fn assert_on(app: &Application, moment: usize, lane: &SampleIdentity) {
        let hits = app.document().unwrap().composer.hitsounds();
        assert!(hits.moment(MomentId(moment)).has_hit(lane), "moment {moment} is not on {lane:?}");
    }

    #[test]
    fn kick_and_snare_bounce_into_drum_hitnormal_and_soft_hitclap() {
        let scratch = Scratch::new("drum-bounce-osu-names");
        let (mut app, mapset) = kick_and_snare(&scratch, false, &[]);
        let plan = bounce(&mut app);
        let mut files: Vec<&str> = plan.jobs.iter().map(|j| j.filename.as_str()).collect();
        files.sort_unstable();
        assert_eq!(files, ["drum-hitnormal.wav", "soft-hitclap.wav"]);
        assert!(!mapset.join("drum-hitnormal.wav").exists(), "nothing is written before Save");

        let kick_file = lane(SampleSet::Drum, Hitsound::Normal, 1);
        let snare_file = lane(SampleSet::Soft, Hitsound::Clap, 1);
        for (moment, lane) in [(0, &kick_file), (1, &kick_file), (2, &kick_file), (2, &snare_file)] {
            assert_on(&app, moment, lane);
        }
        assert!(app.clip_for_lane(&kick_file).is_some(), "the note plays the bounced file");
        assert!(app.status.contains("Files: soft-hitclap.wav (volume 40), drum-hitnormal.wav (volume 40)."), "{}", app.status);

        save(&mut app, scratch.path("backups"));
        assert!(mapset.join("drum-hitnormal.wav").is_file());
        assert!(
            mapset.join("soft-hitclap.wav").is_file(),
            "{:?}",
            std::fs::read_dir(&mapset).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>()
        );
        // The saved notes point at the files: opened again, they sit on custom index 1.
        let reopened = open(&scratch, &mapset.join("Map.osu"));
        for (moment, lane) in [(0, &kick_file), (1, &kick_file), (2, &kick_file), (2, &snare_file)] {
            assert_on(&reopened, moment, lane);
        }
    }

    #[test]
    fn velocity_layers_take_their_own_index_and_existing_files_are_never_replaced() {
        let scratch = Scratch::new("drum-bounce-osu-layers");
        let existing: &[u8] = b"KNOWN_MAPSET_WAV_BYTES";
        let (mut app, mapset) = kick_and_snare(&scratch, true, &[("drum-hitnormal.wav", existing)]);
        let (_, names) = app.plan_drum_vst_render_with_osu_names(VelocityExportMode::Tiered { max_interval: 20 }).unwrap();
        let first = names.iter().find(|n| n.lane == "drum-hitnormal").unwrap();
        assert_eq!(first.skipped, ["drum-hitnormal.wav"], "the mapset file is passed over");

        bounce(&mut app);
        assert_on(&app, 0, &lane(SampleSet::Drum, Hitsound::Normal, 2));
        assert_on(&app, 1, &lane(SampleSet::Drum, Hitsound::Normal, 3));
        assert!(app.status.contains("drum-hitnormal2.wav (volume 40), drum-hitnormal3.wav (volume 90)"), "{}", app.status);
        save(&mut app, scratch.path("backups"));
        assert_eq!(std::fs::read(mapset.join("drum-hitnormal.wav")).unwrap(), existing);
        assert!(mapset.join("drum-hitnormal2.wav").is_file() && mapset.join("drum-hitnormal3.wav").is_file());
    }
}
