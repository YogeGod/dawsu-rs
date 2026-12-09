//! The editor's view snapshot: every value a frontend draws from, built from [`Application`].
//! Moved here from the Tauri app (rust/MAP.md W0-2) so the native egui app reads the same data.

use crate::{
    Application, EditorTimeSignature, LaneLayout,
    desktop_services::{BackgroundPathCache, is_osu_hs_diff},
    drum_view, lane_name,
    presentation::{ComboOverlay, GameplayOverlay, PlaybackStart, combo_overlay, gameplay_overlay, lane_header_rows, sample_set_name, scene_lane_key},
    selection,
};
use dawsu_editor::{
    keys::{Key, KeyCombination, Mods},
    tempo::SnapMode,
    tools::ToolPreview,
    volume_ramp::ramp_at,
};
use dawsu_foundation::{CustomIndex, SampleIdentity, Sound};
use dawsu_hitsounding::{LaneSource, Place};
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
pub struct SceneLane {
    pub can_add_layer: bool,
    pub can_delete: bool,
    pub can_replace: bool,
    pub colour_key: String,
    pub family: Option<String>,
    pub fx_key: String,
    pub gain: f64,
    pub group: Option<&'static str>,
    pub hit_count: usize,
    pub index: Option<u32>,
    pub key: String,
    pub muted: bool,
    pub name: String,
    pub sample: Option<String>,
    pub solo: bool,
    pub source_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vst_bypassed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vst_routed: Option<bool>,
}

pub struct SceneHit {
    row: usize,
    selected: bool,
    muted: bool,
    gain: Option<i32>,
    color: Option<[u8; 3]>,
}

impl serde::Serialize for SceneHit {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let len = if self.color.is_some() {
            5
        } else if self.gain.is_some() {
            4
        } else if self.muted {
            3
        } else {
            2
        };
        let mut seq = serializer.serialize_seq(Some(len))?;
        seq.serialize_element(&self.row)?;
        seq.serialize_element(&self.selected)?;
        if let Some([r, g, b]) = self.color {
            seq.serialize_element(&self.muted)?;
            seq.serialize_element(&self.gain)?;
            let hex = format!("#{r:02x}{g:02x}{b:02x}");
            seq.serialize_element(&hex)?;
        } else if let Some(gain) = self.gain {
            seq.serialize_element(&self.muted)?;
            seq.serialize_element(&gain)?;
        } else if self.muted {
            seq.serialize_element(&true)?;
        }
        seq.end()
    }
}

/// One hit as [`SceneMoments::hits_by_time`] hands it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneHitView {
    pub row: usize,
    pub gain: Option<i32>,
    pub muted: bool,
    pub selected: bool,
    pub color: Option<[u8; 3]>,
}

pub struct SceneMomentEntry {
    time: f64,
    volume: i32,
    on_object: bool,
    hits_start: usize,
    hits_end: usize,
}

pub struct SceneMoments {
    moments: Vec<SceneMomentEntry>,
    hits: Vec<SceneHit>,
}

impl SceneMoments {
    /// Each moment's time and whether a hit object sits there (what Snap's Objects mode snaps to).
    pub fn times(&self) -> impl Iterator<Item = (f64, bool)> + '_ {
        self.moments.iter().map(|m| (m.time, m.on_object))
    }
    /// Each moment's time and volume with its hits: the row (an index into `SceneSnapshot::lanes`),
    /// the hit's own gain when it has one, whether it is muted and whether it is selected. What a
    /// native frontend draws, read without the JSON tuples the WebView gets.
    pub fn hits_by_time(&self) -> impl Iterator<Item = (f64, i32, impl Iterator<Item = SceneHitView> + '_)> + '_ {
        self.moments.iter().map(|m| {
            let hits = self.hits[m.hits_start..m.hits_end].iter();
            (m.time, m.volume, hits.map(|h| SceneHitView { row: h.row, gain: h.gain, muted: h.muted, selected: h.selected, color: h.color }))
        })
    }
}

impl serde::Serialize for SceneMoments {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        struct MomentTuple<'a> {
            entry: &'a SceneMomentEntry,
            hits: &'a [SceneHit],
        }
        impl serde::Serialize for MomentTuple<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeSeq;
                let mut seq = serializer.serialize_seq(Some(4))?;
                seq.serialize_element(&self.entry.time)?;
                seq.serialize_element(&self.entry.volume)?;
                seq.serialize_element(&self.entry.on_object)?;
                seq.serialize_element(self.hits)?;
                seq.end()
            }
        }
        let mut seq = serializer.serialize_seq(Some(self.moments.len()))?;
        for entry in &self.moments {
            seq.serialize_element(&MomentTuple { entry, hits: &self.hits[entry.hits_start..entry.hits_end] })?;
        }
        seq.end()
    }
}

