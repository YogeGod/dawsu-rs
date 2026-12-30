use crate::{DEFAULT_AUTOSAVE_INTERVAL_SECS, OutputBackend, normalize_autosave_interval_secs, shortcuts};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Top workspace ribbon complexity preset: `Focus` hides secondary Hitsounds-tab controls while
/// keeping every menu, shortcut, and `Ctrl+K` command active; `Studio` shows the full DAW bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspacePreset {
    Focus,
    #[default]
    Studio,
}

impl WorkspacePreset {
    pub const fn studio() -> Self {
        Self::Studio
    }
}

/// Valid persisted Right Zone tab IDs (`Media | History | Bookmarks | Difficulty`).
pub const DEFAULT_RIGHT_ZONE_TAB: &str = "media";

/// Normalizes a stored Right Zone tab identifier into one of the four valid tab IDs.
pub fn normalize_right_zone_tab(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "history" => "history",
        "bookmarks" => "bookmarks",
        "difficulty" => "difficulty",
        _ => DEFAULT_RIGHT_ZONE_TAB,
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub recent: Vec<PathBuf>,
    pub songs_folder: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hitsound_library: Option<PathBuf>,
    pub default_samples: PathBuf,
    pub device: Option<String>,
    #[serde(skip_serializing_if = "system_audio_backend")]
    pub audio_backend: OutputBackend,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_buffer_ms: Option<u32>,
    pub song_gain: f32,
    pub song_muted: bool,
    #[serde(default = "default_hitsound_gain")]
    pub hitsound_gain: f32,
    #[serde(default)]
    pub hitsounds_muted: bool,
    pub master_gain: f32,
    pub audition: bool,
    pub follow: bool,
    pub return_on_stop: bool,
    pub show_browser: bool,
    pub show_inspector: bool,
    pub show_controller: bool,
    pub used_only: bool,
    pub lane_names: bool,
    pub object_lines: bool,
    /// Use the Timing editor's osu!stable subdivision colors in Hitsounds and Drums.
    pub stable_snap_colors: bool,
    pub classic_browser: bool,
    pub theme: usize,
    pub key_preset: String,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub key_overrides: std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<String>>>,
    /// The user's choices for the mouse wheel by key preset: "Ctrl+Wheel" to "zoom" (`wheel.rs`).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub wheel: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    pub protect_hitnormals: bool,
    pub clean_redundant_greenlines: bool,
    /// A hit drawn without a hitnormal gets a silent one in Save, Export and Copy hitsounds
    /// (default true). Off, the skin's hitnormal plays under it.
    #[serde(default = "default_true")]
    pub silent_hitnormals: bool,
    /// Keep original song pitch when slowed down or sped up (default true).
    #[serde(default = "default_true")]
    pub keep_pitch: bool,
    /// Automatically check GitHub Releases for newer builds when the app launches (default true).
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    /// Opt-in: after Save, send Ctrl+L to a matching osu!stable editor window on Windows (default false).
    #[serde(default)]
    pub reload_osu_after_save: bool,
    /// The map preview's own window: where it was, and whether it was open when the editor closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_window: Option<WindowPlace>,
    /// UI scale percentage (`90..=200`, default `100`).
    #[serde(default = "default_ui_scale_pct")]
    pub ui_scale_pct: u16,
    /// Active UI colour scheme preset name and optional 9-token HSB overrides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<ColorSchemePreference>,
    /// Last chosen MIDI input port name for hardware keyboard/controller input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_input_port: Option<String>,
    /// Whether the start-screen onboarding checklist card has been dismissed.
    #[serde(default)]
    pub setup_checklist_dismissed: bool,
    /// Whether the user has opened the bundled practice mapset at least once.
    #[serde(default)]
    pub practice_tried: bool,
    /// Optional osu! skin override id/path used by the native Map Preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_skin: Option<String>,
    /// Seconds between timed recovery copies of a dirty difficulty; `0` is Off (default `30`).
    #[serde(default = "default_autosave_interval_secs")]
    pub autosave_interval_secs: u32,
    /// Height in logical pixels of the timeline Song audio bar (`44..=220`, default `84`).
    #[serde(default = "default_song_bar_height")]
    pub song_bar_height: f32,
    /// Disable blinking playhead animations for accessibility (default `false`).
    #[serde(default)]
    pub reduced_motion: bool,
    /// Active tab in the Right Zone (`"media"`, `"history"`, `"bookmarks"`, `"difficulty"`).
    #[serde(default = "default_right_zone_tab")]
    pub right_zone_tab: String,
    /// Render top workspace ribbon pills in compact icon-only mode (Wave 2 `W2-Q4`, default `false`).
    #[serde(default)]
    pub compact_toolbar: bool,
    /// The drum guides' look, when it differs from the standard one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_guides: Option<crate::DrumGuidePreferences>,
    /// User-added custom sample folders shown in the Media tab Location selector (max 16).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_media_folders: Vec<PathBuf>,
    /// Auto-play samples when clicking or arrow-navigating rows in the Media tab (default true).
    #[serde(default = "default_true")]
    pub media_auto_play: bool,
    /// Start a sample at its attack when the browser puts it in the map: silence before the hit
    /// is cut (owner direction 2026-12-12, default true; off keeps effect sounds' lead-in).
    #[serde(default = "default_true")]
    pub media_trim_to_attack: bool,
    /// The one-time "the sample browser has a folder tree" hint was closed; it never shows again.
    #[serde(default)]
    pub sample_browser_hint_seen: bool,
    /// Keep floating VST3 plugin editor windows always on top (`FIX-10`, default `false`).
    #[serde(default)]
    pub vst3_always_on_top: bool,
    /// A newly opened mapset lands on the Overview (default `true`); off: straight in the editor.
    #[serde(default = "default_true")]
    pub open_mapset_in_overview: bool,
    /// The VST3 instrument last loaded on a keysound track, with what was picked inside it. A
    /// track without an instrument offers it as "Load last instrument"; it never loads by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_vst3_instrument: Option<LastVst3Instrument>,
    /// The user's drum sound defaults (Drum Map Setup's "Drum sound defaults" window): a drum
    /// sound id to its osu! hitsound (`drum-hitnormal`) or `auto`. Only the user's changes are
    /// kept; an empty map is the dawsu! defaults.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub drum_sound_defaults: std::collections::BTreeMap<String, String>,
    /// The osu! hitsounds the user gave single rows of one drum map as their defaults, over
    /// `drum_sound_defaults`: by drum map id, then by row.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub drum_row_defaults: dawsu_hitsounding::drums::DrumRowChoices,
    /// Show inline amber markers where multiple sample sets merge into one osu! sound (default `false`).
    #[serde(default)]
    pub show_set_merges: bool,
    /// Workspace toolbar density preset (`Focus` or `Studio`; existing installs default to `Studio`).
    #[serde(default = "WorkspacePreset::studio")]
    pub workspace_preset: WorkspacePreset,
    /// Bottom volume controller lane mode (`false` = per-note bars, `true` = continuous volume line).
    #[serde(default)]
    pub volume_lane_line_mode: bool,
    /// Default Hitsounding mode (`true` = restrict interactive edits to osu!stable's 12 built-in skin lanes).
    #[serde(default)]
    pub default_hitsound_mode: bool,
    /// Whether the collapsible `SliderSamples` drawer above `Song · objects` is expanded (default `false`).
    #[serde(default)]
    pub slider_samples_drawer_open: bool,
    /// The bug & idea helper of beta builds (welcome answer, on/off, developer tools, intro).
    #[serde(default)]
    pub helper: HelperPreferences,
    /// Enable osu!stable Editor Live Sync via local `tosu` WebSocket and 3-way `.osu` merge.
    #[serde(default)]
    pub live_sync_enabled: bool,
    /// Live Sync transport/edit flow direction (default: `Bidirectional`).
    #[serde(default = "default_live_sync_direction")]
    pub live_sync_direction: dawsu_live_sync::SyncDirection,
    /// Live Sync audio routing policy (default: `SongInOsu`).
    #[serde(default)]
    pub live_sync_audio_routing: dawsu_live_sync::SyncAudioRouting,
    /// Manual static latency calibration offset for Live Sync (`-150.0..=150.0` ms, default `0.0`).
    #[serde(default)]
    pub live_sync_offset_ms: f32,
    /// Forward Play/Pause (`Space`) to osu!stable in Bidirectional Live Sync (default: `true`).
    #[serde(default = "default_true")]
    pub live_sync_control_osu_play: bool,
    /// Automatically save `.osu` and reload `osu!stable` (`Ctrl+L`) ~700 ms after edits settle
    /// while Live Sync is enabled and Bidirectional (default: `true`).
    #[serde(default = "default_true")]
    pub live_sync_auto_push_edits: bool,
    /// Opt-in: automatically switch to osu!stable's active difficulty when dawsu! has no unsaved edits.
    #[serde(default)]
    pub live_sync_auto_switch_diff: bool,
    /// Loopback TCP port for `tosu` WebSocket telemetry (default `24050`).
    #[serde(default = "default_live_sync_port")]
    pub live_sync_port: u16,
    /// Optional remembered path to `tosu.exe` for automatic launch when Live Sync turns on.
    #[serde(default)]
    pub live_sync_tosu_path: Option<PathBuf>,
}

