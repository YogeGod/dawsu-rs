//! Owned sub-structs for [`crate::Application`] plus internal background-job payloads.

use crate::app_save_io::cut_off::{CutOffJob, CutOffState};
use crate::export::transaction::settle;
use crate::project_file::moved;
use crate::{
    Document, KeyMap, OutputProblem, PlatformRequest, Preferences, SelectionVolumeScope, WaveBin, WaveLevels, async_jobs, base_layer, bounce_plan, controller,
    default_copies, drum_editing, drum_view, drum_vst, export, export_manifest, keysound_live, keysound_ops, keysound_session, keysound_vst, lane_selection,
    live_sync, media_preview, midi_record, mixer_fx, open_project, original_snapshot, osu_watch, output, preview_skin_audio, problems, project, recovery,
    sample_editor, sample_watch,
    save_job::{PendingSave, SaveEvents, SaveJob},
    skin_only, slider_body, song_object_select, sound_sets, stem_separation, sweep, volume_line, vst3,
};
use dawsu_audio::{AudioClip, AudioEngine};
use dawsu_editor::commands::CommandCatalog;
use dawsu_editor::tools::ToolBox;
use dawsu_editor_composer::HitKey;
use dawsu_foundation::SampleIdentity;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};

pub(crate) struct Loaded {
    pub(crate) checked_save: Option<crate::app_save_io::CheckedSave>,
    pub(crate) snapshot_ready: bool,
    pub(crate) undo_legacy: Option<bool>,
    pub(crate) document: Document,
    pub(crate) project: Option<project::Project>,
    pub(crate) song_path: Option<PathBuf>,
    pub(crate) stem_path: Option<PathBuf>,
    pub(crate) samples: HashMap<SampleIdentity, Arc<AudioClip>>,
    pub(crate) drum_sounds: crate::drum_classify::PreparedSounds,
    pub(crate) warnings: Vec<String>,
    /// What the mapper must see about this open, in a message that stays.
    pub(crate) note: Option<OpenNote>,
    pub(crate) recovery: Option<recovery::RecoveryCopy>,
    /// The pending names a record of the outgoing mapset still lists, read by the open job.
    pub(crate) outgoing_keep: Option<BTreeSet<String>>,
    /// Additional difficulties imported in a multi-file `.osz`/map batch (added to Recent).
    pub(crate) extra_imported: Vec<PathBuf>,
    pub(crate) belongs: open_project::Belongs,
    /// What became of a write that was cut off in this map's folder.
    pub(crate) cut_off: Result<settle::Look, String>,
    /// The earlier work that came along because the map was renamed or moved.
    pub(crate) moved: moved::Moved,
}

/// A message about the opened map that stays until the mapper closes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenNote {
    pub title: String,
    pub body: String,
}

pub(crate) enum OpenSource {
    /// A difficulty, an `.osz` or a project file.
    Map(PathBuf),
    MapBatch(Vec<PathBuf>),
    /// Recovery copy file, and the map path when continuing an open or switch.
    Recovery(PathBuf, Option<PathBuf>),
    Practice,
    /// A map, once the question whether it is a renamed or moved one is answered.
    Moved(PathBuf, moved::Answer),
    /// The difficulty that was open here, under the name osu! gave it since.
    Renamed(PathBuf),
    /// A project file, once the question about its unsaved work is answered.
    Project(PathBuf, open_project::Choice),
    SaveAs(Box<open_project::SaveAs>),
}

pub(crate) struct ReloadPreserve {
    pub(crate) position_ms: f64,
    pub(crate) view_start: f64,
    pub(crate) zoom: f64,
    pub(crate) row_height: f32,
    pub(crate) was_playing: bool,
    pub(crate) playback_speed: f64,
    pub(crate) song_path: Option<PathBuf>,
    pub(crate) forced: bool,
    /// Why the session could not be saved before the reload.
    pub(crate) unsaved_session: Option<String>,
    pub(crate) status_note: &'static str,
    pub(crate) snap_mode: dawsu_editor::tempo::SnapMode,
    pub(crate) snap_enabled: bool,
    pub(crate) spacing: dawsu_editor::tempo::SnapSpacing,
    /// The lanes that stay hidden, and those of them that the mapper hid. Rows that only a check of
    /// the export record hid are in none of these three: the reload checks them again.
    pub(crate) hidden_lanes: BTreeSet<SampleIdentity>,
    pub(crate) hidden_by_hand: BTreeSet<SampleIdentity>,
    /// The lanes that stay as they are.
    pub(crate) lanes: BTreeSet<SampleIdentity>,
}

