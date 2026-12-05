//! Application-level VST3 plug-in manager wrapping `dawsu-audio-instruments`.
//!
//! Coordinates plug-in discovery, isolated sidecar `HostSession` lifecycle
//! (instrument/effect loading, native editor windows, MIDI preview notes),
//! and WAV bouncing with graceful fallback when the `dawsu-vst3-host` sidecar
//! binary has not been built yet.

pub(crate) mod plugin_warnings;
use dawsu_audio_instruments::bounce::{
    DEFAULT_TAIL_FADE_MS, trim_and_fade_tail, write_wav_f32, write_wav_i16,
};
use dawsu_audio_instruments::MidiStateTracker;
use dawsu_audio_instruments::host::{
    HostError, HostSession, MidiEvent, ProcessTransport, RenderRequest, Vst3HostConfig,
};
pub use dawsu_audio_instruments::scanner::{
    BlacklistEntry, InstalledVst3, ScanError, Vst3Blacklist, Vst3PluginInfo, default_vst3_dirs,
    discover_vst3_paths_in, list_installed_vst3, list_installed_vst3_in, resolve_vst3_binary,
    scan_plugin, try_scan_moduleinfo, uids_equivalent,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

/// Whether a loaded VST3 instance acts as a MIDI instrument or an audio effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginRole {
    Instrument,
    Effect,
}

/// A short preview note sent to a loaded VST3 instrument (e.g. clicking a pad or key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiPreviewNote {
    pub channel: u8,
    pub note: u8,
    pub velocity: u8,
    pub duration_ms: u32,
}

impl MidiPreviewNote {
    /// Clamps channel (`0..=15`), note (`0..=127`), and velocity (`0..=127`) to valid MIDI ranges.
    pub fn clamped(self) -> Self {
        Self {
            channel: self.channel.min(15),
            note: self.note.min(127),
            velocity: self.velocity.min(127),
            duration_ms: self.duration_ms.max(1),
        }
    }
}

/// Snapshot of a loaded VST3 plug-in instance for UI and session state reporting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedPluginSummary {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub uid: Option<String>,
    pub role: PluginRole,
    pub editor_open: bool,
    pub alive: bool,
    pub last_preview_note: Option<MidiPreviewNote>,
}

/// Non-fatal per-file failure encountered while scanning a VST3 folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanSkip {
    pub path: PathBuf,
    pub reason: String,
}

/// Result of scanning one or more VST3 directories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vst3ScanReport {
    pub discovered_paths: Vec<PathBuf>,
    pub plugins: Vec<Vst3PluginInfo>,
    pub skipped: Vec<ScanSkip>,
    #[serde(default)]
    pub blocked: Vec<ScanSkip>,
    pub sidecar_available: bool,
}

/// Output sample encoding when bouncing audio to WAV.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BounceFormat {
    #[default]
    Pcm16,
    Float32,
}

fn default_tail_fade_ms() -> f32 {
    DEFAULT_TAIL_FADE_MS
}

/// Options controlling offline VST3 rendering and WAV bouncing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BounceOptions {
    pub sample_rate: u32,
    pub max_frames: u64,
    pub quiet_frames: u64,
    pub silence_threshold: f32,
    pub format: BounceFormat,
    #[serde(default = "default_tail_fade_ms")]
    pub tail_fade_ms: f32,
}

impl Default for BounceOptions {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            max_frames: 48_000 * 10,
            quiet_frames: 48_000 / 2,
            silence_threshold: 1e-4,
            format: BounceFormat::Pcm16,
            tail_fade_ms: DEFAULT_TAIL_FADE_MS,
        }
    }
}

/// Metadata for a bounced WAV file written to disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BounceOutput {
    pub path: PathBuf,
    pub frames: usize,
    pub sample_rate: u32,
    pub peak: f32,
    pub truncated: bool,
}

/// Strategy for grouping hit volumes/velocities when bouncing VST3 drum samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VelocityExportMode {
    /// Groups nearby volumes on each drum pitch whose span stays within `max_interval`
    /// and bounces one shared WAV per tier at the weighted average velocity.
    Tiered { max_interval: u8 },
    /// Emits a separate WAV file for every distinct volume level on each drum pitch.
    ExactPerVolume,
}

impl Default for VelocityExportMode {
    fn default() -> Self {
        Self::Tiered { max_interval: 20 }
    }
}

/// A programmed drum hit destined for VST3 offline bouncing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vst3DrumHit {
    pub time_ms: f64,
    pub pitch: u8,
    pub volume: u8,
    pub name: String,
}

/// One WAV file to bounce from the VST3 instrument for a drum pitch/velocity tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vst3BounceJob {
    pub filename: String,
    pub pitch: u8,
    pub midi_velocity: u8,
    pub hit_count: usize,
    pub min_volume: u8,
    pub max_volume: u8,
}

/// Maps a single input [`Vst3DrumHit`] to the bounced [`Vst3BounceJob`] it shares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vst3HitAssignment {
    pub hit_index: usize,
    pub time_ms: f64,
    pub pitch: u8,
    pub original_volume: u8,
    pub tier_volume: u8,
    pub midi_velocity: u8,
    pub filename: String,
    pub job_index: usize,
}

/// Complete VST3 drum export plan pairing deduplicated bounce jobs with per-hit assignments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vst3DrumExportPlan {
    pub mode: VelocityExportMode,
    pub jobs: Vec<Vst3BounceJob>,
    pub assignments: Vec<Vst3HitAssignment>,
    pub saved_files_vs_exact: usize,
}

fn sanitize_drum_slug(name: &str, pitch: u8) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !slug.is_empty() && !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        format!("note-{pitch}")
    } else {
        slug.to_string()
    }
}

fn volume_to_midi_velocity(volume: u8) -> u8 {
    let clamped = volume.clamp(5, 100);
    ((f64::from(clamped) * 127.0 / 100.0).round() as u8).clamp(1, 127)
}