#[derive(serde::Serialize)]
pub struct SceneBookmark {
    label: Option<String>,
    time: f64,
}

#[derive(serde::Serialize)]
pub struct SceneTimeSignature {
    bar: u32,
    denominator: u32,
    numerator: u32,
}

impl From<&EditorTimeSignature> for SceneTimeSignature {
    fn from(s: &EditorTimeSignature) -> Self {
        Self { bar: s.bar, denominator: s.denominator, numerator: s.numerator }
    }
}

#[derive(serde::Serialize)]
pub struct SceneEditorBarSection {
    bar: i64,
    beat: f64,
    denominator: u32,
    numerator: u32,
    start: f64,
}

impl From<&crate::EditorBarSection> for SceneEditorBarSection {
    fn from(s: &crate::EditorBarSection) -> Self {
        Self { bar: s.bar, beat: s.beat, denominator: s.denominator, numerator: s.numerator, start: s.start }
    }
}

#[derive(serde::Serialize)]
pub struct SceneLaneLayout {
    collapsed_families: std::collections::BTreeSet<String>,
    collapsed_folders: std::collections::BTreeSet<String>,
    folder_order: Vec<String>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    lane_colours: std::collections::BTreeMap<String, String>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    lane_names: std::collections::BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    lane_order: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    plain_list: bool,
}

impl SceneLaneLayout {
    /// The sample-set folders in the mapper's order (`normal`, `soft`, `drum`).
    pub fn folder_order(&self) -> &[String] {
        &self.folder_order
    }
    /// The mapper's own lane names, by `SceneLane::colour_key`.
    pub fn lane_name(&self, colour_key: &str) -> Option<&str> {
        self.lane_names.get(colour_key).map(String::as_str)
    }
    /// The colour the mapper picked for a lane (`#rrggbb`), by `SceneLane::colour_key`.
    pub fn lane_colour(&self, colour_key: &str) -> Option<&str> {
        self.lane_colours.get(colour_key).map(String::as_str)
    }
    /// The mapper's lane order (lane moves), by `SceneLane::colour_key`; empty when never moved.
    pub fn lane_order(&self) -> &[String] {
        &self.lane_order
    }
    /// Whether the lanes show as one list, without the sample-set folders.
    pub fn plain_list(&self) -> bool {
        self.plain_list
    }
    /// Whether the mapper folded a lane family's numbered layers under its main lane.
    pub fn family_collapsed(&self, family: &str) -> bool {
        self.collapsed_families.contains(family)
    }
    /// Whether the mapper folded a sample-set folder (`normal`, `soft`, `drum`) shut.
    pub fn folder_collapsed(&self, group: &str) -> bool {
        self.collapsed_folders.contains(group)
    }
}