pub(crate) type DrumVstSource = (usize, SampleIdentity, i32);
pub(crate) type OutputJobResult =
    (usize, Option<String>, Vec<crate::export::published::Published>, Option<std::collections::BTreeMap<String, u32>>, Option<export_manifest::CommitCleanup>);

/// What tells whether the mapper went on with the outgoing difficulty while the next one loaded.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct OutgoingEdits {
    pub(crate) hits: u64,
    pub(crate) keysounds: u64,
}

pub(crate) enum JobResult {
    Restore(u64, PathBuf, Box<Result<original_snapshot::Completion, String>>),
    Created(u64, Arc<AtomicBool>, Result<PathBuf, String>),
    /// First the edits of the outgoing difficulty when the open began.
    Open(Option<OutgoingEdits>, bool, Option<ReloadPreserve>, Result<Box<Loaded>, open_project::OpenFailed>),
    SongReady {
        generation: u64,
        song: Option<Arc<AudioClip>>,
        waveform: Vec<WaveBin>,
        levels: Option<Arc<WaveLevels>>,
        warning: Option<String>,
    },
    DrumStemReady {
        generation: u64,
        path: PathBuf,
        clip: Option<Arc<AudioClip>>,
        waveform: Vec<WaveBin>,
        levels: Option<Arc<WaveLevels>>,
        warning: Option<String>,
    },
    DrumVstReady {
        generation: u64,
        saved: project::DrumVstSession,
        note_names: Vec<(u8, String)>,
        result: Result<dawsu_audio_instruments::HostSession<dawsu_audio_instruments::ProcessTransport>, String>,
    },
    Save {
        job: SaveJob,
        result: Result<Box<crate::SaveReport>, String>,
    },
    SaveCheck {
        document_generation: u64,
        version: u64,
        path: PathBuf,
        hs: bool,
        result: Result<Box<PendingSave>, String>,
        diagnostics: Vec<OutputProblem>,
    },
    Review(Result<Box<(output::WritePlan, default_copies::review::Review)>, String>, Vec<OutputProblem>),
    /// The files written, a receipt warning, and the pending files the write put in the mapset.
    Output(Result<OutputJobResult, String>),
    ExportOsz {
        target: PathBuf,
        result: Result<(dawsu_osu_format::OszExport, Option<u64>), String>,
    },
    CutOff(Box<CutOffJob>),
}

#[derive(Clone)]
pub(crate) struct JobProgress {
    pub(crate) label: &'static str,
    pub(crate) unit: &'static str,
    pub(crate) current: Arc<Mutex<Option<(usize, usize)>>>,
}

impl JobProgress {
    pub(crate) fn report(&self, done: usize, total: usize) {
        if let Ok(mut current) = self.current.lock() {
            *current = Some((done, total));
        }
    }
}

pub(crate) type PendingLocators = ((f64, f64), (f64, Option<f64>, bool));

pub(crate) struct DocSessionState {
    pub(crate) document: Option<Document>,
    pub(crate) project_root: Option<PathBuf>,
    /// The difficulty's session. The project file (`.dawsuhs`) is `project_file`.
    pub(crate) project: Option<project::Project>,
    pub(crate) project_file: Option<open_project::OpenProject>,
    pub(crate) project_question: Option<open_project::ProjectQuestion>,
    pub(crate) moved_question: Option<moved::MovedQuestion>,
    /// Locate found the first folder at the second place: the next open brings its work along.
    pub(crate) located: Option<(PathBuf, PathBuf)>,
    pub(crate) project_save: Option<open_project::ProjectSave>,
    pub(crate) project_to_osu: Option<open_project::ToOsu>,
    pub(crate) cut_off: CutOffState,
    pub(crate) base_layer: base_layer::SharedBaseRuntime,
    /// Counts loads and Saves of the open difficulty, for the Export preview's identity.
    pub(crate) document_generation: u64,
    /// Difficulties opened so far: an update question closed without an answer comes back on the
    /// next open.
    pub(crate) opens: u64,
    pub(crate) created_difficulty: bool,
    pub(crate) has_original_snapshot: bool,
    pub(crate) can_undo_revert: Arc<AtomicBool>,
    pub(crate) restore: original_snapshot::RestoreState,
    pub(crate) revert_requested: bool,
    pub(crate) external_osu_changed: bool,
    pub(crate) keep_edits: Option<crate::app_save_io::KeepEdits>,
    pub(crate) switch: Option<crate::app_save_io::switch::Switch>,
    pub(crate) lost_sliders: Option<crate::app_save_io::LostSliders>,
    pub(crate) sample_watch: sample_watch::Watch,
    pub(crate) osu_watch: osu_watch::OsuWatch,
    pub(crate) silent_switch_decides: std::cell::Cell<Option<crate::silent_switch::Decides>>,
    pub(crate) played_on_disk: crate::unused_sounds::PlayedOnDisk,
}

