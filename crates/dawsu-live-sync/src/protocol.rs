//! `tosu` WebSocket v2 + v2/precise telemetry protocol, Live Sync configuration types, and
//! canonical `Songs/` path validation.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::path::{Path, PathBuf};

/// Default loopback TCP port used by `tosu`.
pub const DEFAULT_TOSU_PORT: u16 = 24050;

/// Minimum allowed manual sync offset (ms).
pub const MIN_SYNC_OFFSET_MS: f64 = -150.0;

/// Maximum allowed manual sync offset (ms).
pub const MAX_SYNC_OFFSET_MS: f64 = 150.0;

/// Direction of Live Sync transport and edit flow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncDirection {
    /// `osu!stable` drives dawsu!'s transport and `.osu` saves merge into dawsu!.
    #[default]
    FollowOsu,
    /// `osu!stable` drives dawsu!, and dawsu! ruler seeks (plus opt-in Play/Pause) drive `osu!stable`.
    Bidirectional,
    /// Transport stays independent; only `.osu` save diff-merge runs.
    EditsOnly,
}

/// Audio routing policy while Live Sync is locked to `osu!stable` playback.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncAudioRouting {
    /// `osu!stable` plays the music track; dawsu! mutes its song bus non-destructively and plays hitsounds/instruments.
    #[default]
    SongInOsu,
    /// dawsu! plays the full mix (song + hitsounds); user mutes `osu!stable`.
    AllInDawsu,
    /// Visual playhead and preview follow `osu!stable` silently while dawsu! audio stays muted.
    VisualOnly,
}

/// High-level Live Sync connection and alignment status surfaced to the UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LiveSyncStatus {
    #[default]
    Off,
    WaitingForTosu,
    NotInEditor,
    LazerUnsupported,
    MapMismatch {
        active_osu_path: PathBuf,
        display_name: String,
    },
    Synced,
}

/// Persisted user configuration for `osu!stable` Live Sync.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LiveSyncConfig {
    pub enabled: bool,
    pub direction: SyncDirection,
    pub audio_routing: SyncAudioRouting,
    pub offset_ms: f64,
    pub auto_switch_when_clean: bool,
    pub control_osu_play_pause: bool,
    pub port: u16,
}

impl Default for LiveSyncConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            direction: SyncDirection::FollowOsu,
            audio_routing: SyncAudioRouting::SongInOsu,
            offset_ms: 0.0,
            auto_switch_when_clean: false,
            control_osu_play_pause: false,
            port: DEFAULT_TOSU_PORT,
        }
    }
}

impl LiveSyncConfig {
    /// Returns `offset_ms` clamped to `[-150.0, +150.0]` with non-finite values mapped to `0.0`.
    pub fn clamped_offset_ms(&self) -> f64 {
        if self.offset_ms.is_finite() { self.offset_ms.clamp(MIN_SYNC_OFFSET_MS, MAX_SYNC_OFFSET_MS) } else { 0.0 }
    }
}

/// Active telemetry transport feeding Live Sync.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TelemetrySource {
    /// Built-in 120 Hz read-only `osu!stable` reader (zero external `tosu.exe` required).
    Direct,
    /// Loopback `tosu` WebSocket (`127.0.0.1:24050`) fallback.
    #[default]
    Tosu,
}

/// Which osu! client `tosu` or direct reader reports. Only `Stable` is supported by Live Sync.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TosuClientKind {
    Stable,
    Lazer,
    #[default]
    Unknown,
}

/// Parsed snapshot from `tosu`'s `/websocket/v2` endpoint.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TosuSnapshot {
    pub client: TosuClientKind,
    pub in_editor: bool,
    pub state_number: Option<i32>,
    pub state_name: Option<String>,
    pub game_folder: Option<String>,
    pub songs_folder: Option<String>,
    pub beatmap_file: Option<String>,
    pub live_time_ms: Option<f64>,
    pub artist: Option<String>,
    pub title: Option<String>,
    pub version: Option<String>,
    /// Pre-resolved canonical `.osu` path populated on the background `dawsu-live-sync-v2`
    /// worker thread so the 60 Hz UI thread performs zero filesystem I/O.
    pub resolved_path: Option<PathBuf>,
    /// Pre-resolved `osu!.exe` path derived from `folders.game` on the background worker thread.
    pub resolved_osu_exe: Option<PathBuf>,
    /// Optional live Beat Snap Divisor reported by a direct reader (Stage 2B hook).
    pub live_beat_divisor: Option<u32>,
}