/// Plans deduplicated VST3 drum sample bounces for `hits` using the requested [`VelocityExportMode`].
///
/// Volumes are grouped per unique MIDI `pitch` so different drum pieces never merge together.
/// In [`VelocityExportMode::Tiered`], adjacent sorted volumes on the same pitch whose span
/// (`max - min`) stays within `max_interval` are clustered into one tier bounced at the
/// hit-count-weighted average volume (rounded, clamped `5..=100`, mapped to MIDI velocity `1..=127`).
pub fn plan_vst3_drum_export(
    hits: &[Vst3DrumHit],
    mode: VelocityExportMode,
) -> Vst3DrumExportPlan {
    let mut by_pitch: BTreeMap<u8, BTreeMap<u8, Vec<usize>>> = BTreeMap::new();
    let mut pitch_slugs: BTreeMap<u8, String> = BTreeMap::new();

    for (idx, hit) in hits.iter().enumerate() {
        let vol = hit.volume.clamp(5, 100);
        by_pitch
            .entry(hit.pitch)
            .or_default()
            .entry(vol)
            .or_default()
            .push(idx);
        pitch_slugs
            .entry(hit.pitch)
            .or_insert_with(|| sanitize_drum_slug(&hit.name, hit.pitch));
    }

    // Disambiguate filename slugs only if two distinct pitches share the exact same sanitized name.
    let mut slug_counts: BTreeMap<String, usize> = BTreeMap::new();
    for slug in pitch_slugs.values() {
        *slug_counts.entry(slug.clone()).or_insert(0) += 1;
    }

    let exact_file_count: usize = by_pitch.values().map(BTreeMap::len).sum();
    let mut jobs = Vec::new();
    let mut assignments = Vec::with_capacity(hits.len());

    for (pitch, volume_groups) in by_pitch {
        let base_slug = &pitch_slugs[&pitch];
        let slug = if slug_counts.get(base_slug).copied().unwrap_or(0) > 1 {
            format!("{base_slug}-p{pitch}")
        } else {
            base_slug.clone()
        };

        let clusters: Vec<Vec<(u8, Vec<usize>)>> = match mode {
            VelocityExportMode::ExactPerVolume => volume_groups
                .into_iter()
                .map(|entry| vec![entry])
                .collect(),
            VelocityExportMode::Tiered { max_interval } => {
                let mut grouped: Vec<Vec<(u8, Vec<usize>)>> = Vec::new();
                for (vol, indices) in volume_groups {
                    if let Some(last) = grouped.last_mut()
                        && last
                            .first()
                            .is_some_and(|(min_vol, _)| vol.saturating_sub(*min_vol) <= max_interval)
                    {
                        last.push((vol, indices));
                    } else {
                        grouped.push(vec![(vol, indices)]);
                    }
                }
                grouped
            }
        };

        for cluster in clusters {
            let min_volume = cluster.first().map(|(v, _)| *v).unwrap_or(5);
            let max_volume = cluster.last().map(|(v, _)| *v).unwrap_or(min_volume);
            let mut weighted_sum: u64 = 0;
            let mut hit_count: usize = 0;
            for (vol, indices) in &cluster {
                weighted_sum += u64::from(*vol) * (indices.len() as u64);
                hit_count += indices.len();
            }
            let tier_volume = ((weighted_sum as f64 / hit_count.max(1) as f64).round() as u8)
                .clamp(5, 100);
            let midi_velocity = volume_to_midi_velocity(tier_volume);
            let filename = format!("vst-{slug}-v{tier_volume}.wav");
            let job_index = jobs.len();

            jobs.push(Vst3BounceJob {
                filename: filename.clone(),
                pitch,
                midi_velocity,
                hit_count,
                min_volume,
                max_volume,
            });

            for (_, indices) in cluster {
                for hit_index in indices {
                    let hit = &hits[hit_index];
                    assignments.push(Vst3HitAssignment {
                        hit_index,
                        time_ms: hit.time_ms,
                        pitch: hit.pitch,
                        original_volume: hit.volume,
                        tier_volume,
                        midi_velocity,
                        filename: filename.clone(),
                        job_index,
                    });
                }
            }
        }
    }

    assignments.sort_by_key(|a| a.hit_index);
    let saved_files_vs_exact = exact_file_count.saturating_sub(jobs.len());

    Vst3DrumExportPlan {
        mode,
        jobs,
        assignments,
        saved_files_vs_exact,
    }
}

/// Ensures every job (and its hit assignments) in `plan` takes a filename that is free in
/// `taken_names` (case-insensitively, including `.wav`/`.ogg`/`.mp3` stem collisions).
pub(crate) fn assign_free_vst3_filenames(
    plan: &mut Vst3DrumExportPlan,
    taken_names: &mut BTreeSet<String>,
) -> Result<(), String> {
    for (job_index, job) in plan.jobs.iter_mut().enumerate() {
        let chosen = if !crate::mixes::name_is_reserved(&job.filename, taken_names) {
            job.filename.clone()
        } else {
            let (stem, ext) = match job.filename.rsplit_once('.') {
                Some((s, e)) if !s.is_empty() && !e.is_empty() => (s, e),
                _ => (job.filename.as_str(), "wav"),
            };
            (2..=u32::MAX)
                .map(|n| format!("{stem}-{n}.{ext}"))
                .find(|candidate| !crate::mixes::name_is_reserved(candidate, taken_names))
                .ok_or_else(|| "No safe sample filename is available for rendered drums.".to_string())?
        };
        taken_names.insert(chosen.to_ascii_lowercase());
        if chosen != job.filename {
            job.filename = chosen.clone();
            for assignment in plan.assignments.iter_mut().filter(|a| a.job_index == job_index) {
                assignment.filename = chosen.clone();
            }
        }
    }
    Ok(())
}

/// Errors returned by [`Vst3Manager`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vst3Error {
    /// The isolated `dawsu-vst3-host` sidecar binary is not built or installed yet.
    SidecarNotBuilt { searched: Vec<PathBuf> },
    /// No loaded plug-in instance matches the requested ID.
    PluginNotFound(String),
    /// Scanning a plug-in failed.
    Scan(ScanError),
    /// Communicating with or spawning the sidecar host failed.
    Host(HostError),
    /// Bouncing audio to a WAV file failed.
    Bounce(String),
}

impl fmt::Display for Vst3Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SidecarNotBuilt { searched } => {
                if searched.is_empty() {
                    write!(
                        f,
                        "VST3 host sidecar is not built yet. Build dawsu-vst3-host to use VST3 plug-ins."
                    )
                } else {
                    let paths: Vec<String> =
                        searched.iter().map(|p| p.display().to_string()).collect();
                    write!(
                        f,
                        "VST3 host sidecar is not built yet (looked in: {}).",
                        paths.join(", ")
                    )
                }
            }
            Self::PluginNotFound(id) => write!(f, "VST3 plug-in instance '{id}' is not loaded."),
            Self::Scan(err) => write!(f, "{err}"),
            Self::Host(err) => write!(f, "{err}"),
            Self::Bounce(msg) => write!(f, "Failed to bounce WAV: {msg}"),
        }
    }
}

impl std::error::Error for Vst3Error {}

impl From<ScanError> for Vst3Error {
    fn from(err: ScanError) -> Self {
        Self::Scan(err)
    }
}

impl From<HostError> for Vst3Error {
    fn from(err: HostError) -> Self {
        Self::Host(err)
    }
}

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
    search_dirs: Vec<PathBuf>,
    blacklist_path: Option<PathBuf>,
    blacklist: Vst3Blacklist,
    scanned_plugins: Vec<Vst3PluginInfo>,
    instances: BTreeMap<String, LoadedInstance>,
    next_instance_id: u64,
    next_shm_seq: u64,
    owner_hwnd: Option<u64>,
    always_on_top: bool,
}

impl Default for Vst3Manager {
    fn default() -> Self {
        Self::new()
    }
}

/// Linear amplitude threshold corresponding to `-60 dBFS` (`10^(-60/20)`).
pub const AUTO_TRIM_MINUS_60_DBFS: f32 = 0.001;

/// Loads a VST3 instrument in a dedicated sidecar process.
pub struct Vst3RenderTarget<'a> {
    pub live_instance_id: Option<&'a str>,
    pub plugin_path: &'a Path,
    pub plugin_uid: Option<String>,
    pub saved_state_b64: Option<&'a str>,
}

impl Vst3Manager {
    /// Creates a manager configured with the platform's default VST3 search folders.
    pub fn new() -> Self {
        Self::with_search_dirs(default_vst3_dirs())
    }

    /// Creates a manager using explicit VST3 search folders.
    pub fn with_search_dirs(dirs: Vec<PathBuf>) -> Self {
        Self {
            host_executable: None,
            search_dirs: dirs,
            blacklist_path: None,
            blacklist: Vst3Blacklist::default(),
            scanned_plugins: Vec::new(),
            instances: BTreeMap::new(),
            next_instance_id: 1,
            next_shm_seq: 1,
            owner_hwnd: None,
            always_on_top: false,
        }
    }

    /// Overrides the path to the `dawsu-vst3-host` sidecar executable.
    pub fn with_host_executable(mut self, path: impl Into<PathBuf>) -> Self {
        self.host_executable = Some(path.into());
        self
    }