pub(crate) struct PlaybackState {
    pub(crate) audio: Option<AudioEngine>,
    pub(crate) spectrum_enabled: bool,
    pub(crate) samples: HashMap<SampleIdentity, Arc<AudioClip>>,
    pub(crate) drum_sounds: crate::drum_classify::PreparedSounds,
    pub(crate) song: Option<Arc<AudioClip>>,
    pub(crate) playback_speed: f64,
    pub(crate) waveform: Vec<WaveBin>,
    /// The song's min/max/RMS columns per zoom level, built with `waveform` off the UI thread.
    pub(crate) song_wave_levels: Option<Arc<WaveLevels>>,
    pub(crate) waveform_revision: u64,
    pub(crate) skin_only: skin_only::SkinOnly,
    pub(crate) preview_skin_audio: preview_skin_audio::PreviewSkinAudio,
    pub(crate) drum_stem_path: Option<PathBuf>,
    pub(crate) drum_stem: Option<Arc<AudioClip>>,
    pub(crate) drum_stem_waveform: Option<Arc<Vec<WaveBin>>>,
    pub(crate) drum_stem_wave_levels: Option<Arc<WaveLevels>>,
    pub(crate) drum_stem_loading: bool,
    pub(crate) monitor_stem: bool,
    pub(crate) drum_stem_auto_monitor: bool,
    pub(crate) drum_stem_job: Option<mpsc::Receiver<JobResult>>,
    pub(crate) drum_stem_cancel: Arc<AtomicBool>,
    pub(crate) drum_stem_generation: u64,
    pub(crate) muted: Vec<SampleIdentity>,
    pub(crate) solo: Vec<SampleIdentity>,
    pub(crate) lane_gains: HashMap<SampleIdentity, f32>,
    pub(crate) song_solo: bool,
    pub(crate) hitsounds_solo: bool,
    pub(crate) cached_version: u64,
    pub(crate) cached_listen_version: u64,
    pub(crate) playback_start: f64,
    pub(crate) playhead_seek_revision: u64,
    /// Goes up with every step of the Song, Hitsounds and Master faders.
    pub(crate) bus_gain_revision: u64,
    pub(crate) simulated_playing: Option<bool>,
    pub(crate) return_position: f64,
    pub(crate) last_endpoint_jump: Option<(bool, std::time::Instant)>,
    pub(crate) listen_owner: media_preview::ListenOwner,
    pub(crate) media_preview: media_preview::MediaPreviewState,
    pub(crate) song_listen: crate::song_listen::SongListen,
    #[cfg(test)]
    pub(crate) started_play_count: usize,
}

/// Edits append loose moments without moving the IDs used by selection and undo.
/// Cache only the order, never a copy of the hits or a single ID per timestamp.
#[derive(Default)]
pub(crate) struct MomentOrder {
    revision: Option<(u64, u64)>,
    ids: Vec<usize>,
}

impl MomentOrder {
    pub(crate) fn window(&mut self, doc: &Document, generation: u64, start: f64, end: f64) -> &[usize] {
        let revision = (generation, doc.composer.history.version());
        let moments = doc.composer.hitsounds().moments();
        let time = |&id: &usize| moments[id].time().ms();
        if self.revision != Some(revision) {
            self.ids.clear();
            self.ids.extend(0..moments.len());
            self.ids.sort_by(|a, b| time(a).total_cmp(&time(b)));
            self.revision = Some(revision);
        }
        let first = self.ids.partition_point(|id| time(id) < start);
        let rest = &self.ids[first..];
        &rest[..rest.partition_point(|id| time(id) <= end)]
    }
}

