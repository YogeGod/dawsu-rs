//! Keysound domain model and `.dawsuks` project serialization.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Current `.dawsuks` project schema version.
pub const PROJECT_VERSION: u32 = 2;

/// Default ticks per quarter note used when synthesizing a tempo map without an imported MIDI.
pub const DEFAULT_TICKS_PER_QUARTER: u16 = 480;

/// Errors returned when loading or validating a `.dawsuks` project.
#[derive(Debug)]
pub enum ProjectError {
    Json(serde_json::Error),
    UnsupportedVersion { found: u64, supported: u32 },
}

impl ProjectError {
    /// A newer dawsu! wrote the file. It is not damaged, so nothing may take its place.
    pub fn is_newer(&self) -> bool {
        matches!(self, Self::UnsupportedVersion { found, supported } if *found > u64::from(*supported))
    }
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectError::Json(err) => write!(f, "failed to parse .dawsuks JSON: {err}"),
            ProjectError::UnsupportedVersion { found, supported } => {
                write!(f, "unsupported .dawsuks version {found} (expected {supported})")
            }
        }
    }
}

impl std::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ProjectError::Json(err) => Some(err),
            ProjectError::UnsupportedVersion { .. } => None,
        }
    }
}

impl From<serde_json::Error> for ProjectError {
    fn from(value: serde_json::Error) -> Self {
        ProjectError::Json(value)
    }
}

/// A single pitched note on a keysound track.
///
/// Editing `velocity` changes only the instrument velocity (TDD Responsibility 3a),
/// never the beatmap's sample volume directly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeysoundNote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_id: Option<u64>,
    pub start_ms: f64,
    pub end_ms: f64,
    pub pitch: u8,
    pub velocity: u8,
    #[serde(default)]
    pub muted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_group: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl KeysoundNote {
    pub fn new(start_ms: f64, end_ms: f64, pitch: u8, velocity: u8) -> Self {
        Self {
            voice_id: None,
            start_ms,
            end_ms: end_ms.max(start_ms),
            pitch: pitch.min(127),
            velocity: velocity.clamp(1, 127),
            muted: false,
            split_group: None,
            color: None,
        }
    }

    /// Note length in milliseconds (clamped at 0.0).
    pub fn duration_ms(&self) -> f64 {
        (self.end_ms - self.start_ms).max(0.0)
    }
}

/// Instrument configuration attached to a [`KeysoundTrack`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstrumentSettings {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<u8>,
    #[serde(default)]
    pub channel: u8,
    #[serde(default)]
    pub is_drum: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soundfont_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vst3_plugin_uid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vst3_state_b64: Option<String>,
    #[serde(default)]
    pub gain_db: f64,
}

impl Default for InstrumentSettings {
    fn default() -> Self {
        Self {
            name: "Default Instrument".to_string(),
            program: None,
            channel: 0,
            is_drum: false,
            soundfont_path: None,
            vst3_plugin_uid: None,
            vst3_state_b64: None,
            gain_db: 0.0,
        }
    }
}

/// One CC64 sustain-pedal hold interval (`start_ms..=end_ms`) extracted from MIDI import.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SustainSpan {
    pub start_ms: f64,
    pub end_ms: f64,
}

/// One track of pitched keysound notes and its instrument settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeysoundTrack {
    pub id: u64,
    pub name: String,
    pub channel: u8,
    #[serde(default)]
    pub is_drum: bool,
    /// True for the Drum Map VST3 mirror track older builds generated from drum hit detection.
    /// Kept so saved keysound files still load; nothing sets it now.
    #[serde(default)]
    pub is_drum_sync: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub instrument: InstrumentSettings,
    #[serde(default)]
    pub notes: Vec<KeysoundNote>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sustain_spans: Vec<SustainSpan>,
    /// The track's 'Use sustain pedal' switch: when off, every note stops at its own end and
    /// the bounce sends no pedal. On by default; saved only when off.
    #[serde(default = "default_use_sustain_pedal", skip_serializing_if = "is_true")]
    pub use_sustain_pedal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

fn default_use_sustain_pedal() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

impl KeysoundTrack {
    pub fn new(id: u64, name: impl Into<String>, channel: u8, is_drum: bool) -> Self {
        let name = name.into();
        Self {
            id,
            name: name.clone(),
            channel: channel & 0x0F,
            is_drum,
            is_drum_sync: false,
            muted: false,
            solo: false,
            instrument: InstrumentSettings {
                name,
                program: None,
                channel: channel & 0x0F,
                is_drum,
                soundfont_path: None,
                vst3_plugin_uid: None,
                vst3_state_b64: None,
                gain_db: 0.0,
            },
            notes: Vec::new(),
            sustain_spans: Vec::new(),
            use_sustain_pedal: true,
            color: None,
        }
    }

