use crate::{
    DEFAULT_AUTOSAVE_INTERVAL_SECS, OutputBackend, Preferences, default_song_bar_height,
    normalize_autosave_interval_secs, shortcuts,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Active tab inside the unified Right Zone panel (`Media | History | Bookmarks | Difficulty`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RightZoneTab {
    #[default]
    Media,
    History,
    Bookmarks,
    Difficulty,
}

impl RightZoneTab {
    fn from_serialized(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "history" => Self::History,
            "bookmarks" => Self::Bookmarks,
            "difficulty" => Self::Difficulty,
            _ => Self::Media,
        }
    }
}

impl<'de> Deserialize<'de> for RightZoneTab {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserialize_right_zone_tab(deserializer)
    }
}

/// Deserializes `RightZoneTab` without failing on unknown strings or legacy/malformed values,
/// falling back to `RightZoneTab::Media` so existing `preferences.json` settings are never wiped.
pub(crate) fn deserialize_right_zone_tab<'de, D>(deserializer: D) -> Result<RightZoneTab, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .map(RightZoneTab::from_serialized)
        .unwrap_or(RightZoneTab::Media))
}

impl Preferences {
    /// Clamps and normalizes loaded preferences so every entry point (`with_data_root`,
    /// `headless_persistent`, legacy import) observes identical invariants.
    pub(crate) fn normalize(&mut self) {
        self.master_gain = self.master_gain.clamp(0.2, 1.0);
        self.autosave_interval_secs = normalize_autosave_interval_secs(self.autosave_interval_secs);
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
            show_browser: true,
            show_inspector: true,
            show_controller: true,
            used_only: false,
            lane_names: true,
            object_lines: false,
            classic_browser: false,
            theme: 0,
            key_preset: "DAW".into(),
            key_overrides: Default::default(),
            protect_hitnormals: false,
            clean_redundant_greenlines: false,
            keep_pitch: true,
            auto_check_updates: true,
            step_pads_mode: false,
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
            compact_toolbar: false,
            right_zone_tab: RightZoneTab::Media,
        }
    }
}

pub(super) fn load(native: &Path, legacy: Option<&Path>) -> (Preferences, bool) {
    let (mut preferences, first_launch) = match std::fs::read(native) {
        Ok(bytes) => (
            serde_json::from_slice(without_bom(&bytes)).unwrap_or_default(),
            false,
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => legacy
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<LegacyPreferences>(without_bom(&bytes)).ok())
            .map_or_else(
                || (Preferences::default(), true),
                LegacyPreferences::convert,
            ),
        Err(_) => (Preferences::default(), false),
    };
    preferences.normalize();
    (preferences, first_launch)
}

pub(super) fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
}

impl crate::Application {
    /// Active data root folder (`data_folder()` in production, isolated scratch dir in tests).
    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    /// Headless application with isolated on-disk `preferences.json` persistence (no audio device,
    /// no `%LOCALAPPDATA%` reads) for UI persistence tests.
    pub fn headless_persistent(data_root: PathBuf) -> Self {
        let (preferences, _) = load(&data_root.join("preferences.json"), None);
        let mut app = Self::create(preferences, false, None, None, true, data_root.clone());
        app.project_root = Some(data_root.join("projects"));
        app
    }

    /// Persists whether the top ribbon renders in compact icon-only mode.
    pub fn set_compact_toolbar(&mut self, compact: bool) {
        if self.preferences.compact_toolbar == compact {
            return;
        }
        self.preferences.compact_toolbar = compact;
        self.bump_view_revision();
        self.save_preferences();
    }

    /// Persists the active tab inside the unified Right Zone panel.
    pub fn set_right_zone_tab(&mut self, tab: RightZoneTab) {
        if self.preferences.right_zone_tab == tab {
            return;
        }
        self.preferences.right_zone_tab = tab;
        self.bump_view_revision();
        self.save_preferences();
    }
}