impl TosuSnapshot {
    /// Human-readable label for the beatmap currently open in `osu!stable`.
    pub fn display_name(&self) -> String {
        let artist = self.artist.as_deref().unwrap_or("").trim();
        let title = self.title.as_deref().unwrap_or("").trim();
        let version = self.version.as_deref().unwrap_or("").trim();
        let base = match (artist.is_empty(), title.is_empty()) {
            (false, false) => format!("{artist} - {title}"),
            (true, false) => title.to_owned(),
            (false, true) => artist.to_owned(),
            (true, true) => {
                self.beatmap_file.as_deref().and_then(|p| Path::new(p).file_name()).and_then(|n| n.to_str()).unwrap_or("Unknown beatmap").to_owned()
            }
        };
        if version.is_empty() { base } else { format!("{base} [{version}]") }
    }

    /// Resolves and validates the active `.osu` path against `songs_folder`.
    pub fn resolved_beatmap_path(&self) -> Option<PathBuf> {
        let songs = self.songs_folder.as_deref()?;
        let beatmap = self.beatmap_file.as_deref()?;
        validate_songs_beatmap_path(Path::new(songs), beatmap)
    }

    /// Resolves `<folders.game>/osu!.exe` when `folders.game` points to an `osu!stable` install.
    pub fn resolve_osu_stable_exe(&self) -> Option<PathBuf> {
        let game = self.game_folder.as_deref()?;
        if game.to_ascii_lowercase().contains("lazer") {
            return None;
        }
        let cand = Path::new(game).join("osu!.exe");
        std::fs::metadata(&cand).ok().filter(|m| m.is_file()).map(|_| cand)
    }
}

/// Optional Phase 3 hook for read-only incremental hitsound deltas published over loopback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalHitDelta {
    pub time_ms: f64,
    pub volume: i32,
    pub hits: Vec<String>,
}