    /// Sorts notes deterministically by `(start_ms, pitch, end_ms)`.
    pub fn sort_notes(&mut self) {
        self.notes.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms).then_with(|| a.pitch.cmp(&b.pitch)).then_with(|| a.end_ms.total_cmp(&b.end_ms)));
    }

    /// When each note stops sounding, indexed like `notes`: a note released while the sustain
    /// pedal is down rings until the pedal comes up, or until the same pitch is struck again.
    /// Never earlier than the note's own end. A note released exactly when the pedal goes down
    /// is not held. With the track's sustain pedal switched off, each note stops at its own end.
    /// Sound only: no note or hit object moves.
    pub fn sounding_ends_ms(&self) -> Vec<f64> {
        let mut spans: Vec<SustainSpan> = self
            .sustain_spans
            .iter()
            .filter(|_| self.use_sustain_pedal)
            .copied()
            .filter(|s| s.start_ms.is_finite() && s.end_ms.is_finite() && s.end_ms > s.start_ms)
            .collect();
        spans.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
        // Onsets of the sounding notes per pitch, to stop a held note at its next strike.
        let mut onsets: BTreeMap<u8, Vec<f64>> = BTreeMap::new();
        for note in self.notes.iter().filter(|n| !n.muted && n.start_ms.is_finite()) {
            onsets.entry(note.pitch).or_default().push(note.start_ms);
        }
        for starts in onsets.values_mut() {
            starts.sort_by(f64::total_cmp);
        }
        self.notes
            .iter()
            .map(|note| {
                let end = note.end_ms.max(note.start_ms);
                if !end.is_finite() {
                    return end;
                }
                // Spans that started before the release; the held ones end after it.
                let started = spans.partition_point(|s| s.start_ms < end);
                let Some(pedal_up) = spans[..started].iter().filter(|s| end < s.end_ms).map(|s| s.end_ms).reduce(f64::max) else {
                    return end;
                };
                let next_strike = onsets.get(&note.pitch).and_then(|starts| {
                    let i = starts.partition_point(|&t| t <= note.start_ms);
                    starts.get(i).copied()
                });
                pedal_up.min(next_strike.unwrap_or(f64::INFINITY)).max(end)
            })
            .collect()
    }
}

/// An editor-only time signature (TDD Responsibility 4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorTimeSignature {
    pub time_ms: f64,
    pub numerator: u8,
    pub denominator: u16,
}

/// An editor-only bookmark (TDD Responsibility 4, Invariant 3: never written into a map).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub time_ms: f64,
    #[serde(default)]
    pub label: String,
}

/// Serializable tempo map point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TempoPoint {
    pub tick: u64,
    pub time_ms: f64,
    pub us_per_quarter: u32,
}

/// The editable keysound document: tracks, tempo map, editor-only time signatures and bookmarks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeysoundDocument {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<crate::performance::Reference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assignments: Vec<crate::performance::Assignment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub styles: Vec<crate::performance::StyleSpan>,
    #[serde(default)]
    pub tracks: Vec<KeysoundTrack>,
    #[serde(default = "default_tpq")]
    pub ticks_per_quarter: u16,
    #[serde(default)]
    pub tempo_points: Vec<TempoPoint>,
    #[serde(default)]
    pub time_signatures: Vec<EditorTimeSignature>,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
}

fn default_tpq() -> u16 {
    DEFAULT_TICKS_PER_QUARTER
}

impl Default for KeysoundDocument {
    fn default() -> Self {
        Self {
            reference: None,
            assignments: Vec::new(),
            styles: Vec::new(),
            tracks: Vec::new(),
            ticks_per_quarter: DEFAULT_TICKS_PER_QUARTER,
            tempo_points: vec![TempoPoint { tick: 0, time_ms: 0.0, us_per_quarter: dawsu_foundation::midi::DEFAULT_US_PER_QUARTER }],
            time_signatures: vec![EditorTimeSignature { time_ms: 0.0, numerator: 4, denominator: 4 }],
            bookmarks: Vec::new(),
        }
    }
}

impl KeysoundDocument {
    /// Adds a new track with the next available id and returns its id.
    pub fn add_track(&mut self, name: impl Into<String>, channel: u8, is_drum: bool) -> u64 {
        let next_id = self.tracks.iter().map(|t| t.id).max().map_or(1, |m| m + 1);
        self.tracks.push(KeysoundTrack::new(next_id, name, channel, is_drum));
        next_id
    }