/// The bug & idea helper's settings. Builds without the helper keep them and never read them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HelperPreferences {
    /// The first-start question "Use the bug & idea helper?" was answered; it is never asked again.
    pub asked: bool,
    /// The mascot and panel show. Off: nothing is drawn and no helper thread runs.
    pub enabled: bool,
    /// Developer tools: chat with Claude, the test checklist, mockups, Point at it, Record a bug.
    pub developer: bool,
    /// The intro cards were shown once.
    pub intro_seen: bool,
}

/// A keysound VST3 instrument remembered across maps and restarts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastVst3Instrument {
    pub plugin_path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_uid: Option<String>,
    #[serde(default)]
    pub plugin_name: String,
    /// The plug-in's own saved state (base64), for example the Kontakt patch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_b64: Option<String>,
}

/// Colour scheme preset and optional per-token HSB overrides stored in preferences.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorSchemePreference {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub custom_hsb: std::collections::BTreeMap<String, [f32; 3]>,
}

/// A window's place and size in logical pixels, and whether it was open.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlace {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub open: bool,
}

fn default_hitsound_gain() -> f32 {
    1.0
}
fn default_true() -> bool {
    true
}
fn default_ui_scale_pct() -> u16 {
    100
}
fn default_autosave_interval_secs() -> u32 {
    DEFAULT_AUTOSAVE_INTERVAL_SECS
}
fn default_song_bar_height() -> f32 {
    84.0
}
fn default_right_zone_tab() -> String {
    DEFAULT_RIGHT_ZONE_TAB.into()
}
fn system_audio_backend(backend: &OutputBackend) -> bool {
    *backend == OutputBackend::System
}
fn default_live_sync_direction() -> dawsu_live_sync::SyncDirection {
    dawsu_live_sync::SyncDirection::Bidirectional
}
fn default_live_sync_port() -> u16 {
    dawsu_live_sync::DEFAULT_TOSU_PORT
}