    /// Configures and loads a persistent `vst3-blacklist.json` path.
    pub fn with_blacklist_path(mut self, path: impl Into<PathBuf>) -> Self {
        let p = path.into();
        self.blacklist = Vst3Blacklist::load(&p);
        self.blacklist_path = Some(p);
        self
    }

    /// Initializes the always-on-top preference before any editor opens.
    pub fn with_always_on_top(mut self, enabled: bool) -> Self { self.always_on_top = enabled; self }
    pub fn always_on_top(&self) -> bool { self.always_on_top }

    /// Updates the persistent blacklist path and reloads its entries.
    pub fn set_blacklist_path(&mut self, path: PathBuf) {
        self.blacklist = Vst3Blacklist::load(&path);
        self.blacklist_path = Some(path);
    }

    fn save_blacklist(&self) {
        if let Some(path) = &self.blacklist_path {
            let _ = self.blacklist.save(path);
        }
    }

    pub(crate) fn blacklist_snapshot(&self, reset: bool) -> (Vst3Blacklist, bool) {
        if reset {
            (Vst3Blacklist::default(), true)
        } else {
            (self.blacklist.clone(), false)
        }
    }

    pub(crate) fn apply_scan_result(
        &mut self,
        report: &Vst3ScanReport,
        blacklist: Vst3Blacklist,
        blacklist_dirty: bool,
    ) {
        self.blacklist = blacklist;
        if blacklist_dirty {
            self.save_blacklist();
        }
        self.scanned_plugins = report.plugins.clone();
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
        let (report, blacklist, blacklist_dirty) =
            scan_dirs_with_blacklist(host_exe_res, dirs, self.blacklist.clone())?;
        self.apply_scan_result(&report, blacklist, blacklist_dirty);
        Ok(report)
    }

    /// Clears all persisted blacklist entries and re-scans the configured search directories.
    pub fn retry_blocked_plugins(&mut self) -> Result<Vst3ScanReport, Vst3Error> {
        self.blacklist.clear();
        self.save_blacklist();
        self.scan_plugins()
    }

    /// Returns the plug-ins cached from the most recent scan.
    pub fn scanned_plugins(&self) -> &[Vst3PluginInfo] {
        &self.scanned_plugins
    }

    /// Loads a VST3 instrument in a dedicated sidecar process at 44.1 kHz.
    pub fn load_instrument(
        &mut self,
        plugin_path: impl Into<PathBuf>,
        plugin_uid: Option<String>,
    ) -> Result<LoadedPluginSummary, Vst3Error> {
        self.load_plugin_at_rate(plugin_path, plugin_uid, PluginRole::Instrument, false, 44_100)
    }

    /// Loads a VST3 instrument in a dedicated sidecar process at `sample_rate_hz`.
    pub fn load_instrument_at_rate(
        &mut self,
        plugin_path: impl Into<PathBuf>,
        plugin_uid: Option<String>,
        sample_rate_hz: u32,
    ) -> Result<LoadedPluginSummary, Vst3Error> {
        self.load_plugin_at_rate(
            plugin_path,
            plugin_uid,
            PluginRole::Instrument,
            false,
            sample_rate_hz,
        )
    }

    /// Loads a VST3 audio effect in a dedicated sidecar process.
    pub fn load_effect(
        &mut self,
        plugin_path: impl Into<PathBuf>,
        plugin_uid: Option<String>,
    ) -> Result<LoadedPluginSummary, Vst3Error> {
        self.load_effect_at_rate(plugin_path, plugin_uid, 44_100)
    }

    /// Loads a VST3 audio effect in a dedicated sidecar process at `sample_rate_hz`.
    pub fn load_effect_at_rate(
        &mut self,
        plugin_path: impl Into<PathBuf>,
        plugin_uid: Option<String>,
        sample_rate_hz: u32,
    ) -> Result<LoadedPluginSummary, Vst3Error> {
        self.load_plugin_at_rate(
            plugin_path,
            plugin_uid,
            PluginRole::Effect,
            false,
            sample_rate_hz,
        )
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
        let mut instance = LoadedInstance {
            id: id.clone(),
            role,
            plugin_path: plugin_path.into(),
            plugin_uid,
            editor_open: false,
            last_preview_note: None,
            session,
        };
        let summary = instance.summary();
        self.instances.insert(id, instance);
        summary
    }

    /// Loads a VST3 plug-in (instrument or effect, live or offline) in a dedicated sidecar.
    pub fn load_plugin(
        &mut self,
        plugin_path: impl Into<PathBuf>,
        plugin_uid: Option<String>,
        role: PluginRole,
        offline: bool,
    ) -> Result<LoadedPluginSummary, Vst3Error> {
        self.load_plugin_at_rate(plugin_path, plugin_uid, role, offline, 44_100)
    }

    /// Loads a VST3 plug-in configured at the given `sample_rate_hz`.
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
        let mut instance = self
            .instances
            .remove(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        if !instance.session.is_crashed() {
            let _ = instance.session.quit();
        }
        Ok(())
    }

    /// Opens the plug-in's native VST3 editor window via the sidecar.
    pub fn open_editor(&mut self, instance_id: &str) -> Result<(), Vst3Error> {
        let (owner, top) = (self.owner_hwnd, self.always_on_top);
        let instance = self.instances.get_mut(instance_id).ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        if let Some(hwnd) = owner { let _ = instance.session.set_owner(hwnd); }
        let _ = instance.session.set_topmost(top);
        instance.session.show()?;
        instance.editor_open = true;
        Ok(())
    }
    pub fn set_owner_hwnd(&mut self, hwnd: u64) {
        self.owner_hwnd = (hwnd != 0).then_some(hwnd);
        for inst in self.instances.values_mut() { if !inst.session.is_crashed() { let _ = inst.session.set_owner(hwnd); } }
    }
    pub fn set_always_on_top(&mut self, enabled: bool) {
        self.always_on_top = enabled;
        for inst in self.instances.values_mut() { if !inst.session.is_crashed() { let _ = inst.session.set_topmost(enabled); } }
    }
    pub fn on_app_focus_changed(&mut self, focused: bool) {
        if !focused && !self.always_on_top {
            for inst in self.instances.values_mut() { if inst.editor_open && !inst.session.is_crashed() { let _ = inst.session.lower_editor(); } }
        }
    }

    /// Hides the plug-in's native VST3 editor window via the sidecar.
    pub fn close_editor(&mut self, instance_id: &str) -> Result<(), Vst3Error> {
        let instance = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        instance.session.hide()?;
        instance.editor_open = false;
        Ok(())
    }

    /// Sets soft bypass on a loaded VST3 plug-in instance.
    pub fn set_plugin_bypass(
        &mut self,
        instance_id: &str,
        bypassed: bool,
    ) -> Result<(), Vst3Error> {
        let instance = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        instance.session.set_bypass(bypassed)?;
        Ok(())
    }

    /// Reads the base64-encoded preset/component state from a loaded plug-in.
    pub fn get_plugin_state(&mut self, instance_id: &str) -> Result<String, Vst3Error> {
        let instance = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        Ok(instance.session.get_state()?)
    }

    /// Restores a base64-encoded preset/component state on a loaded plug-in.
    pub fn set_plugin_state(
        &mut self,
        instance_id: &str,
        base64_state: &str,
    ) -> Result<(), Vst3Error> {
        let instance = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        instance.session.set_state(base64_state)?;
        Ok(())
    }

    /// Queries pitched note names (`NOTENAMES`) from a loaded VST3 instrument.
    pub fn note_names(&mut self, instance_id: &str) -> Result<Vec<(u8, String)>, Vst3Error> {
        let instance = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        Ok(instance.session.note_names()?)
    }