/// Error returned when decoding a `tosu` WebSocket payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    InvalidJson(String),
    MissingField(&'static str),
    NonFiniteNumber(&'static str),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(err) => write!(f, "invalid tosu JSON: {err}"),
            Self::MissingField(field) => write!(f, "missing tosu field: {field}"),
            Self::NonFiniteNumber(field) => write!(f, "non-finite tosu number: {field}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

/// Parses a JSON payload from `tosu`'s `/websocket/v2` endpoint.
pub fn parse_v2_json(text: &str) -> Result<TosuSnapshot, ProtocolError> {
    let root: Value = serde_json::from_str(text).map_err(|e| ProtocolError::InvalidJson(e.to_string()))?;
    if !root.is_object() {
        return Err(ProtocolError::InvalidJson("expected JSON object".to_owned()));
    }

    let client = parse_client_kind(&root);
    let (state_number, state_name) = parse_state(&root);
    let in_editor = state_number == Some(1) || state_name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("edit") || n.eq_ignore_ascii_case("editor"));

    let game_folder = get_non_empty_str(&root, &["folders", "game"]);
    let songs_folder = get_non_empty_str(&root, &["folders", "songs"]);
    let beatmap_file = get_non_empty_str(&root, &["directPath", "beatmapFile"]).or_else(|| {
        let folder = get_non_empty_str(&root, &["folders", "beatmap"])?;
        let file = get_non_empty_str(&root, &["files", "beatmap"])?;
        Some(Path::new(&folder).join(file).to_string_lossy().into_owned())
    });

    let live_time_ms = match get_f64(&root, &["beatmap", "time", "live"]) {
        Some(v) if v.is_finite() => Some(v),
        Some(_) => return Err(ProtocolError::NonFiniteNumber("beatmap.time.live")),
        None => None,
    };

    let artist = get_non_empty_str(&root, &["beatmap", "artist"]);
    let title = get_non_empty_str(&root, &["beatmap", "title"]);
    let version = get_non_empty_str(&root, &["beatmap", "version"]);

    Ok(TosuSnapshot {
        client,
        in_editor,
        state_number,
        state_name,
        game_folder,
        songs_folder,
        beatmap_file,
        live_time_ms,
        artist,
        title,
        version,
        resolved_path: None,
        resolved_osu_exe: None,
        live_beat_divisor: None,
    })
}

/// Parses a JSON payload from `tosu`'s `/websocket/v2/precise` endpoint and returns `currentTime` in ms.
///
/// Negative values (beatmap lead-in) are preserved as-is so the clock lock can park at `0.0 ms`.
pub fn parse_precise_json(text: &str) -> Result<f64, ProtocolError> {
    let root: Value = serde_json::from_str(text).map_err(|e| ProtocolError::InvalidJson(e.to_string()))?;
    let value = get_f64(&root, &["currentTime"]).or_else(|| get_f64(&root, &["beatmap", "time", "live"])).ok_or(ProtocolError::MissingField("currentTime"))?;
    if !value.is_finite() {
        return Err(ProtocolError::NonFiniteNumber("currentTime"));
    }
    Ok(value)
}

/// Validates that `raw_rel_or_abs` resolves to an existing `.osu` file canonically contained
/// strictly inside `songs_root`.
///
/// Rejects path traversal (`..`), symlinks escaping `songs_root`, null bytes, and non-`.osu` files.
pub fn validate_songs_beatmap_path(songs_root: &Path, raw_rel_or_abs: &str) -> Option<PathBuf> {
    let trimmed = raw_rel_or_abs.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let candidate = if Path::new(trimmed).is_absolute() { PathBuf::from(trimmed) } else { songs_root.join(trimmed.replace('\\', "/")) };
    if !candidate.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("osu")) {
        return None;
    }
    let canon_root = std::fs::canonicalize(songs_root).ok()?;
    let canon_candidate = std::fs::canonicalize(&candidate).ok()?;
    if canon_candidate == canon_root || !canon_candidate.starts_with(&canon_root) || !canon_candidate.is_file() {
        return None;
    }
    Some(dawsu_foundation::path::plain_os_path(&canon_candidate))
}

fn parse_client_kind(root: &Value) -> TosuClientKind {
    let raw = get_non_empty_str(root, &["client"]).or_else(|| get_non_empty_str(root, &["settings", "client"]));
    let lower = raw.as_deref().map(str::to_ascii_lowercase);
    match lower.as_deref() {
        Some("stable" | "osu!stable") => TosuClientKind::Stable,
        Some("lazer" | "osu!lazer") => TosuClientKind::Lazer,
        _ => TosuClientKind::Unknown,
    }
}

fn parse_state(root: &Value) -> (Option<i32>, Option<String>) {
    let Some(state) = root.get("state") else {
        return (None, None);
    };
    match state {
        Value::Number(n) => (n.as_i64().and_then(|v| i32::try_from(v).ok()), None),
        Value::String(s) => {
            let trimmed = s.trim();
            (None, (!trimmed.is_empty()).then(|| trimmed.to_owned()))
        }
        Value::Object(map) => {
            let number = map.get("number").and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok());
            let name = map.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
            (number, name)
        }
        _ => (None, None),
    }
}

fn get_path<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = root;
    for &key in path {
        cur = cur.get(key)?;
    }
    Some(cur)
}

