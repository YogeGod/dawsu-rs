use crate::app_state::{DocSessionState, EditorViewState, JobsState, KeysoundState, PlaybackState, PluginsState, RecoveryState, SaveExportState, ShellState};
use crate::{
    Application, DEFAULT_SONG_OFFSET_MS, OutputBackend, Preferences, SelectionVolumeScope, bounce_plan, commands, data_folder, export, keysound_session,
    live_sync, live_sync_merge, media_pool, media_preview, midi_record, mixer_fx, normalize_autosave_interval_secs, osu_watch, preferences, preview_skin_audio,
    problems, sample_watch, shortcuts, skin_only, stem_separation, volume_line, vst3,
};
use dawsu_audio::AudioEngine;
use dawsu_editor::tools::ToolBox;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub(crate) fn open_preferred_audio(preferences: &Preferences, buffer_ms: Option<u32>) -> Result<AudioEngine, String> {
    match (preferences.audio_backend, preferences.audio_device_id.as_deref(), preferences.device.as_deref()) {
        (OutputBackend::System, None, Some(legacy_name)) => AudioEngine::open_with_buffer(Some(legacy_name), buffer_ms),
        (backend, device, _) => AudioEngine::open_output(backend, device, buffer_ms),
    }
}

/// Gives pamuso's temp files a folder in the data folder, without those that a power cut left there. They go
/// nowhere else: when the folder cannot be made, dawsu!'s own reader takes every line.
fn prepare_temp_folder(data_root: &Path) {
    let folder = data_root.join("temp");
    let _ = std::fs::create_dir_all(&folder);
    for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        // One that another dawsu! window has open can go too: that window reads on.
        if entry.file_name().to_str().is_some_and(dawsu_osu_format::is_temp_file) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    dawsu_osu_format::set_temp_folder(folder);
}

impl Application {
    pub fn new() -> Self {
        Self::with_data_root(data_folder())
    }

    pub fn with_data_root(data_root: PathBuf) -> Self {
        prepare_temp_folder(&data_root);
        let file = data_root.join("preferences.json");
        let legacy = data_folder::legacy_editor_folder().map(|base| base.join("preferences.json"));
        let mut startup = preferences::Startup::load(&file, legacy.as_deref());
        let preferences = &mut startup.preferences;
        preferences::detect_songs_folder_if_empty(preferences);
        preferences.master_gain = preferences.master_gain.clamp(0.0, 1.0);
        preferences.autosave_interval_secs = normalize_autosave_interval_secs(preferences.autosave_interval_secs);
        preferences.custom_media_folders = media_pool::normalize_custom_folders(std::mem::take(&mut preferences.custom_media_folders));
        let output = open_preferred_audio(preferences, preferences.audio_buffer_ms);
        let (audio, error) = match output {
            Ok(engine) => (Some(engine), None),
            Err(error) => {
                let same_device = preferences.audio_buffer_ms.is_some().then(|| open_preferred_audio(preferences, None));
                match same_device {
                    Some(Ok(engine)) => (Some(engine), Some(format!("Using the default audio buffer. {error}"))),
                    _ if preferences.audio_backend != OutputBackend::System || preferences.audio_device_id.is_some() || preferences.device.is_some() => {
                        match AudioEngine::open_output(OutputBackend::System, None, None) {
                            Ok(engine) => (Some(engine), Some(format!("Using the default system output. {error}"))),
                            Err(fallback) => (None, Some(format!("{error} System default: {fallback}"))),
                        }
                    }
                    Some(Err(fallback)) => (None, Some(format!("{error} Device default: {fallback}"))),
                    None => (None, Some(error)),
                }
            }
        };
        if let Some(a) = &audio {
            a.gains(preferences.effective_song_gain(), preferences.master_gain);
            a.hitsound_gain(preferences.effective_hitsound_gain());
        }
        startup.into_app(audio, error, data_root)
    }