    /// Takes the shared-memory audio channel from a loaded live VST3 instance so it can be
    /// attached to the audio output thread.
    pub fn take_shm(
        &mut self,
        instance_id: &str,
    ) -> Result<Option<dawsu_audio_instruments::ShmChannel>, Vst3Error> {
        let instance = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        Ok(instance.session.take_shm())
    }

    /// Returns `(plugin_path, plugin_uid)` for a loaded instance.
    pub fn instance_info(&self, instance_id: &str) -> Option<(PathBuf, Option<String>)> {
        self.instances
            .get(instance_id)
            .map(|inst| (inst.plugin_path.clone(), inst.plugin_uid.clone()))
    }

    /// Returns `Some(editor_open)` when `instance_id` is currently loaded, or `None`.
    pub fn instance_editor_open(&self, instance_id: &str) -> Option<bool> {
        self.instances.get(instance_id).map(|inst| inst.editor_open)
    }

    /// Records a MIDI preview note for a loaded VST3 instance after verifying it is alive.
    pub fn send_preview_note(
        &mut self,
        instance_id: &str,
        note: MidiPreviewNote,
    ) -> Result<(), Vst3Error> {
        let instance = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        if instance.session.is_crashed() {
            return Err(Vst3Error::Host(HostError::Crashed(
                "VST3 plug-in host is no longer running".to_string(),
            )));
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
            MidiEvent {
                frame: 0,
                status: 0x90 | clamped.channel,
                data1: clamped.note,
                data2: clamped.velocity,
            },
            MidiEvent {
                frame: off_frame,
                status: 0x80 | clamped.channel,
                data1: clamped.note,
                data2: 0,
            },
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
            events.push(MidiEvent {
                frame: close_frame,
                status: ev.status,
                data1: ev.data1,
                data2: ev.data2,
            });
        }
    }

    /// Renders a MIDI event sequence through a loaded VST3 instance to a WAV file via the sidecar.
    pub fn bounce_midi_to_wav(
        &mut self,
        instance_id: &str,
        mut events: Vec<MidiEvent>,
        out_path: impl AsRef<Path>,
        options: &BounceOptions,
    ) -> Result<BounceOutput, Vst3Error> {
        Self::ensure_closed_midi_events(&mut events);
        dawsu_audio_instruments::enforce_same_pitch_note_off_gap_frames(&mut events, options.sample_rate);
        let instance = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        let path = out_path.as_ref().to_path_buf();
        let request = RenderRequest {
            out_path: path.clone(),
            max_frames: options.max_frames,
            quiet_frames: options.quiet_frames,
            threshold: f64::from(options.silence_threshold),
            events,
        };
        let rendered = instance.session.render(&request)?;
        Ok(BounceOutput {
            path,
            frames: rendered.frames as usize,
            sample_rate: options.sample_rate,
            peak: rendered.peak,
            truncated: rendered.truncated,
        })
    }

    /// Executes a [`Vst3DrumExportPlan`] by bouncing every [`Vst3BounceJob`] through an isolated
    /// `--offline` VST3 host into `out_dir/<filename>` as a valid stereo WAV file.
    pub fn execute_vst3_drum_export(
        &mut self,
        instance_id: &str,
        plan: &Vst3DrumExportPlan,
        out_dir: impl AsRef<Path>,
        sample_rate: u32,
    ) -> Result<Vec<BounceOutput>, Vst3Error> {
        self.execute_vst3_drum_export_with_options(instance_id, plan, out_dir, sample_rate, true, None)
    }

    /// Executes a [`Vst3DrumExportPlan`] with explicit `-60 dBFS` `auto_trim` control and
    /// cooperative cancellation.
    pub fn execute_vst3_drum_export_with_options(
        &mut self,
        instance_id: &str,
        plan: &Vst3DrumExportPlan,
        out_dir: impl AsRef<Path>,
        sample_rate: u32,
        auto_trim: bool,
        cancel: Option<&crate::bounce_plan::BounceCancelToken>,
    ) -> Result<Vec<BounceOutput>, Vst3Error> {
        let host_executable = self.host_executable()?;
        let (plugin_path, plugin_uid) = self
            .instance_info(instance_id)
            .ok_or_else(|| Vst3Error::PluginNotFound(instance_id.to_string()))?;
        let state_b64 = plugin_warnings::state_or_warn(self.get_plugin_state(instance_id), &plugin_path);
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
        )
    }

    /// Renders a batch of MIDI event lists through an isolated `--offline` VST3 host and returns
    /// interleaved stereo `f32` buffers at `sample_rate`. Copies state from `target.live_instance_id`
    /// when loaded, otherwise falls back to `target.saved_state_b64`.
    pub fn render_midi_batches_via_vst3(
        &mut self,
        target: Vst3RenderTarget<'_>,
        batches: &[Vec<MidiEvent>],
        sample_rate: u32,
        cancel: Option<&crate::bounce_plan::BounceCancelToken>,
    ) -> Result<Vec<Vec<f32>>, Vst3Error> {
        let Vst3RenderTarget { live_instance_id, plugin_path, plugin_uid, saved_state_b64 } = target;
        let host_executable = self.host_executable()?;
        let state_b64 = live_instance_id
            .and_then(|id| plugin_warnings::state_or_warn(self.get_plugin_state(id), plugin_path))
            .filter(|s| !s.is_empty())
            .or_else(|| saved_state_b64.filter(|s| !s.is_empty()).map(str::to_owned));
        let shm_name = self.next_shm_name();
        let tmp_dir = std::env::temp_dir().join(format!(
            "dawsu-ks-vst3-{}-{}",
            std::process::id(),
            shm_name
        ));
        render_midi_batches_standalone(
            host_executable,
            shm_name,
            tmp_dir,
            plugin_path.to_path_buf(),
            plugin_uid,
            state_b64,
            batches,
            sample_rate,
            cancel,
        )
    }

    /// Bounces interleaved stereo `f32` audio directly to a WAV file using `bounce.rs`.
    pub fn bounce_audio_to_wav(
        interleaved_stereo: &[f32],
        out_path: impl AsRef<Path>,
        options: &BounceOptions,
    ) -> Result<BounceOutput, Vst3Error> {
        let path = out_path.as_ref().to_path_buf();
        let threshold = options.silence_threshold.max(0.0);
        let trimmed = trim_and_fade_tail(
            interleaved_stereo,
            threshold,
            options.sample_rate,
            options.tail_fade_ms,
        );
        let peak = trimmed
            .iter()
            .copied()
            .filter(|s| s.is_finite())
            .fold(0.0_f32, |acc, s| acc.max(s.abs()));

        let frames = match options.format {
            BounceFormat::Pcm16 => write_wav_i16(&path, &trimmed, options.sample_rate, None),
            BounceFormat::Float32 => write_wav_f32(&path, &trimmed, options.sample_rate, None),
        }
        .map_err(|err| Vst3Error::Bounce(err.to_string()))?;

        Ok(BounceOutput {
            path,
            frames,
            sample_rate: options.sample_rate,
            peak,
            truncated: false,
        })
    }

    /// Lists all currently loaded VST3 plug-in instances and their live status.
    pub fn list_loaded(&mut self) -> Vec<LoadedPluginSummary> {
        self.instances
            .values_mut()
            .map(LoadedInstance::summary)
            .collect()
    }

    /// Number of currently loaded VST3 plug-in instances.
    pub fn loaded_count(&self) -> usize {
        self.instances.len()
    }
}

/// Executes every bounce job in `plan` into `out_dir`, removing all `.f32.tmp` and WAV files
/// created during this render if any job fails.
#[cfg(test)]
pub(crate) fn execute_vst3_drum_export_with<F>(
    plan: &Vst3DrumExportPlan,
    out_dir: &Path,
    sample_rate: u32,
    render_raw: F,
) -> Result<Vec<BounceOutput>, Vst3Error>
where
    F: FnMut(Vec<MidiEvent>, &Path, &BounceOptions) -> Result<bool, Vst3Error>,
{
    execute_vst3_drum_export_with_options(plan, out_dir, sample_rate, true, None, render_raw)
}