pub(crate) struct EditorViewState {
    pub(crate) view_revision: u64,
    pub(crate) zoom: f64,
    /// Zoom steps asked by Zoom in/out (+1 in, -1 out) for the native timeline to take.
    pub(crate) zoom_steps: i32,
    pub(crate) row_height: f32,
    /// The Song row's vertical waveform zoom, saved per map (`wave_gain`).
    pub(crate) wave_gain: f32,
    pub(crate) locator_left: f64,
    pub(crate) locator_right: f64,
    pub(crate) cycle: bool,
    /// Locators as loaded (clamped pre-decode), then as saved (L, R, cycle), for `SongReady`.
    pub(crate) pending_locators: Option<PendingLocators>,
    pub(crate) song_offset: f64,
    pub(crate) active_lane: usize,
    pub(crate) lane_selection: lane_selection::LaneSelection,
    pub(crate) song_object_selection: song_object_select::SongObjectSelection,
    pub(crate) moment_order: Mutex<MomentOrder>,
    pub(crate) tick_overrides: slider_body::TickOverrideUndoLog,
    pub(crate) selection_volume_scope: SelectionVolumeScope,
    pub(crate) tools: ToolBox<HitKey>,
    pub(crate) controller_stroke: Option<controller::ControllerStroke>,
    pub(crate) key_lane_view: Option<(PathBuf, Vec<usize>, f64)>,
    pub(crate) edit_dialog: Option<&'static str>,
    pub(crate) quantize_strength: f64,
    /// The bookmark Previous or Next bookmark last jumped to, until the Tauri view takes it.
    pub(crate) bookmark_step: Option<f64>,
    pub(crate) editor_volume_line: volume_line::EditorVolumeLineHistory,
    pub(crate) prev_volume_line_mode: Option<bool>,
    pub(crate) drum_inputs: Option<(u64, crate::midi_record::routing::Routes)>,
    /// The lanes that are one part of a note's velocities, with the Drums view on or off.
    pub(crate) drum_parts: (u64, HashMap<SampleIdentity, dawsu_hitsounding::model::DrumStrike>),
    pub(crate) drum_row_groups: Option<drum_view::DrumRowGroups>,
    pub(crate) drum_move_stroke: Option<drum_editing::DrumMoveStroke>,
    pub(crate) cutoff: Option<crate::hit_tail::CutoffDraft>,
    pub(crate) tail_focus: Option<(u64, usize)>,
    pub(crate) hit_tail: Option<crate::hit_tail::HitTail>,
    pub(crate) sample_editor: sample_editor::SampleEditorState,
    /// The session set aside while the pack maker uses the Sample Editor.
    pub(crate) sample_editor_aside: Option<Box<sample_editor::SampleEditorState>>,
}

pub(crate) struct SaveExportState {
    pub(crate) output_review: Option<output::WritePlan>,
    /// The default copies `output_review` holds back, and the mapper's choices.
    pub(crate) output_copies: default_copies::review::Review,
    /// The Silent hitnormals setting the last output review was prepared with.
    pub(crate) output_silent: Option<crate::SilentHitnormals>,
    pub(crate) export: export::Slot,
    /// The Export that follows a Save by hand, until its message.
    pub(crate) on_save: Option<export::OnSave>,
    /// The Save that follows an Export, until its message.
    pub(crate) then: Option<export::Then>,
    /// Where the hits in the other difficulties came from.
    pub(crate) records: export::behind::Records,
    pub(crate) saves: SaveEvents,
    pub(crate) pending_save_review: Option<PendingSave>,
    pub(crate) output_problems: Vec<OutputProblem>,
    pub(crate) output_problem_revision: Option<(u64, bool)>,
    /// `output_problems` are of the last Save, and nothing shows that they still hold.
    pub(crate) old_output_problems: bool,
    pub(crate) last_saves: crate::app_save_io::LastSaves,
    /// Where F8 / Shift+F8 last stopped in `output_problems()`.
    pub(crate) problem_cursor: problems::ProblemCursor,
    pub(crate) save_problem_review: bool,
    /// Open-time questions about placements on an older version of a library set (M9).
    pub(crate) sound_set_prompts: Vec<sound_sets::SetUpdatePrompt>,
    /// The open-time check waits for the library index's background read.
    pub(crate) sound_set_check_pending: bool,
}

pub(crate) struct RecoveryState {
    pub(crate) checkpoint: Option<recovery::Checkpoint>,
    pub(crate) restored_recovery: Option<String>,
    /// The mapper chose to drop the open difficulty's restored work on close, switch, Revert or reload.
    pub(crate) drop_restored_recovery: bool,
    /// The timed recovery copy being written, at most one at a time.
    pub(crate) autosave_job: Option<recovery::AutosaveJob>,
    /// This session's timed recovery copy on disk.
    pub(crate) autosave_id: Option<String>,
    pub(crate) autosaved_key: Option<recovery::AutosaveKey>,
    pub(crate) autosave_last: Option<std::time::Instant>,
    pub(crate) autosave_generation: u64,
    pub(crate) autosave_error_logged: bool,
    /// The copies the start screen already read.
    pub(crate) known_offers: std::sync::Mutex<recovery::KnownOffers>,
    #[cfg(test)]
    pub(crate) autosave_write_hold: Option<Arc<AtomicBool>>,
}