impl Preferences {
    pub(crate) fn effective_song_gain(&self) -> f32 {
        if self.song_muted { 0.0 } else { self.song_gain }
    }
    pub(crate) fn effective_hitsound_gain(&self) -> f32 {
        if self.hitsounds_muted { 0.0 } else { self.hitsound_gain }
    }
    /// Clamps and normalizes loaded preferences so every entry point (`with_data_root`,
    /// `headless_persistent`, legacy import) observes identical invariants.
    pub(crate) fn normalize(&mut self) {
        self.master_gain = self.master_gain.clamp(0.0, 1.0);
        self.autosave_interval_secs = normalize_autosave_interval_secs(self.autosave_interval_secs);
        self.right_zone_tab = normalize_right_zone_tab(&self.right_zone_tab).into();
        self.custom_media_folders = crate::media_pool::normalize_custom_folders(std::mem::take(&mut self.custom_media_folders));
        self.drum_sound_defaults.retain(|id, value| dawsu_hitsounding::drums::DrumFamily::is_valid_sound_choice(id, value));
        dawsu_hitsounding::drums::clean_row_choices(&mut self.drum_row_defaults);
        self.live_sync_offset_ms = if self.live_sync_offset_ms.is_finite() { self.live_sync_offset_ms.clamp(-150.0, 150.0) } else { 0.0 };
        if self.live_sync_port == 0 {
            self.live_sync_port = dawsu_live_sync::DEFAULT_TOSU_PORT;
        }
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            songs_folder: PathBuf::new(),
            hitsound_library: None,
            default_samples: PathBuf::new(),
            device: None,
            audio_backend: OutputBackend::System,
            audio_device_id: None,
            audio_buffer_ms: None,
            song_gain: 0.7,
            song_muted: false,
            hitsound_gain: 1.0,
            hitsounds_muted: false,
            master_gain: 0.2,
            audition: true,
            follow: false,
            return_on_stop: true,
            // P2-02: the Side Panel starts closed so the timeline gets the width (owner decision 2026-12-03).
            show_browser: false,
            show_inspector: true,
            show_controller: true,
            used_only: false,
            lane_names: true,
            object_lines: false,
            stable_snap_colors: false,
            classic_browser: false,
            theme: 0,
            key_preset: "DAW".into(),
            key_overrides: Default::default(),
            wheel: Default::default(),
            protect_hitnormals: false,
            clean_redundant_greenlines: false,
            silent_hitnormals: true,
            keep_pitch: true,
            auto_check_updates: true,
            reload_osu_after_save: false,
            preview_window: None,
            ui_scale_pct: 100,
            color_scheme: None,
            midi_input_port: None,
            setup_checklist_dismissed: false,
            practice_tried: false,
            preview_skin: None,
            autosave_interval_secs: DEFAULT_AUTOSAVE_INTERVAL_SECS,
            song_bar_height: default_song_bar_height(),
            reduced_motion: false,
            right_zone_tab: default_right_zone_tab(),
            compact_toolbar: false,
            drum_guides: None,
            custom_media_folders: Vec::new(),
            media_auto_play: true,
            media_trim_to_attack: true,
            sample_browser_hint_seen: false,
            vst3_always_on_top: false,
            open_mapset_in_overview: true,
            last_vst3_instrument: None,
            drum_sound_defaults: Default::default(),
            drum_row_defaults: Default::default(),
            show_set_merges: false,
            workspace_preset: WorkspacePreset::Studio,
            volume_lane_line_mode: false,
            default_hitsound_mode: false,
            slider_samples_drawer_open: false,
            helper: HelperPreferences::default(),
            live_sync_enabled: false,
            live_sync_direction: default_live_sync_direction(),
            live_sync_audio_routing: dawsu_live_sync::SyncAudioRouting::SongInOsu,
            live_sync_offset_ms: 0.0,
            live_sync_control_osu_play: true,
            live_sync_auto_push_edits: true,
            live_sync_auto_switch_diff: false,
            live_sync_port: default_live_sync_port(),
            live_sync_tosu_path: None,
        }
    }
}

/// Why the settings file could not be used.
enum FileProblem {
    Damaged,
    Unreadable(String),
}

fn read(native: &Path, legacy: Option<&Path>) -> (Preferences, bool, Option<FileProblem>) {
    let (mut preferences, first_launch, problem) = match std::fs::read(native) {
        Ok(bytes) => match parse(without_bom(&bytes)) {
            Some(preferences) => (preferences, false, None),
            None => (Preferences::default(), false, Some(FileProblem::Damaged)),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let (preferences, first_launch) = legacy
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|bytes| serde_json::from_slice::<LegacyPreferences>(without_bom(&bytes)).ok())
                .map_or_else(|| (Preferences::default(), true), LegacyPreferences::convert);
            (preferences, first_launch, None)
        }
        Err(error) => (Preferences::default(), false, Some(FileProblem::Unreadable(error.to_string()))),
    };
    preferences.normalize();
    (preferences, first_launch, problem)
}

/// A value that does not fit falls back to its default alone. `None` when the file is no JSON object.
fn parse(bytes: &[u8]) -> Option<Preferences> {
    if let Ok(preferences) = serde_json::from_slice(bytes) {
        return Some(preferences);
    }
    let mut entries: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(bytes).ok()?;
    entries.retain(|name, value| serde_json::from_value::<Preferences>(serde_json::json!({ (name.as_str()): value })).is_ok());
    serde_json::from_value(entries.into()).ok()
}

/// Reads the settings and leaves the file as it is.
#[cfg(test)]
pub(super) fn load(native: &Path, legacy: Option<&Path>) -> (Preferences, bool) {
    let (preferences, first_launch, _) = read(native, legacy);
    (preferences, first_launch)
}

/// The settings a start of dawsu! begins with.
pub(super) struct Startup {
    pub(super) preferences: Preferences,
    pub(super) first_launch: bool,
    /// What the mapper has to know about the settings file.
    problem: Option<String>,
    /// The file holds settings that could not be read: nothing may be written over it.
    keep_file: bool,
}

impl Startup {
    /// Reads the settings and sets a damaged file aside.
    pub(super) fn load(native: &Path, legacy: Option<&Path>) -> Self {
        let (preferences, first_launch, problem) = read(native, legacy);
        let unreadable = |error: &str| {
            let text = format!("Your settings could not be read: {error}. dawsu! shows the default settings and saves no settings until you start it again.");
            (Some(text), true)
        };
        let (problem, keep_file) = match problem {
            None => (None, false),
            Some(FileProblem::Damaged) => match crate::mapset_overview::volume_curves::keep_aside(native) {
                Some(name) => {
                    (Some(format!("Your settings file was damaged. dawsu! starts with the default settings and keeps the old file as {name}.")), false)
                }
                None => unreadable("the file is damaged and could not be renamed"),
            },
            Some(FileProblem::Unreadable(error)) => unreadable(&error),
        };
        Self { preferences, first_launch, problem, keep_file }
    }

    /// The application with these settings. A problem with the settings is shown before one of the audio device.
    pub(super) fn into_app(self, audio: Option<dawsu_audio::AudioEngine>, audio_error: Option<String>, data_root: PathBuf) -> crate::Application {
        let mut app = crate::Application::create(self.preferences, self.first_launch, audio, self.problem.or(audio_error), true, data_root);
        app.shell.keep_settings_file = self.keep_file;
        app
    }
}

pub(super) fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
}

impl crate::Application {
    /// Active data root folder (`data_folder()` in production, isolated scratch dir in tests).
    pub fn data_root(&self) -> &Path {
        &self.shell.data_root
    }