impl From<&LaneLayout> for SceneLaneLayout {
    fn from(layout: &LaneLayout) -> Self {
        Self {
            collapsed_families: layout.collapsed_families.clone(),
            collapsed_folders: layout.collapsed_folders.clone(),
            folder_order: layout.folder_order.clone(),
            lane_colours: layout.lane_colours.clone(),
            lane_names: layout.lane_names.clone(),
            lane_order: layout.lane_order.clone(),
            plain_list: layout.plain_list,
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneSnapshot {
    pub beats: u32,
    pub bookmarks: Vec<SceneBookmark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combos: Option<ComboOverlay>,
    pub coverage: crate::CoverageSummary,
    pub difficulties: Vec<PathBuf>,
    pub divisor: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drum_rows: Option<Vec<drum_view::DrumRowSnapshot>>,
    pub editor_bars: Vec<SceneEditorBarSection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gameplay: Option<GameplayOverlay>,
    pub history: Vec<String>,
    pub history_position: usize,
    pub hs: bool,
    pub hs_difficulties: Vec<PathBuf>,
    pub insert_volume: i32,
    pub lane_layout: Option<SceneLaneLayout>,
    pub lane_order: Vec<usize>,
    pub lane_revision: u64,
    pub lanes: Vec<SceneLane>,
    pub map_title: String,
    pub moments: SceneMoments,
    pub orphaned_hits: Vec<f64>,
    pub path: PathBuf,
    pub placement: Option<u64>,
    pub preview_key: u64,
    pub protect: bool,
    pub ramp_preview: Option<Vec<(f64, i32)>>,
    pub range: Option<[f64; 2]>,
    pub repeat_gap: Option<u32>,
    pub row_height: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sections: Option<Vec<(f64, f64, u32)>>,
    pub selection: Option<selection::SelectionSummary>,
    pub snap: bool,
    pub snap_mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starter_mode: Option<&'static str>,
    pub time_signatures: Vec<SceneTimeSignature>,
    pub title: String,
    pub version: String,
    pub view_start: f64,
    pub zoom: f64,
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

pub fn snapshot_view(app: &Application, include_scene: bool) -> ViewSnapshot {
    snapshot_with_static(app, include_scene, true)
}

pub use crate::presentation::musical_position_text;

pub fn snapshot_with_static(app: &Application, include_scene: bool, include_static: bool) -> ViewSnapshot {
    let document = app.document();
    let position = app.position_ms();
    let musical_position = musical_position_text(app, position);
    let scene = if include_scene {
        document.map(|d| {
            let c = &d.composer;
            let model = c.hitsounds();
            let row_by_lane: std::collections::HashMap<_, _> = c.lanes.iter().enumerate().map(|(row, lane)| (lane, row)).collect();
            let mut hit_counts = std::collections::HashMap::new();
            for lane in model.moments().iter().flat_map(|moment| moment.hits()) {
                *hit_counts.entry(lane).or_insert(0) += 1;
            }
            let (lane_order, backing_slots) = lane_header_rows(d, &|lane| hit_counts.contains_key(lane));
            let lanes = c
                .lanes
                .iter()
                .enumerate()
                .map(|(row, lane)| {
                    let slot = backing_slots.get(&row).copied().unwrap_or(lane);
                    let (family, index, group) = match slot {
                        SampleIdentity::Standard { set, sound, index } => {
                            let family = lane_name(&SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(0) });
                            (Some(family), Some(index.get()), Some(sample_set_name(*set)))
                        }
                        SampleIdentity::File(_) => (None, None, None),
                    };
                    let sample = model.lane(lane).and_then(|lane| match &lane.source {
                        LaneSource::File(name) => Some(name.clone()),
                        LaneSource::Skin => None,
                    });
                    let hit_count = hit_counts.get(lane).copied().unwrap_or(0);
                    let read_only = matches!(slot, SampleIdentity::Standard { sound: Sound::Slider(_), .. });
                    let protected = c.protect_normals
                        && hit_count > 0
                        && matches!(slot, SampleIdentity::Standard { sound: Sound::Hit(dawsu_foundation::Hitsound::Normal), .. });
                    let plays_as = model.lane(lane).map(|m| m.plays_as()).unwrap_or_else(|| lane.clone());
                    let (vst_routed, vst_bypassed) = match app.drum_vst() {
                        Some(vst) if vst.is_enabled() => {
                            let has_note = vst.routed_notes().contains_key(lane);
                            let bypassed = has_note && vst.is_lane_vst_muted(lane);
                            (Some(has_note && !bypassed), Some(bypassed))
                        }
                        Some(_) => (Some(false), Some(false)),
                        None => (None, None),
                    };
                    SceneLane {
                        can_add_layer: index.is_some(),
                        can_delete: !read_only && !protected,
                        can_replace: !matches!(lane, SampleIdentity::Standard { sound: Sound::Slider(_), .. }),
                        colour_key: crate::lane_layout_key(slot),
                        family,
                        fx_key: format!("lane:{}", crate::lane_layout_key(&plays_as)),
                        gain: f64::from(app.lane_gain(&plays_as)),
                        group,
                        hit_count,
                        index,
                        key: scene_lane_key(slot),
                        muted: app.is_muted(lane),
                        name: lane_name(slot),
                        sample,
                        solo: app.is_solo(lane),
                        source_key: scene_lane_key(lane),
                        vst_bypassed,
                        vst_routed,
                    }
                })
                .collect::<Vec<_>>();
            let has_selected = !c.selected.items().is_empty();
            let selected: std::collections::HashSet<_> =
                if has_selected { c.selected.items().iter().map(|key| (key.moment, &key.lane)).collect() } else { std::collections::HashSet::new() };
            let has_listen_muted = !c.listen_muted.is_empty();
            let listen_muted: std::collections::HashSet<_> =
                if has_listen_muted { c.listen_muted.iter().map(|key| (key.moment, &key.lane)).collect() } else { std::collections::HashSet::new() };
            let source_moments = c.hitsounds().moments();
            let mut moment_entries = Vec::with_capacity(source_moments.len());
            let mut hit_entries = Vec::with_capacity(source_moments.len());
            for (i, moment) in source_moments.iter().enumerate() {
                let hits_start = hit_entries.len();
                let moment_vol = moment.reference_volume();
                for lane in moment.hits() {
                    let Some(&row) = row_by_lane.get(lane) else { continue };
                    let is_selected = has_selected && selected.contains(&(i, lane));
                    let muted = has_listen_muted && listen_muted.contains(&(i, lane));
                    let gain = moment.hit_volume(lane);
                    hit_entries.push(SceneHit {
                        row,
                        selected: is_selected,
                        muted,
                        gain: (gain != moment_vol).then_some(gain),
                        color: moment.hit_color(lane).and_then(dawsu_hitsounding::colors::parse_hex_rgb),
                    });
                }
                moment_entries.push(SceneMomentEntry {
                    time: moment.time().ms(),
                    volume: moment.reference_volume(),
                    on_object: moment.place() != Place::NoObject,
                    hits_start,
                    hits_end: hit_entries.len(),
                });
            }
            moment_entries.sort_by(|a, b| a.time.total_cmp(&b.time));
            let moments = SceneMoments { moments: moment_entries, hits: hit_entries };
            let sections = include_static.then(|| c.tempo.sections().iter().map(|s| (s.start.ms(), s.beat_length_ms, s.beats_per_bar)).collect::<Vec<_>>());
            let ramp_preview = match c.preview {
                ToolPreview::RampLine { from, to, shape } => {
                    let (from, to) = if from.0 > to.0 { (to, from) } else { (from, to) };
                    Some(
                        (0..=16)
                            .map(|sample| {
                                let fraction = sample as f64 / 16.0;
                                let time = from.0.ms() + (to.0.ms() - from.0.ms()) * fraction;
                                (time, ramp_at(shape, fraction, from.1, to.1))
                            })
                            .collect::<Vec<_>>(),
                    )
                }
                _ => None,
            };
            let mut selection = selection::summary(model, selected.iter().copied());
            if let Some(selection) = selection.as_mut() {
                let merges = app.set_merges();
                selection.playback_summary = selection::resolve_moment_playback(
                    model,
                    selected.iter().copied(),
                    &app.muted,
                    &app.solo,
                    app.skin_sounds_only(),
                    |lane| app.drum_vst.as_ref().and_then(|vst| vst.routed_note_for(lane)),
                    &merges,
                );
                if let Some(index) = d.selected_slider_body_index() {
                    let body = &model.bodies()[index];
                    selection.slider_body = Some(selection::SliderBodySelection {
                        index,
                        set: body.set().map(sample_set_name),
                        start: body.start().ms(),
                        volume: body.volume(),
                        whistle: body.whistle(),
                        whistle_set: body.whistle_set().map_or("auto", sample_set_name),
                    });
                }
            }
            SceneSnapshot {
                beats: c.spacing.beats(),
                bookmarks: d.bookmarks().iter().map(|b| SceneBookmark { label: b.label.clone(), time: b.time.ms() }).collect(),
                combos: include_static.then(|| combo_overlay(d)),
                coverage: d.coverage_summary(),
                difficulties: d.difficulties.clone(),
                divisor: c.spacing.divisions(),
                drum_rows: None,
                editor_bars: d.editor_bars().iter().map(Into::into).collect(),
                gameplay: (include_static || d.hs_mode).then(|| gameplay_overlay(d)),
                history: c.history.steps().into_iter().map(str::to_owned).collect(),
                history_position: c.history.position(),
                hs: d.hs_mode,
                hs_difficulties: d.difficulties.iter().filter(|p| is_osu_hs_diff(p)).cloned().collect(),
                insert_volume: c.insert_volume,
                lane_layout: d.lane_layout().map(Into::into),
                lane_order,
                lane_revision: c.history.version(),
                lanes,
                map_title: d.map_title(),
                moments,
                orphaned_hits: crate::orphaned_hit_times(model, d.hs_mode),
                path: d.path.clone(),
                placement: c.selected_placement(),
                // The map preview asks for its objects again when this changes (map_preview).
                preview_key: app.document_generation(),
                protect: c.protect_normals,
                ramp_preview,
                range: c.range.map(|r| [r.from.ms(), r.to.ms()]),
                repeat_gap: app.requested_edit().filter(|&id| id == "repeat").and_then(|_| c.repeat_gap()),
                row_height: f64::from(app.row_height()),
                sections,
                selection,
                snap: c.snap_enabled,
                snap_mode: match c.snap_mode {
                    SnapMode::Grid => "grid",
                    SnapMode::GridRelative => "relative",
                    SnapMode::Objects => "objects",
                },
                starter_mode: d.starter_mode.map(crate::HsStarterMode::as_str),
                time_signatures: d.time_signatures().iter().map(Into::into).collect(),
                title: d.title.clone(),
                version: d.version(),
                view_start: c.view_start,
                zoom: app.zoom(),
            }
        })
    } else {
        None
    };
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
                    let id = app.keymap.command_for(KeyCombination::new(Key::Tab, mods))?;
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
