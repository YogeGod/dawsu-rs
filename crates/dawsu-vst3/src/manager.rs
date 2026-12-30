//! Core `Vst3Manager` coordinating plug-in discovery, sidecar `HostSession` lifecycle,
//! native editor windows, MIDI preview notes, and WAV bouncing.

use crate::offline::{run_offline_drum_export, scan_dirs_with_blacklist};
use crate::pick::{PickJob, ScanCacheStore};
use crate::types::{
    BounceCancelToken, BounceOptions, BounceOutput, LoadedPluginSummary, MidiPreviewNote, PluginRole, Vst3DrumExportPlan, Vst3Error, Vst3ScanReport,
};
use crate::warnings::PluginWarningQueue;
use dawsu_audio_instruments::MidiStateTracker;
use dawsu_audio_instruments::bounce::{DEFAULT_TAIL_FADE_MS, trim_and_fade_tail, write_wav_i16};
use dawsu_audio_instruments::host::{HostError, HostSession, MidiEvent, ProcessTransport, Vst3HostConfig};
use dawsu_audio_instruments::scanner::{Vst3Blacklist, Vst3PluginInfo, default_vst3_dirs};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct LoadedInstance {
    id: String,
    role: PluginRole,
    plugin_path: PathBuf,
    plugin_uid: Option<String>,
    editor_open: bool,
    last_preview_note: Option<MidiPreviewNote>,
    session: HostSession<ProcessTransport>,
}

impl LoadedInstance {
    fn summary(&mut self) -> LoadedPluginSummary {
        let alive = !self.session.is_crashed();
        LoadedPluginSummary {
            id: self.id.clone(),
            name: self.session.plugin_name().to_string(),
            path: self.plugin_path.clone(),
            uid: self.plugin_uid.clone(),
            role: self.role,
            editor_open: self.editor_open && alive,
            alive,
            last_preview_note: self.last_preview_note,
        }
    }
}

/// Manages VST3 plug-in discovery, isolated sidecar sessions, preview notes, and WAV bouncing.
pub struct Vst3Manager {
    host_executable: Option<PathBuf>,
    pub(crate) search_dirs: Vec<PathBuf>,
    blacklist_path: Option<PathBuf>,
    blacklist: Vst3Blacklist,
    pub(crate) scanned_plugins: Vec<Vst3PluginInfo>,
    pub(crate) scan_cache: ScanCacheStore,
    pub(crate) pick: PickJob,
    instances: BTreeMap<String, LoadedInstance>,
    next_instance_id: u64,
    next_shm_seq: u64,
    always_on_top: bool,
    warnings: Arc<PluginWarningQueue>,
}

impl Default for Vst3Manager {
    fn default() -> Self {
        Self::new()
    }
}

impl Vst3Manager {
    /// Creates a manager configured with the platform's default VST3 search folders.
    pub fn new() -> Self {
        Self::with_search_dirs(default_vst3_dirs())
    }

    pub fn with_search_dirs(dirs: Vec<PathBuf>) -> Self {
        Self {
            host_executable: None,
            search_dirs: dirs,
            blacklist_path: None,
            blacklist: Vst3Blacklist::default(),
            scanned_plugins: Vec::new(),
            scan_cache: Default::default(),
            pick: Default::default(),
            instances: BTreeMap::new(),
            next_instance_id: 1,
            next_shm_seq: 1,
            always_on_top: false,
            warnings: Arc::new(PluginWarningQueue::new()),
        }
    }

    /// Instance-owned plug-in warning queue shared with worker threads.
    pub fn warnings(&self) -> &Arc<PluginWarningQueue> {
        &self.warnings
    }

    /// Overrides the path to the `dawsu-vst3-host` sidecar executable.
    pub fn with_host_executable(mut self, path: impl Into<PathBuf>) -> Self {
        self.host_executable = Some(path.into());
        self
    }