    pub fn delete_track(&mut self, track_id: u64) -> Option<KeysoundTrack> {
        let pos = self.tracks.iter().position(|t| t.id == track_id)?;
        self.assignments.retain(|a| a.track_id != track_id);
        self.styles.retain(|s| s.track_id != track_id);
        Some(self.tracks.remove(pos))
    }
}

/// Settings governing sample bucketing and `[Keysounds]` difficulty generation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSettings {
    /// Number of velocity quantization buckets across `1..=127` (e.g. 8 or 16).
    #[serde(default = "default_velocity_buckets")]
    pub velocity_buckets: u8,
    /// Duration quantization step in milliseconds (e.g. 50.0 ms).
    #[serde(default = "default_duration_bucket_ms")]
    pub duration_bucket_ms: f64,
    /// Prefix for generated sample filenames (e.g. `"ks"`).
    #[serde(default = "default_sample_prefix")]
    pub sample_prefix: String,
    /// File extension for generated samples (without leading dot, e.g. `"wav"` or `"ogg"`).
    #[serde(default = "default_sample_extension")]
    pub sample_extension: String,
    /// Maximum distance in milliseconds to sync a keysound note to a reference hit object.
    #[serde(default = "default_sync_tolerance_ms")]
    pub sync_tolerance_ms: f64,
    /// Difficulty Version name for the generated keysounds beatmap (default `"Keysounds"`).
    #[serde(default = "default_target_version")]
    pub target_version: String,
    /// When true, simultaneous chord notes on one osu!standard hit circle flatten into one polyphonic sample.
    #[serde(default = "default_flatten_chords")]
    pub flatten_chords: bool,
}

fn default_flatten_chords() -> bool {
    true
}

fn default_velocity_buckets() -> u8 {
    16
}
fn default_duration_bucket_ms() -> f64 {
    50.0
}
fn default_sample_prefix() -> String {
    "ks".to_string()
}
fn default_sample_extension() -> String {
    "wav".to_string()
}
fn default_sync_tolerance_ms() -> f64 {
    10.0
}
fn default_target_version() -> String {
    "Keysounds".to_string()
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            velocity_buckets: default_velocity_buckets(),
            duration_bucket_ms: default_duration_bucket_ms(),
            sample_prefix: default_sample_prefix(),
            sample_extension: default_sample_extension(),
            sync_tolerance_ms: default_sync_tolerance_ms(),
            target_version: default_target_version(),
            flatten_chords: default_flatten_chords(),
        }
    }
}

/// A `.dawsuks` keysound project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeysoundProject {
    pub version: u32,
    pub song_path: String,
    pub target_difficulty: String,
    #[serde(default)]
    pub export_settings: ExportSettings,
    #[serde(flatten)]
    pub document: KeysoundDocument,
}

impl KeysoundProject {
    pub fn new(song_path: impl Into<String>, target_difficulty: impl Into<String>) -> Self {
        Self {
            version: 1,
            song_path: song_path.into(),
            target_difficulty: target_difficulty.into(),
            export_settings: ExportSettings::default(),
            document: KeysoundDocument::default(),
        }
    }

