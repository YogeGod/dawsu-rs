use super::{SceneSnapshot, snapshot_scene};
use crate::{
    Application,
    desktop_services::{BackgroundPathCache, is_osu_hs_diff},
    drum_view,
    presentation::{PlaybackStart, musical_position_text},
};
use dawsu_editor::keys::{Key, KeyCombination, Mods};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewTickSnapshot {
    pub tick: bool,
    pub rev: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_rev: Option<u64>,
    pub position: f64,
    pub playing: bool,
    pub busy: bool,
    pub peaks: PeaksSnapshot,
    pub musical_position: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum ViewResponse {
    View(Box<ViewSnapshot>),
    Tick(ViewTickSnapshot),
    Fault {
        fault: String,
    },
    NameTaken {
        #[serde(rename = "nameTaken")]
        name_taken: String,
    },
}

impl ViewResponse {
    pub fn stamp_state_rev(&mut self, rev: u64) {
        match self {
            Self::View(view) => view.state_rev = Some(rev),
            Self::Tick(tick) => tick.state_rev = Some(rev),
            Self::Fault { .. } | Self::NameTaken { .. } => {}
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrumVstSnapshot {
    enabled: bool,
    instance_id: String,
    loaded: bool,
    mapped_lanes: usize,
    plugin_name: String,
    plugin_path: String,
    plugin_uid: Option<String>,
}

#[derive(serde::Serialize)]
pub struct OutputProblemSnapshot {
    message: String,
    target: PathBuf,
    time: f64,
    timeline: PathBuf,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelsSnapshot {
    browser: bool,
    controller: bool,
    inspector: bool,
    lane_names: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentMetaSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    pub is_hs: bool,
    pub path: PathBuf,
}

#[derive(serde::Serialize)]
pub struct PeaksSnapshot {
    pub hitsounds: f64,
    pub master: f64,
    pub song: f64,
}

#[derive(serde::Serialize)]
pub struct PlannedFileSnapshot {
    added: usize,
    changed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    diff: Option<crate::output::OsuDiffSummary>,
    path: PathBuf,
    removed: usize,
    replace: bool,
    timing: usize,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputReviewSnapshot {
    combinations: Value,
    created_mixes: Vec<PathBuf>,
    details: Vec<String>,
    files: Vec<PlannedFileSnapshot>,
    include_slider_audio: bool,
    label: String,
    mixes: Vec<PathBuf>,
    reused_mixes: Vec<PathBuf>,
    sample_warnings: Vec<String>,
    volume_summary: Vec<String>,
}

#[derive(serde::Serialize)]
pub struct RecoveryOfferSnapshot {
    created_ms: u64,
    difficulty: String,
    id: String,
    mapset: String,
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum RecoverySnapshot {
    Offers { offers: Vec<RecoveryOfferSnapshot> },
    Error { error: String },
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundSetPromptSnapshot {
    edited_keep_files: usize,
    name: String,
    open: u64,
    placements: usize,
    set_id: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewSnapshot {
    pub active_lane: usize,
    pub audition: bool,
    pub auto_check_updates: bool,
    pub autosave_interval_secs: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bookmark_step: Option<Option<f64>>,
    pub busy: bool,
    pub can_undo_revert: bool,
    pub classic_browser: bool,
    pub clean_redundant_greenlines: bool,
    pub cycle: bool,
    pub dirty: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drum_view: Option<drum_view::DrumViewSnapshot>,
    pub drum_vst: Option<DrumVstSnapshot>,
    pub duration: f64,
    pub edit_dialog: Option<&'static str>,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub external_osu_changed: bool,
    pub first_launch: bool,
    pub follow: bool,
    pub has_document: bool,
    pub has_original_snapshot: bool,
    pub hitsound_library: Option<PathBuf>,
    pub hitsounds: f64,
    pub hitsounds_muted: bool,
    pub hitsounds_solo: bool,
    pub hs_mode: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_lazer_external_edit: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_practice_mapset: bool,
    pub keep_pitch: bool,
    pub key_preset: String,
    pub lane_count: usize,
    pub left: f64,
    pub main: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mixer_fx: Option<crate::MixerFxSnapshot>,
    pub musical_position: Option<String>,
    pub object_lines: bool,
    pub offset: f64,
    pub output_device: String,
    pub output_problems: Vec<OutputProblemSnapshot>,
    pub panels: PanelsSnapshot,
    pub peaks: PeaksSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_home: Option<bool>,
    pub pending_open: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playback_start: Option<PlaybackStart>,
    pub playing: bool,
    pub position: f64,
    pub preview_window: bool,
    pub quantize_strength: f64,
    pub ramp_shape: String,
    pub recent: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recent_meta: Option<Vec<RecentMetaSnapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<RecoverySnapshot>,
    pub reload_osu_after_save: bool,
    pub return_on_stop: bool,
    pub revert: bool,
    pub review: Option<OutputReviewSnapshot>,
    pub right: f64,
    pub save_problem_review: bool,
    pub save_review: Option<Vec<(&'static str, PathBuf)>>,
    pub scene: Option<SceneSnapshot>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shared_base_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut_action: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut_help: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut_open: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_home: Option<bool>,
    pub song: f64,
    pub song_loading: bool,
    pub song_muted: bool,
    pub song_solo: bool,
    pub songs_folder: Option<PathBuf>,
    pub sound_set_prompts: Vec<SoundSetPromptSnapshot>,
    pub speed: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_rev: Option<u64>,
    pub status: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stem_active: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stem_loaded: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stem_loading: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stem_name: Option<String>,
    pub tab_routes: Vec<(bool, bool, bool, bool)>,
    pub tap_recorded_count: usize,
    pub tap_recording_armed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_rev: Option<u64>,
    pub tool: String,
    pub volume_scope: &'static str,
    pub warnings: Vec<String>,
    pub waveform_revision: u64,
}

pub fn snapshot_with_static(app: &Application, include_scene: bool, include_static: bool) -> ViewSnapshot {
    let document = app.document();
    let position = app.position_ms();
    let musical_position = musical_position_text(app, position);
    let scene = if include_scene { snapshot_scene(app, include_static) } else { None };
    let review = app.output_review().map(|plan| {
        let files = plan
            .files
            .iter()
            .map(|file| {
                let summary = file.file.change_summary();
                let diff = file.diff_summary();
                PlannedFileSnapshot {
                    added: summary.hit_objects_added,
                    changed: summary.hit_objects_changed,
                    diff: (!diff.is_empty()).then(|| diff.clone()),
                    path: file.path.clone(),
                    removed: summary.hit_objects_removed,
                    replace: file.expected.is_some(),
                    timing: summary.green_lines_added + summary.green_lines_edited + summary.green_lines_removed + summary.red_lines_changed,
                }
            })
            .collect::<Vec<_>>();
        let mut details = plan.details.clone();
        details.extend(plan.volume_clarity_lines());
        let sample_warnings = plan.sample_warning_lines();
        details.extend(sample_warnings.iter().cloned());
        OutputReviewSnapshot {
            combinations: serde_json::to_value(plan.export_combinations()).unwrap_or_default(),
            created_mixes: plan.created_mix_paths().map(Path::to_path_buf).collect(),
            details,
            files,
            include_slider_audio: plan.includes_slider_audio(),
            label: plan.label.clone(),
            mixes: plan.mix_paths().map(Path::to_path_buf).collect(),
            reused_mixes: plan.reused_mix_paths().map(Path::to_path_buf).collect(),
            sample_warnings,
            volume_summary: plan.volume_clarity_lines(),
        }
    });
    let output_problems = app.output_problems();
    let save_problem_review = app.save_problem_review_requested() && !output_problems.is_empty();
    let output_problems = output_problems
        .into_iter()
        .map(|problem| OutputProblemSnapshot { message: problem.message, target: problem.target, time: problem.time, timeline: problem.timeline })
        .collect();
    let (master_peak, song_peak, hitsound_peak) = app.audio_peaks();
    let tab_routes = [false, true]
        .into_iter()
        .flat_map(|ctrl| {
            [false, true].into_iter().flat_map(move |shift| {
                [false, true].into_iter().filter_map(move |alt| {
                    let mut mods = Mods::NONE;
                    for (pressed, flag) in [(ctrl, Mods::CTRL), (shift, Mods::SHIFT), (alt, Mods::ALT)] {
                        if pressed {
                            mods = mods.union(flag);
                        }
                    }
                    let id = app.shell.keymap.command_for(KeyCombination::new(Key::Tab, mods))?;
                    Some((ctrl, shift, alt, matches!(id, "open" | "help")))
                })
            })
        })
        .collect::<Vec<_>>();
    let recovery = if include_scene && document.is_none() {
        Some(match app.recovery_offers() {
            Ok(offers) => RecoverySnapshot::Offers {
                offers: offers
                    .into_iter()
                    .map(|o| RecoveryOfferSnapshot { created_ms: o.created_ms, difficulty: o.difficulty, id: o.id, mapset: o.mapset })
                    .collect(),
            },
            Err(error) => RecoverySnapshot::Error { error: format!("Could not list recovery copies. {error}") },
        })
    } else {
        None
    };
    let prefs = app.preferences();
    ViewSnapshot {
        active_lane: app.active_lane(),
        audition: prefs.audition,
        bookmark_step: None,
        busy: app.is_busy(),
        can_undo_revert: app.can_undo_revert(),
        classic_browser: prefs.classic_browser,
        cycle: app.cycle_enabled(),
        dirty: app.is_dirty(),
        drum_view: None,
        drum_vst: app.drum_vst().map(|v| DrumVstSnapshot {
            enabled: v.is_enabled(),
            instance_id: v.instance_id.clone(),
            loaded: true,
            mapped_lanes: v.routed_notes().len(),
            plugin_name: v.plugin_name.clone(),
            plugin_path: v.plugin_path.clone(),
            plugin_uid: v.plugin_uid.clone(),
        }),
        duration: app.duration_ms(),
        edit_dialog: app.requested_edit(),
        error: app.error().map(str::to_owned),
        external_osu_changed: app.external_osu_changed(),
        first_launch: app.first_launch(),
        follow: prefs.follow,
        has_document: document.is_some(),
        has_original_snapshot: app.has_original_snapshot(),
        hitsound_library: prefs.hitsound_library.clone(),
        hitsounds: f64::from(prefs.hitsound_gain),
        hitsounds_muted: prefs.hitsounds_muted,
        hitsounds_solo: app.hitsounds_solo(),
        hs_mode: document.is_some_and(|d| d.hs_mode),
        is_lazer_external_edit: document.is_some_and(|d| crate::osu_link::is_lazer_external_edit_path(&d.path)),
        is_practice_mapset: document.is_some_and(|d| crate::practice::is_practice_mapset_path(&d.path)),
        key_preset: prefs.key_preset.clone(),
        lane_count: document.map_or(0, |d| d.composer.lanes.len()),
        left: app.locator_left(),
        main: f64::from(prefs.master_gain),
        mixer_fx: document.map(|_| app.mixer_fx_snapshot()),
        musical_position,
        object_lines: prefs.object_lines,
        offset: app.song_offset(),
        output_device: app.device_name().to_owned(),
        output_problems,
        panels: PanelsSnapshot {
            browser: prefs.show_browser,
            controller: prefs.show_controller,
            inspector: prefs.show_inspector,
            lane_names: prefs.lane_names,
        },
        peaks: PeaksSnapshot { hitsounds: f64::from(hitsound_peak), master: f64::from(master_peak), song: f64::from(song_peak) },
        pending_home: None,
        pending_open: app.has_pending_open(),
        playback_start: None,
        playing: app.is_playing(),
        position,
        // The map preview was in its own window when the editor last closed: main opens it again.
        preview_window: prefs.preview_window.is_some_and(|place| place.open),
        quantize_strength: app.quantize_strength(),
        ramp_shape: format!("{:?}", app.ramp_shape()),
        recent: prefs.recent.clone(),
        recent_meta: (document.is_none() || include_static).then(|| prefs.recent.iter().map(|path| cached_recent_meta(path)).collect()),
        recovery,
        return_on_stop: prefs.return_on_stop,
        reload_osu_after_save: prefs.reload_osu_after_save,
        clean_redundant_greenlines: prefs.clean_redundant_greenlines,
        keep_pitch: prefs.keep_pitch,
        auto_check_updates: prefs.auto_check_updates,
        autosave_interval_secs: prefs.autosave_interval_secs,
        tap_recorded_count: app.tap_recorded_count(),
        tap_recording_armed: app.tap_recording_armed(),
        revert: app.revert_requested(),
        review,
        right: app.locator_right(),
        save_problem_review,
        save_review: app.save_review_files().map(|files| files.into_iter().map(|(label, path)| (label, path.to_path_buf())).collect()),
        scene,
        shared_base_enabled: app.shared_base_enabled(),
        shortcut_action: None,
        shortcut_help: None,
        shortcut_open: None,
        show_home: None,
        song: f64::from(prefs.song_gain),
        song_loading: app.is_song_loading(),
        song_muted: prefs.song_muted,
        song_solo: app.song_solo(),
        songs_folder: (!prefs.songs_folder.as_os_str().is_empty()).then(|| prefs.songs_folder.clone()),
        sound_set_prompts: document
            .map(|_| app.sound_set_prompts())
            .unwrap_or_default()
            .iter()
            .map(|p| SoundSetPromptSnapshot {
                edited_keep_files: p.edited_keep_files,
                name: p.name.clone(),
                open: app.sound_set_prompt_open(),
                placements: p.placements,
                set_id: p.set_id.clone(),
            })
            .collect(),
        speed: app.playback_speed(),
        state_rev: None,
        status: app.status().to_owned(),
        stem_active: app.is_monitoring_stem(),
        stem_loaded: app.has_drum_stem(),
        stem_loading: app.is_drum_stem_loading(),
        stem_name: app.drum_stem_name(),
        tab_routes,
        tick_rev: None,
        tool: format!("{:?}", app.tool()),
        volume_scope: app.selection_volume_scope_str(),
        warnings: app.warnings().to_vec(),
        waveform_revision: app.waveform_revision(),
    }
}

pub fn resolve_mapset_background_path(osu_path: &Path) -> Option<PathBuf> {
    static CACHE: std::sync::OnceLock<BackgroundPathCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(BackgroundPathCache::new).resolve(osu_path)
}

pub fn recent_osu_meta(path: &Path) -> (Option<String>, bool) {
    let is_hs = is_osu_hs_diff(path);
    let background = resolve_mapset_background_path(path).as_deref().and_then(crate::skin_textures::image_data_url);
    (background, is_hs)
}

pub fn cached_recent_meta(path: &Path) -> RecentMetaSnapshot {
    type RecentMetaCache = std::collections::HashMap<PathBuf, (Option<String>, bool)>;
    static CACHE: std::sync::OnceLock<std::sync::Mutex<RecentMetaCache>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some((background, is_hs)) = guard.get(path)
    {
        return RecentMetaSnapshot { path: path.to_path_buf(), background: background.clone(), is_hs: *is_hs };
    }
    let (background, is_hs) = recent_osu_meta(path);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 64 {
            guard.clear();
        }
        guard.insert(path.to_path_buf(), (background.clone(), is_hs));
    }
    RecentMetaSnapshot { path: path.to_path_buf(), background, is_hs }
}