    /// Configures and loads a persistent `vst3-blacklist.json` path.
    pub fn with_blacklist_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.set_blacklist_path(path.into());
        self
    }

    /// Initializes the always-on-top preference before any editor opens.
    pub fn with_always_on_top(mut self, enabled: bool) -> Self {
        self.always_on_top = enabled;
        self
    }

    pub fn always_on_top(&self) -> bool {
        self.always_on_top
    }

    /// Updates the persistent blacklist path and reloads its entries, and lists the plug-ins
    /// cached in `vst3-scan-cache.json` beside it.
    pub fn set_blacklist_path(&mut self, path: PathBuf) {
        self.blacklist = Vst3Blacklist::load(&path);
        self.load_scan_cache(path.parent());
        self.blacklist_path = Some(path);
    }

    fn save_blacklist(&self) {
        if let Some(path) = &self.blacklist_path {
            let _ = self.blacklist.save(path);
        }
    }

    pub fn blacklist_snapshot(&self, reset: bool) -> (Vst3Blacklist, bool) {
        if reset { (Vst3Blacklist::default(), true) } else { (self.blacklist.clone(), false) }
    }

    pub fn apply_scan_result(&mut self, report: &Vst3ScanReport, blacklist: Vst3Blacklist, blacklist_dirty: bool) {
        self.blacklist = blacklist;
        if blacklist_dirty {
            self.save_blacklist();
        }
        self.merge_full_scan(report);
    }

    pub fn search_dirs(&self) -> &[PathBuf] {
        &self.search_dirs
    }

    pub fn set_search_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.search_dirs = dirs;
    }

    /// Returns the resolved sidecar executable path, or [`Vst3Error::SidecarNotBuilt`] if
    /// the sidecar binary is not present on disk yet.
    pub fn host_executable(&self) -> Result<PathBuf, Vst3Error> {
        let mut searched = Vec::new();
        if let Some(explicit) = &self.host_executable {
            if explicit.is_file() {
                return Ok(explicit.clone());
            }
            searched.push(explicit.clone());
            return Err(Vst3Error::SidecarNotBuilt { searched });
        }

        if let Some(env_path) = std::env::var_os("DAWSU_VST3_HOST") {
            let candidate = PathBuf::from(env_path);
            if candidate.is_file() {
                return Ok(candidate);
            }
            searched.push(candidate);
        }

        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            for name in sidecar_binary_names() {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Ok(candidate);
                }
                searched.push(candidate);
            }
        }

        Err(Vst3Error::SidecarNotBuilt { searched })
    }

    /// Whether the `dawsu-vst3-host` sidecar executable is available on disk.
    pub fn is_sidecar_available(&self) -> bool {
        self.host_executable().is_ok()
    }

    /// Scans the manager's configured VST3 search directories.
    pub fn scan_plugins(&mut self) -> Result<Vst3ScanReport, Vst3Error> {
        let dirs = self.search_dirs.clone();
        self.scan_in_dirs(&dirs)
    }

    /// Discovers `.vst3` bundles/files in `dirs`, using verified `moduleinfo.json` pre-scans
    /// where a matching inner platform binary exists, skipping known blacklisted binaries, and
    /// querying unknown plug-ins via the sidecar.
    pub fn scan_in_dirs(&mut self, dirs: &[PathBuf]) -> Result<Vst3ScanReport, Vst3Error> {
        let host_exe_res = self.host_executable();
        let (report, blacklist, blacklist_dirty) = scan_dirs_with_blacklist(host_exe_res, dirs, self.blacklist.clone())?;
        self.apply_scan_result(&report, blacklist, blacklist_dirty);
        Ok(report)
    }

    /// Returns the plug-ins cached from the most recent scan.
    pub fn scanned_plugins(&self) -> &[Vst3PluginInfo] {
        &self.scanned_plugins
    }

    /// Loads a VST3 instrument in a dedicated sidecar process at `sample_rate_hz`.
    pub fn load_instrument_at_rate(
        &mut self,
        plugin_path: impl Into<PathBuf>,
        plugin_uid: Option<String>,
        sample_rate_hz: u32,
    ) -> Result<LoadedPluginSummary, Vst3Error> {
        self.load_plugin_at_rate(plugin_path, plugin_uid, PluginRole::Instrument, false, sample_rate_hz)
    }

    /// Loads a VST3 audio effect in a dedicated sidecar process at `sample_rate_hz`.
    pub fn load_effect_at_rate(
        &mut self,
        plugin_path: impl Into<PathBuf>,
        plugin_uid: Option<String>,
        sample_rate_hz: u32,
    ) -> Result<LoadedPluginSummary, Vst3Error> {
        self.load_plugin_at_rate(plugin_path, plugin_uid, PluginRole::Effect, false, sample_rate_hz)
    }

    /// Allocates a unique shared-memory channel name for spawning a sidecar off-thread.
    pub fn next_shm_name(&mut self) -> String {
        let seq = self.next_shm_seq;
        self.next_shm_seq += 1;
        format!("dawsu_vst3_{}_{}", std::process::id(), seq)
    }

    /// Attaches a pre-spawned sidecar [`HostSession`] into this manager as a loaded instance.
    pub fn insert_loaded_session(
        &mut self,
        plugin_path: impl Into<PathBuf>,
        plugin_uid: Option<String>,
        role: PluginRole,
        session: HostSession<ProcessTransport>,
    ) -> LoadedPluginSummary {
        let id_num = self.next_instance_id;
        self.next_instance_id += 1;
        let id = format!("vst3-{id_num}");
        let mut instance =
            LoadedInstance { id: id.clone(), role, plugin_path: plugin_path.into(), plugin_uid, editor_open: false, last_preview_note: None, session };
        let summary = instance.summary();
        self.instances.insert(id, instance);
        summary
    }

    pub fn load_plugin_at_rate(
        &mut self,
        plugin_path: impl Into<PathBuf>,
        plugin_uid: Option<String>,
        role: PluginRole,
        offline: bool,
        sample_rate_hz: u32,
    ) -> Result<LoadedPluginSummary, Vst3Error> {
        let host_executable = self.host_executable()?;
        let plugin_path = plugin_path.into();
        let pid = std::process::id();
        let config = Vst3HostConfig {
            host_executable,
            shm_name: self.next_shm_name(),
            parent_pid: pid,
            plugin_path: plugin_path.clone(),
            plugin_uid: plugin_uid.clone(),
            offline,
            sample_rate_hz: if sample_rate_hz > 0 { sample_rate_hz } else { 44_100 },
        };
        let session = HostSession::spawn(&config)?;
        Ok(self.insert_loaded_session(plugin_path, plugin_uid, role, session))
    }

    /// Shuts down and removes a loaded VST3 plug-in instance.
    pub fn unload_plugin(&mut self, instance_id: &str) -> Result<(), Vst3Error> {
        let mut instance = self.instances.remove(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        if !instance.session.is_crashed() {
            let _ = instance.session.quit();
        }
        Ok(())
    }

    /// Opens the plug-in's native VST3 editor window via the sidecar.
    pub fn open_editor(&mut self, instance_id: &str) -> Result<(), Vst3Error> {
        let top = self.always_on_top;
        let instance = self.instances.get_mut(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        if let Err(err @ HostError::Crashed(_)) = instance.session.set_topmost(top) {
            return Err(err.into());
        }
        instance.session.show()?;
        instance.editor_open = true;
        Ok(())
    }

    /// Retained as a no-op: cross-process Win32 owner attachment (`GWLP_HWNDPARENT`) links input
    /// queues and deadlocks synchronous editor commands, so `OWNER` is never sent to the sidecar.
    pub fn set_owner_hwnd(&mut self, _hwnd: u64) {}

    pub fn set_always_on_top(&mut self, enabled: bool) {
        self.always_on_top = enabled;
        for inst in self.instances.values_mut() {
            if !inst.session.is_crashed() {
                let _ = inst.session.set_topmost(enabled);
            }
        }
    }

    pub fn on_app_focus_changed(&mut self, focused: bool) {
        if !focused && !self.always_on_top {
            for inst in self.instances.values_mut() {
                if inst.editor_open && !inst.session.is_crashed() {
                    let _ = inst.session.lower_editor();
                }
            }
        }
    }

    /// Hides the plug-in's native VST3 editor window via the sidecar.
    pub fn close_editor(&mut self, instance_id: &str) -> Result<(), Vst3Error> {
        let instance = self.instances.get_mut(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        instance.session.hide()?;
        instance.editor_open = false;
        Ok(())
    }

    /// Sets soft bypass on a loaded VST3 plug-in instance.
    pub fn set_plugin_bypass(&mut self, instance_id: &str, bypassed: bool) -> Result<(), Vst3Error> {
        let instance = self.instances.get_mut(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        instance.session.set_bypass(bypassed)?;
        Ok(())
    }

    /// Reads the base64-encoded preset/component state from a loaded plug-in.
    pub fn get_plugin_state(&mut self, instance_id: &str) -> Result<String, Vst3Error> {
        let instance = self.instances.get_mut(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        Ok(instance.session.get_state()?)
    }

    /// Restores a base64-encoded preset/component state on a loaded plug-in.
    pub fn set_plugin_state(&mut self, instance_id: &str, base64_state: &str) -> Result<(), Vst3Error> {
        let instance = self.instances.get_mut(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        instance.session.set_state(base64_state)?;
        Ok(())
    }

    /// Queries pitched note names (`NOTENAMES`) from a loaded VST3 instrument.
    pub fn note_names(&mut self, instance_id: &str) -> Result<Vec<(u8, String)>, Vst3Error> {
        let instance = self.instances.get_mut(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        Ok(instance.session.note_names()?)
    }

    /// Takes the shared-memory audio channel from a loaded live VST3 instance so it can be
    /// attached to the audio output thread.
    pub fn take_shm(&mut self, instance_id: &str) -> Result<Option<dawsu_audio_instruments::ShmChannel>, Vst3Error> {
        let instance = self.instances.get_mut(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        Ok(instance.session.take_shm())
    }

    /// Returns `(plugin_path, plugin_uid)` for a loaded instance.
    pub fn instance_info(&self, instance_id: &str) -> Option<(PathBuf, Option<String>)> {
        self.instances.get(instance_id).map(|inst| (inst.plugin_path.clone(), inst.plugin_uid.clone()))
    }

    /// Returns `Some(editor_open)` when `instance_id` is currently loaded, or `None`.
    pub fn instance_editor_open(&self, instance_id: &str) -> Option<bool> {
        self.instances.get(instance_id).map(|inst| inst.editor_open)
    }

    /// Records a MIDI preview note for a loaded VST3 instance after verifying it is alive.
    pub fn send_preview_note(&mut self, instance_id: &str, note: MidiPreviewNote) -> Result<(), Vst3Error> {
        let instance = self.instances.get_mut(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        if instance.session.is_crashed() {
            return Err(Vst3Error::Host(HostError::Crashed("VST3 plug-in host is no longer running".to_string())));
        }
        instance.last_preview_note = Some(note.clamped());
        Ok(())
    }

    /// Converts a [`MidiPreviewNote`] into a Note On / Note Off [`MidiEvent`] pair for rendering.
    pub fn preview_note_to_midi_events(note: MidiPreviewNote, sample_rate: u32) -> [MidiEvent; 2] {
        let clamped = note.clamped();
        let rate = u64::from(sample_rate.max(1));
        let off_frame = (u64::from(clamped.duration_ms) * rate / 1000).max(1);
        [
            MidiEvent { frame: 0, status: 0x90 | clamped.channel, data1: clamped.note, data2: clamped.velocity },
            MidiEvent { frame: off_frame, status: 0x80 | clamped.channel, data1: clamped.note, data2: 0 },
        ]
    }

    /// Closes any unclosed `NoteOn` or held sustain pedal events after the final MIDI event
    /// so offline bounce tails never hang when `NoteOff` was omitted.
    pub fn ensure_closed_midi_events(events: &mut Vec<MidiEvent>) {
        if events.is_empty() {
            return;
        }
        let mut tracker = MidiStateTracker::new();
        let mut max_frame = 0u64;
        for ev in events.iter() {
            max_frame = max_frame.max(ev.frame);
            tracker.track_event(ev.status, ev.data1, ev.data2);
        }
        let has_open_pedal = (0..16u8).any(|ch| tracker.is_sustain_held(ch));
        if tracker.active_note_count() == 0 && !has_open_pedal {
            return;
        }
        let close_frame = max_frame.saturating_add(1);
        let mut closing = Vec::new();
        tracker.flush_all_notes(0, &mut closing, usize::MAX);
        for ev in closing {
            if (ev.status & 0xF0) == 0xB0 && (ev.data1 == 120 || ev.data1 == 123) {
                continue;
            }
            events.push(MidiEvent { frame: close_frame, status: ev.status, data1: ev.data1, data2: ev.data2 });
        }
    }

    /// Executes a [`Vst3DrumExportPlan`] by bouncing every [`crate::Vst3BounceJob`] through an isolated
    /// `--offline` VST3 host into `out_dir/<filename>` as a valid stereo WAV file, with explicit
    /// `-60 dBFS` `auto_trim` control and cooperative cancellation.
    pub fn execute_vst3_drum_export_with_options(
        &mut self,
        instance_id: &str,
        plan: &Vst3DrumExportPlan,
        out_dir: impl AsRef<Path>,
        sample_rate: u32,
        auto_trim: bool,
        cancel: Option<&BounceCancelToken>,
    ) -> Result<Vec<BounceOutput>, Vst3Error> {
        let host_executable = self.host_executable()?;
        let (plugin_path, plugin_uid) = self.instance_info(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        let warnings = Arc::clone(&self.warnings);
        let state_b64 = warnings.state_or_warn(self.get_plugin_state(instance_id), &plugin_path);
        let shm_name = self.next_shm_name();
        run_offline_drum_export(
            host_executable,
            shm_name,
            plugin_path,
            plugin_uid,
            state_b64,
            plan,
            out_dir.as_ref(),
            sample_rate,
            auto_trim,
            cancel,
            &warnings,
        )
    }

    /// Bounces interleaved stereo `f32` audio directly to a 16-bit WAV file using `bounce.rs`.
    pub fn bounce_audio_to_wav(interleaved_stereo: &[f32], out_path: impl AsRef<Path>, options: &BounceOptions) -> Result<BounceOutput, Vst3Error> {
        let path = out_path.as_ref().to_path_buf();
        let threshold = options.silence_threshold.max(0.0);
        let trimmed = trim_and_fade_tail(interleaved_stereo, threshold, options.sample_rate, DEFAULT_TAIL_FADE_MS);
        let peak = trimmed.iter().copied().filter(|s| s.is_finite()).fold(0.0_f32, |acc, s| acc.max(s.abs()));

        let frames = write_wav_i16(&path, &trimmed, options.sample_rate, None).map_err(|err| Vst3Error::Bounce(err.to_string()))?;

        Ok(BounceOutput { path, frames, sample_rate: options.sample_rate, peak, truncated: false })
    }

    /// Lists all currently loaded VST3 plug-in instances and their live status.
    pub fn list_loaded(&mut self) -> Vec<LoadedPluginSummary> {
        self.instances.values_mut().map(LoadedInstance::summary).collect()
    }
}

fn sidecar_binary_names() -> &'static [&'static str] {
    #[cfg(target_os = "windows")]
    {
        &["dawsu-vst3-host.exe", "dawsu_vst3_host.exe"]
    }
    #[cfg(not(target_os = "windows"))]
    {
        &["dawsu-vst3-host", "dawsu_vst3_host"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{VelocityExportMode, Vst3DrumHit, plan_vst3_drum_export};
    use dawsu_test_support::{Scratch, moduleinfo_bundle};
    use std::fs;

    #[test]
    fn scan_empty_and_missing_paths_succeeds_without_sidecar() {
        let scratch = Scratch::new("vst3-mgr-empty");
        let empty_dir = scratch.dir().to_path_buf();
        let missing_dir = empty_dir.join("does-not-exist");
        let missing_sidecar = empty_dir.join("dawsu-vst3-host.exe");

        let mut manager = Vst3Manager::with_search_dirs(vec![missing_dir, empty_dir]).with_host_executable(&missing_sidecar);

        assert!(!manager.is_sidecar_available());
        let report = manager.scan_plugins().unwrap();

        assert!(report.discovered_paths.is_empty());
        assert!(report.plugins.is_empty());
        assert!(report.skipped.is_empty());
        assert!(!report.sidecar_available);
        assert!(manager.scanned_plugins().is_empty());
    }

    #[test]
    fn graceful_missing_sidecar_error_on_scan_and_load() {
        let scratch = Scratch::new("vst3-mgr-missing-sidecar");
        let plugin_path = scratch.path("Vital.vst3");
        fs::write(&plugin_path, b"placeholder").unwrap();
        let missing_sidecar = scratch.path("dawsu-vst3-host.exe");

        let mut manager = Vst3Manager::with_search_dirs(vec![scratch.dir().to_path_buf()]).with_host_executable(&missing_sidecar);

        let scan_err = manager.scan_plugins().unwrap_err();
        assert!(
            matches!(scan_err, Vst3Error::SidecarNotBuilt { ref searched } if searched == std::slice::from_ref(&missing_sidecar)),
            "unexpected scan error: {scan_err:?}"
        );
        assert!(scan_err.to_string().contains("not built yet"));

        let load_inst_err = manager.load_instrument_at_rate(&plugin_path, None, 44_100).unwrap_err();
        assert!(matches!(load_inst_err, Vst3Error::SidecarNotBuilt { .. }));

        let load_fx_err = manager.load_effect_at_rate(&plugin_path, None, 44_100).unwrap_err();
        assert!(matches!(load_fx_err, Vst3Error::SidecarNotBuilt { .. }));
    }

    #[test]
    fn state_listing_and_missing_instance_errors() {
        let mut manager = Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(PathBuf::from("nonexistent-dawsu-vst3-host"));

        assert!(manager.list_loaded().is_empty());
        assert!(manager.scanned_plugins().is_empty());

        assert!(matches!(
            manager.open_editor("vst3-99"),
            Err(Vst3Error::PluginNotFound(id)) if id == "vst3-99"
        ));
        assert!(matches!(manager.close_editor("vst3-99"), Err(Vst3Error::PluginNotFound(_))));
        assert!(matches!(manager.unload_plugin("vst3-99"), Err(Vst3Error::PluginNotFound(_))));
        assert!(matches!(manager.get_plugin_state("vst3-99"), Err(Vst3Error::PluginNotFound(_))));
        assert!(matches!(
            manager.send_preview_note("vst3-99", MidiPreviewNote { channel: 0, note: 60, velocity: 100, duration_ms: 250 }),
            Err(Vst3Error::PluginNotFound(_))
        ));
    }

    #[test]
    fn preview_note_converts_to_clamped_midi_events() {
        let events = Vst3Manager::preview_note_to_midi_events(MidiPreviewNote { channel: 20, note: 200, velocity: 127, duration_ms: 500 }, 48_000);
        assert_eq!(events[0], MidiEvent { frame: 0, status: 0x9F, data1: 127, data2: 127 });
        assert_eq!(events[1], MidiEvent { frame: 24_000, status: 0x8F, data1: 127, data2: 0 });
    }

    #[test]
    fn bounce_audio_to_wav_writes_trimmed_pcm16() {
        let scratch = Scratch::new("vst3-mgr-bounce");
        let stereo = [0.5_f32, -0.5, 0.25, -0.25, 0.0, 0.0];
        for sample_rate in [48_000, 44_100] {
            let path = scratch.path(&format!("hit_{sample_rate}.wav"));
            let options = BounceOptions { sample_rate, silence_threshold: 0.001, ..BounceOptions::default() };
            let out = Vst3Manager::bounce_audio_to_wav(&stereo, &path, &options).unwrap();
            assert_eq!(out.frames, 2);
            assert_eq!(out.sample_rate, sample_rate);
            assert!((out.peak - 0.5).abs() < 1e-6);
            assert!(!out.truncated);
            assert_eq!(fs::read(&path).unwrap()[24..28], sample_rate.to_le_bytes(), "the rate in the file");
        }
    }

    #[test]
    fn execute_vst3_drum_export_reports_sidecar_not_built_gracefully() {
        let scratch = Scratch::new("vst3-mgr-drum-export-no-sidecar");
        let missing_sidecar = scratch.path("dawsu-vst3-host.exe");
        let mut manager = Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(&missing_sidecar);

        let hits = vec![Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 85, name: "Kick".into() }];
        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
        let err = manager.execute_vst3_drum_export_with_options("vst3-1", &plan, scratch.dir(), 48_000, true, None).unwrap_err();
        assert!(matches!(err, Vst3Error::SidecarNotBuilt { .. }));
    }

    #[test]
    fn ensure_closed_midi_events_closes_dangling_notes_and_keeps_closed_pairs() {
        let mut closed = Vst3Manager::preview_note_to_midi_events(MidiPreviewNote { channel: 0, note: 60, velocity: 100, duration_ms: 100 }, 48_000).to_vec();
        Vst3Manager::ensure_closed_midi_events(&mut closed);
        assert_eq!(closed.len(), 2);

        let mut dangling = vec![MidiEvent { frame: 10, status: 0x92, data1: 64, data2: 110 }, MidiEvent { frame: 20, status: 0xB2, data1: 64, data2: 127 }];
        Vst3Manager::ensure_closed_midi_events(&mut dangling);
        assert!(dangling.iter().any(|e| e.frame == 21 && e.status == 0xB2 && e.data1 == 64 && e.data2 == 0));
        assert!(dangling.iter().any(|e| e.frame == 21 && e.status == 0x82 && e.data1 == 64));
    }

    #[test]
    fn moduleinfo_fast_scan_and_blacklist_retry_work_without_sidecar() {
        let scratch = Scratch::new("vst3-mgr-moduleinfo-blacklist");
        let root = scratch.dir().to_path_buf();
        let missing_sidecar = root.join("dawsu-vst3-host.exe");
        let blacklist_file = root.join("vst3-blacklist.json");

        let good = moduleinfo_bundle(&root, "GoodSynth");

        let wrong_arch = root.join("WrongArch.vst3");
        fs::create_dir_all(wrong_arch.join("Contents").join("Resources")).unwrap();
        fs::write(
            wrong_arch.join("Contents").join("Resources").join("moduleinfo.json"),
            serde_json::json!({
                "Factory Info": { "Vendor": "Other" },
                "Classes": [{
                    "CID": "11111111111111111111111111111111",
                    "Category": "Audio Module Class",
                    "Name": "WrongArch",
                    "Sub Categories": ["Fx"]
                }]
            })
            .to_string(),
        )
        .unwrap();

        let mut manager = Vst3Manager::with_search_dirs(vec![root.clone()]).with_host_executable(&missing_sidecar).with_blacklist_path(&blacklist_file);

        let report = manager.scan_plugins().unwrap();
        assert_eq!(report.plugins.len(), 1);
        assert_eq!(report.plugins[0].name, "GoodSynth");
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(report.skipped[0].path, wrong_arch);
        assert!(report.blocked.is_empty());

        let mut bl = Vst3Blacklist::load(&blacklist_file);
        bl.record_failure(&good, "Previous crash".to_string());
        bl.save(&blacklist_file).unwrap();

        let mut reloaded = Vst3Manager::with_search_dirs(vec![root.clone()]).with_host_executable(&missing_sidecar).with_blacklist_path(&blacklist_file);
        let blocked_report = reloaded.scan_plugins().unwrap();
        assert!(blocked_report.plugins.is_empty());
        assert_eq!(blocked_report.blocked.len(), 1);
        assert_eq!(blocked_report.blocked[0].path, good);

        // Retry blocked plug-ins, as the scan in the background does it.
        let (blacklist, reset) = reloaded.blacklist_snapshot(true);
        let (retried, blacklist, changed) = scan_dirs_with_blacklist(reloaded.host_executable(), &[root], blacklist).unwrap();
        reloaded.apply_scan_result(&retried, blacklist, reset || changed);
        assert_eq!(retried.plugins.len(), 1);
        assert!(retried.blocked.is_empty());
        assert!(Vst3Blacklist::load(&blacklist_file).entries.is_empty());
    }

    #[test]
    fn open_editor_never_sends_owner_and_preserves_topmost_crash_error() {
        let scratch = Scratch::new("vst3-mgr-open-editor-no-owner");
        let root = scratch.dir().to_path_buf();

        #[cfg(windows)]
        let (ok_host, crash_host) = {
            // Let cmd itself answer READY. Starting a PowerShell child can exhaust the host
            // timeout on CI and leave that child holding the pipe after cmd is killed.
            let ok_script = root.join("fake_ok.cmd");
            let ok_body = "@echo off\r\n\
                echo READY\tFakePlug\t4\r\n\
                :next\r\n\
                set \"line=\"\r\n\
                set /p line=\r\n\
                rem The previous command's newline can arrive in a separate write.\r\n\
                if not defined line set /p line=\r\n\
                if not defined line exit /b 1\r\n\
                >>\"%~dp0commands.log\" echo %line%\r\n\
                for /f \"tokens=1,2 delims=\t\" %%i in (\"%line%\") do (\r\n\
                    if \"%%j\"==\"QUIT\" exit /b 0\r\n\
                    echo %%i\tOK\r\n\
                )\r\n\
                goto next\r\n";
            fs::write(&ok_script, ok_body).unwrap();

            let crash_script = root.join("fake_crash_topmost.cmd");
            let crash_body = "@echo off\r\necho READY\tCrashPlug\t4\r\nset /p line=\r\nexit /b 1\r\n";
            fs::write(&crash_script, crash_body).unwrap();
            (ok_script, crash_script)
        };
        #[cfg(unix)]
        let (ok_host, crash_host) = {
            use std::os::unix::fs::PermissionsExt;
            let ok_script = root.join("fake_ok.sh");
            let ok_body = "#!/bin/sh\n\
                printf 'READY\\tFakePlug\\t4\\n'\n\
                while IFS= read -r line; do\n\
                    printf '%s\\n' \"$line\" >> \"$(dirname \"$0\")/commands.log\"\n\
                    id=\"${line%%\t*}\"\n\
                    cmd=\"${line#*\t}\"\n\
                    [ \"$cmd\" = \"QUIT\" ] && break\n\
                    printf '%s\\tOK\\n' \"$id\"\n\
                done\n";
            fs::write(&ok_script, ok_body).unwrap();
            fs::set_permissions(&ok_script, fs::Permissions::from_mode(0o755)).unwrap();

            let crash_script = root.join("fake_crash_topmost.sh");
            let crash_body = "#!/bin/sh\n\
                printf 'READY\\tCrashPlug\\t4\\n'\n\
                IFS= read -r _\n\
                exit 1\n";
            fs::write(&crash_script, crash_body).unwrap();
            fs::set_permissions(&crash_script, fs::Permissions::from_mode(0o755)).unwrap();
            (ok_script, crash_script)
        };

        let make_session = |exe: PathBuf| {
            let cfg = Vst3HostConfig {
                host_executable: exe,
                shm_name: "dawsu_test_unused".into(),
                parent_pid: std::process::id(),
                plugin_path: root.join("Fake.vst3"),
                plugin_uid: None,
                offline: false,
                sample_rate_hz: 44_100,
            };
            let transport = ProcessTransport::spawn(&cfg).unwrap();
            HostSession::from_transport(transport).unwrap()
        };

        let mut manager = Vst3Manager::with_search_dirs(Vec::new());
        manager.set_owner_hwnd(0x1234);
        let ok_loaded = manager.insert_loaded_session("Fake.vst3", None, PluginRole::Instrument, make_session(ok_host));
        manager.set_owner_hwnd(0x5678);
        manager.open_editor(&ok_loaded.id).unwrap();
        let log = fs::read_to_string(root.join("commands.log")).unwrap();
        let sent: Vec<&str> = log.lines().collect();
        assert_eq!(sent, vec!["1\tTOPMOST\t0", "2\tSHOW"], "Vst3Manager must not send OWNER to the sidecar");
        let _ = manager.unload_plugin(&ok_loaded.id);

        let crash_loaded = manager.insert_loaded_session("Crash.vst3", None, PluginRole::Instrument, make_session(crash_host));
        let err = manager.open_editor(&crash_loaded.id).unwrap_err();
        assert!(
            matches!(err, Vst3Error::Host(HostError::Crashed(ref msg)) if msg.contains("closed stdout before replying")),
            "expected TOPMOST crash cause to surface directly, got {err:?}"
        );
        let _ = manager.unload_plugin(&crash_loaded.id);
    }
}
