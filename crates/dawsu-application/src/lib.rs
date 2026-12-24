//! Documents, playback, storage and background jobs.

mod app_accessors;
mod app_drum_vst;
mod app_editing;
mod app_init;
mod app_playback;
mod app_save_io;
mod app_state;
mod save_job;
pub use save_job::BeatmapSaveOutcome;
use save_job::{PendingSave, SaveJob};
mod async_jobs;
pub mod base_layer;
mod bookmarks;
pub mod bounce_plan;
pub mod browser_query;
pub mod chord_check;
mod colors;
mod commands;
mod commands_catalogue;
mod controller;
mod controller_transform;
mod data_folder;
mod default_copies;
mod default_hitsound_mode;
mod default_sounds;
pub mod desktop_services;
mod document;
mod document_verify;
pub mod drum_classify;
mod drum_editing;
pub mod drum_library;
mod drum_paint;
mod drum_preset_jobs;
mod drum_sample_presets;
pub mod drum_view;
pub mod drum_view_presets;
mod drum_view_snapshot;
pub mod drum_vst;
mod edit_workflows;
mod editor_meter;
mod effect_copies;
mod export;
pub use export::transaction::settle::{CutOff, CutOffKind};
pub mod export_manifest;
mod export_settings;
pub mod folders;
pub mod free_soundfonts;
mod gain_recovery;
mod generate_receipt;
pub mod guide;
pub mod hitsound_pack_presets;
mod keysound_color;
mod keysound_edit;
mod keysound_export;
mod keysound_live;
mod keysound_ops;
mod keysound_session;
pub(crate) mod keysound_vst;
mod lane_bulk;
mod lane_edit;
pub mod lane_selection;
mod layers;
pub mod library;
mod live_sync;
mod live_sync_live_edits;
mod live_sync_merge;
mod live_sync_ops;
pub mod mapset_overview;
pub mod mapset_peek;
pub mod media_facets;
pub mod media_pool;
pub mod media_pool_query;
pub mod media_pool_wave;
pub mod media_preview;
pub mod midi_import;
pub mod midi_record;
mod mix_notes;
pub mod mixer_fx;
pub mod mixer_write;
mod mixes;
mod open_project;
pub use open_project::{ProjectQuestion, ToOsu};
mod original_snapshot;
pub mod osu_link;
pub mod osz_budget;
pub mod output;
mod pending;
mod played;
mod playhead_snap;
pub mod practice;
pub mod presentation;
pub mod preview_diff;
mod preview_skin_audio;
mod project;
pub mod project_file;
pub use project_file::moved::{MovedQuestion, Notice};
pub mod rc_audit;
pub mod sample_editor;
mod sample_editor_bounce;
mod sample_editor_kit;
mod sample_editor_lane_fx;
mod sample_editor_target;
pub mod sample_editor_vst;
mod sample_editor_vst_chain;
pub mod selection;
pub mod set_merges;
mod silent_switch;
pub mod skin_textures;
mod slider_body;
mod slider_end_mute_action;
mod slider_export;
pub mod song_listen;
mod song_object_select;
pub mod stem_separation;
mod sweep;
#[cfg(test)]
mod tests;
mod tick_sounds;
pub mod verdict;
pub mod view;
mod view_token;
mod volume_line;
pub mod vst3;
pub mod wheel;
pub use app_drum_vst::DrumVstBounceOutcome;
use app_init::open_preferred_audio;
use app_save_io::recorded_pending;
pub use app_save_io::{MovedAnswer, problem_description};
#[cfg(test)]
use app_save_io::{load, project_hits, restore_project_hits};
pub use app_state::OpenNote;
use app_state::{DrumVstSource, JobProgress, JobResult, Loaded, OpenSource, ReloadPreserve};
pub use base_layer::{
    BaseHit, BaseMoment, BaseRule, DiffProjectionTab, RelinkMapsetResult, SharedBaseApplyAllResult, SharedBaseApplyResult, SharedBaseLayer, SharedBaseStatus,
    TimeRangeMs,
};
pub use dawsu_audio::{OutputBackend, OutputDevice};
pub use dawsu_audio_instruments::midi_in::{MidiInputEvent, MidiInputRouter, decode_midi_bytes, list_midi_input_ports};
pub use dawsu_audio_instruments::{SampleInstrument, SamplerNote, SamplerSummary};
pub use dawsu_hitsounding::index_packing::{AdditionOnlyNormal, CustomIndexBucket, CustomIndexPool, STANDARD_SILENT_WAV, SlotContent, SlotKey};
pub use dawsu_hitsounding::tick_render::{SliderEditHistory, TickPolicy, TickWrite};
pub use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};
pub use dawsu_live_sync::{LiveSyncStatus, SyncAudioRouting, SyncDirection, TelemetrySource};
pub use document::{CoverageSummary, Document, SaveReport, save_document, save_document_with_cleanup};
use document::{Pass, PreparedSave, compile_snapshot, last_written};
#[cfg(test)]
use document::{PrepareSaveInput, compile_for_save, prepare_save, unfinished_record};
pub use export_manifest::{ExportOwnershipManifest, ExportWriteMode, HitsoundOnlyExportResult, SingleSampleFormat, StaleCleanupReport};
pub use live_sync::LiveSyncView;
pub use midi_import::{
    MidiImportOptions, MidiImportOutcome, MidiInspectResult, MidiTrackSummary, apply_midi_import, drum_lane, export_midi_file, inspect_midi_file,
};
pub use project::lane_key as lane_layout_key;
pub use slider_body::{SliderBodyInfo, SliderBodyPreview, SliderDrawerSnapshot};
pub use stem_separation::{StemSeparationJobState, StemSeparationStartOptions, StemSeparationStatus};
use tick_sounds::compile_pass;
pub use view_token::ViewStateToken;