    /// An application with no audio and no saved preferences. Its data folder is a temporary
    /// one of its own (`<pid>/app-<n>`), so its files never reach the user's or another app's.
    pub fn headless() -> Self {
        static FRESH: std::sync::Once = std::sync::Once::new();
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let pid_root = std::env::temp_dir().join("dawsu-headless").join(std::process::id().to_string());
        // Pids repeat across runs: stale ledgers from an earlier process broke exact-state tests.
        FRESH.call_once(|| drop(std::fs::remove_dir_all(&pid_root)));
        let app_dir = format!("app-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        Self::create(Preferences::default(), false, None, None, false, pid_root.join(app_dir))
    }

    pub fn headless_with_projects(data_root: PathBuf) -> Self {
        let mut app = Self::create(Preferences::default(), false, None, None, false, data_root.clone());
        app.doc_session.project_root = Some(data_root.join("projects"));
        app
    }

    /// Sets Grid snap and shows the lanes a first open hides, for integration tests.
    #[doc(hidden)]
    pub fn reset_fresh_open_for_tests(&mut self) {
        if let Some(doc) = self.doc_session.document.as_mut() {
            doc.composer.snap_mode = dawsu_editor::tempo::SnapMode::Grid;
            doc.composer.history.update_external(|hits| {
                hits.restore_hidden_lanes(std::iter::empty());
            });
            doc.composer.lanes = doc.composer.hitsounds().lanes().iter().map(|lane| lane.identity.clone()).collect();
        }
        self.bump_view_revision();
    }

    pub(crate) fn create(
        mut preferences: Preferences,
        first_launch: bool,
        audio: Option<AudioEngine>,
        error: Option<String>,
        persist_preferences: bool,
        data_root: PathBuf,
    ) -> Self {
        // Default Hitsounding forces Line. The mapper's own choice comes back when it is turned off.
        let prev_volume_line_mode = preferences.default_hitsound_mode.then(|| std::mem::replace(&mut preferences.volume_lane_line_mode, true));
        let catalogue = Arc::new(commands::catalogue());
        let keymap = shortcuts::keymap(catalogue.definitions(), &preferences);
        let vst3_always_on_top = preferences.vst3_always_on_top;
        let live_sync = live_sync::LiveSyncHandle::from_preferences(&preferences, !live_sync_merge::is_isolated_data_root(&data_root));
        let project_root = persist_preferences.then(|| data_root.join("projects"));
        let vst3 = vst3::Vst3Manager::new().with_blacklist_path(data_root.join("vst3-blacklist.json")).with_always_on_top(vst3_always_on_top);
        Self {
            doc_session: DocSessionState {
                document: None,
                project_root,
                project: None,
                project_file: None,
                project_question: None,
                moved_question: None,
                located: None,
                project_to_osu: None,
                cut_off: Default::default(),
                project_save: None,
                base_layer: Default::default(),
                document_generation: 0,
                opens: 0,
                created_difficulty: false,
                has_original_snapshot: false,
                can_undo_revert: Arc::new(AtomicBool::new(false)),
                restore: Default::default(),
                revert_requested: false,
                external_osu_changed: false,
                keep_edits: None,
                switch: None,
                lost_sliders: None,
                sample_watch: sample_watch::Watch::default(),
                osu_watch: osu_watch::OsuWatch::default(),
                silent_switch_decides: Default::default(),
                played_on_disk: Default::default(),
            },
            playback: PlaybackState {
                audio,
                spectrum_enabled: false,
                samples: HashMap::new(),
                drum_sounds: HashMap::new(),
                song: None,
                playback_speed: 1.0,
                waveform: Vec::new(),
                song_wave_levels: None,
                waveform_revision: 0,
                skin_only: skin_only::SkinOnly::default(),
                preview_skin_audio: preview_skin_audio::PreviewSkinAudio::default(),
                drum_stem_path: None,
                drum_stem: None,
                drum_stem_waveform: None,
                drum_stem_wave_levels: None,
                drum_stem_loading: false,
                monitor_stem: false,
                drum_stem_auto_monitor: false,
                drum_stem_job: None,
                drum_stem_cancel: Arc::new(AtomicBool::new(false)),
                drum_stem_generation: 0,
                muted: Vec::new(),
                solo: Vec::new(),
                lane_gains: HashMap::new(),
                song_solo: false,
                hitsounds_solo: false,
                cached_version: 0,
                cached_listen_version: 0,
                playback_start: 0.0,
                playhead_seek_revision: 0,
                bus_gain_revision: 0,
                simulated_playing: None,
                return_position: 0.0,
                last_endpoint_jump: None,
                listen_owner: media_preview::ListenOwner::None,
                media_preview: Default::default(),
                song_listen: Default::default(),
                #[cfg(test)]
                started_play_count: 0,
            },
            editor_view: EditorViewState {
                view_revision: 0,
                zoom: 0.12,
                zoom_steps: 0,
                row_height: 30.0,
                wave_gain: 1.0,
                locator_left: 0.0,
                locator_right: 10000.0,
                cycle: false,
                pending_locators: None,
                song_offset: DEFAULT_SONG_OFFSET_MS,
                active_lane: 0,
                lane_selection: Default::default(),
                song_object_selection: Default::default(),
                moment_order: Default::default(),
                tick_overrides: Default::default(),
                selection_volume_scope: SelectionVolumeScope::SelectedHits,
                tools: ToolBox::new(),
                controller_stroke: None,
                key_lane_view: None,
                edit_dialog: None,
                quantize_strength: 100.0,
                bookmark_step: None,
                editor_volume_line: volume_line::EditorVolumeLineHistory::default(),
                prev_volume_line_mode,
                drum_inputs: None,
                drum_parts: Default::default(),
                drum_row_groups: None,
                drum_move_stroke: None,
                cutoff: None,
                tail_focus: None,
                hit_tail: None,
                sample_editor: Default::default(),
                sample_editor_aside: None,
            },
            save_export: SaveExportState {
                output_review: None,
                output_copies: Default::default(),
                output_silent: None,
                export: export::Slot::default(),
                on_save: None,
                then: None,
                records: Default::default(),
                saves: Default::default(),
                pending_save_review: None,
                output_problems: Vec::new(),
                output_problem_revision: None,
                old_output_problems: false,
                last_saves: Default::default(),
                problem_cursor: problems::ProblemCursor::default(),
                save_problem_review: false,
                sound_set_prompts: Vec::new(),
                sound_set_check_pending: false,
            },
            recovery: RecoveryState {
                checkpoint: None,
                restored_recovery: None,
                drop_restored_recovery: false,
                autosave_job: None,
                autosave_id: None,
                autosaved_key: None,
                autosave_last: None,
                autosave_generation: 0,
                autosave_error_logged: false,
                known_offers: Default::default(),
                #[cfg(test)]
                autosave_write_hold: None,
            },
            keysound: KeysoundState {
                reference: Default::default(),
                assigned_preview: None,
                keysounds: dawsu_keysounding::KeysoundProject::new("", "Keysounds"),
                keysound_history: keysound_session::KeysoundUndoHistory::default(),
                keysounds_playback: false,
                keysound_cue_clips: Default::default(),
                keysound_live: Default::default(),
                keysound_vst: Default::default(),
                midi_recorder: midi_record::MidiRecorder::new(),
                tap_recording_armed: false,
                tap_recorded_hits: Vec::new(),
                bounce_cancel: bounce_plan::BounceCancelToken::new(),
            },
            plugins: PluginsState {
                vst3,
                mixer_fx: mixer_fx::MixerFxManager::default(),
                mixer_write: None,
                mixer_versions: Default::default(),
                drum_vst: None,
                drum_vst_loading: false,
                drum_vst_job: None,
                drum_vst_cancel: Arc::new(AtomicBool::new(false)),
                drum_vst_generation: 0,
                drum_pick_generation: 0,
                drum_vst_state_b64: None,
                drum_vst_saved: None,
                #[cfg(test)]
                drum_vst_restore_hold: None,
                stem_separation: stem_separation::StemSeparationManager::default(),
                free_soundfont: None,
                live_sync,
            },
            jobs: JobsState {
                busy: false,
                song_loading: false,
                pending_play_on_song: false,
                song_job: None,
                song_cancel: Arc::new(AtomicBool::new(false)),
                song_generation: 0,
                switched_song_ms: None,
                jobs: None,
                sweep: None,
                sweep_detached: false,
                sweep_wait: std::time::Duration::from_secs(5),
                sweep_after_open: false,
                job_progress: None,
                cancel: Arc::new(AtomicBool::new(false)),
                async_jobs: Default::default(),
                #[cfg(test)]
                song_decode_hold: None,
            },
            shell: ShellState {
                preferences,
                status: "Open a difficulty to start".into(),
                error,
                warnings: Vec::new(),
                opened: None,
                notices: Vec::new(),
                requests: Vec::new(),
                pending_open: None,
                first_launch,
                catalogue,
                keymap,
                help_requested: false,
                persist_preferences,
                keep_settings_file: false,
                data_root,
            },
        }
    }
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}