    /// Headless application with isolated on-disk `preferences.json` persistence (no audio device,
    /// no `%LOCALAPPDATA%` reads) for UI persistence tests.
    pub fn headless_persistent(data_root: PathBuf) -> Self {
        let mut app = Self::headless_first_launch(data_root);
        app.shell.first_launch = false;
        app
    }

    /// Headless persistent application that preserves `first_launch` when `preferences.json` does
    /// not yet exist in `data_root` (no audio device, no `%LOCALAPPDATA%` reads).
    pub fn headless_first_launch(data_root: PathBuf) -> Self {
        let mut app = Startup::load(&data_root.join("preferences.json"), None).into_app(None, None, data_root.clone());
        app.doc_session.project_root = Some(data_root.join("projects"));
        app
    }

    /// Persists whether the top workspace ribbon renders in compact icon-only mode.
    pub fn set_compact_toolbar(&mut self, compact: bool) {
        if self.shell.preferences.compact_toolbar == compact {
            return;
        }
        self.shell.preferences.compact_toolbar = compact;
        self.bump_view_revision();
        self.save_preferences();
    }

    /// Persists the active workspace toolbar preset (`Focus` or `Studio`).
    pub fn set_workspace_preset(&mut self, preset: WorkspacePreset) {
        if self.shell.preferences.workspace_preset == preset {
            return;
        }
        self.shell.preferences.workspace_preset = preset;
        self.bump_view_revision();
        self.save_preferences();
    }

    /// Atomically saves both first-launch onboarding choices (keyboard preset and workspace mode)
    /// and clears the `first_launch` flag.
    pub fn complete_first_launch(&mut self, key_preset: &str, workspace_preset: WorkspacePreset) {
        self.shell.preferences.key_preset = key_preset.into();
        self.shell.preferences.workspace_preset = workspace_preset;
        self.shell.keymap = shortcuts::keymap(self.shell.catalogue.definitions(), &self.shell.preferences);
        self.shell.first_launch = false;
        self.save_preferences();
        self.bump_view_revision();
    }

    /// The user's drum sound defaults as stored (only the changed sounds).
    pub fn drum_sound_choices(&self) -> &std::collections::BTreeMap<String, String> {
        &self.shell.preferences.drum_sound_defaults
    }

    /// Sets the default osu! hitsound of drum sound `id` (`drum-hitnormal`, or `auto` for a
    /// pinnable sound) and saves preferences. A value equal to the dawsu! default is not stored;
    /// an invalid one is refused.
    pub fn set_drum_sound_default(&mut self, id: &str, value: &str) -> Result<(), String> {
        use dawsu_hitsounding::drums::DrumFamily;
        if !DrumFamily::is_valid_sound_choice(id, value) {
            return Err(format!("\"{value}\" is not a drum sound default for {id}."));
        }
        let built_in = DrumFamily::SOUND_DEFAULTS
            .iter()
            .find(|d| d.id == id)
            .and_then(|d| d.default)
            .map_or_else(|| DrumFamily::AUTOMATIC.to_string(), DrumFamily::osu_sound_name);
        if value == built_in {
            self.shell.preferences.drum_sound_defaults.remove(id);
        } else {
            self.shell.preferences.drum_sound_defaults.insert(id.to_string(), value.to_string());
        }
        self.save_preferences();
        Ok(())
    }

    /// "Reset to dawsu! defaults": forgets every drum sound default the user set.
    pub fn reset_drum_sound_defaults(&mut self) {
        self.shell.preferences.drum_sound_defaults.clear();
        self.save_preferences();
    }
}

/// Probes standard cross-platform osu! Songs locations when `songs_folder` is not yet configured,
/// and unconditionally auto-wires any installed sample packs across known app/data directories.
pub(super) fn detect_songs_folder_if_empty(preferences: &mut Preferences) {
    detect_startup_folders_with(preferences, default_songs_candidates(), &crate::media_pool::installed_app_dir_candidates());
}

fn detect_startup_folders_with(preferences: &mut Preferences, songs_candidates: Vec<PathBuf>, pack_candidates: &[PathBuf]) {
    detect_songs_folder_with(preferences, songs_candidates);
    crate::media_pool::apply_installed_sample_packs_in(preferences, pack_candidates);
}

fn detect_songs_folder_with(preferences: &mut Preferences, candidates: Vec<PathBuf>) {
    if !preferences.songs_folder.as_os_str().is_empty() {
        return;
    }
    if let Some(found) = candidates.into_iter().find(|path| path.is_dir()) {
        preferences.songs_folder = found;
    }
}

fn default_songs_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("osu!").join("Songs"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        candidates.push(home.join("Library").join("Application Support").join("osu!").join("Songs"));
        candidates.push(home.join(".local").join("share").join("osu-wine").join("osu!").join("Songs"));
        candidates.push(home.join(".local").join("share").join("osu!").join("Songs"));
    }
    candidates
}

/// How two paths are compared: the `\\?\` prefix stripped, case folded only on Windows.
pub(crate) fn recent_key(path: &Path) -> String {
    let shown = dawsu_foundation::display_path(path);
    if cfg!(windows) { shown.to_lowercase() } else { shown }
}

/// The rows of maps that moved get the new path, `(old, new)`. True when there was one.
pub(crate) fn follow_recent(recent: &mut Vec<PathBuf>, moved: &[(PathBuf, PathBuf)]) -> bool {
    let mut changed = false;
    for row in recent.iter_mut() {
        if let Some((_, new)) = moved.iter().find(|(old, _)| recent_key(old) == recent_key(row)) {
            row.clone_from(new);
            changed = true;
        }
    }
    if changed {
        let mut seen = std::collections::BTreeSet::new();
        recent.retain(|row| seen.insert(recent_key(row)));
    }
    changed
}