/// Probes standard cross-platform osu! Songs locations when `songs_folder` is not yet configured.
pub(super) fn detect_songs_folder_if_empty(preferences: &mut Preferences) {
    detect_songs_folder_with(preferences, default_songs_candidates());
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
            hitsound_library: self
                .hitsound_folder
                .filter(|path| !path.as_os_str().is_empty()),
            ..Preferences::default()
        };
        let mut seen = HashSet::new();
        preferences.recent = self
            .recent_maps
            .unwrap_or_default()
            .into_iter()
            .filter(|path| {
                path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("osu") || ext.eq_ignore_ascii_case("osz")
                })
            })
            .filter(|path| seen.insert(path.to_string_lossy().to_lowercase()))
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
        assert_eq!(
            app.keymap
                .command_for(dawsu_editor::keys::KeyCombination::plain(
                    dawsu_editor::keys::Key::F5
                )),
            Some("play")
        );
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
    fn legacy_json_missing_wave2_fields_defaults_compact_toolbar_and_right_zone_tab() {
        let json = br#"{"songs_folder":"E:/osu!/Songs","show_inspector":false}"#;
        let prefs: Preferences = serde_json::from_slice(json).expect("legacy prefs must parse");
        assert_eq!(prefs.songs_folder, PathBuf::from("E:/osu!/Songs"));
        assert!(!prefs.show_inspector);
        assert!(!prefs.compact_toolbar);
        assert_eq!(prefs.right_zone_tab, RightZoneTab::Media);
    }

    #[test]
    fn unknown_and_mixed_case_right_zone_tab_normalize_without_wiping_preferences() {
        for raw_tab in [r#""future_unknown_tab""#, r#""""#, "null", "42", r#"{"nested":true}"#] {
            let json = format!(
                r#"{{"songs_folder":"E:/Custom/Songs","compact_toolbar":true,"right_zone_tab":{raw_tab}}}"#
            );
            let prefs: Preferences =
                serde_json::from_slice(json.as_bytes()).expect("unknown right_zone_tab must not fail");
            assert_eq!(prefs.songs_folder, PathBuf::from("E:/Custom/Songs"), "raw={raw_tab}");
            assert!(prefs.compact_toolbar, "raw={raw_tab}");
            assert_eq!(prefs.right_zone_tab, RightZoneTab::Media, "raw={raw_tab}");
        }
        for (raw, expected, canonical) in [
            ("media", RightZoneTab::Media, "media"),
            ("History", RightZoneTab::History, "history"),
            ("bookmarks", RightZoneTab::Bookmarks, "bookmarks"),
            ("DIFFICULTY", RightZoneTab::Difficulty, "difficulty"),
        ] {
            let json = format!(r#"{{"right_zone_tab":"{raw}"}}"#);
            let prefs: Preferences = serde_json::from_slice(json.as_bytes()).unwrap();
            assert_eq!(prefs.right_zone_tab, expected);
            assert_eq!(serde_json::to_string(&expected).unwrap(), format!(r#""{canonical}""#));
        }
    }

    #[test]
    fn set_compact_toolbar_and_right_zone_tab_persist_and_bump_view_revision() {
        let fixture = Scratch::new("wave2-preferences-roundtrip");
        let root = fixture.path("data");
        let mut app = crate::Application::headless_persistent(root.clone());
        assert!(!app.preferences().compact_toolbar);
        assert_eq!(app.preferences().right_zone_tab, RightZoneTab::Media);

        // No-op calls must not bump view_revision.
        let tok0 = app.view_state_token();
        app.set_compact_toolbar(false);
        app.set_right_zone_tab(RightZoneTab::Media);
        assert_eq!(app.view_state_token(), tok0);

        // Changing compact_toolbar bumps view_revision and persists via safe_write.
        app.set_compact_toolbar(true);
        let tok1 = app.view_state_token();
        assert_ne!(tok1, tok0);
        assert!(app.preferences().compact_toolbar);

        // Changing right_zone_tab bumps view_revision and persists via safe_write.
        app.set_right_zone_tab(RightZoneTab::Bookmarks);
        let tok2 = app.view_state_token();
        assert_ne!(tok2, tok1);
        assert_eq!(app.preferences().right_zone_tab, RightZoneTab::Bookmarks);

        // Reloading from disk restores both fields cleanly.
        let reloaded = crate::Application::headless_persistent(root);
        assert!(reloaded.preferences().compact_toolbar);
        assert_eq!(reloaded.preferences().right_zone_tab, RightZoneTab::Bookmarks);
    }
}