pub(crate) struct KeysoundState {
    pub(crate) reference: keysound_session::reference::State,
    pub(crate) assigned_preview: Option<keysound_session::performance::Preview>,
    pub(crate) keysounds: dawsu_keysounding::KeysoundProject,
    pub(crate) keysound_history: keysound_session::KeysoundUndoHistory,
    pub(crate) keysounds_playback: bool,
    /// Synth clips for live Keysounds cues, kept between `sync_audio` calls.
    pub(crate) keysound_cue_clips: Mutex<keysound_ops::CueClipCache>,
    pub(crate) keysound_live: keysound_live::KeysoundLiveHandle,
    pub(crate) keysound_vst: keysound_vst::KeysoundVstRackHandle,
    pub(crate) midi_recorder: midi_record::MidiRecorder,
    pub(crate) tap_recording_armed: bool,
    pub(crate) tap_recorded_hits: Vec<midi_record::RecordedTap>,
    pub(crate) bounce_cancel: bounce_plan::BounceCancelToken,
}

pub(crate) struct PluginsState {
    pub(crate) vst3: vst3::Vst3Manager,
    pub(crate) mixer_fx: mixer_fx::MixerFxManager,
    pub(crate) mixer_write: Option<crate::mixer_write::MixerWrite>,
    /// Sounds that a bounce or the Mixer made a new version of, and those versions.
    pub(crate) mixer_versions: BTreeSet<SampleIdentity>,
    pub(crate) drum_vst: Option<drum_vst::DrumVstLiveHandle>,
    pub(crate) drum_vst_loading: bool,
    pub(crate) drum_vst_job: Option<mpsc::Receiver<JobResult>>,
    pub(crate) drum_vst_cancel: Arc<AtomicBool>,
    pub(crate) drum_vst_generation: u64,
    /// `drum_vst_generation` when the last pick of a plug-in for the drums started.
    pub(crate) drum_pick_generation: u64,
    pub(crate) drum_vst_state_b64: Option<String>,
    pub(crate) drum_vst_saved: Option<project::DrumVstSession>,
    #[cfg(test)]
    pub(crate) drum_vst_restore_hold: Option<Arc<AtomicBool>>,
    pub(crate) stem_separation: stem_separation::StemSeparationManager,
    pub(crate) free_soundfont: Option<crate::free_soundfonts::FreeSoundFontDownload>,
    pub(crate) live_sync: live_sync::LiveSyncHandle,
}

pub(crate) struct JobsState {
    pub(crate) busy: bool,
    pub(crate) song_loading: bool,
    pub(crate) pending_play_on_song: bool,
    pub(crate) song_job: Option<mpsc::Receiver<JobResult>>,
    pub(crate) song_cancel: Arc<AtomicBool>,
    pub(crate) song_generation: u64,
    /// The song's length after a switch to another difficulty with it, while it loads again.
    pub(crate) switched_song_ms: Option<f64>,
    pub(crate) jobs: Option<mpsc::Receiver<JobResult>>,
    /// The running cleanup of unused sample files, which keeps `busy` set until close or open
    /// stops waiting for it.
    pub(crate) sweep: Option<mpsc::Receiver<sweep::Outcome>>,
    /// Set once close or open stopped waiting: the job's document is gone, so what it moved goes back.
    pub(crate) sweep_detached: bool,
    /// How long close and open wait for a cleanup job (Yoge, 2026-11-21: 5 seconds).
    pub(crate) sweep_wait: std::time::Duration,
    pub(crate) sweep_after_open: bool,
    pub(crate) job_progress: Option<JobProgress>,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) async_jobs: async_jobs::AsyncJobsState,
    #[cfg(test)]
    pub(crate) song_decode_hold: Option<Arc<AtomicBool>>,
}

pub(crate) struct ShellState {
    pub(crate) preferences: Preferences,
    pub(crate) status: String,
    pub(crate) error: Option<String>,
    pub(crate) warnings: Vec<String>,
    /// Waits for [`crate::Application::take_opened`].
    pub(crate) opened: Option<Option<OpenNote>>,
    /// Wait for [`crate::Application::take_notices`].
    pub(crate) notices: Vec<moved::Notice>,
    pub(crate) requests: Vec<PlatformRequest>,
    pub(crate) pending_open: Option<PathBuf>,
    pub(crate) first_launch: bool,
    pub(crate) catalogue: Arc<CommandCatalog<crate::Application>>,
    pub(crate) keymap: KeyMap,
    pub(crate) help_requested: bool,
    pub(crate) persist_preferences: bool,
    /// The settings file could not be read at the start: nothing is written over it.
    pub(crate) keep_settings_file: bool,
    pub(crate) data_root: PathBuf,
}