/// Summary returned after importing hitsounds from an osu!mania (Mode 3) difficulty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManiaImportReport {
    pub hits_imported: usize,
    pub lanes_touched: usize,
    pub lanes_added: usize,
    pub matched_moments: usize,
    pub created_moments: usize,
}
pub use midi_record::{MidiRecordStatus, NOTHING_RECORDED, RecordedTap, TapRecordStatus};
pub use mixer_fx::{
    AbBank, AvailableEffectView, FxSlotConfig, FxSlotView, MAX_INSERTS_PER_STRIP, MixerFxManager, MixerFxSession, MixerFxSnapshot, normalize_strip_key,
};
pub use vst3::{
    BounceFormat, BounceOptions, BounceOutput, LoadedPluginSummary, MidiPreviewNote, PluginRole, ScanSkip, VelocityExportMode, Vst3BounceJob,
    Vst3DrumExportPlan, Vst3DrumHit, Vst3Error, Vst3HitAssignment, Vst3Manager, Vst3ScanReport, plan_vst3_drum_export,
};
mod drum_guide_preferences;
mod preferences;
mod problems;
mod recovery;
mod refusals;
mod roll_back;
pub mod sample_checks;
pub mod sample_fingerprint;
pub mod sample_tags;
pub mod sample_trim;
mod shortcuts;
mod test_hooks;
pub use dawsu_songs::{songs_filter, songs_index, songs_list};
mod osu_watch;
mod sample_watch;
mod skin_only;
pub(crate) mod sound_groups;
mod sound_sets;
pub mod spectrum;
pub mod unused_sounds;
mod unwritten;
use skin_only::sample_path;
pub mod wave_gain;
pub mod waveform;
pub use dawsu_audio::{AudioTelemetryHandle, SpectrumTap};
pub use dawsu_editor::commands::KeyMap;
#[cfg(test)]
use dawsu_editor::keys::KeyChord;
/// The song's min/max/RMS columns per zoom level (Song row waveform, R-SONG-WAVE-CUBASE).
pub use dawsu_media_pool::wave::WaveLevels;
pub use default_copies::{DefaultCopy, reason_words, sound_words};
pub use edit_workflows::{RangeOperation, TimelineEdit, VolumeScope};
pub use editor_meter::{EditorBarSection, EditorTimeSignature};
pub use export::{ExportChoices, ExportOptions, ExportPreview, ExportStatus, OwnChoices, PreviewOrigin, Stale};
pub use export_settings::{ExportCombination, ExportSettings};
pub use mixes::MixFormat;
pub use original_snapshot::SnapshotPreview;
pub use problems::{OutputProblem, orphaned_hit_times};
pub use project::{HsStarterMode, LaneLayout};
pub use recovery::{AUTOSAVE_INTERVAL_CHOICES, DEFAULT_AUTOSAVE_INTERVAL_SECS, RecoveryOffer, autosave_due, normalize_autosave_interval_secs};
pub use sample_checks::{FixedWav, SampleHealthIssue, SampleHealthReport};
pub use sound_sets::{LibrarySet, PlacementView, SaveSetError, SetUpdatePrompt, SoundSetLibrary};
pub use waveform::{WaveBin, build_pyramid_levels, pool_wave_bins_r4};