/// Executes every bounce job in `plan` into `out_dir` with explicit `-60 dBFS` `auto_trim`
/// and cooperative cancellation, removing all temp/WAV files created if cancelled or failed.
pub(crate) fn execute_vst3_drum_export_with_options<F>(
    plan: &Vst3DrumExportPlan,
    out_dir: &Path,
    sample_rate: u32,
    auto_trim: bool,
    cancel: Option<&crate::bounce_plan::BounceCancelToken>,
    mut render_raw: F,
) -> Result<Vec<BounceOutput>, Vst3Error>
where
    F: FnMut(Vec<MidiEvent>, &Path, &BounceOptions) -> Result<bool, Vst3Error>,
{
    std::fs::create_dir_all(out_dir)
        .map_err(|err| Vst3Error::Bounce(format!("create output dir failed: {err}")))?;

    let options = BounceOptions {
        sample_rate,
        silence_threshold: if auto_trim { AUTO_TRIM_MINUS_60_DBFS } else { 0.0 },
        ..BounceOptions::default()
    };
    let mut outputs = Vec::with_capacity(plan.jobs.len());
    let mut created_files: Vec<PathBuf> = Vec::new();
    let result = (|| -> Result<(), Vst3Error> {
        for job in &plan.jobs {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                return Err(Vst3Error::Bounce("Render cancelled.".into()));
            }
            let events = Vst3Manager::preview_note_to_midi_events(
                MidiPreviewNote {
                    channel: 9,
                    note: job.pitch,
                    velocity: job.midi_velocity,
                    duration_ms: 100,
                },
                sample_rate,
            )
            .to_vec();
            let raw_path = out_dir.join(format!(".{}.f32.tmp", job.filename));
            let wav_path = out_dir.join(&job.filename);
            created_files.push(raw_path.clone());
            let truncated = render_raw(events, &raw_path, &options)?;
            let raw_bytes = std::fs::read(&raw_path).map_err(|err| {
                Vst3Error::Bounce(format!("read raw VST3 render failed: {err}"))
            })?;
            let _ = std::fs::remove_file(&raw_path);
            let mut interleaved = Vec::with_capacity(raw_bytes.len() / 4);
            for chunk in raw_bytes.as_chunks::<4>().0 {
                interleaved.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
            created_files.push(wav_path.clone());
            let mut wav = Vst3Manager::bounce_audio_to_wav(&interleaved, &wav_path, &options)?;
            wav.truncated = truncated;
            outputs.push(wav);
        }
        Ok(())
    })();
    if result.is_err() {
        for path in created_files {
            let _ = std::fs::remove_file(path);
        }
    }
    result?;
    Ok(outputs)
}