/// Puts `path` first in Recent, dropping any other spelling of the same file, and keeps 20.
pub(crate) fn remember_recent(recent: &mut Vec<PathBuf>, path: PathBuf) {
    let key = recent_key(&path);
    recent.retain(|p| recent_key(p) != key);
    recent.insert(0, path);
    recent.truncate(20);
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct LegacyPreferences {
    songs_folder: Option<PathBuf>,
    hitsound_folder: Option<PathBuf>,
    recent_maps: Option<Vec<PathBuf>>,
    key_preset: Option<u32>,
    key_style_asked: bool,
    key_overrides: Option<shortcuts::LegacyOverrides>,
    classic_browser: bool,
    browser_open: Option<bool>,
    inspector_open: Option<bool>,
    audition_on_placement: Option<bool>,
    protect_hitnormals: bool,
    lane_names_collapsed: bool,
    global_volume: Option<f32>,
    buffer_ms: Option<u32>,
}

impl LegacyPreferences {
    fn convert(self) -> (Preferences, bool) {
        let mut preferences = Preferences {
            songs_folder: self.songs_folder.unwrap_or_default(),
            hitsound_library: self.hitsound_folder.filter(|path| !path.as_os_str().is_empty()),
            ..Preferences::default()
        };
        let mut seen = HashSet::new();
        preferences.recent = self
            .recent_maps
            .unwrap_or_default()
            .into_iter()
            .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu") || ext.eq_ignore_ascii_case("osz")))
            .filter(|path| seen.insert(recent_key(path)))
            .take(20)
            .collect();
        if self.key_preset == Some(1) {
            preferences.key_preset = "osu!".into();
        }
        preferences.key_overrides = shortcuts::migrate(self.key_overrides.unwrap_or_default());
        preferences.classic_browser = self.classic_browser;
        preferences.audio_buffer_ms = self.buffer_ms.filter(|ms| (2..=500).contains(ms));
        preferences.show_browser = self.browser_open.unwrap_or(preferences.show_browser);
        preferences.show_inspector = self.inspector_open.unwrap_or(preferences.show_inspector);
        preferences.audition = self.audition_on_placement.unwrap_or(preferences.audition);
        preferences.protect_hitnormals = self.protect_hitnormals;
        preferences.lane_names = !self.lane_names_collapsed;
        if let Some(volume) = self.global_volume {
            preferences.master_gain = (volume / 100.0).clamp(0.2, 1.0);
        }
        let first = !self.key_style_asked && !matches!(self.key_preset, Some(0 | 1));
        (preferences, first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::path::PathBuf;

    #[test]
    fn helper_settings_default_off_and_load_from_older_files() {
        assert_eq!(Preferences::default().helper, HelperPreferences::default());
        let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
        assert!(!old.helper.asked && !old.helper.enabled && !old.helper.developer && !old.helper.intro_seen, "a file from before the helper asks again");
        let part: Preferences = serde_json::from_str(r#"{"helper":{"asked":true}}"#).unwrap();
        assert_eq!(part.helper, HelperPreferences { asked: true, ..HelperPreferences::default() }, "missing helper fields take their defaults");
        let on = Preferences { helper: HelperPreferences { asked: true, enabled: true, developer: true, intro_seen: true }, ..Preferences::default() };
        let back: Preferences = serde_json::from_str(&serde_json::to_string(&on).unwrap()).unwrap();
        assert_eq!(back.helper, on.helper, "the helper settings survive a restart");
    }

    #[test]
    fn default_preferences_start_with_side_panel_closed() {
        let prefs = Preferences::default();
        assert!(!prefs.show_browser, "Side Panel must start closed");
        assert!(prefs.show_inspector, "Inspector stays open by default");
        let saved: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
        assert!(saved.show_browser, "a saved open Side Panel stays open");
    }

    /// R-DRUM-DEFAULTS-SETUP: the drum sound defaults survive a restart; only changes are stored,
    /// and a bad value in the file is dropped on load.
    #[test]
    fn drum_sound_defaults_survive_a_restart() {
        let scratch = Scratch::new("prefs-drum-sound-defaults");
        let root = scratch.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let mut app = crate::Application::headless_persistent(root.clone());
        app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
        app.set_drum_sound_default("ride", "drum-hitwhistle").unwrap();
        app.set_drum_sound_default("snare", "soft-hitclap").unwrap();
        assert!(app.set_drum_sound_default("kick", "auto").is_err(), "a family slot is never automatic");
        drop(app);
        let app = crate::Application::headless_persistent(root.clone());
        let want: std::collections::BTreeMap<String, String> =
            [("kick", "normal-hitnormal"), ("ride", "drum-hitwhistle")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(app.drum_sound_choices(), &want, "the snare's own default is not stored");
        drop(app);
        let text = std::fs::read_to_string(root.join("preferences.json")).unwrap().replace("drum-hitwhistle", "drum-sliderslide");
        std::fs::write(root.join("preferences.json"), text).unwrap();
        let mut app = crate::Application::headless_persistent(root.clone());
        assert_eq!(app.drum_sound_choices().len(), 1, "a bad value is dropped on load");
        app.reset_drum_sound_defaults();
        assert!(crate::Application::headless_persistent(root).drum_sound_choices().is_empty(), "Reset to dawsu! defaults");
    }

    #[test]
    fn recent_dedupes_unc_and_plain_forms() {
        let mut recent = vec![PathBuf::from(r"E:\Maps\a.osu"), PathBuf::from(r"\\srv\share\b.osu")];
        remember_recent(&mut recent, PathBuf::from(r"\\?\E:\Maps\a.osu"));
        assert_eq!(recent, [PathBuf::from(r"\\?\E:\Maps\a.osu"), PathBuf::from(r"\\srv\share\b.osu")]);
        remember_recent(&mut recent, PathBuf::from(r"\\?\UNC\srv\share\b.osu"));
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0], PathBuf::from(r"\\?\UNC\srv\share\b.osu"));
        // Case only folds on Windows, where the file system ignores it.
        remember_recent(&mut recent, PathBuf::from(r"e:\maps\A.osu"));
        assert_eq!(recent.len(), if cfg!(windows) { 2 } else { 3 });
        for n in 0..30 {
            remember_recent(&mut recent, PathBuf::from(format!("{n}.osu")));
        }
        assert_eq!(recent.len(), 20);
    }

    #[test]
    fn first_launch_reads_a_copied_csharp_file_without_changing_it() {
        let fixture = Scratch::new("legacy-preferences");
        let native = fixture.path("rust.json");
        let legacy = fixture.path("csharp.json");
        let bytes = br#"{
            "SongsFolder":"test Songs",
            "HitsoundFolder":"test Library",
            "RecentMaps":["first.osu","second.osz","first.osu"],
            "KeyPreset":1,
            "KeyStyleAsked":true,
            "ClassicBrowser":true,
            "InspectorOpen":false,
            "BrowserOpen":false,
            "GlobalVolume":47,
            "BufferMs":45,
            "AuditionOnPlacement":false,
            "ProtectHitnormals":true,
            "LaneNamesCollapsed":true,
            "KeyOverrides":{
                "Cubase":{"undo":["None+F6"]},
                "Osu":{"undo":["None+F5"],"play":["None+F5","None+Space"],"moveLeft":["Alt+OemComma"]}
            }
        }"#;
        std::fs::write(&legacy, bytes).unwrap();
        let (pref, first) = load(&native, Some(&legacy));
        assert!(!first);
        assert_eq!(pref.songs_folder, PathBuf::from("test Songs"));
        assert_eq!(pref.hitsound_library, Some(PathBuf::from("test Library")));
        assert_eq!(pref.recent, ["first.osu", "second.osz"].map(PathBuf::from));
        assert_eq!(pref.key_preset, "osu!");
        assert_eq!(pref.audio_buffer_ms, Some(45));
        assert_eq!(pref.key_overrides["DAW"]["undo"], ["None+F6"]);
        assert!(pref.key_overrides["osu!"]["undo"].is_empty());
        assert_eq!(pref.key_overrides["osu!"]["nudgeLeft"], ["Alt+OemComma"]);
        let app = crate::Application::create(pref.clone(), false, None, None, false, crate::data_folder());
        assert_eq!(app.shell.keymap.command_for(dawsu_editor::keys::KeyCombination::plain(dawsu_editor::keys::Key::F5)), Some("play"));
        assert!(pref.classic_browser && pref.protect_hitnormals);
        assert!(!pref.show_browser && !pref.show_inspector && !pref.audition && !pref.lane_names);
        assert!((pref.master_gain - 0.47).abs() < 0.0001);
        assert!(pref.default_samples.as_os_str().is_empty());
        assert!(!native.exists());
        assert_eq!(std::fs::read(&legacy).unwrap(), bytes);

        std::fs::write(&native, br#"{"classic_browser":false,"key_preset":"DAW"}"#).unwrap();
        let (pref, first) = load(&native, Some(&legacy));
        assert!(!first && !pref.classic_browser);
        assert_eq!(pref.key_preset, "DAW");
        assert!(pref.hitsound_library.is_none());
        assert!(pref.audio_buffer_ms.is_none());

        std::fs::write(&native, b"invalid").unwrap();
        let (pref, first) = load(&native, Some(&legacy));
        assert!(!first && !pref.classic_browser);
        assert_eq!(std::fs::read(&native).unwrap(), b"invalid");
        assert_eq!(std::fs::read(&legacy).unwrap(), bytes);
    }

    #[test]
    fn songs_folder_auto_detection_respects_existing_value_and_picks_first_existing_dir() {
        let fixture = Scratch::new("songs-autodetect");
        let missing = fixture.path("missing");
        let existing = fixture.path("Songs");
        std::fs::create_dir_all(&existing).unwrap();

        let mut pref = Preferences::default();
        detect_songs_folder_with(&mut pref, vec![missing.clone(), existing.clone()]);
        assert_eq!(pref.songs_folder, existing);

        let custom = fixture.path("CustomSongs");
        pref.songs_folder = custom.clone();
        detect_songs_folder_with(&mut pref, vec![existing]);
        assert_eq!(pref.songs_folder, custom);
    }

    #[test]
    fn startup_auto_applies_installed_sample_packs_even_when_songs_folder_is_already_configured() {
        let fixture = Scratch::new("startup-packs-with-existing-songs");
        let existing_songs = fixture.path("Songs");
        let exe_without_packs = fixture.path("test-build");
        let installed_app = fixture.path("installed-dawsu");
        let hitsounds = installed_app.join("Sample Packs").join("Hitsounds");
        let drums = installed_app.join("Sample Packs").join("Drums");
        std::fs::create_dir_all(&existing_songs).unwrap();
        std::fs::create_dir_all(&exe_without_packs).unwrap();
        std::fs::create_dir_all(&hitsounds).unwrap();
        std::fs::create_dir_all(&drums).unwrap();
        std::fs::write(hitsounds.join("kick.wav"), b"RIFF").unwrap();
        std::fs::write(drums.join("snare.wav"), b"RIFF").unwrap();

        let pack_candidates = vec![exe_without_packs, installed_app.clone()];

        // 1. Existing songs_folder + unset hitsound_library -> sets hitsound_library to Sample Packs.
        let mut pref = Preferences { songs_folder: existing_songs.clone(), ..Preferences::default() };
        detect_startup_folders_with(&mut pref, vec![fixture.path("OtherSongs")], &pack_candidates);
        assert_eq!(pref.songs_folder, existing_songs, "existing songs_folder must not be overwritten");
        assert_eq!(pref.hitsound_library, Some(installed_app.join("Sample Packs")));
        assert!(pref.custom_media_folders.is_empty());

        // 2. Existing songs_folder + user-chosen hitsound_library -> appends Hitsounds & Drums custom folders.
        let user_lib = fixture.path("UserLibrary");
        std::fs::create_dir_all(&user_lib).unwrap();
        let mut pref2 = Preferences { songs_folder: existing_songs.clone(), hitsound_library: Some(user_lib.clone()), ..Preferences::default() };
        detect_startup_folders_with(&mut pref2, vec![fixture.path("OtherSongs")], &pack_candidates);
        assert_eq!(pref2.songs_folder, existing_songs);
        assert_eq!(pref2.hitsound_library, Some(user_lib));
        assert_eq!(pref2.custom_media_folders, vec![hitsounds, drums]);
    }

    #[test]
    fn autosave_interval_preferences_normalize_when_the_app_loads_them() {
        let fixture = Scratch::new("autosave-interval-preferences");
        for (stored, expected) in [(Some(5), 15), (Some(999), 120), (Some(0), 0), (Some(60), 60), (None, 30)] {
            let root = fixture.path(&format!("data-{stored:?}"));
            std::fs::create_dir_all(&root).unwrap();
            let json = match stored {
                Some(secs) => format!("{{\"autosave_interval_secs\": {secs}}}"),
                None => "{}".into(),
            };
            std::fs::write(root.join("preferences.json"), json).unwrap();
            let app = crate::Application::with_data_root(root);
            assert_eq!(app.preferences().autosave_interval_secs, expected, "{stored:?}");
        }
    }

    #[test]
    fn media_pool_preferences_default_autoplay_true_and_normalize_custom_folders() {
        let fixture = Scratch::new("media-pool-preferences");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let mut folders = Vec::new();
        for i in 0..20 {
            folders.push(format!("custom_{i}"));
        }
        folders.push("custom_0".into()); // duplicate
        folders.push("".into()); // empty
        let json = serde_json::json!({ "custom_media_folders": folders }).to_string();
        std::fs::write(root.join("preferences.json"), json).unwrap();
        let app = crate::Application::with_data_root(root);
        assert!(app.preferences().media_auto_play, "missing media_auto_play must default true");
        assert_eq!(app.preferences().custom_media_folders.len(), crate::media_pool::MAX_CUSTOM_MEDIA_FOLDERS);
    }

    #[test]
    fn right_zone_tab_normalizes_in_load_and_headless_persistent_and_persists() {
        let fixture = Scratch::new("right-zone-tab-preferences");
        for (idx, (raw, expected)) in [
            (None, "media"),
            (Some("media"), "media"),
            (Some("History"), "history"),
            (Some("bookmarks"), "bookmarks"),
            (Some("DIFFICULTY"), "difficulty"),
            (Some("bogus-tab"), "media"),
            (Some(""), "media"),
        ]
        .into_iter()
        .enumerate()
        {
            let root = fixture.path(&format!("case-{idx}"));
            std::fs::create_dir_all(&root).unwrap();
            let json = match raw {
                Some(tab) => format!("{{\"right_zone_tab\": {tab:?}}}"),
                None => "{}".into(),
            };
            std::fs::write(root.join("preferences.json"), json).unwrap();
            let app = crate::Application::headless_persistent(root.clone());
            assert_eq!(app.preferences().right_zone_tab, expected, "headless_persistent {raw:?}");
            let (loaded, _) = load(&root.join("preferences.json"), None);
            assert_eq!(loaded.right_zone_tab, expected, "load {raw:?}");
        }

        // Round-trip save via Application::save_preferences -> reload via headless_persistent.
        let save_root = fixture.path("save-roundtrip");
        std::fs::create_dir_all(&save_root).unwrap();
        let mut app = crate::Application::headless_persistent(save_root.clone());
        assert_eq!(app.preferences().right_zone_tab, "media");
        app.update_preferences(|p| p.right_zone_tab = "bookmarks".into());
        app.save_preferences();
        let reloaded = crate::Application::headless_persistent(save_root);
        assert_eq!(reloaded.preferences().right_zone_tab, "bookmarks");
    }

    #[test]
    fn mapset_overview_preferences_default_and_round_trip() {
        let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
        assert!(old.open_mapset_in_overview, "old files without the field open mapsets in the Overview (P3-02b SD2)");
        assert!(Preferences::default().open_mapset_in_overview);
        // A file from the old panel (P3-02) still loads; its two keys are dropped (P3-02b m5).
        let panel: Preferences = serde_json::from_str(r#"{"show_browser":false,"show_mapset_overview":false,"mapset_overview_height":150.0}"#).unwrap();
        assert!(!panel.show_browser, "the other keys still load");
        assert!(panel.open_mapset_in_overview);
        let saved = serde_json::to_string(&panel).unwrap();
        assert!(!saved.contains("show_mapset_overview") && !saved.contains("mapset_overview_height"), "{saved}");

        let fixture = Scratch::new("prefs_mapset_overview");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let mut app = crate::Application::headless_persistent(root.clone());
        assert!(app.preferences().open_mapset_in_overview);
        app.update_preferences(|p| p.open_mapset_in_overview = false);
        app.save_preferences();
        let reloaded = crate::Application::headless_persistent(root);
        assert!(!reloaded.preferences().open_mapset_in_overview, "the choice survives a restart");
    }

    #[test]
    fn a_file_from_the_old_mapset_overview_panel_still_loads() {
        // The old in-editor panel's two keys (P3-02 S2) are gone (R-OVX-DEL-OLDPANEL); a file that
        // still carries them loads with every other key kept, and the next save drops them.
        let fixture = Scratch::new("prefs_old_mapset_overview");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("preferences.json");
        std::fs::write(&file, r#"{"show_browser":false,"right_zone_tab":"bookmarks","show_mapset_overview":true,"mapset_overview_height":150.0}"#).unwrap();
        let mut app = crate::Application::headless_persistent(root.clone());
        assert!(!app.preferences().show_browser, "the other keys load, not the defaults");
        assert_eq!(app.preferences().right_zone_tab, "bookmarks");
        app.update_preferences(|p| p.lane_names = !p.lane_names);
        app.save_preferences();
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(!saved.contains("show_mapset_overview") && !saved.contains("mapset_overview_height"), "{saved}");
        let reloaded = crate::Application::headless_persistent(root);
        assert!(!reloaded.preferences().show_browser);
        assert_eq!(reloaded.preferences().right_zone_tab, "bookmarks");
    }

    #[test]
    fn a_file_with_the_removed_step_pads_switch_still_loads() {
        // The beat step pads are gone (R-UX-REMOVE-STEP-PADS); a file that still carries
        // `step_pads_mode: true` loads with every other key kept, and the next save drops it.
        let fixture = Scratch::new("prefs_old_step_pads");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("preferences.json");
        std::fs::write(&file, r#"{"show_browser":true,"right_zone_tab":"bookmarks","step_pads_mode":true}"#).unwrap();
        let mut app = crate::Application::headless_persistent(root.clone());
        assert!(app.preferences().show_browser, "the other keys load, not the defaults");
        assert_eq!(app.preferences().right_zone_tab, "bookmarks");
        app.update_preferences(|p| p.lane_names = !p.lane_names);
        app.save_preferences();
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(!saved.contains("step_pads_mode"), "{saved}");
        let reloaded = crate::Application::headless_persistent(root);
        assert!(reloaded.preferences().show_browser);
        assert_eq!(reloaded.preferences().right_zone_tab, "bookmarks");
    }

    #[test]
    fn vst3_always_on_top_persists_and_initializes_vst3_manager_on_boot() {
        let fixture = Scratch::new("prefs_vst3_topmost");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();

        let mut app = crate::Application::headless_persistent(root.clone());
        assert!(!app.preferences().vst3_always_on_top);
        assert!(!app.plugins.vst3.always_on_top());

        app.set_vst3_always_on_top(true);
        assert!(app.preferences().vst3_always_on_top);
        assert!(app.plugins.vst3.always_on_top());

        let reloaded = crate::Application::headless_persistent(root);
        assert!(reloaded.preferences().vst3_always_on_top);
        assert!(reloaded.plugins.vst3.always_on_top());
    }

    #[test]
    fn the_last_vst3_instrument_survives_a_restart_and_old_files_still_load() {
        let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
        assert_eq!(old.last_vst3_instrument, None);
        assert!(!serde_json::to_string(&old).unwrap().contains("last_vst3_instrument"));

        let fixture = Scratch::new("prefs_last_vst3");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let mut app = crate::Application::headless_persistent(root.clone());
        let last = LastVst3Instrument {
            plugin_path: PathBuf::from("C:/VST3/Kontakt 7.vst3"),
            plugin_uid: Some("UID-K7".into()),
            plugin_name: "Kontakt 7".into(),
            state_b64: Some("S0FUQ0g=".into()),
        };
        app.shell.preferences.last_vst3_instrument = Some(last.clone());
        app.save_preferences();
        let reloaded = crate::Application::headless_persistent(root);
        assert_eq!(reloaded.preferences().last_vst3_instrument, Some(last));
    }

    #[test]
    fn show_set_merges_defaults_false_deserializes_from_legacy_json_and_roundtrips() {
        assert!(!Preferences::default().show_set_merges);
        let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
        assert!(!old.show_set_merges);

        let fixture = Scratch::new("prefs_show_set_merges");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let mut app = crate::Application::headless_persistent(root.clone());
        assert!(!app.preferences().show_set_merges);
        let token_before = app.view_state_token();
        app.set_show_set_merges(true);
        assert!(app.preferences().show_set_merges);
        assert_ne!(app.view_state_token(), token_before);

        let reloaded = crate::Application::headless_persistent(root);
        assert!(reloaded.preferences().show_set_merges);
    }

    #[test]
    fn workspace_preset_defaults_studio_deserializes_legacy_json_and_roundtrips() {
        assert_eq!(Preferences::default().workspace_preset, WorkspacePreset::Studio);
        let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
        assert_eq!(old.workspace_preset, WorkspacePreset::Studio, "existing installs must default to Studio");

        let fixture = Scratch::new("prefs_workspace_preset");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let mut app = crate::Application::headless_persistent(root.clone());
        assert_eq!(app.preferences().workspace_preset, WorkspacePreset::Studio);

        let token_before = app.view_state_token();
        app.set_workspace_preset(WorkspacePreset::Focus);
        assert_eq!(app.preferences().workspace_preset, WorkspacePreset::Focus);
        assert_ne!(app.view_state_token(), token_before);

        let reloaded = crate::Application::headless_persistent(root.clone());
        assert_eq!(reloaded.preferences().workspace_preset, WorkspacePreset::Focus);

        // Atomic first-launch commit sets both key preset and workspace mode independently.
        let mut fresh = crate::Application::create(Preferences::default(), false, None, None, true, root.clone());
        fresh.shell.first_launch = true;
        fresh.complete_first_launch("osu!", WorkspacePreset::Focus);
        assert!(!fresh.first_launch());
        assert_eq!(fresh.preferences().key_preset, "osu!");
        assert_eq!(fresh.preferences().workspace_preset, WorkspacePreset::Focus);
        let reloaded2 = crate::Application::headless_persistent(root);
        assert_eq!(reloaded2.preferences().key_preset, "osu!");
        assert_eq!(reloaded2.preferences().workspace_preset, WorkspacePreset::Focus);
    }

    #[test]
    fn a_value_this_build_does_not_know_costs_only_that_setting() {
        let fixture = Scratch::new("prefs_odd_value");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("preferences.json");
        std::fs::write(&file, r#"{"workspace_preset":"cinema","ui_scale_pct":-5,"songs_folder":"E:/osu!/Songs","key_overrides":{"DAW":{"undo":["None+F6"]}}}"#)
            .unwrap();
        let mut app = crate::Application::headless_persistent(root);
        app.save_preferences();
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["songs_folder"], "E:/osu!/Songs", "the Songs folder stays");
        assert_eq!(saved["key_overrides"]["DAW"]["undo"][0], "None+F6", "the changed shortcut stays");
        assert_eq!((app.preferences().workspace_preset, app.preferences().ui_scale_pct), (WorkspacePreset::Studio, 100), "the odd values are the defaults");
    }

    #[test]
    fn a_damaged_settings_file_is_kept_aside_and_named() {
        let fixture = Scratch::new("prefs_damaged");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("preferences.json"), b"{ not json").unwrap();
        let mut app = crate::Application::headless_persistent(root.clone());
        let error = app.error().map(str::to_owned);
        app.save_preferences();
        let kept = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).find(|p| p.is_file() && std::fs::read(p).unwrap() == b"{ not json");
        let name = kept.expect("the old file is still in the folder").file_name().unwrap().to_string_lossy().into_owned();
        let want = format!("Your settings file was damaged. dawsu! starts with the default settings and keeps the old file as {name}.");
        assert_eq!(error, Some(want));
        assert!(serde_json::from_slice::<Preferences>(&std::fs::read(root.join("preferences.json")).unwrap()).is_ok(), "the new settings are saved");
    }

    #[cfg(windows)]
    #[test]
    fn a_settings_file_that_cannot_be_read_is_not_written_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let fixture = Scratch::new("prefs_held");
        let root = fixture.path("data");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("preferences.json");
        let old = br#"{"songs_folder":"E:/osu!/Songs"}"#;
        std::fs::write(&file, old).unwrap();
        let holder = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        let mut app = crate::Application::headless_persistent(root);
        drop(holder);
        let error = app.error().unwrap_or_default().to_owned();
        app.save_preferences();
        assert_eq!(std::fs::read(&file).unwrap(), old, "the file stays byte for byte");
        assert!(error.starts_with("Your settings could not be read: "), "{error}");
        assert!(error.ends_with(" dawsu! shows the default settings and saves no settings until you start it again."), "{error}");
    }
}
