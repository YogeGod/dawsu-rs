//! The editor's view snapshot: scene and output review snapshots built from [`Application`].

use crate::{
    Application, EditorTimeSignature, LaneLayout,
    desktop_services::BackgroundPathCache,
    drum_view, lane_name,
    presentation::{ComboOverlay, GameplayOverlay, combo_overlay, gameplay_overlay, lane_header_rows, sample_set_name, scene_lane_key},
    selection,
};
use dawsu_editor::{tempo::SnapMode, tools::ToolPreview, volume_ramp::ramp_at};
use dawsu_foundation::{CustomIndex, SampleIdentity, Sound};
use dawsu_hitsounding::{LaneSource, Place};
use serde_json::Value;
use std::path::{Path, PathBuf};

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
    folder_colours: std::collections::BTreeMap<String, String>,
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
    /// The colour the mapper picked for a sample-set folder (`normal`, `soft`, `drum`), as `#rrggbb`.
    pub fn folder_colour(&self, group: &str) -> Option<&str> {
        self.folder_colours.get(group).map(String::as_str)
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
            folder_colours: layout.folder_colours.clone(),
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
    pub insert_volume_match: bool,
    pub lane_layout: Option<SceneLaneLayout>,
    pub lane_order: Vec<usize>,
    pub lane_revision: u64,
    pub lanes: Vec<SceneLane>,
    pub map_title: String,
    pub moments: SceneMoments,
    pub orphaned_hits: Vec<f64>,
    /// Rows of `lane_order` under the "Other lanes in this map" divider (default hitsound mode).
    pub other_lane_rows: Vec<usize>,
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

/// Builds a [`SceneSnapshot`], optionally including static overlays and timing sections.
pub fn snapshot_scene(app: &Application, include_static: bool) -> Option<SceneSnapshot> {
    build_scene(app, include_static, include_static, true)
}

/// Fast native desktop scene projection: includes timing `sections` (used by Keysounds),
/// uses cached `hs_difficulties` (zero sibling `.osu` disk I/O), and skips unused legacy
/// `combos`/`gameplay` overlays.
pub fn snapshot_native_scene(app: &Application) -> Option<SceneSnapshot> {
    build_scene(app, true, false, false)
}

/// Builds the pending output review snapshot for the Save/Export review dialog.
pub fn snapshot_output_review(app: &Application) -> Option<OutputReviewSnapshot> {
    app.output_review().map(|plan| {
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
    })
}

fn build_scene(app: &Application, include_sections: bool, include_overlays: bool, include_hs_gameplay: bool) -> Option<SceneSnapshot> {
    let document = app.document();
    document.map(|d| {
        let c = &d.composer;
        let model = c.hitsounds();
        let row_by_lane: std::collections::HashMap<_, _> = c.lanes.iter().enumerate().map(|(row, lane)| (lane, row)).collect();
        let mut hit_counts = std::collections::HashMap::new();
        for lane in model.moments().iter().flat_map(|moment| moment.hits()) {
            *hit_counts.entry(lane).or_insert(0) += 1;
        }
        let (lane_order, backing_slots) = lane_header_rows(d, &|lane| hit_counts.contains_key(lane));
        let other_lane_rows = crate::presentation::other_lane_rows(d, &lane_order);
        let lanes = c
            .lanes
            .iter()
            .enumerate()
            .map(|(row, lane)| {
                let slot = backing_slots.get(&row).copied().unwrap_or(lane);
                let (family, index, group) = match slot {
                    SampleIdentity::Standard { set, sound: sound @ Sound::Hit(_), index } => {
                        let family = lane_name(&SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(0) });
                        (Some(family), Some(index.get()), Some(sample_set_name(*set)))
                    }
                    SampleIdentity::Standard { sound: Sound::Slider(_), .. } | SampleIdentity::File(_) => (None, None, None),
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
        let sections = include_sections.then(|| c.tempo.sections().iter().map(|s| (s.start.ms(), s.beat_length_ms, s.beats_per_bar)).collect::<Vec<_>>());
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
        let selection = selection::build_view_selection(app, d, model, &selected, &listen_muted);
        SceneSnapshot {
            beats: c.spacing.beats(),
            bookmarks: d.bookmarks().iter().map(|b| SceneBookmark { label: b.label.clone(), time: b.time.ms() }).collect(),
            combos: include_overlays.then(|| combo_overlay(d)),
            coverage: d.coverage_summary(),
            difficulties: d.difficulties.clone(),
            divisor: c.spacing.divisions(),
            drum_rows: None,
            editor_bars: d.editor_bars().iter().map(Into::into).collect(),
            gameplay: (include_overlays || (include_hs_gameplay && d.hs_mode)).then(|| gameplay_overlay(d)),
            history: c.history.steps().into_iter().map(str::to_owned).collect(),
            history_position: c.history.position(),
            hs: d.hs_mode,
            hs_difficulties: d.hs_difficulties.clone(),
            insert_volume: c.insert_volume,
            insert_volume_match: c.inherit_moment_volume,
            lane_layout: d.lane_layout().map(Into::into),
            lane_order,
            lane_revision: c.history.version(),
            lanes,
            map_title: d.map_title(),
            moments,
            orphaned_hits: crate::orphaned_hit_times(model, d.hs_mode),
            other_lane_rows,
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
}

pub fn resolve_mapset_background_path(osu_path: &Path) -> Option<PathBuf> {
    static CACHE: std::sync::OnceLock<BackgroundPathCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(BackgroundPathCache::new).resolve(osu_path)
}