    /// Undo can remove the last edit that needs the newer format.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        let version = if self.document.has_performance_edits() { PROJECT_VERSION } else { 1 };
        if version == self.version {
            return serde_json::to_string_pretty(self);
        }
        let mut output = self.clone();
        output.version = version;
        serde_json::to_string_pretty(&output)
    }

    /// Read the version independently, even when a newer file no longer has our fields.
    pub fn from_json(json: &str) -> Result<Self, ProjectError> {
        #[derive(Deserialize)]
        struct Header {
            version: u64,
        }
        let Header { version } = serde_json::from_str(json)?;
        if !(1..=u64::from(PROJECT_VERSION)).contains(&version) {
            return Err(ProjectError::UnsupportedVersion { found: version, supported: PROJECT_VERSION });
        }
        let project: Self = serde_json::from_str(json)?;
        if version == 1 && project.document.has_performance_edits() {
            return Err(ProjectError::Json(serde::de::Error::custom("performance edits require .dawsuks version 2")));
        }
        Ok(project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_round_trips_through_dawsuks_v1_json() {
        let mut project = KeysoundProject::new("audio.mp3", "Artist - Song (Mapper) [Normal].osu");
        project.document.add_track("Lead Piano", 0, false);
        project.document.tracks[0].name = "Grand Piano".into();
        project.document.tracks[0].color = Some("#5ac8fa".into());
        project.document.tracks[0].notes.push(KeysoundNote {
            voice_id: None,
            start_ms: 1000.0,
            end_ms: 1500.0,
            pitch: 60,
            velocity: 100,
            muted: false,
            split_group: Some(7),
            color: Some("#e04545".into()),
        });
        project.document.bookmarks.push(Bookmark { time_ms: 1000.0, label: "Chorus".into() });

        let json = project.to_json().expect("serialize .dawsuks");
        assert!(json.contains("\"version\": 1"));
        assert!(json.contains("\"tracks\""));
        assert!(json.contains("\"target_difficulty\""));
        assert!(json.contains("\"export_settings\""));

        let loaded = KeysoundProject::from_json(&json).expect("deserialize .dawsuks");
        assert_eq!(loaded, project);
    }

    #[test]
    fn rejects_unsupported_project_version() {
        let json = r#"{"version": 99, "song_path": "a.mp3", "target_difficulty": "b.osu"}"#;
        let err = KeysoundProject::from_json(json).unwrap_err();
        assert!(matches!(err, ProjectError::UnsupportedVersion { found: 99, supported: PROJECT_VERSION }));
    }

    #[test]
    fn track_lifecycle() {
        let mut doc = KeysoundDocument::default();
        let t1 = doc.add_track("Bass", 1, false);
        let t2 = doc.add_track("Drums", 9, true);
        assert_eq!(doc.tracks.len(), 2);
        assert!(doc.delete_track(t2).is_some());
        assert_eq!(doc.tracks.len(), 1);
        assert_eq!(doc.tracks[0].id, t1);
    }

    #[test]
    fn a_note_released_under_the_pedal_rings_until_pedal_up_or_its_next_strike() {
        let mut track = KeysoundTrack::new(1, "Piano", 0, false);
        track.notes = vec![
            KeysoundNote::new(0.0, 200.0, 60, 100),     // held to pedal up
            KeysoundNote::new(100.0, 300.0, 62, 100),   // held, but struck again at 600
            KeysoundNote::new(600.0, 700.0, 62, 100),   // held to pedal up
            KeysoundNote::new(800.0, 1000.0, 64, 100),  // ends at pedal up: unchanged
            KeysoundNote::new(1100.0, 1200.0, 65, 100), // after the pedal: unchanged
            KeysoundNote::new(0.0, 50.0, 67, 100),      // released as the pedal goes down: unchanged
        ];
        track.sustain_spans = vec![SustainSpan { start_ms: 50.0, end_ms: 1000.0 }];
        assert_eq!(track.sounding_ends_ms(), vec![1000.0, 600.0, 1000.0, 1000.0, 1200.0, 50.0]);

        track.sustain_spans.clear();
        let own_ends: Vec<f64> = track.notes.iter().map(|n| n.end_ms).collect();
        assert_eq!(track.sounding_ends_ms(), own_ends);
    }

    #[test]
    fn with_the_sustain_pedal_switched_off_notes_stop_at_their_own_end() {
        let mut doc = KeysoundDocument::default();
        doc.add_track("Piano", 2, false);
        let track = &mut doc.tracks[0];
        assert!(track.use_sustain_pedal, "the switch is on by default");
        track.notes = vec![KeysoundNote::new(0.0, 200.0, 60, 100), KeysoundNote::new(100.0, 300.0, 62, 100)];
        track.sustain_spans = vec![SustainSpan { start_ms: 50.0, end_ms: 1000.0 }];
        assert_eq!(track.sounding_ends_ms(), vec![1000.0, 1000.0]);

        track.use_sustain_pedal = false;
        assert_eq!(track.sounding_ends_ms(), vec![200.0, 300.0]);
    }

    #[test]
    fn the_sustain_pedal_switch_is_saved_only_when_off_and_older_files_load_with_it_on() {
        let mut track = KeysoundTrack::new(1, "Piano", 0, false);
        let on = serde_json::to_value(&track).unwrap();
        assert!(on.get("use_sustain_pedal").is_none(), "an on switch keeps saved files unchanged: {on}");
        let loaded: KeysoundTrack = serde_json::from_value(on).unwrap();
        assert!(loaded.use_sustain_pedal, "a file without the key loads with the pedal on");

        track.use_sustain_pedal = false;
        let off = serde_json::to_value(&track).unwrap();
        assert_eq!(off["use_sustain_pedal"], serde_json::json!(false));
        let loaded: KeysoundTrack = serde_json::from_value(off).unwrap();
        assert!(!loaded.use_sustain_pedal);
    }
}