pub(crate) fn scan_dirs_with_blacklist(
    host_exe_result: Result<PathBuf, Vst3Error>,
    dirs: &[PathBuf],
    mut blacklist: Vst3Blacklist,
) -> Result<(Vst3ScanReport, Vst3Blacklist, bool), Vst3Error> {
    let sidecar_available = host_exe_result.is_ok();
    let discovered_paths = discover_vst3_paths_in(dirs);
    if discovered_paths.is_empty() {
        return Ok((
            Vst3ScanReport {
                discovered_paths,
                plugins: Vec::new(),
                skipped: Vec::new(),
                blocked: Vec::new(),
                sidecar_available,
            },
            blacklist,
            false,
        ));
    }

    let mut plugins = Vec::new();
    let mut skipped = Vec::new();
    let mut blocked = Vec::new();
    let mut blacklist_dirty = false;

    for path in &discovered_paths {
        if resolve_vst3_binary(path).is_none() {
            skipped.push(ScanSkip {
                path: path.clone(),
                reason: "No compatible platform binary found in VST3 bundle.".to_string(),
            });
            continue;
        }
        if let Some(entry) = blacklist.is_blocked(path) {
            blocked.push(ScanSkip {
                path: path.clone(),
                reason: entry.reason.clone(),
            });
            continue;
        }
        if let Some(found) = try_scan_moduleinfo(path) {
            plugins.extend(found);
            continue;
        }
        let host_exe = host_exe_result.clone()?;
        match scan_plugin(&host_exe, path) {
            Ok(found) => plugins.extend(found),
            Err(err) => {
                let reason = err.to_string();
                blacklist.record_failure(path, reason.clone());
                blacklist_dirty = true;
                skipped.push(ScanSkip {
                    path: path.clone(),
                    reason,
                });
            }
        }
    }
    Ok((
        Vst3ScanReport {
            discovered_paths,
            plugins,
            skipped,
            blocked,
            sidecar_available,
        },
        blacklist,
        blacklist_dirty,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_offline_drum_export(
    host_executable: PathBuf,
    shm_name: String,
    plugin_path: PathBuf,
    plugin_uid: Option<String>,
    state_b64: Option<String>,
    plan: &Vst3DrumExportPlan,
    out_dir: &Path,
    sample_rate: u32,
    auto_trim: bool,
    cancel: Option<&crate::bounce_plan::BounceCancelToken>,
) -> Result<Vec<BounceOutput>, Vst3Error> {
    let config = Vst3HostConfig {
        host_executable,
        shm_name,
        parent_pid: std::process::id(),
        plugin_path,
        plugin_uid,
        offline: true,
        sample_rate_hz: if sample_rate > 0 { sample_rate } else { 44_100 },
    };
    let (mut session, mut silence) = plugin_warnings::spawn_offline(&config, state_b64.as_deref())?;
    let result = execute_vst3_drum_export_with_options(
        plan,
        out_dir,
        sample_rate,
        auto_trim,
        cancel,
        |events, raw_path, options| {
            let request = RenderRequest {
                out_path: raw_path.to_path_buf(),
                max_frames: options.max_frames,
                quiet_frames: options.quiet_frames,
                threshold: f64::from(if options.silence_threshold > 0.0 {
                    options.silence_threshold
                } else {
                    1e-5
                }),
                events,
            };
            session
                .render(&request)
                .map(|rendered| silence.note(rendered).truncated)
                .map_err(Vst3Error::from)
        },
    );
    let _ = session.quit();
    silence.finish(result, &config.plugin_path)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_midi_batches_standalone(
    host_executable: PathBuf,
    shm_name: String,
    tmp_dir: PathBuf,
    plugin_path: PathBuf,
    plugin_uid: Option<String>,
    state_b64: Option<String>,
    batches: &[Vec<MidiEvent>],
    sample_rate: u32,
    cancel: Option<&crate::bounce_plan::BounceCancelToken>,
) -> Result<Vec<Vec<f32>>, Vst3Error> {
    let config = Vst3HostConfig {
        host_executable,
        shm_name,
        parent_pid: std::process::id(),
        plugin_path,
        plugin_uid,
        offline: true,
        sample_rate_hz: if sample_rate > 0 { sample_rate } else { 44_100 },
    };
    let (mut session, mut silence) = plugin_warnings::spawn_offline(&config, state_b64.as_deref())?;
    let _ = std::fs::create_dir_all(&tmp_dir);
    let result = (|| -> Result<Vec<Vec<f32>>, Vst3Error> {
        let mut clips = Vec::with_capacity(batches.len());
        let sr = u64::from(sample_rate.max(8_000));
        for (idx, events) in batches.iter().enumerate() {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                return Err(Vst3Error::Bounce("Render cancelled.".into()));
            }
            let last_frame = events.iter().map(|e| e.frame).max().unwrap_or(0);
            let max_frames = (last_frame + sr * 6).max(sr * 10);
            let raw_path = tmp_dir.join(format!("clip-{idx}.f32.tmp"));
            let mut batch_events = events.clone();
            Vst3Manager::ensure_closed_midi_events(&mut batch_events);
            dawsu_audio_instruments::enforce_same_pitch_note_off_gap_frames(&mut batch_events, sr as u32);
            let request = RenderRequest {
                out_path: raw_path.clone(),
                max_frames,
                quiet_frames: sr / 2,
                threshold: f64::from(AUTO_TRIM_MINUS_60_DBFS),
                events: batch_events,
            };
            silence.note(session.render(&request)?);
            let raw_bytes = std::fs::read(&raw_path).map_err(|err| {
                Vst3Error::Bounce(format!("read raw VST3 render failed: {err}"))
            })?;
            let _ = std::fs::remove_file(&raw_path);
            let mut interleaved = Vec::with_capacity(raw_bytes.len() / 4);
            for chunk in raw_bytes.as_chunks::<4>().0 {
                interleaved.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
            let trimmed = trim_and_fade_tail(
                &interleaved,
                AUTO_TRIM_MINUS_60_DBFS,
                sample_rate,
                DEFAULT_TAIL_FADE_MS,
            );
            clips.push(trimmed);
        }
        Ok(clips)
    })();
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let _ = session.quit();
    silence.finish(result, &config.plugin_path)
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
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dawsu-app-vst3-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scan_empty_and_missing_paths_succeeds_without_sidecar() {
        let empty_dir = make_temp_dir("empty");
        let missing_dir = empty_dir.join("does-not-exist");
        let missing_sidecar = empty_dir.join("dawsu-vst3-host.exe");

        let mut manager = Vst3Manager::with_search_dirs(vec![missing_dir, empty_dir.clone()])
            .with_host_executable(&missing_sidecar);

        assert!(!manager.is_sidecar_available());
        let report = manager.scan_plugins().unwrap();
        let _ = fs::remove_dir_all(&empty_dir);

        assert!(report.discovered_paths.is_empty());
        assert!(report.plugins.is_empty());
        assert!(report.skipped.is_empty());
        assert!(!report.sidecar_available);
        assert!(manager.scanned_plugins().is_empty());
    }

    #[test]
    fn graceful_missing_sidecar_error_on_scan_and_load() {
        let root = make_temp_dir("missing-sidecar");
        let plugin_path = root.join("Vital.vst3");
        fs::write(&plugin_path, b"placeholder").unwrap();
        let missing_sidecar = root.join("dawsu-vst3-host.exe");

        let mut manager = Vst3Manager::with_search_dirs(vec![root.clone()])
            .with_host_executable(&missing_sidecar);

        let scan_err = manager.scan_plugins().unwrap_err();
        assert!(
            matches!(scan_err, Vst3Error::SidecarNotBuilt { ref searched } if searched == std::slice::from_ref(&missing_sidecar)),
            "unexpected scan error: {scan_err:?}"
        );
        assert!(scan_err.to_string().contains("not built yet"));

        let load_inst_err = manager.load_instrument(&plugin_path, None).unwrap_err();
        assert!(matches!(load_inst_err, Vst3Error::SidecarNotBuilt { .. }));

        let load_fx_err = manager.load_effect(&plugin_path, None).unwrap_err();
        assert!(matches!(load_fx_err, Vst3Error::SidecarNotBuilt { .. }));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn state_listing_and_missing_instance_errors() {
        let mut manager = Vst3Manager::with_search_dirs(Vec::new())
            .with_host_executable(PathBuf::from("nonexistent-dawsu-vst3-host"));

        assert_eq!(manager.loaded_count(), 0);
        assert!(manager.list_loaded().is_empty());
        assert!(manager.scanned_plugins().is_empty());

        assert!(matches!(
            manager.open_editor("vst3-99"),
            Err(Vst3Error::PluginNotFound(id)) if id == "vst3-99"
        ));
        assert!(matches!(
            manager.close_editor("vst3-99"),
            Err(Vst3Error::PluginNotFound(_))
        ));
        assert!(matches!(
            manager.unload_plugin("vst3-99"),
            Err(Vst3Error::PluginNotFound(_))
        ));
        assert!(matches!(
            manager.get_plugin_state("vst3-99"),
            Err(Vst3Error::PluginNotFound(_))
        ));
        assert!(matches!(
            manager.send_preview_note(
                "vst3-99",
                MidiPreviewNote {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                    duration_ms: 250,
                }
            ),
            Err(Vst3Error::PluginNotFound(_))
        ));
        assert!(matches!(
            manager.bounce_midi_to_wav(
                "vst3-99",
                Vec::new(),
                Path::new("out.wav"),
                &BounceOptions::default()
            ),
            Err(Vst3Error::PluginNotFound(_))
        ));
    }

    #[test]
    fn preview_note_converts_to_clamped_midi_events() {
        let events = Vst3Manager::preview_note_to_midi_events(
            MidiPreviewNote {
                channel: 20, // clamps to 15
                note: 200,   // clamps to 127
                velocity: 127,
                duration_ms: 500,
            },
            48_000,
        );
        assert_eq!(
            events[0],
            MidiEvent {
                frame: 0,
                status: 0x9F,
                data1: 127,
                data2: 127,
            }
        );
        assert_eq!(
            events[1],
            MidiEvent {
                frame: 24_000,
                status: 0x8F,
                data1: 127,
                data2: 0,
            }
        );
    }

    #[test]
    fn bounce_audio_to_wav_writes_trimmed_pcm16_and_float32() {
        let root = make_temp_dir("bounce");
        let stereo = [
            0.5_f32, -0.5, // loud frame
            0.25, -0.25, // quiet frame
            0.0, 0.0, // trailing silence trimmed
        ];

        let pcm_path = root.join("hit_pcm16.wav");
        let pcm_out = Vst3Manager::bounce_audio_to_wav(
            &stereo,
            &pcm_path,
            &BounceOptions {
                sample_rate: 48_000,
                format: BounceFormat::Pcm16,
                silence_threshold: 0.001,
                ..BounceOptions::default()
            },
        )
        .unwrap();
        assert_eq!(pcm_out.frames, 2);
        assert_eq!(pcm_out.sample_rate, 48_000);
        assert!((pcm_out.peak - 0.5).abs() < 1e-6);
        assert!(!pcm_out.truncated);
        assert!(pcm_path.is_file());

        let f32_path = root.join("hit_f32.wav");
        let f32_out = Vst3Manager::bounce_audio_to_wav(
            &stereo,
            &f32_path,
            &BounceOptions {
                sample_rate: 44_100,
                format: BounceFormat::Float32,
                silence_threshold: 0.001,
                ..BounceOptions::default()
            },
        )
        .unwrap();
        assert_eq!(f32_out.frames, 2);
        assert_eq!(f32_out.sample_rate, 44_100);
        assert!(f32_path.is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tiered_drum_export_groups_nearby_volumes_with_weighted_average() {
        let volumes = [25_u8, 30, 35, 70, 75, 95, 100];
        let hits: Vec<Vst3DrumHit> = volumes
            .iter()
            .enumerate()
            .map(|(i, &volume)| Vst3DrumHit {
                time_ms: (i as f64) * 250.0,
                pitch: 36,
                volume,
                name: "Kick".to_string(),
            })
            .collect();

        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
        assert_eq!(plan.mode, VelocityExportMode::Tiered { max_interval: 20 });
        assert_eq!(plan.jobs.len(), 3);
        assert_eq!(plan.saved_files_vs_exact, 4);
        assert_eq!(plan.assignments.len(), hits.len());

        // Tier 1: [25, 30, 35] -> avg 30 -> MIDI vel round(30 * 127 / 100) = 38
        assert_eq!(
            plan.jobs[0],
            Vst3BounceJob {
                filename: "vst-kick-v30.wav".to_string(),
                pitch: 36,
                midi_velocity: 38,
                hit_count: 3,
                min_volume: 25,
                max_volume: 35,
            }
        );
        // Tier 2: [70, 75] -> avg 72.5 -> 73 -> MIDI vel round(73 * 127 / 100) = 93
        assert_eq!(
            plan.jobs[1],
            Vst3BounceJob {
                filename: "vst-kick-v73.wav".to_string(),
                pitch: 36,
                midi_velocity: 93,
                hit_count: 2,
                min_volume: 70,
                max_volume: 75,
            }
        );
        // Tier 3: [95, 100] -> avg 97.5 -> 98 -> MIDI vel round(98 * 127 / 100) = 124
        assert_eq!(
            plan.jobs[2],
            Vst3BounceJob {
                filename: "vst-kick-v98.wav".to_string(),
                pitch: 36,
                midi_velocity: 124,
                hit_count: 2,
                min_volume: 95,
                max_volume: 100,
            }
        );

        assert_eq!(plan.assignments[0].filename, "vst-kick-v30.wav");
        assert_eq!(plan.assignments[3].filename, "vst-kick-v73.wav");
        assert_eq!(plan.assignments[6].filename, "vst-kick-v98.wav");

        // Verify weighted average favors volume with more hits: three 80s + one 60 => (240 + 60)/4 = 75.
        let weighted_hits = vec![
            Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 60, name: "Kick".into() },
            Vst3DrumHit { time_ms: 100.0, pitch: 36, volume: 80, name: "Kick".into() },
            Vst3DrumHit { time_ms: 200.0, pitch: 36, volume: 80, name: "Kick".into() },
            Vst3DrumHit { time_ms: 300.0, pitch: 36, volume: 80, name: "Kick".into() },
        ];
        let weighted_plan = plan_vst3_drum_export(&weighted_hits, VelocityExportMode::Tiered { max_interval: 20 });
        assert_eq!(weighted_plan.jobs.len(), 1);
        assert_eq!(weighted_plan.jobs[0].filename, "vst-kick-v75.wav");
        assert_eq!(weighted_plan.jobs[0].midi_velocity, 95);
        assert_eq!(weighted_plan.jobs[0].hit_count, 4);
        assert_eq!(weighted_plan.saved_files_vs_exact, 1);
    }

    #[test]
    fn exact_per_volume_creates_one_job_per_distinct_volume() {
        let volumes = [25_u8, 30, 35, 70, 75, 95, 100, 75];
        let hits: Vec<Vst3DrumHit> = volumes
            .iter()
            .enumerate()
            .map(|(i, &volume)| Vst3DrumHit {
                time_ms: (i as f64) * 125.0,
                pitch: 38,
                volume,
                name: "Snare".to_string(),
            })
            .collect();

        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::ExactPerVolume);
        assert_eq!(plan.mode, VelocityExportMode::ExactPerVolume);
        assert_eq!(plan.jobs.len(), 7);
        assert_eq!(plan.saved_files_vs_exact, 0);
        assert_eq!(plan.assignments.len(), 8);
        assert_eq!(plan.assignments[4].filename, "vst-snare-v75.wav");
        assert_eq!(plan.assignments[7].filename, "vst-snare-v75.wav");
        assert_eq!(
            plan.jobs.iter().find(|j| j.filename == "vst-snare-v75.wav").unwrap().hit_count,
            2
        );
    }

    #[test]
    fn different_pitches_never_merge_at_identical_volumes() {
        let hits = vec![
            Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 70, name: "Kick".into() },
            Vst3DrumHit { time_ms: 100.0, pitch: 36, volume: 75, name: "Kick".into() },
            Vst3DrumHit { time_ms: 200.0, pitch: 38, volume: 70, name: "Snare".into() },
            Vst3DrumHit { time_ms: 300.0, pitch: 38, volume: 75, name: "Snare".into() },
        ];

        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::Tiered { max_interval: 20 });
        assert_eq!(plan.jobs.len(), 2);
        assert_eq!(plan.saved_files_vs_exact, 2);
        assert_eq!(plan.jobs[0].pitch, 36);
        assert_eq!(plan.jobs[0].filename, "vst-kick-v73.wav");
        assert_eq!(plan.jobs[1].pitch, 38);
        assert_eq!(plan.jobs[1].filename, "vst-snare-v73.wav");

        // Distinct pitches sharing the same display name still produce distinct filenames.
        let same_name_hits = vec![
            Vst3DrumHit { time_ms: 0.0, pitch: 45, volume: 80, name: "Tom".into() },
            Vst3DrumHit { time_ms: 100.0, pitch: 47, volume: 80, name: "Tom".into() },
        ];
        let same_name_plan =
            plan_vst3_drum_export(&same_name_hits, VelocityExportMode::Tiered { max_interval: 20 });
        assert_eq!(same_name_plan.jobs.len(), 2);
        assert_ne!(same_name_plan.jobs[0].filename, same_name_plan.jobs[1].filename);
        assert_eq!(same_name_plan.jobs[0].filename, "vst-tom-p45-v80.wav");
        assert_eq!(same_name_plan.jobs[1].filename, "vst-tom-p47-v80.wav");
    }

    #[test]
    fn execute_vst3_drum_export_reports_sidecar_not_built_gracefully() {
        let root = make_temp_dir("drum-export-no-sidecar");
        let missing_sidecar = root.join("dawsu-vst3-host.exe");
        let mut manager = Vst3Manager::with_search_dirs(Vec::new())
            .with_host_executable(&missing_sidecar);

        let hits = vec![Vst3DrumHit {
            time_ms: 0.0,
            pitch: 36,
            volume: 85,
            name: "Kick".into(),
        }];
        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
        let err = manager
            .execute_vst3_drum_export("vst3-1", &plan, &root, 48_000)
            .unwrap_err();
        assert!(matches!(err, Vst3Error::SidecarNotBuilt { .. }));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn forced_failure_on_second_job_cleans_up_tmp_and_partial_wavs() {
        let root = make_temp_dir("drum-export-failure-cleanup");
        let unrelated = root.join("keep-me.wav");
        fs::write(&unrelated, b"unrelated").unwrap();

        let hits = vec![
            Vst3DrumHit {
                time_ms: 0.0,
                pitch: 36,
                volume: 73,
                name: "Kick".into(),
            },
            Vst3DrumHit {
                time_ms: 250.0,
                pitch: 38,
                volume: 80,
                name: "Snare".into(),
            },
        ];
        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
        assert_eq!(plan.jobs.len(), 2);

        let mut call_count = 0usize;
        let err = execute_vst3_drum_export_with(&plan, &root, 44_100, |_events, raw_path, _opts| {
            call_count += 1;
            if call_count == 1 {
                let mut bytes = Vec::new();
                for sample in [0.5_f32, -0.5, 0.25, -0.25] {
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }
                fs::write(raw_path, bytes).unwrap();
                Ok(false)
            } else {
                // Simulate partial .f32.tmp written before the sidecar fails on job 2.
                fs::write(raw_path, b"partial-raw-data").unwrap();
                Err(Vst3Error::Bounce("simulated second job failure".into()))
            }
        })
        .unwrap_err();

        assert!(err.to_string().contains("simulated second job failure"), "{err}");
        let entries: Vec<String> = fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            entries,
            vec!["keep-me.wav".to_string()],
            "all .f32.tmp and partial WAV files from the failed render must be removed"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn assign_free_vst3_filenames_avoids_case_insensitive_and_extension_collisions() {
        let hits = vec![
            Vst3DrumHit {
                time_ms: 0.0,
                pitch: 36,
                volume: 73,
                name: "Kick".into(),
            },
            Vst3DrumHit {
                time_ms: 100.0,
                pitch: 38,
                volume: 80,
                name: "Snare".into(),
            },
        ];
        let mut plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
        let mut taken = BTreeSet::from([
            "vst-kick-v73.wav".to_string(),
            "vst-snare-v80.ogg".to_string(),
        ]);
        assign_free_vst3_filenames(&mut plan, &mut taken).unwrap();
        assert_eq!(plan.jobs[0].filename, "vst-kick-v73-2.wav");
        assert_eq!(plan.assignments[0].filename, "vst-kick-v73-2.wav");
        assert_eq!(plan.jobs[1].filename, "vst-snare-v80-2.wav");
        assert_eq!(plan.assignments[1].filename, "vst-snare-v80-2.wav");
    }

    #[test]
    fn drum_export_auto_trim_and_cancel_work_as_configured() {
        let root = std::env::temp_dir().join(format!(
            "dawsu-vst3-autotrim-cancel-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let hits = vec![Vst3DrumHit {
            time_ms: 0.0,
            pitch: 36,
            volume: 100,
            name: "Kick".into(),
        }];
        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());

        // 0.25 s tone followed by 0.75 s silence at 48 kHz written as raw interleaved f32.
        let render_one = |_events: Vec<MidiEvent>,
                          raw_path: &Path,
                          _opts: &BounceOptions|
         -> Result<bool, Vst3Error> {
            let mut bytes = Vec::with_capacity(48_000 * 2 * 4);
            for i in 0..48_000usize {
                let s = if i < 12_000 {
                    0.5 * (i as f32 * 0.05).sin()
                } else {
                    0.0
                };
                bytes.extend_from_slice(&s.to_le_bytes());
                bytes.extend_from_slice(&s.to_le_bytes());
            }
            fs::write(raw_path, bytes).map_err(|e| Vst3Error::Bounce(e.to_string()))?;
            Ok(false)
        };

        let trimmed_dir = root.join("trimmed");
        let untrimmed_dir = root.join("untrimmed");
        let cancel = crate::bounce_plan::BounceCancelToken::new();
        let trimmed = execute_vst3_drum_export_with_options(
            &plan,
            &trimmed_dir,
            48_000,
            true,
            Some(&cancel),
            render_one,
        )
        .unwrap();
        let untrimmed = execute_vst3_drum_export_with_options(
            &plan,
            &untrimmed_dir,
            48_000,
            false,
            Some(&cancel),
            render_one,
        )
        .unwrap();

        let trimmed_clip = dawsu_audio::decode(&trimmed[0].path).unwrap();
        let untrimmed_clip = dawsu_audio::decode(&untrimmed[0].path).unwrap();
        assert!(
            trimmed_clip.samples.len() < untrimmed_clip.samples.len() / 2,
            "auto_trim=true ({} samples) must trim trailing silence compared to auto_trim=false ({} samples)",
            trimmed_clip.samples.len(),
            untrimmed_clip.samples.len()
        );

        // Cancelled token aborts before writing output.
        cancel.cancel();
        let cancelled = execute_vst3_drum_export_with_options(
            &plan,
            &root.join("cancelled"),
            48_000,
            true,
            Some(&cancel),
            render_one,
        );
        assert!(cancelled.is_err(), "pre-cancelled bounce token must abort drum export");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ensure_closed_midi_events_closes_dangling_notes_and_keeps_closed_pairs() {
        let mut closed = Vst3Manager::preview_note_to_midi_events(
            MidiPreviewNote {
                channel: 0,
                note: 60,
                velocity: 100,
                duration_ms: 100,
            },
            48_000,
        )
        .to_vec();
        Vst3Manager::ensure_closed_midi_events(&mut closed);
        assert_eq!(closed.len(), 2);

        let mut dangling = vec![
            MidiEvent {
                frame: 10,
                status: 0x92,
                data1: 64,
                data2: 110,
            },
            MidiEvent {
                frame: 20,
                status: 0xB2,
                data1: 64,
                data2: 127,
            },
        ];
        Vst3Manager::ensure_closed_midi_events(&mut dangling);
        assert!(dangling.iter().any(|e| e.frame == 21 && e.status == 0xB2 && e.data1 == 64 && e.data2 == 0));
        assert!(dangling.iter().any(|e| e.frame == 21 && e.status == 0x82 && e.data1 == 64));
    }

    #[test]
    fn moduleinfo_fast_scan_and_blacklist_retry_work_without_sidecar() {
        let root = make_temp_dir("moduleinfo-blacklist");
        let missing_sidecar = root.join("dawsu-vst3-host.exe");
        let blacklist_file = root.join("vst3-blacklist.json");

        // Bundle 1: valid moduleinfo.json + matching inner binary.
        let good = root.join("GoodSynth.vst3");
        fs::create_dir_all(good.join("Contents").join("Resources")).unwrap();
        #[cfg(target_os = "windows")]
        let good_inner = good.join("Contents").join("x86_64-win").join("GoodSynth.vst3");
        #[cfg(target_os = "macos")]
        let good_inner = good.join("Contents").join("MacOS").join("GoodSynth");
        #[cfg(all(unix, not(target_os = "macos")))]
        let good_inner = good.join("Contents").join("x86_64-linux").join("GoodSynth.so");
        fs::create_dir_all(good_inner.parent().unwrap()).unwrap();
        fs::write(&good_inner, b"good-bin").unwrap();
        fs::write(
            good.join("Contents").join("Resources").join("moduleinfo.json"),
            serde_json::json!({
                "Factory Info": { "Vendor": "GoodAudio" },
                "Classes": [{
                    "CID": "0123456789ABCDEF0123456789ABCDEF",
                    "Category": "Audio Module Class",
                    "Name": "GoodSynth",
                    "Sub Categories": ["Instrument"]
                }]
            })
            .to_string(),
        )
        .unwrap();

        // Bundle 2: moduleinfo.json present, but missing current arch binary -> skipped!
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

        let mut manager = Vst3Manager::with_search_dirs(vec![root.clone()])
            .with_host_executable(&missing_sidecar)
            .with_blacklist_path(&blacklist_file);

        let report = manager.scan_plugins().unwrap();
        assert_eq!(report.plugins.len(), 1);
        assert_eq!(report.plugins[0].name, "GoodSynth");
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(report.skipped[0].path, wrong_arch);
        assert!(report.blocked.is_empty());

        // Blacklist GoodSynth, persist it, verify report.blocked catches it, then retry_blocked_plugins clears it.
        let mut bl = Vst3Blacklist::load(&blacklist_file);
        bl.record_failure(&good, "Previous crash".to_string());
        bl.save(&blacklist_file).unwrap();

        let mut reloaded = Vst3Manager::with_search_dirs(vec![root.clone()])
            .with_host_executable(&missing_sidecar)
            .with_blacklist_path(&blacklist_file);
        let blocked_report = reloaded.scan_plugins().unwrap();
        assert!(blocked_report.plugins.is_empty());
        assert_eq!(blocked_report.blocked.len(), 1);
        assert_eq!(blocked_report.blocked[0].path, good);

        let retried = reloaded.retry_blocked_plugins().unwrap();
        assert_eq!(retried.plugins.len(), 1);
        assert!(retried.blocked.is_empty());
        assert!(Vst3Blacklist::load(&blacklist_file).entries.is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