fn get_non_empty_str(root: &Value, path: &[&str]) -> Option<String> {
    get_path(root, path).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn get_f64(root: &Value, path: &[&str]) -> Option<f64> {
    get_path(root, path).and_then(Value::as_f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn unique_temp_dir(label: &str) -> PathBuf {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("dawsu-live-sync-proto-{label}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_tosu_v2_editor_object_state() {
        let payload = r#"{
            "client": "stable",
            "state": { "number": 1, "name": "edit" },
            "folders": { "songs": "C:\\osu!\\Songs" },
            "directPath": { "beatmapFile": "12345 Artist - Song\\Artist - Song (Mapper) [Insane].osu" },
            "beatmap": {
                "artist": "Camellia",
                "title": "Exit This Earth's Atomosphere",
                "version": "Insane",
                "time": { "live": 42150.5 }
            }
        }"#;
        let snap = parse_v2_json(payload).unwrap();
        assert_eq!(snap.client, TosuClientKind::Stable);
        assert!(snap.in_editor);
        assert_eq!(snap.state_number, Some(1));
        assert_eq!(snap.state_name.as_deref(), Some("edit"));
        assert_eq!(snap.songs_folder.as_deref(), Some(r"C:\osu!\Songs"));
        assert_eq!(snap.beatmap_file.as_deref(), Some(r"12345 Artist - Song\Artist - Song (Mapper) [Insane].osu"));
        assert_eq!(snap.live_time_ms, Some(42150.5));
        assert_eq!(snap.display_name(), "Camellia - Exit This Earth's Atomosphere [Insane]");
    }

    #[test]
    fn parses_tosu_v2_integer_state_and_lazer_rejection() {
        let int_state = r#"{ "client": "stable", "state": 1, "beatmap": { "time": { "live": 1000 } } }"#;
        let snap = parse_v2_json(int_state).unwrap();
        assert_eq!(snap.client, TosuClientKind::Stable);
        assert!(snap.in_editor);
        assert_eq!(snap.state_number, Some(1));

        let menu_state = r#"{ "client": "stable", "state": { "number": 5, "name": "selectPlay" } }"#;
        let snap_menu = parse_v2_json(menu_state).unwrap();
        assert!(!snap_menu.in_editor);

        let lazer_state = r#"{ "client": "lazer", "state": { "number": 1, "name": "edit" } }"#;
        let snap_lazer = parse_v2_json(lazer_state).unwrap();
        assert_eq!(snap_lazer.client, TosuClientKind::Lazer);
        assert!(snap_lazer.in_editor);
    }

    #[test]
    fn parses_precise_json_including_negative_lead_in() {
        assert_eq!(parse_precise_json(r#"{"currentTime": 12345.25}"#).unwrap(), 12345.25);
        assert_eq!(parse_precise_json(r#"{"currentTime": -1500}"#).unwrap(), -1500.0);
        assert!(matches!(parse_precise_json(r#"{"other": 1}"#), Err(ProtocolError::MissingField("currentTime"))));
    }

    #[test]
    fn validates_songs_containment_and_rejects_traversal() {
        let root = unique_temp_dir("containment");
        let songs = root.join("Songs");
        let mapset = songs.join("100 Test Song");
        std::fs::create_dir_all(&mapset).unwrap();

        let inside_osu = mapset.join("diff.osu");
        let inside_txt = mapset.join("notes.txt");
        let outside_osu = root.join("escape.osu");
        std::fs::write(&inside_osu, b"osu file format v14\n").unwrap();
        std::fs::write(&inside_txt, b"hello\n").unwrap();
        std::fs::write(&outside_osu, b"osu file format v14\n").unwrap();

        // Valid relative and absolute paths inside Songs/ are accepted.
        let rel_ok = validate_songs_beatmap_path(&songs, r"100 Test Song\diff.osu");
        assert!(rel_ok.is_some());
        let abs_ok = validate_songs_beatmap_path(&songs, &inside_osu.to_string_lossy());
        assert_eq!(rel_ok, abs_ok);
        assert_eq!(validate_songs_beatmap_path(&songs, "100 Test Song/diff.osu"), abs_ok);

        // Traversal outside Songs/, absolute outside Songs/, and non-.osu files are rejected.
        assert!(validate_songs_beatmap_path(&songs, r"..\escape.osu").is_none());
        assert!(validate_songs_beatmap_path(&songs, "../escape.osu").is_none());
        assert!(validate_songs_beatmap_path(&songs, &outside_osu.to_string_lossy()).is_none());
        assert!(validate_songs_beatmap_path(&songs, r"100 Test Song\notes.txt").is_none());
        assert!(validate_songs_beatmap_path(&songs, "100 Test Song/diff.osu\0.wav").is_none());

        let _ = std::fs::remove_dir_all(&root);
    }
}