#[cfg(test)]
use dawsu_audio::AudioClip;
#[cfg(test)]
use dawsu_editor::tempo::SnapSpacing;
#[cfg(test)]
use dawsu_editor_composer::HitKey;
#[cfg(test)]
use dawsu_foundation::SongTime;
#[cfg(test)]
use dawsu_foundation::{Hitsound, SliderSound, Sound};
use dawsu_foundation::{SampleIdentity, SampleSet};
#[cfg(test)]
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
#[cfg(test)]
use dawsu_hitsounding::{Lane, LaneSource};
#[cfg(test)]
use dawsu_osu_format::OsuFile;
use dawsu_osu_format::{check_map_path, find_case_insensitive};
use std::collections::BTreeSet;
#[cfg(test)]
use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::sync::{Arc, mpsc};

/// The farthest the timeline zooms out, in pixels per millisecond: low enough that Fit shows a
/// 30-minute song in a 1000 px timeline. The view, Zoom out and reopening all use it.
pub const MIN_ZOOM: f64 = 0.0005;
/// Where the song plays against the map. osu! plays a hitsound a little after its object time, and
/// maps are timed by ear to that: in 11 maps the music's hits came 22-25 ms after the object times
/// (2026-12-22). dawsu! places hitsounds exactly, so the song moves earlier by that much.
pub const DEFAULT_SONG_OFFSET_MS: f64 = -25.0;

pub use data_folder::{base_data_folder, data_folder, data_folder_override, set_data_folder_override};
pub use drum_guide_preferences::DrumGuidePreferences;
pub use preferences::{ColorSchemePreference, HelperPreferences, Preferences, WindowPlace, WorkspacePreset, normalize_right_zone_tab};

#[derive(Debug, Clone)]
pub enum PlatformRequest {
    OpenMap,
    OpenSamples,
    OpenSongs,
    OpenFolder(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SelectionVolumeScope {
    #[default]
    SelectedHits,
    AllLanes,
    SelectedLanes(BTreeSet<SampleIdentity>),
}

impl SelectionVolumeScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SelectedHits => "hits",
            Self::AllLanes => "all",
            Self::SelectedLanes(_) => "selected",
        }
    }

    pub fn lane_scope(&self) -> Option<&BTreeSet<SampleIdentity>> {
        match self {
            Self::SelectedLanes(lanes) => Some(lanes),
            Self::SelectedHits | Self::AllLanes => None,
        }
    }
}

pub struct Application {
    pub(crate) doc_session: app_state::DocSessionState,
    pub(crate) playback: app_state::PlaybackState,
    pub(crate) editor_view: app_state::EditorViewState,
    pub(crate) save_export: app_state::SaveExportState,
    pub(crate) recovery: app_state::RecoveryState,
    pub(crate) keysound: app_state::KeysoundState,
    pub(crate) plugins: app_state::PluginsState,
    pub(crate) jobs: app_state::JobsState,
    pub(crate) shell: app_state::ShellState,
}

fn toggle<T: PartialEq>(items: &mut Vec<T>, item: T) {
    if let Some(i) = items.iter().position(|v| v == &item) {
        items.remove(i);
    } else {
        items.push(item);
    }
}

pub fn lane_name(identity: &SampleIdentity) -> String {
    dawsu_hitsounding::rules::lane_name(identity)
}

pub(crate) fn safe_child(root: &Path, name: &str) -> Result<PathBuf, String> {
    check_map_path(name).map_err(|e| refusals::file_name(&e))?;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let name = name.replace('\\', "/");
    let child = root.join(&name).canonicalize().or_else(|e| in_other_capitals(&root, &name).ok_or(e)).map_err(|e| e.to_string())?;
    if !child.starts_with(&root) {
        return Err("A sample path leaves its folder".into());
    }
    Ok(child)
}

/// osu! and Windows find `Audio.mp3` when a map says `audio.mp3`. Linux knows only the exact name.
fn in_other_capitals(root: &Path, name: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    let mut found = root.to_path_buf();
    for part in name.split('/').filter(|part| !matches!(*part, "" | ".")) {
        let wanted = part.to_lowercase();
        found = std::fs::read_dir(&found).ok()?.flatten().find(|entry| entry.file_name().to_string_lossy().to_lowercase() == wanted)?.path();
    }
    found.canonicalize().ok()
}
