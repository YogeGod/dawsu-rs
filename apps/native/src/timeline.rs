//! The hitsound timeline (MAP.md W0-1, W1-1): the bar ruler, the song row (waveform and the map's
//! objects), one row per lane that has hits with each hit a diamond in its volume's colour, the
//! overview strip of the whole song, and the playhead.

use crate::lanes::{HeaderRow, header_rows, lane_caption, lane_sound};
pub use crate::lanes::{LaneIcon, draw_lane_icon};
use dawsu_application::{Application, drum_view::DrumRowSnapshot, view::SceneSnapshot};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Stroke};

pub(crate) mod corner;
pub(crate) mod header_layout;
#[cfg(test)]
mod ux_smoke;
mod velocity_hints;
pub(crate) mod volume_line;

/// What part of the song the timeline shows: its left edge and its zoom, and whether a press that
/// started on the lanes is still held (its moves and release go to the editor's tools).
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub start_ms: f64,
    pub ms_per_px: f64,
    pub pressing: bool,
    /// Where the pointer was last frame while pressing: any change is a move, however slow (egui's
    /// velocity is zero for moves that come far apart).
    pub last_pointer: Option<Pos2>,
    /// Where a press on the lanes started (its time and screen y), for the box-select rectangle.
    pub press_at: Option<(f64, f32)>,
    /// The last lane the held press passed over (the row the editor's tools get on a folder row).
    pub last_row: Option<i32>,
    /// The Mixer tab is open in the bottom panel, in the volume (or velocity) lane's place.
    pub mixer: bool,
    /// Where the docked Mixer occupies the bottom split's canvas (above Overview), set by `show`.
    pub mixer_rect: Option<Rect>,
    /// The snap group the wheel steps through (Tauri keeps it beside the snap slider).
    pub snap_group: Option<crate::snap::Group>,
    /// How far the lanes are scrolled down, in px (Tauri's lane column scrolls).
    pub row_scroll: f32,
    /// A middle-button drag that started on the timeline's time area is panning the view.
    pub middle_panning: bool,
    /// When the hit card shows (`hit_card::show`).
    pub card: crate::hit_card::Timing,
    /// View › Song waveform (and the Song row's waveform button): true by default.
    pub show_waveform: bool,
    /// View › Sound-first (and the Song row's Music button): hides missing-object warnings.
    pub sound_first: bool,
    /// Last frame's lane header rects (index into `Lanes::rows`), for the Menu key's lane menu.
    pub header_rects: Vec<(usize, Rect)>,
    /// The held press on the lanes is the right button (Tauri `gesture.button`), for its moves.
    pub press_right: bool,
    /// The held press started in the Volume lane (Paint, Drag, or Ramp): keep clamping `value` even
    /// if the pointer leaves `volume_lane` vertically.
    pub volume_stroke: bool,
    /// Shared Cubase-style Volume-lane smart handles & marquee state.
    pub vol_handles: crate::volume_handles::State,
    /// Continuous Volume Line drag & double-click state when `Line` mode is selected.
    pub(crate) volume_line: volume_line::State,
    /// Last primary press `(time_sec, pos)` on the lanes for `Down`-time double-click-and-drag.
    pub last_lane_click: Option<(f64, Pos2)>,
    /// Last-frame lane drop geometry for OS audio file drops and Browser drags.
    pub drop_geom: crate::timeline_dnd::LaneDropGeometry,
    /// Active vertical drag-to-reorder state on lane headers.
    pub lane_reorder: Option<crate::timeline_dnd::LaneReorderDrag>,
    /// A held folder-header press or drag (P2-04 S5).
    pub(crate) folder_drag: Option<crate::folder_dnd::FolderDrag>,
    /// User-resized Song audio bar height (`44..=220 px`, persisted in preferences).
    pub song_height: f32,
    /// True while dragging the bottom splitter of the Song audio bar.
    pub song_resizing: bool,
    /// True while primary pointer is scrubbing across the ruler or song row (`FIX-04`).
    pub ruler_scrubbing: bool,
    pub(crate) last_scrub_ms: Option<f64>,
    /// Whether that press scrubs, zooms, or is still undecided (P2-03 S3).
    pub(crate) ruler_axis: crate::follow_ui::RulerAxis,
    /// A press held on the ruler's cycle strip (P2-03).
    pub(crate) cycle_drag: Option<crate::cycle_ruler::CycleDrag>,
    /// Latches after one retry repaint on a degenerate (`<= 1 px`) viewport rect to avoid a spin loop.
    pub(crate) zero_rect_retried: bool,
    /// Zoom in/out steps (G/H, View menu, palette) still to apply, like the corner − / + buttons.
    /// Cached per-frame flag: true while Follow + Center (`StationaryCursor`) is active so zoom anchors on the centered playhead.
    pub(crate) center_on_playhead: bool,
    pub(crate) zoom_steps: i32,
    /// Per-window UI state for the collapsible `SliderSamples` drawer below `Song · objects`.
    pub(crate) slider_lanes: crate::slider_lanes::SliderLanesState,
    /// Point-level song-object selection (`(object_index, time_ms.round() as i64)`) so clicking a
    /// specific slider head/repeat/tail highlights only that circle in yellow.
    pub selected_song_points: std::collections::BTreeSet<(usize, i64)>,
    /// Per-revision derived render caches (volume bars, overview bins/dots, object radii).
    pub(crate) cache: RenderCache,
    /// Placement pops and the drag follow of hit diamonds (`hit_motion`), and the resizable panel sizes.
    pub(crate) motion: crate::hit_motion::HitMotion,
    pub(crate) sizes: crate::panel_sizes::PanelSizes,
}

type NodeRadius = (f32, bool);
type OverviewDot = (usize, usize, usize, i32);
type OverviewBin = (usize, f32);

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RenderCache {
    node_radii: Option<(u64, usize, u64, u32, Vec<NodeRadius>)>,
    volume_bars: Option<(dawsu_application::ViewStateToken, usize, Vec<VolumeBar>)>,
    overview_dots: Option<(dawsu_application::ViewStateToken, usize, u64, Vec<OverviewDot>)>,
    overview_bins: Option<(u64, usize, u64, u64, Vec<OverviewBin>)>,
    wave_mipmap: Option<(usize, usize, u64, crate::wave::WaveMipmap)>,
    set_merges: Option<(dawsu_application::ViewStateToken, bool, crate::timeline_merges::SetMergeOverlay)>,
}

impl Default for View {
    fn default() -> Self {
        View {
            start_ms: 0.0,
            ms_per_px: 5.0,
            pressing: false,
            last_pointer: None,
            press_at: None,
            last_row: None,
            mixer: false,
            mixer_rect: None,
            snap_group: None,
            row_scroll: 0.0,
            middle_panning: false,
            card: Default::default(),
            show_waveform: true,
            sound_first: false,
            header_rects: Vec::new(),
            press_right: false,
            volume_stroke: false,
            vol_handles: Default::default(),
            volume_line: Default::default(),
            last_lane_click: None,
            drop_geom: Default::default(),
            lane_reorder: None,
            folder_drag: None,
            song_height: crate::timeline_ux::SONG_H_DEFAULT,
            song_resizing: false,
            ruler_scrubbing: false,
            last_scrub_ms: None,
            ruler_axis: Default::default(),
            cycle_drag: None,
            zero_rect_retried: false,
            center_on_playhead: false,
            zoom_steps: 0,
            slider_lanes: Default::default(),
            selected_song_points: Default::default(),
            cache: RenderCache::default(),
            motion: Default::default(),
            sizes: Default::default(),
        }
    }
}

impl View {
    /// The widest zoom: the lead-in from `MIN_START_MS` to the song end fills `width_px`.
    pub fn zoom_out_cap(duration_ms: f64, width_px: f32) -> f64 {
        (duration_ms.max(1000.0) - MIN_START_MS) / f64::from(width_px.max(1.0))
    }
    pub fn clear_cache(&mut self) {
        let wave_mipmap = self.cache.wave_mipmap.take();
        let node_radii = self.cache.node_radii.take();
        let overview_bins = self.cache.overview_bins.take();
        self.cache = RenderCache { wave_mipmap, node_radii, overview_bins, ..RenderCache::default() };
    }
    pub fn x_of(&self, ms: f64) -> f32 {
        ((ms - self.start_ms) / self.ms_per_px) as f32
    }
    pub fn ms_of(&self, x: f32) -> f64 {
        self.start_ms + f64::from(x) * self.ms_per_px
    }
    /// Zooms by `factor` (above 1 zooms out) keeping the time under `anchor_x` where it is,
    /// zooming out no further than `max_ms_per_px` (`zoom_out_cap`), however long the song.
    pub fn zoom_at(&mut self, anchor_x: f32, factor: f64, max_ms_per_px: f64) {
        let anchor = self.ms_of(anchor_x);
        self.ms_per_px = (self.ms_per_px * factor).clamp(0.05, max_ms_per_px.max(0.05));
        self.start_ms = anchor - f64::from(anchor_x) * self.ms_per_px;
    }
    /// Keeps panning between the lead-in (`MIN_START_MS`) and the song end at the right edge.
    pub(crate) fn clamp_start(&mut self, duration_ms: f64, width_px: f32) {
        let last = (duration_ms.max(1000.0) - f64::from(width_px) * self.ms_per_px).max(0.0);
        self.start_ms = self.start_ms.min(last).max(MIN_START_MS);
    }
}

/// One lane with its hits' times, in the composer's lane order.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The lane's row in the scene (`SceneSnapshot::lanes`), which the editor's tools take.
    pub scene_row: usize,
    /// The scene's lane key, which mute and solo name the lane by.
    pub key: String,
    /// The lanes the row shows (one, or a drum's merged lanes) as scene rows and lane keys.
    pub members: Vec<usize>,
    pub keys: Vec<String>,
    /// The lane layout's key for this lane's colour and name, and the colour the mapper picked.
    pub colour_key: String,
    pub member_colour_keys: Vec<String>,
    pub colour: Option<String>,
    /// The header's name ("Clap 2", or the mapper's own name), optional resolved sample filename
    /// subtitle ("soft-hitclap.wav"), tag ("Soft", "File"), and per-lane sound icon.
    pub name: String,
    pub caption: Option<String>,
    pub set: String,
    pub icon: LaneIcon,
    pub group: Option<&'static str>,
    pub muted: bool,
    pub solo: bool,
    /// The lane family (a sample and its numbered layers) and the row's place in it: the main lane
    /// with a fold arrow, or a layer under it (Tauri `familyParents`, `familyLayers`).
    pub family: Option<String>,
    pub family_head: bool,
    pub layer: bool,
    /// + adds a numbered layer; − removes the lane (`None`: no − at all, as for a drum row).
    pub can_add_layer: bool,
    pub remove: Option<bool>,
    /// The lane's sample can be replaced (and cloned); false for slider lanes (`SceneLane::can_replace`).
    pub can_replace: bool,
    /// The lane's own name before any rename (`SceneLane::name`), which a rename back to it clears.
    pub default_name: String,
    /// The lane's hits in the map (`SceneLane::hit_count`), not counting folded layers.
    pub hit_count: usize,
    /// The scene's key for the lane's sample, which removing it names.
    pub source_key: String,
    /// The drum VST3 tag: `Some(true)` when the lane plays through the instrument, `Some(false)`
    /// when it has a note but is bypassed, `None` when it has no note or no instrument is on.
    pub vst: Option<bool>,
    pub hits_ms: Vec<f64>,
    /// Each hit's volume (its own gain, else its moment's), or `None` when it is muted.
    pub volumes: Vec<Option<i32>>,
    /// Each hit's volume even when muted, and whether an object sits at its time (the hit card).
    pub gains: Vec<i32>,
    pub on_object: Vec<bool>,
    pub selected: Vec<bool>,
    pub hit_colors: Vec<Option<[u8; 3]>>,
}

/// The lanes that have hits and the header rows that lay them out in sample-set folders.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lanes {
    pub rows: Vec<Row>,
    pub header: Vec<HeaderRow>,
    /// The default skin lanes the map hides (Tauri `hiddenSkinCount`): 'Show N default lanes'.
    pub hidden_skin: usize,
    /// Custom sample-set folder header colours (`normal`, `soft`, `drum` -> `#rrggbb`).
    pub folder_colours: std::collections::BTreeMap<String, String>,
    /// Each moment's time, volume and the scene rows of its hits, for the overview's lane dots.
    pub overview: Vec<(f64, i32, Vec<usize>)>,
}

/// The scene's moments as the overview reads them (Tauri `overviewLaneDots` reads `scene.moments`).
fn overview_moments(scene: &SceneSnapshot) -> Vec<(f64, i32, Vec<usize>)> {
    scene.moments.hits_by_time().map(|(time, volume, hits)| (time, volume, hits.map(|h| h.row).collect())).collect()
}

/// Tauri's overview lane dots (`overviewLaneDots`): the lanes with hits, in the order they first
/// sound, spread over at most 10 rows; one dot per row and column, in its moment's volume band.
/// Returns (column, row, row count, volume).
pub fn overview_dots(moments: &[(f64, i32, Vec<usize>)], duration_ms: f64, columns: usize) -> Vec<(usize, usize, usize, i32)> {
    let mut slots: Vec<usize> = Vec::new();
    for (_, _, rows) in moments {
        for &row in rows {
            if !slots.contains(&row) {
                slots.push(row);
            }
        }
    }
    let count = slots.len().min(10);
    let mut drawn = std::collections::HashSet::new();
    let mut dots = Vec::new();
    for (time, volume, rows) in moments {
        if !(*time >= 0.0 && *time <= duration_ms) || columns == 0 {
            continue;
        }
        let col = ((time / duration_ms * columns as f64) as usize).min(columns - 1);
        for row in rows {
            let Some(slot) = slots.iter().position(|s| s == row) else { continue };
            let row = if count > 1 { slot * (count - 1) / (slots.len() - 1).max(1) } else { 0 };
            if drawn.insert((row, col)) {
                dots.push((col, row, count, *volume));
            }
        }
    }
    dots
}

/// Tauri's object bins (`overviewBins`): each object's start counted into 300 columns; a column's
/// strength is 0.3 + 0.7 × its share of the fullest one. Returns (column, strength).
pub fn overview_bins(points: &[(&'static str, f64, usize)], duration_ms: f64) -> Vec<(usize, f32)> {
    let mut starts: std::collections::HashMap<usize, f64> = std::collections::HashMap::new();
    for &(_, time, object) in points {
        starts.entry(object).or_insert(time);
    }
    let mut counts = [0u32; OVERVIEW_COLUMNS];
    for time in starts.into_values() {
        if (0.0..=duration_ms).contains(&time) && duration_ms > 0.0 {
            counts[((time / duration_ms * OVERVIEW_COLUMNS as f64) as usize).min(OVERVIEW_COLUMNS - 1)] += 1;
        }
    }
    let most = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    counts.iter().enumerate().filter(|(_, c)| **c > 0).map(|(i, c)| (i, 0.3 + 0.7 * *c as f32 / most)).collect()
}

/// `overviewColumns` in ui/src/editor/helpers.js.
const OVERVIEW_COLUMNS: usize = 300;

/// The lanes that have at least one hit, in the scene's order (the same view snapshot the Tauri app
/// draws from, MAP.md W0-2), named and foldered as the Tauri lane headers do (MAP.md W1-3).
#[cfg(test)]
pub fn lanes(app: &Application) -> Lanes {
    dawsu_application::view::snapshot_view(app, true).scene.as_ref().map_or_else(Lanes::default, lanes_of)
}

/// [`lanes`] from a scene already built (the app keeps one per view state, `main.rs`).
#[cfg(test)]
pub fn lanes_of(scene: &SceneSnapshot) -> Lanes {
    let mut rows = lane_rows(scene, true);
    rows.retain(|row| !row.hits_ms.is_empty());
    finish(scene, rows)
}

/// The timeline's lanes: every lane, or the Used only snapshot, that matches the lane filter
/// (Tauri `renderLanes`' `eligible`), in folders unless the layout is a plain list.
pub fn lanes_with(scene: &SceneSnapshot, options: &crate::popovers::LaneOptions) -> Lanes {
    let mut rows = lane_rows(scene, true);
    rows.retain(|row| {
        let lane = &scene.lanes[row.scene_row];
        options.used.as_ref().is_none_or(|keys| keys.contains(&lane.key))
            && crate::popovers::lane_matches(&[row.name.as_str(), lane.name.as_str(), lane.sample.as_deref().unwrap_or("")], &options.filter)
    });
    finish(scene, rows)
}

/// [`finish_listed`] on the listed lanes, then the scene's other lanes under the "Other lanes in
/// this map" divider, outside folders, families and folding, so none of their hits hide.
fn finish(scene: &SceneSnapshot, rows: Vec<Row>) -> Lanes {
    let (rows, others): (Vec<Row>, Vec<Row>) = rows.into_iter().partition(|r| !scene.other_lane_rows.contains(&r.scene_row));
    let mut lanes = finish_listed(scene, rows);
    crate::lanes::append_other_lanes(&mut lanes.header, &mut lanes.rows, others);
    lanes
}

fn finish_listed(scene: &SceneSnapshot, mut rows: Vec<Row>) -> Lanes {
    let layout = scene.lane_layout.as_ref();
    fold_families(scene, &mut rows);
    // The default skin lanes left out of the scene's lane order (Tauri `hiddenSkinCount`).
    let hidden_skin = if scene.lane_order.is_empty() {
        0
    } else {
        scene.lanes.iter().enumerate().filter(|(i, l)| !scene.lane_order.contains(i) && l.index == Some(0) && l.group.is_some()).count()
    };
    let folder_colours: std::collections::BTreeMap<String, String> =
        ["normal", "soft", "drum"].into_iter().filter_map(|g| layout.and_then(|l| l.folder_colour(g)).map(|c| (g.to_owned(), c.to_owned()))).collect();
    if layout.is_some_and(|l| l.plain_list()) {
        let header = (0..rows.len()).map(HeaderRow::Lane).collect();
        return Lanes { rows, header, hidden_skin, folder_colours, overview: overview_moments(scene) };
    }
    let default_order = ["normal", "soft", "drum"].map(String::from);
    let order: Vec<&str> = layout.map_or(&default_order[..], |l| l.folder_order()).iter().map(String::as_str).collect();
    let groups: Vec<Option<&str>> = rows.iter().map(|r| r.group).collect();
    let mut header = header_rows(&groups, &order);
    // A folded folder keeps its row and hides its lanes (Tauri `collapsedFolders`).
    header.retain(|h| !matches!(h, HeaderRow::Lane(i) if rows[*i].group.is_some_and(|g| layout.is_some_and(|l| l.folder_collapsed(g)))));
    Lanes { rows, header, hidden_skin, folder_colours, overview: overview_moments(scene) }
}

/// The Drums view's rows, as the backend's drum view decided them (`SceneSnapshot::drum_rows`):
/// one row per drum with its lanes' hits on it, and a name-only row for a drum with no lane. The
/// view adds no lanes; turning it off shows the lanes again.
#[cfg(test)]
pub fn drum_lanes_of(scene: &SceneSnapshot, drums: &[DrumRowSnapshot]) -> Lanes {
    drum_lanes_with(scene, drums, &crate::popovers::LaneOptions::default())
}

/// [`drum_lanes_of`] through the lane options: a drum shows when one of its lanes is used and its
/// name or one of its lanes' names matches the filter (Tauri `eligible(entry.row, entry.name, …)`).
pub fn drum_lanes_with(scene: &SceneSnapshot, drums: &[DrumRowSnapshot], options: &crate::popovers::LaneOptions) -> Lanes {
    let all = lane_rows(scene, false);
    let (mut rows, mut header) = (Vec::new(), Vec::new());
    for drum in drums {
        let members: Vec<usize> = if drum.rows.is_empty() { drum.row.into_iter().collect() } else { drum.rows.clone() };
        let lanes: Vec<_> = members.iter().filter_map(|&m| scene.lanes.get(m)).collect();
        let used = options.used.as_ref().is_none_or(|keys| lanes.iter().any(|l| keys.contains(&l.key)));
        let mut names: Vec<&str> = drum.name.as_deref().into_iter().collect();
        names.extend(lanes.iter().map(|l| l.name.as_str()));
        if !used || !crate::popovers::lane_matches(&names, &options.filter) {
            continue;
        }
        let Some(primary) = drum.row.filter(|&r| r < all.len()) else {
            header.push(HeaderRow::Drum { name: drum.name.clone().unwrap_or_default(), index: drum.drum_row_index });
            continue;
        };
        let members: Vec<usize> = if drum.rows.is_empty() { vec![primary] } else { drum.rows.iter().copied().filter(|&r| r < all.len()).collect() };
        let mut hits: Vec<_> = members
            .iter()
            .flat_map(|&m| {
                let lane = &all[m];
                (0..lane.hits_ms.len())
                    .map(|i| (lane.hits_ms[i], lane.volumes[i], lane.selected[i], lane.gains[i], lane.on_object[i], lane.hit_colors.get(i).copied().flatten()))
            })
            .collect();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let lane = &all[primary];
        let row = Row {
            name: drum.name.clone().unwrap_or_else(|| lane.name.clone()),
            caption: None,
            set: String::new(),
            member_colour_keys: members.iter().map(|&m| all[m].colour_key.clone()).collect(),
            // The drum row's own color, else its kind's standard color: the Drums view ignores the
            // osu! lane color (owner decision R-DRUM-KIT-COLORS-r3). Non-drum "Other lanes" keep
            // their own osu! lane color so Ctrl+Alt+wheel stays visible on them too.
            colour: if drum.drum_row_index.is_some() { drum.color.clone().or_else(|| drum.standard_color.clone()) } else { lane.colour.clone() },
            muted: members.iter().all(|&m| all[m].muted),
            solo: members.iter().any(|&m| all[m].solo),
            keys: members.iter().map(|&m| all[m].key.clone()).collect(),
            hits_ms: hits.iter().map(|h| h.0).collect(),
            volumes: hits.iter().map(|h| h.1).collect(),
            selected: hits.iter().map(|h| h.2).collect(),
            // The drum view adds no lanes and removes none (vault rule), while still allowing sample replacement.
            family: None,
            family_head: false,
            layer: false,
            can_add_layer: false,
            remove: None,
            can_replace: !members.is_empty() && members.iter().all(|&m| all[m].can_replace),
            gains: hits.iter().map(|h| h.3).collect(),
            on_object: hits.iter().map(|h| h.4).collect(),
            hit_colors: hits.iter().map(|h| h.5).collect(),
            members,
            ..lane.clone()
        };
        // Lanes the drum map does not bind follow the drums, under the "Other lanes" divider.
        if drum.drum_row_index.is_none() && !header.contains(&HeaderRow::Divider) {
            header.push(HeaderRow::Divider);
        }
        header.push(HeaderRow::Lane(rows.len()));
        rows.push(row);
    }
    Lanes { rows, header, hidden_skin: 0, folder_colours: Default::default(), overview: overview_moments(scene) }
}

/// `familyMains`: each family's main lane among `lanes` (family, index): its lane 1, else its first
/// lane 0.
pub fn family_mains(lanes: &[(Option<&str>, Option<u32>)]) -> Vec<(String, usize)> {
    let mut mains: Vec<(String, usize)> = Vec::new();
    for (row, (family, index)) in lanes.iter().enumerate() {
        let Some(family) = family else { continue };
        let known = mains.iter().position(|m| m.0 == *family);
        match (index, known) {
            (Some(1), Some(at)) => mains[at].1 = row,
            (Some(1), None) | (Some(0), None) => mains.push((family.to_string(), row)),
            _ => {}
        }
    }
    mains
}

/// Marks each family's main lane and its layers (Tauri `groupedLaneRows`): a family of two or
/// more shown lanes under a shown main lane. A folded family's layers leave the list and their
/// hits show on the main lane.
fn fold_families(scene: &SceneSnapshot, rows: &mut Vec<Row>) {
    let info: Vec<(Option<&str>, Option<u32>)> = rows.iter().map(|r| (r.family.as_deref(), scene.lanes[r.scene_row].index)).collect();
    let mains = family_mains(&info);
    let mut folded: Vec<(usize, usize)> = Vec::new();
    for (family, main) in &mains {
        let members: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].family.as_deref() == Some(family.as_str())).collect();
        if members.len() < 2 {
            continue;
        }
        rows[*main].family_head = true;
        let collapsed = scene.lane_layout.as_ref().is_some_and(|l| l.family_collapsed(family));
        for &i in members.iter().filter(|&&i| i != *main) {
            rows[i].layer = true;
            if collapsed {
                folded.push((i, *main));
            }
        }
    }
    for &(layer, main) in &folded {
        let from = &rows[layer];
        let from_key = from.colour_key.clone();
        let moved: Vec<_> = (0..from.hits_ms.len())
            .map(|h| (from.hits_ms[h], from.volumes[h], from.selected[h], from.gains[h], from.on_object[h], from.hit_colors.get(h).copied().flatten()))
            .collect();
        let head = &mut rows[main];
        if !head.member_colour_keys.contains(&from_key) {
            head.member_colour_keys.push(from_key);
        }
        let mut all: Vec<_> = (0..head.hits_ms.len())
            .map(|h| (head.hits_ms[h], head.volumes[h], head.selected[h], head.gains[h], head.on_object[h], head.hit_colors.get(h).copied().flatten()))
            .chain(moved)
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        head.hits_ms = all.iter().map(|h| h.0).collect();
        head.volumes = all.iter().map(|h| h.1).collect();
        head.selected = all.iter().map(|h| h.2).collect();
        head.gains = all.iter().map(|h| h.3).collect();
        head.on_object = all.iter().map(|h| h.4).collect();
        head.hit_colors = all.iter().map(|h| h.5).collect();
    }
    let hidden: Vec<usize> = folded.iter().map(|f| f.0).collect();
    let mut index = 0;
    rows.retain(|_| {
        index += 1;
        !hidden.contains(&(index - 1))
    });
}

/// The lane header's VST tag (Tauri `vstRouted` / `vstBypassed`): lit, dim, or none.
pub fn vst_tag(routed: Option<bool>, bypassed: Option<bool>) -> Option<bool> {
    match (routed, bypassed) {
        (Some(true), _) => Some(true),
        (_, Some(true)) => Some(false),
        _ => None,
    }
}

pub use crate::lanes::{family_order, saved_order};

/// One row per scene lane, in scene order, with its hits.
/// The lanes' rows with their hits: those that show (`visible`, Tauri `laneOrder`) or every lane in
/// scene order (the Drums view looks lanes up by scene row).
fn lane_rows(scene: &SceneSnapshot, visible: bool) -> Vec<Row> {
    let layout = scene.lane_layout.as_ref();
    // The lanes that show, in the scene's order (Tauri `laneOrder`); all of them without one.
    let order: Vec<usize> = if !visible || scene.lane_order.is_empty() { (0..scene.lanes.len()).collect() } else { scene.lane_order.clone() };
    // Shown lanes follow the mapper's moves, layers under their main lane (Tauri `orderedLaneRows`);
    // the Drums view (`!visible`) indexes rows by scene row, so it keeps scene order.
    let order = if visible { family_order(scene, saved_order(scene, order)) } else { order };
    let mut rows: Vec<Row> = order
        .into_iter()
        .filter_map(|scene_row| scene.lanes.get(scene_row).map(|lane| (scene_row, lane)))
        .map(|(scene_row, lane)| {
            let sound = lane_sound(&lane.name, lane.group, lane.index, lane.family.as_deref());
            let name = layout.and_then(|l| l.lane_name(&lane.colour_key)).map_or(sound.name, str::to_string);
            let caption = lane_caption(lane.sample.as_deref(), &name, false);
            let colour = layout.and_then(|l| l.lane_colour(&lane.colour_key)).map(str::to_string);
            Row {
                scene_row,
                key: lane.key.clone(),
                members: vec![scene_row],
                keys: vec![lane.key.clone()],
                colour_key: lane.colour_key.clone(),
                member_colour_keys: vec![lane.colour_key.clone()],
                colour,
                name,
                caption,
                set: sound.set,
                icon: sound.icon,
                group: lane.group,
                muted: lane.muted,
                solo: lane.solo,
                family: lane.family.clone(),
                family_head: false,
                layer: false,
                can_add_layer: lane.can_add_layer,
                remove: Some(lane.can_delete),
                can_replace: lane.can_replace,
                default_name: lane.name.clone(),
                hit_count: lane.hit_count,
                source_key: lane.source_key.clone(),
                vst: vst_tag(lane.vst_routed, lane.vst_bypassed),
                hits_ms: Vec::new(),
                volumes: Vec::new(),
                gains: Vec::new(),
                on_object: Vec::new(),
                selected: Vec::new(),
                hit_colors: Vec::new(),
            }
        })
        .collect();
    let mut row_by_scene_row = vec![None; scene.lanes.len()];
    for (idx, row) in rows.iter().enumerate() {
        if let Some(slot) = row_by_scene_row.get_mut(row.scene_row) {
            slot.get_or_insert(idx);
        }
    }
    for ((time, volume, hits), (_, on_object)) in scene.moments.hits_by_time().zip(scene.moments.times()) {
        for hit in hits {
            // A hit on a hidden lane has no row.
            let Some(row_idx) = row_by_scene_row.get(hit.row).and_then(|&idx| idx) else { continue };
            let row = &mut rows[row_idx];
            row.hits_ms.push(time);
            row.volumes.push((!hit.muted).then_some(hit.gain.unwrap_or(volume)));
            row.gains.push(hit.gain.unwrap_or(volume));
            row.on_object.push(on_object);
            row.selected.push(hit.selected);
            row.hit_colors.push(hit.color);
        }
    }
    rows
}

/// Each time with a hit, and its loudest unmuted hit's volume, for the volume lane.
/// Whether the volume panel shows a row's hits: a row with a selected hit while any is selected,
/// else the active lane's row (Tauri `visibleVolumeLanes`).
fn shows_volume(row: &Row, any_selected: bool, active: usize) -> bool {
    if any_selected { row.selected.contains(&true) } else { row.members.contains(&active) }
}

/// Whether a press snaps to the nearest hit: any press without Alt (Tauri's `!event.altKey`).
fn on_volume_press(pressed: bool, alt: bool) -> bool {
    pressed && !alt
}

/// The scene rows the volume panel shows, which its clicks and the tools' strokes edit (Tauri's
/// `volume_lanes`); the active lane alone when none of its hits are on a row.
pub fn volume_rows(lanes: &Lanes, active: usize) -> Vec<usize> {
    let any_selected = lanes.rows.iter().any(|r| r.selected.contains(&true));
    let mut rows: Vec<usize> = lanes.rows.iter().filter(|r| shows_volume(r, any_selected, active)).flat_map(|r| r.members.iter().copied()).collect();
    if rows.is_empty() && !any_selected {
        rows.push(active);
    }
    rows
}

/// Tauri `nearestHitTime` with a lane scope: the time of the hit on one of `scope`'s scene rows
/// nearest `ms`, closer than `tolerance` ms; none when no such hit is that close.
pub fn nearest_hit_ms(lanes: &Lanes, ms: f64, scope: &[usize], tolerance: f64) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for row in lanes.rows.iter().filter(|r| r.members.iter().any(|m| scope.contains(m))) {
        for &time in &row.hits_ms {
            let distance = (time - ms).abs();
            if distance < best.map_or(tolerance, |b| b.0) {
                best = Some((distance, time));
            }
        }
    }
    best.map(|b| b.1)
}

/// Tauri `timeline.js`'s grid pointer: on a lane (`scope`, its scene rows), a right press or a
/// Select, Erase, Mute or Ramp press lands on the lane's nearest visible hit, and so do the
/// right button's, Erase's and Mute's drags; otherwise the time stays where the pointer is.
pub fn grid_hit_ms(
    lanes: &Lanes,
    ms: f64,
    scope: &[usize],
    ms_per_px: f64,
    phase: dawsu_application::PointerPhase,
    tool: dawsu_editor::tools::ToolKind,
    right: bool,
) -> f64 {
    use dawsu_application::PointerPhase;
    use dawsu_editor::tools::ToolKind;
    let snaps = match phase {
        PointerPhase::Down => right || matches!(tool, ToolKind::Select | ToolKind::Erase | ToolKind::Mute | ToolKind::Ramp),
        PointerPhase::Move => right || matches!(tool, ToolKind::Erase | ToolKind::Mute),
        _ => false,
    };
    if !snaps || scope.is_empty() {
        return ms;
    }
    nearest_hit_ms(lanes, ms, scope, crate::timeline_paint::hit_reach_ms(ms_per_px)).unwrap_or(ms)
}

/// One bar of the volume panel: the moment's time, the volume it shows, whether a shown hit there
/// is selected, and the other shown hits' volumes that differ from it.
#[derive(Clone, Debug, PartialEq)]
pub struct VolumeBar {
    pub ms: f64,
    pub volume: i32,
    pub selected: bool,
    pub others: Vec<i32>,
    pub color: Option<[u8; 3]>,
}

/// The volume panel's bars as Tauri shows them (`visibleVolumeLanes` and `paint`): the lanes with a
/// selected hit, else the active lane; at each moment the active lane's hit (else the first shown)
/// gives the bar.
pub fn volume_bars(lanes: &Lanes, active: usize) -> Vec<VolumeBar> {
    let any_selected = lanes.rows.iter().any(|r| r.selected.contains(&true));
    let mut hits = Vec::new();
    for row in lanes.rows.iter().filter(|r| shows_volume(r, any_selected, active)) {
        let primary = row.members.contains(&active);
        let row_rgb = row.colour.as_deref().and_then(crate::event_color::parse_hex_rgb);
        for (i, &ms) in row.hits_ms.iter().enumerate() {
            let color = row.hit_colors.get(i).copied().flatten().or(row_rgb);
            hits.push((ms, primary, row.gains.get(i).copied().unwrap_or(100), row.selected.get(i).copied().unwrap_or(false), color));
        }
    }
    // The active lane's hit first at each time; a stable sort keeps the rows' order otherwise.
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    let mut bars: Vec<VolumeBar> = Vec::new();
    for (ms, _, volume, selected, color) in hits {
        match bars.last_mut() {
            Some(bar) if bar.ms == ms => {
                bar.selected |= selected;
                if volume != bar.volume && !bar.others.contains(&volume) {
                    bar.others.push(volume);
                }
            }
            _ => bars.push(VolumeBar { ms, volume, selected, others: Vec::new(), color }),
        }
    }
    bars
}

/// Keysounds mode: the roll takes the lanes' place (its state, Snap and the Draw tool's key).
pub struct Keys<'a> {
    pub roll: &'a mut crate::roll::Roll,
    pub snap: &'a crate::keysounds::SnapScene,
    pub draw_key: Option<&'a str>,
}

/// What a click on the timeline asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Seek(f64),
    /// A gesture on the ruler's cycle strip, committed on release (raw press and release times).
    Ruler {
        gesture: dawsu_application::presentation::RulerGesture,
        from: f64,
        to: f64,
        bypass: bool,
    },
    /// Primary or secondary pointer pressed inside the timeline canvas (suspends `FollowMode` while playing).
    TimelineInteract,
    /// The wheel stepped the snap to 1/x.
    Snap(u32),
    /// The wheel ran an editor command (seekBack, seekForward and their Far forms).
    Command(&'static str),
    /// Mute or solo a row's lanes together (the first is the lane clicked).
    Mute(Vec<String>),
    Solo(Vec<String>),
    /// A click on a drum with no lane: Drum Map Setup, at that drum's row.
    DrumSetup(Option<usize>),
    /// The lane column's last row: Add lane.
    AddLane,
    /// 'Show N default lanes' above it.
    ShowDefaultLanes,
    /// The time-zoom strip's Fit: the whole difficulty across the timeline.
    Fit,
    /// A menu toggle flipped from the timeline (the song row's M: `muteSong`).
    Toggle(&'static str),
    /// The song row's S button: solo the song.
    SongSolo(bool),
    /// The song row's stem control: toggle/set drum stem monitoring, open AI separation, or attach a file.
    Stem(crate::timeline_ux::StemAction),
    /// The bottom panel's curve shape for the Ramp tool and Shift+drag.
    RampShape(dawsu_editor::volume_ramp::RampShape),
    /// Toggle between Per-note bars (`false`) and continuous Volume Line (`true`) in the bottom panel.
    SetVolumeLaneLineMode(bool),
    /// Commit a continuous Volume Line envelope edit across the open difficulty's moments.
    ApplyVolumeLine(dawsu_application::VolumeEnvelope),
    /// A sample-set folder's fold button.
    ToggleFolder(String),
    /// Alt-click on a sample-set folder header to tint it.
    FolderColor {
        group: String,
        at: Pos2,
    },
    /// Right-click on a sample-set folder header to open its context menu.
    FolderMenu {
        group: String,
        at: Pos2,
    },
    /// Right-click on a slider span in the Song objects bar to edit its body/whistle/tick sounds.
    OpenSliderBodyPopover {
        object: usize,
        at: Pos2,
    },
    /// Left-click on a circle, slider, or spinner in the Song objects bar to select it (`Shift` multi-select).
    SelectSongObject {
        object: usize,
        shift: bool,
    },
    /// Expand or collapse the `SliderSamples` drawer below `Song · objects`.
    ToggleSliderSamplesDrawer,
    /// Toggle/cycle a slider's `sliderslide` bar (`Alt+Click` Draw / `Double-click` Select).
    ToggleSliderSlideLane {
        body_index: usize,
        set: dawsu_foundation::SampleSet,
    },
    /// Toggle a slider's `sliderwhistle` bar (`Alt+Click` Draw / `Double-click` Select).
    ToggleSliderWhistleLane {
        body_index: usize,
        set: dawsu_foundation::SampleSet,
    },
    SetSliderSlideBatch {
        bodies: Vec<usize>,
        set: dawsu_foundation::SampleSet,
    },
    SetSliderWhistleBatch {
        bodies: Vec<usize>,
        whistle: bool,
        set: Option<dawsu_foundation::SampleSet>,
    },
    /// A Browser sample let go on a lane row (its scene row).
    DropSample {
        row: usize,
        drag: crate::browser::SampleDrag,
    },
    /// A Browser library sample let go on empty timeline lane space to add as a new lane.
    DropNewLaneSample {
        drag: crate::browser::SampleDrag,
    },
    /// Multiple selected Browser samples dropped onto a lane or empty timeline space.
    DropSamples {
        replace_row: Option<usize>,
        drags: Vec<crate::browser::SampleDrag>,
    },
    /// Vertical drag-to-reorder on lane headers committed on release.
    ReorderLanes {
        moving_keys: Vec<String>,
        target_key: String,
        after: bool,
    },
    /// A press, move or release on the lanes, for the editor's tools (`Application::pointer_in_view`):
    /// the time and scene row under the pointer (-1 off the lanes), and the rows on screen in order.
    /// `volume_lanes` are the rows the volume panel shows, which a stroke's volume edits keep to.
    Pointer {
        phase: dawsu_application::PointerPhase,
        ms: f64,
        row: i32,
        x: f64,
        y: f64,
        right: bool,
        clicks: u32,
        visible_rows: Vec<usize>,
        value: Option<f64>,
        volume_lanes: Vec<usize>,
    },
    /// A click or drag in the volume lane: the moment at `ms` takes `value` on the shown `lanes`
    /// (the Tauri MomentVolume with its `volume_lanes`).
    MomentVolume {
        ms: f64,
        value: i32,
        lanes: Vec<usize>,
    },
    /// A click on a lane's number strip or name: Click / Ctrl / Shift pick lanes (P2-04) and the
    /// clicked lane becomes active. `members` are the row's scene rows, `shown` every shown lane.
    SelectLane {
        members: Vec<usize>,
        click: dawsu_application::lane_selection::LaneClick,
        shown: Vec<usize>,
    },
    /// M (`mute`) or S on a one-lane header: the lane selection when the lane is in it (P2-04).
    HeaderMix {
        row: usize,
        mute: bool,
    },
    /// M/S on a folded row of several lanes (`keys`): also the lane selection when the row is in it.
    RowMix {
        keys: Vec<String>,
        mute: bool,
    },
    /// A double-click on a lane header: play the lane's sample (its scene row).
    AuditionLane(usize),
    /// The bottom panel's Mixer tab was picked.
    OpenMixer,
    /// The bottom panel's Volume / Velocity tab was picked.
    CloseMixer,
    /// Something for the keysound roll to do (Keysounds mode).
    Keys(crate::roll::Ask),
    /// The VST tag on a lane's header: route the lane through the drum VST3 instrument, or bypass it.
    ToggleVst(usize),
    /// The wheel set the lanes' height.
    RowHeight(f32),
    /// Ctrl+Alt+wheel or the Song row control set the waveform height (0.25x-8x).
    WaveGain(f32),
    /// The Song bar splitter committed a new Song row height (`44..=220 px`).
    SongHeight(f32),
    /// Session-only Reference Guide difficulty choice.
    SetGuideDifficulty(dawsu_application::guide::GuideChoice),
    /// + on a lane's header: a new numbered layer of that lane's sample.
    AddLayer(usize),
    /// − on a lane's header: the lane and its hits go, in one undo step (by its source key).
    RemoveLane(String),
    /// − on a selected lane's header with more lanes selected: ask, then remove them all in one step.
    RemoveSelectedLanes,
    /// A folder header dragged to a new place: the whole new folder order (P2-04 S5).
    ReorderFolders(Vec<String>),
    /// A gesture that was refused, with the reason for the status bar.
    Refused(&'static str),
    /// The fold arrow on a family's main lane.
    ToggleFamily(String),
    /// Ctrl+wheel on a lane's header: the lane (by its layout key) takes this colour, or none.
    Colour {
        keys: Vec<String>,
        colour: Option<String>,
    },
    /// Ctrl+Alt+wheel on a sample-set folder header: cycles the folder tint, or clears it.
    SetFolderColor {
        group: String,
        colour: Option<String>,
    },
    /// Ctrl+Alt+wheel on an unassigned Drums view row: cycles its instrument colour by `step`.
    CycleDrumRowColor {
        row_index: usize,
        step: i32,
    },
    /// Alt/Opt-click on a lane's color bar or header: opens the Cubase 8x2 Track Color popover.
    OpenTrackColor {
        keys: Vec<String>,
        label: String,
        current: Option<String>,
        at: Pos2,
    },
    /// Right-click on a lane's header (index into `Lanes::rows`): its menu opens at `at`.
    LaneMenu {
        row: usize,
        at: Pos2,
    },
    /// Volume-lane smart-handle transform lifecycle (Cubase 8 vertical modes).
    VolumeTransform(crate::volume_handles::TransformAction),
    /// Volume-lane marquee box selection.
    VolumeMarquee {
        from_ms: f64,
        to_ms: f64,
        rows: Vec<usize>,
        additive: bool,
    },
}

/// The volume at `y` in the volume panel, on the scale its bars are drawn at (Tauri's pointer
/// `value`: `(height - y) / (height - 3) * 100`), from 5 to 100.
pub fn volume_at(y: f32, top: f32, height: f32) -> i32 {
    let ratio = (height - (y - top)) / (height - 3.0).max(1.0);
    ((ratio * 100.0).round() as i32).clamp(5, 100)
}

/// The song row and the overview's data, read once when a map opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub duration_ms: f64,
    /// The waveform's peaks, evenly spread over `duration_ms`.
    pub peaks: Vec<f32>,
    /// Circles and slider heads (`kind`, time), and slider bodies and spinners (start, end).
    pub objects: Vec<(&'static str, f64)>,
    /// The times Snap mode Objects snaps to (`Composer::object_times`), sorted: its lines.
    pub snap_objects: Vec<f64>,
    pub spans: Vec<(f64, f64)>,
    /// Every moment's time and volume, for the overview strip.
    pub moments: Vec<(f64, i32)>,
    /// Each object point (kind, time, object) and each object's combo number, for the hit card.
    pub points: Vec<(&'static str, f64, usize)>,
    pub combos: Vec<u32>,
    /// Each object's combo colour, and each span's kind and object (the Song row's objects).
    pub colours: Vec<egui::Color32>,
    pub gameplay_spans: Vec<(&'static str, f64, f64, usize)>,
    /// The longest span, for culling the time-sorted `gameplay_spans` (P2-05).
    pub max_span_ms: f64,
    /// Cached slider tick timestamps (ms) keyed by hit-object index (computed once in `song()`).
    pub slider_ticks: std::collections::HashMap<usize, Vec<f64>>,
}

pub fn song(app: &Application) -> Song {
    let Some(document) = app.document() else { return Song::default() };
    let overlay = dawsu_application::presentation::gameplay_overlay(document);
    let combo = dawsu_application::presentation::combo_overlay(document);
    // Sliders come before spinners in the overlay; sort by start so the row can cull (P2-05).
    let mut gameplay_spans = overlay.spans.clone();
    gameplay_spans.sort_by(|a, b| a.1.total_cmp(&b.1));
    let index_by_line: std::collections::HashMap<_, _> = document.file.hit_objects().iter().enumerate().map(|(i, o)| (o.line(), i)).collect();
    let slider_ticks = document
        .composer
        .hitsounds()
        .bodies()
        .iter()
        .filter_map(|b| Some((*index_by_line.get(&b.object().line())?, b.ticks().iter().map(|t| t.ms()).collect())))
        .collect();
    Song {
        duration_ms: app.duration_ms().max(document.duration_ms()),
        peaks: app.active_waveform().iter().map(|bin| bin.peak).collect(),
        objects: overlay.points.iter().map(|&(kind, time, _)| (kind, time)).collect(),
        snap_objects: document.composer.object_times().iter().map(|t| t.ms()).collect(),
        spans: overlay.spans.iter().map(|&(_, start, end, _)| (start, end)).collect(),
        moments: document.composer.hitsounds().moments().iter().map(|m| (m.time().ms(), m.volume())).collect(),
        points: overlay.points.clone(),
        combos: combo.objects.iter().map(|&(number, _)| number).collect(),
        colours: combo
            .objects
            .iter()
            .map(|&(_, index)| combo.colours.get(index).and_then(|c| crate::wave::hex_colour(c)).unwrap_or(crate::wave::OBJECT_WHITE))
            .collect(),
        max_span_ms: gameplay_spans.iter().map(|s| s.2 - s.1).fold(0.0, f64::max),
        gameplay_spans,
        slider_ticks,
    }
}

/// The times of the object lines, sorted: in Snap mode Objects exactly the snap targets (so every
/// line is a place an edit can land, and every such place has a line); otherwise the Song row's
/// circles and slider points (View > Object lines).
pub fn object_line_times<'a>(app: &Application, song: &'a Song) -> std::borrow::Cow<'a, [f64]> {
    if app.document().is_some_and(crate::grid::objects_mode) {
        std::borrow::Cow::Borrowed(&song.snap_objects)
    } else {
        std::borrow::Cow::Owned(song.objects.iter().map(|o| o.1).collect())
    }
}

/// The ruler's ticks in `view` over `width` px: each tick's time, and its bar number when it starts
/// a bar. Beats or bars by zoom, as the tempo map spaces them (`TempoMap::ruler_ticks`); bar numbers
/// follow the editor's time signatures (`Document::editor_bar_at`).
#[cfg(test)]
pub fn ticks(app: &Application, view: &View, width: f32) -> Vec<(f64, Option<i64>)> {
    let Some(document) = app.document() else { return Vec::new() };
    let end = view.ms_of(width);
    document
        .composer
        .tempo
        .ruler_ticks(view.start_ms.max(0.0), end, 1.0 / view.ms_per_px)
        .map(|time| {
            let (bar_beat, _) = document.editor_bar_at(time);
            (time.ms(), (bar_beat.beat == 1 && bar_beat.beat_fraction < 1e-6).then_some(bar_beat.bar))
        })
        .collect()
}

/// The song time at `x` on the overview strip, which is drawn from `left` over `width`; none left of
/// it (the header cell) or without a song.
pub fn overview_time(x: f32, left: f32, width: f32, duration_ms: f64) -> Option<f64> {
    (x >= left && width > 0.0 && duration_ms > 0.0).then(|| f64::from(((x - left) / width).clamp(0.0, 1.0)) * duration_ms)
}

/// An overview dot's colour: three volume bands, as `overviewVolumeHex` in `ui/src/editor/canvas.js`.
pub fn overview_colour(volume: i32) -> egui::Color32 {
    match volume {
        75.. => egui::Color32::from_rgb(0xff, 0x6b, 0x81),
        45.. => egui::Color32::from_rgb(0xb3, 0x88, 0xff),
        _ => egui::Color32::from_rgb(0x64, 0xb5, 0xf6),
    }
}

/// The lane header column's width: Tauri's `--lane-default-width`, 18 % of the window between
/// 170 and 250 px.
pub fn header_width(window_width: f32) -> f32 {
    (window_width * 0.18).clamp(170.0, 250.0)
}
pub(crate) const RULER_H: f32 = 40.0;
const OVERVIEW_H: f32 = 45.0;
/// How much of the view one wheel notch pans (FIX-05: 15-20%).
const PAN_PER_NOTCH: f32 = 0.175;
/// How far left of the song start the view may scroll.
pub(crate) const MIN_START_MS: f64 = -1000.0;

/// Draws the timeline into the rest of `ui`: the bar ruler, the song row (waveform and objects),
/// the lanes, and the overview strip of the whole song. The wheel follows the key preset
/// (`status::wheel_intent`); a click on the overview moves the view there. Returns the time a click on the ruler, the song row or the lanes asks
/// the playhead to move to.
#[expect(clippy::too_many_arguments, reason = "the editor's state the timeline draws, each owned elsewhere")]
pub fn show(
    ui: &mut egui::Ui,
    app: &Application,
    lanes_data: &Lanes,
    song: &Song,
    view: &mut View,
    playhead_ms: f64,
    mut keys: Option<Keys<'_>>,
    skin: &mut crate::skin::Skin,
) -> Vec<Action> {
    let p = &crate::theme::palette();
    view.mixer_rect = None;
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        let minimized = ui.ctx().input(|i| i.viewport().minimized == Some(true));
        if !minimized && !view.zero_rect_retried {
            view.zero_rect_retried = true;
            ui.ctx().request_repaint();
        }
        return Vec::new();
    }
    view.zero_rect_retried = false;
    #[expect(non_snake_case, reason = "was a constant; the column now follows the window as Tauri's does")]
    let HEADER_W = header_width(ui.ctx().content_rect().width());
    #[expect(non_snake_case, reason = "was a constant; the lanes now take the editor's lane height")]
    let ROW_H = app.row_height();
    let time_left = rect.left() + HEADER_W;
    let volume_scope = volume_rows(lanes_data, app.active_lane());
    let mut actions = Vec::new();
    let guide_h = crate::timeline_guide::height(app, keys.is_some());
    let slider_drawer_h = crate::slider_lanes::height(app, keys.is_some());
    let song_top = rect.top() + RULER_H;
    let prev_song_h = crate::timeline_ux::effective_song_height(view.song_height, rect.height(), RULER_H, slider_drawer_h + guide_h, OVERVIEW_H);
    let song_splitter_active =
        crate::timeline_ux::update_song_bar_splitter(ui, song_top, song_top + prev_song_h, rect.left(), rect.right(), view, &mut actions);
    let song_h = crate::timeline_ux::effective_song_height(view.song_height, rect.height(), RULER_H, slider_drawer_h + guide_h, OVERVIEW_H);
    // The overview row's right end holds the time-zoom strip (P2-02 S3).
    let overview =
        Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - OVERVIEW_H), Pos2::new(rect.right() - crate::zoom_sliders::STRIP_W, rect.bottom()));
    let max_lower = (rect.height() - RULER_H - song_h - slider_drawer_h - guide_h - OVERVIEW_H - 40.0).max(0.0);
    let lower_h = if !app.preferences().show_controller { 0.0 } else { view.sizes.lower_height(view.mixer, rect.height()).min(max_lower) };
    let volume_lane = Rect::from_min_max(Pos2::new(rect.left() + HEADER_W, overview.top() - lower_h), Pos2::new(rect.right(), overview.top()));
    let lower_grip = crate::panel_sizes::lower_grip(ui, app, view, rect, volume_lane.top(), lower_h);
    let main = Rect::from_min_max(rect.min, Pos2::new(rect.right(), volume_lane.top()));
    let song_row = Rect::from_min_max(Pos2::new(time_left, song_top), Pos2::new(main.right(), song_top + song_h));
    let slider_drawer_rect = Rect::from_min_max(Pos2::new(rect.left(), song_row.bottom()), Pos2::new(main.right(), song_row.bottom() + slider_drawer_h));
    let lanes = Rect::from_min_max(Pos2::new(time_left, slider_drawer_rect.bottom() + guide_h), main.max);
    crate::tour_targets::record_timeline(ui.ctx(), rect, time_left, song_top, song_row, slider_drawer_rect, lanes, volume_lane, overview);
    let width = main.right() - time_left;
    let zoom_cap = View::zoom_out_cap(song.duration_ms, width);
    if let Some(g) = crate::timeline_paint::take_wave_gain_wheel(ui, song_row, app.wave_gain()) {
        actions.push(Action::WaveGain(g));
    }

    // Ctrl+Alt+wheel over the lane headers cycles that lane's colour (down: the next swatch); Ctrl
    // alone no longer does, as Ctrl+wheel zooms over the timeline (UX review L9).
    let mut header_wheel = None;
    // The timeline takes the wheel anywhere over its rect, also over its own child widgets (the
    // lane scroll bar, volume handles) that would otherwise un-hover `response` (FIX-05).
    let over_timeline = ui.rect_contains_pointer(rect);
    if over_timeline {
        let hover = ui.input(|i| i.pointer.hover_pos());
        let on_mixer = view.mixer && hover.is_some_and(|p| volume_lane.contains(p));
        // One wheel notch is one step: read the raw wheel events, not the (possibly smoothed) zoom.
        let notch = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::MouseWheel { delta, modifiers, .. } if (modifiers.ctrl || modifiers.command) && delta.y != 0.0 => Some(delta.y),
                _ => None,
            })
        });
        if on_mixer {
            // The docked Mixer owns wheel gestures over its canvas (horizontal scroll, fader fine step).
        } else if hover.is_some_and(|p| p.x < time_left) {
            let alt_step = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::MouseWheel { delta, modifiers, .. } => header_layout::header_wheel_step(*modifiers, delta.y),
                    _ => None,
                })
            });
            header_wheel = hover.filter(|p| p.y >= lanes.top() && p.y < lanes.bottom()).zip(alt_step).map(|(p, step)| (p.y, step));
            // A plain wheel over the lane names scrolls the rows, as over the lanes (Tauri's column scrolls).
            if notch.is_none() && keys.is_none() {
                let dy: f32 = ui.input(|i| {
                    i.events
                        .iter()
                        .filter_map(|e| match e {
                            egui::Event::MouseWheel { unit, delta, modifiers, .. } if !(modifiers.ctrl || modifiers.command) => {
                                Some(delta.y * if matches!(unit, egui::MouseWheelUnit::Line) { 40.0 } else { 1.0 })
                            }
                            _ => None,
                        })
                        .sum()
                });
                view.row_scroll -= dy;
            }
        } else if keys.as_ref().is_some_and(|k| k.roll.wants_wheel()) || view.vol_handles.is_active() || view.volume_line.is_dragging() {
            // A velocity ramp or volume smart-handle drag is active: leave the wheel alone (M5).
        } else {
            // The preset's wheel gestures (Tauri `wheelIntent`): DAW zooms with Ctrl, steps the
            // snap with Alt and pans with Shift; osu! seeks with the plain wheel, zooms with Alt and
            // steps the snap with Ctrl.
            // Panning takes its own step: a wheel notch (a line) pans 17.5% of the view, as DAWs page
            // by a share of the view; trackpad points pan 1:1.
            let wheel = ui.input(|i| {
                i.events.iter().fold((0.0f32, 0.0f32, egui::Vec2::ZERO, egui::Modifiers::NONE), |(dx, dy, pan_px, m), e| match e {
                    egui::Event::MouseWheel { unit, delta, modifiers, .. } => {
                        let (per, pan_per) = match unit {
                            egui::MouseWheelUnit::Point => (1.0, 1.0),
                            egui::MouseWheelUnit::Line => (40.0, width * PAN_PER_NOTCH),
                            egui::MouseWheelUnit::Page => (width, width),
                        };
                        (dx + delta.x * per, dy + delta.y * per, pan_px + *delta * pan_per, *modifiers)
                    }
                    _ => (dx, dy, pan_px, m),
                })
            });
            let (dx, dy, pan_px, mods) = wheel;
            let ctrl = mods.ctrl || mods.command;
            // Over the keysound roll the plain wheel and Ctrl+Shift+wheel are the roll's.
            let roll_owns = keys.is_some() && ((!ctrl && !mods.shift && !mods.alt) || (ctrl && mods.shift));
            if (dx != 0.0 || dy != 0.0) && !roll_owns {
                let osu = app.preferences().key_preset == "osu!" || app.live_sync_osu_scroll_active();
                // A trackpad swipe is never purely horizontal: its dominant axis decides.
                let horizontal = dx.abs() > dy.abs();
                let [rows, snap, zoom_time, pan, seek] = crate::status::wheel_intent(osu, ctrl, mods.shift, mods.alt, horizontal, true);
                // egui's wheel is positive turning up, the browser's deltaY negative.
                let up = dy > 0.0;
                if rows {
                    // Lane height, a step of 1.15 per notch (Tauri `flushWheel` rows).
                    actions.push(Action::RowHeight(crate::popovers::step_lane_height(app.row_height(), if up { 1.15 } else { 1.0 / 1.15 })));
                } else if snap {
                    // Like osu!lazer: step through the snap's group, up finer, stopping at either end.
                    // Snap mode Objects has no divisor to step: the wheel leaves it as it is.
                    if let Some(document) = app.document().filter(|d| !crate::grid::objects_mode(d)) {
                        let (beats, divisor) = (document.composer.spacing.beats(), document.composer.spacing.divisions());
                        let group = crate::snap::next_group(view.snap_group, beats, divisor);
                        view.snap_group = Some(group);
                        if let Some(next) = crate::snap::step_in_group(group, beats, divisor, up) {
                            actions.push(Action::Snap(next));
                        }
                    }
                } else if zoom_time {
                    let x = ui.input(|i| i.pointer.hover_pos()).map_or(0.0, |p| p.x - time_left);
                    crate::follow_ui::zoom_timeline(view, x, width, playhead_ms, (-f64::from(dy) * 0.0075).exp(), zoom_cap);
                } else if pan {
                    view.start_ms -= f64::from(if horizontal { pan_px.x } else { pan_px.y }) * view.ms_per_px;
                } else if seek {
                    actions.push(Action::Command(match (up, mods.shift) {
                        (true, false) => "seekBack",
                        (true, true) => "seekBackFar",
                        (false, false) => "seekForward",
                        (false, true) => "seekForwardFar",
                    }));
                } else if keys.is_none() && !horizontal {
                    // No gesture of the preset's: the wheel scrolls the lanes (the DAW preset's plain wheel).
                    view.row_scroll -= dy;
                }
            }
        }
    }
    // A middle-button drag that starts over the time area pans the view (time and lanes).
    let (middle_pressed, middle_down, press_at, delta) =
        ui.input(|i| (i.pointer.button_pressed(egui::PointerButton::Middle), i.pointer.middle_down(), i.pointer.press_origin(), i.pointer.delta()));
    if middle_pressed && over_timeline && press_at.is_some_and(|p| p.x >= time_left && main.contains(p)) {
        view.middle_panning = true;
    }
    if !middle_down {
        view.middle_panning = false;
    } else if view.middle_panning && delta != egui::Vec2::ZERO {
        view.start_ms -= f64::from(delta.x) * view.ms_per_px;
        view.row_scroll -= delta.y;
    }
    crate::follow_ui::detect_timeline_canvas_press(ui, response.hovered(), rect, time_left, &mut actions);
    let roll_dragging = keys.as_ref().is_some_and(|k| k.roll.has_active_stroke());
    let over_slider_drawer = !view.ruler_scrubbing
        && slider_drawer_h > 0.5
        && ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).is_some_and(|p| slider_drawer_rect.contains(p));
    let wave_controls = view.show_waveform && !app.active_waveform().is_empty();
    let over_wave_control = !view.ruler_scrubbing && wave_controls && crate::timeline_paint::over_wave_gain_control(ui, song_row);
    let allow_song_click = !song_splitter_active && !view.ruler_scrubbing && !view.pressing && !app.is_busy() && !over_wave_control;
    crate::song_objects_ui::sync_selected_song_points(view, app);
    let song_obj_clicked =
        keys.is_none() && crate::song_objects_ui::hit_test_song_object_click(ui, song_row, time_left, main.right(), view, song, allow_song_click, &mut actions);
    let ruler_blocked = song_splitter_active
        || over_slider_drawer
        || over_wave_control
        || song_obj_clicked
        || view.pressing
        || view.vol_handles.is_active()
        || view.volume_line.is_dragging()
        || roll_dragging;
    crate::cycle_ruler::update_cycle_band(ui, app, view, response.hovered(), ruler_blocked, time_left, main.right(), main.top(), &mut actions);
    crate::follow_ui::update_ruler_scrub(
        ui,
        app,
        view,
        response.hovered(),
        ruler_blocked,
        time_left,
        main.right(),
        main.top(),
        song_row.bottom(),
        &mut actions,
    );
    // A middle-drag pan that crosses the overview keeps panning rather than re-centring the view.
    if !song_splitter_active
        && !view.ruler_scrubbing
        && !view.pressing
        && !view.vol_handles.is_active()
        && !roll_dragging
        && !view.middle_panning
        && let Some(pos) = response.interact_pointer_pos().filter(|_| response.clicked() || response.dragged())
        && overview.contains(pos)
        && let Some(at) = overview_time(pos.x, time_left, overview.right() - 8.0 - time_left, song.duration_ms)
    {
        view.start_ms = at - f64::from(width) * view.ms_per_px / 2.0;
    }

    // The lanes scroll when they are taller than their space; rows are laid out from `rows_top`.
    // The rows, then the Add lane row.
    let max_scroll = ((lanes_data.header.len() + 1 + usize::from(lanes_data.hidden_skin > 0)) as f32 * ROW_H - lanes.height()).max(0.0);
    view.row_scroll = view.row_scroll.clamp(0.0, max_scroll);
    let rows_top = lanes.top() - view.row_scroll;
    // The rows in view: the first and last slot. A row partly scrolled off is drawn, clipped to the
    // lanes, and takes clicks and hover on its visible part (lanes scroll pixel by pixel, as in a DAW).
    let first_slot = (view.row_scroll / ROW_H).floor().max(0.0) as usize;
    let last_slot = (((lanes.bottom() - rows_top) / ROW_H).ceil() as usize).saturating_sub(1);
    // The scroll bar at the lanes' right edge (drag its thumb).
    // It shrinks to leave the scroll bar 28 px on short lanes, and hides below 32 px.
    let slider_h = crate::zoom_sliders::LANE_SLIDER.y.min(lanes.height() - 28.0);
    let lane_slider = (keys.is_none() && slider_h >= 32.0)
        .then(|| Rect::from_min_max(Pos2::new(main.right() - crate::zoom_sliders::LANE_SLIDER.x, lanes.bottom() - slider_h), lanes.right_bottom()));
    let bar_bottom = lane_slider.map_or(lanes.bottom(), |r| (r.top() - 2.0).max(lanes.top()));
    let scrollbar = Rect::from_min_max(Pos2::new(main.right() - 8.0, lanes.top()), Pos2::new(main.right(), bar_bottom));
    let mut thumb = None;
    if max_scroll > 0.0 && keys.is_none() {
        let thumb_h = (scrollbar.height() * lanes.height() / (lanes.height() + max_scroll)).max(24.0).min(scrollbar.height());
        let travel = (scrollbar.height() - thumb_h).max(1.0);
        let bar = ui.interact(scrollbar, ui.scope_id().with("lane-scroll"), Sense::drag());
        if bar.dragged() {
            view.row_scroll = (view.row_scroll + bar.drag_delta().y * max_scroll / travel).clamp(0.0, max_scroll);
        }
        let thumb_top = lanes.top() + view.row_scroll / max_scroll * travel;
        // Painted after the rows, which would cover it.
        thumb = Some((
            Rect::from_min_max(Pos2::new(scrollbar.left() + 2.0, thumb_top), Pos2::new(scrollbar.right() - 1.0, thumb_top + thumb_h)),
            if bar.hovered() || bar.dragged() { p.text } else { p.muted },
        ));
    }

    // Populate volume bar cache before pointer handling so smart handles can hit-test (C4).
    let (vtok, vlane) = (app.view_state_token().without_transport(), app.active_lane());
    let show_merges = app.preferences().show_set_merges;
    if keys.is_none() && !view.cache.set_merges.as_ref().is_some_and(|(t, s, _)| *t == vtok && *s == show_merges) {
        view.cache.set_merges = Some((vtok, show_merges, crate::timeline_merges::SetMergeOverlay::build(app)));
    }
    if keys.is_none() && !view.cache.volume_bars.as_ref().is_some_and(|(t, a, _)| *t == vtok && *a == vlane) {
        view.cache.volume_bars = Some((vtok, vlane, volume_bars(lanes_data, vlane)));
    }
    let line_mode = !view.mixer && keys.is_none() && app.preferences().volume_lane_line_mode;
    let vol_handle_bars = if keys.is_none() && !line_mode {
        crate::volume_handles::from_timeline_bars(&view.cache.volume_bars.as_ref().expect("populated above").2)
    } else {
        Vec::new()
    };
    let was_pressing = view.pressing;
    // The lanes: presses, moves and releases go to the editor's tools as the Tauri canvas sends them.
    if keys.is_none() {
        let visible_rows: Vec<usize> = lanes_data
            .header
            .iter()
            .filter_map(|h| match h {
                HeaderRow::Lane(i) => Some(lanes_data.rows[*i].scene_row),
                _ => None,
            })
            .collect();
        // The lane at `y`, as the Tauri pointer finds it: `clamp` keeps a drag on the first or last row
        // when it leaves the lanes; a folder row has no lane.
        let lane_at = |y: f32, clamp: bool| -> Option<i32> {
            let slot = ((y - rows_top) / ROW_H).floor();
            let last = lanes_data.header.len().checked_sub(1)?.min(last_slot);
            let slot = if clamp {
                (slot.max(0.0) as usize).clamp(first_slot.min(last), last)
            } else if slot < first_slot as f32 || slot as usize > last {
                return None;
            } else {
                slot as usize
            };
            match lanes_data.header.get(slot) {
                Some(HeaderRow::Lane(i)) => Some(lanes_data.rows[*i].scene_row as i32),
                _ => None,
            }
        };
        let (pos, pressed_left, pressed_right, released_left, released_right, any_down) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.secondary_pressed(),
                i.pointer.primary_released(),
                i.pointer.secondary_released(),
                i.pointer.any_down(),
            )
        });
        let prev_pointer = view.last_pointer;
        let moved = pos.is_some() && pos != view.last_pointer;
        if pos.is_some() {
            view.last_pointer = pos;
        }
        if view.pressing && !any_down && pos.is_none() {
            // Mouse released outside the OS window: close the active stroke using the last pointer position.
            let fallback = prev_pointer.unwrap_or_else(|| lanes.center());
            let ms = view.ms_of(fallback.x - time_left).max(0.0);
            let in_vol = view.volume_stroke;
            let row = if in_vol { -1 } else { view.last_row.unwrap_or(-1) };
            let right = view.press_right;
            view.pressing = false;
            view.volume_stroke = false;
            view.press_right = false;
            view.press_at = None;
            actions.push(Action::Pointer {
                phase: dawsu_application::PointerPhase::Up,
                ms,
                row,
                x: f64::from(fallback.x - time_left),
                y: f64::from(fallback.y - rows_top),
                right,
                clicks: 1,
                visible_rows: visible_rows.clone(),
                value: (in_vol || volume_lane.contains(fallback)).then(|| f64::from(volume_at(fallback.y, volume_lane.top(), volume_lane.height()))),
                volume_lanes: volume_scope.clone(),
            });
        }
        if let Some(pos) = pos {
            let ms = view.ms_of(pos.x - time_left).max(0.0);
            // A press starts a new gesture; its row is the last lane it passed over (-1 until one).
            if !view.pressing && (pressed_left || pressed_right) {
                view.last_row = None;
                view.press_right = pressed_right;
            }
            if let Some(row) = lane_at(pos.y, true) {
                view.last_row = Some(row);
            }
            let row = view.last_row.unwrap_or(-1);
            let right = view.press_right;
            let released = if right { released_right } else { released_left };
            // The lane right under the pointer (not clamped), and its rows: a drum row's lanes too.
            let scope: Vec<usize> = lane_at(pos.y, false)
                .and_then(|r| lanes_data.rows.iter().find(|row| row.scene_row as i32 == r))
                .map(|row| row.members.clone())
                .unwrap_or_default();
            // Alt draws (Tauri: `event.altKey ? "Draw"`).
            let tool = crate::timeline_ux::effective_tool(app.tool(), ui.input(|i| i.modifiers.alt));
            let (ms_per_px, at, in_vol_stroke) = (view.ms_per_px, ms, view.volume_stroke);
            let pointer = |phase, clicks, right| Action::Pointer {
                phase,
                ms: if in_vol_stroke { at } else { grid_hit_ms(lanes_data, at, &scope, ms_per_px, phase, tool, right) },
                row: if in_vol_stroke { -1 } else { row },
                x: f64::from(pos.x - time_left),
                y: f64::from(pos.y - rows_top),
                right,
                clicks,
                visible_rows: visible_rows.clone(),
                value: (in_vol_stroke || volume_lane.contains(pos)).then(|| f64::from(volume_at(pos.y, volume_lane.top(), volume_lane.height()))),
                volume_lanes: volume_scope.clone(),
            };
            // Select and Range can start a box anywhere on the lanes; the other tools need a lane.
            let boxes = !pressed_right && matches!(app.tool(), dawsu_editor::tools::ToolKind::Select | dawsu_editor::tools::ToolKind::Range);
            let draw_tool = app.tool() == dawsu_editor::tools::ToolKind::Draw;
            let ramp = app.tool() == dawsu_editor::tools::ToolKind::Ramp || ui.input(|i| i.modifiers.shift);
            let vh_suppressed = ramp || draw_tool;
            let vol_owned = !view.mixer
                && !line_mode
                && !view.ruler_scrubbing
                && !view.pressing
                && view.vol_handles.owns_pointer(
                    volume_lane,
                    &vol_handle_bars,
                    |t| time_left + view.x_of(t),
                    pos,
                    ui.input(|i| i.modifiers),
                    vh_suppressed,
                    pressed_left,
                    10.0,
                );
            let on_lanes = !song_splitter_active
                && !lower_grip
                && !view.ruler_scrubbing
                && !view.volume_line.is_dragging()
                && !vol_owned
                && lanes.contains(pos)
                && !(max_scroll > 0.0 && scrollbar.contains(pos))
                && !lane_slider.is_some_and(|r| r.contains(pos))
                && response.hovered()
                && (boxes || lane_at(pos.y, false).is_some());
            let vol_hover = response.hovered()
                || ((vh_suppressed || ui.input(|i| i.modifiers.ctrl || i.modifiers.command))
                    && !egui::Popup::is_any_open(ui.ctx())
                    && ui.ctx().layer_id_at(pos).is_none_or(|l| l.order == egui::Order::Background)
                    && view.vol_handles.contains_handle(pos));
            let on_volume = !view.mixer && !line_mode && !lower_grip && !view.ruler_scrubbing && !vol_owned && volume_lane.contains(pos) && vol_hover;
            let value = volume_at(pos.y, volume_lane.top(), volume_lane.height());
            let pressed_at = if on_volume_press(pressed_left || pressed_right, ui.input(|i| i.modifiers.alt)) {
                nearest_hit_ms(lanes_data, ms, &volume_scope, crate::timeline_paint::hit_reach_ms(view.ms_per_px)).unwrap_or(ms)
            } else {
                ms
            };
            if !view.pressing && on_volume && (pressed_left || (ramp && pressed_right)) {
                let vol_action = |phase| {
                    let mut act = pointer(phase, 1, right);
                    if let Action::Pointer { value: v, row, ms: at, .. } = &mut act {
                        (*v, *row) = (Some(f64::from(value)), -1);
                        if ramp {
                            *at = pressed_at;
                        }
                    }
                    act
                };
                (view.pressing, view.volume_stroke) = (!released, !released);
                if released {
                    view.press_right = false;
                }
                actions.push(vol_action(dawsu_application::PointerPhase::Down));
                if released {
                    actions.push(vol_action(dawsu_application::PointerPhase::Up));
                }
            } else if view.pressing && view.volume_stroke && !right && pressed_right {
                (view.pressing, view.volume_stroke, view.press_right) = (false, false, false);
                actions.push(pointer(dawsu_application::PointerPhase::Cancel, 1, false));
            } else if !view.pressing && (pressed_left || pressed_right) && on_lanes {
                let now_s = ui.input(|i| i.time);
                let on_lane_row = lane_at(pos.y, false).is_some();
                let clicks = if !right && on_lane_row && view.last_lane_click.is_some_and(|(t, p)| now_s - t <= 0.45 && p.distance(pos) <= 6.0) {
                    view.last_lane_click = None;
                    2
                } else {
                    view.last_lane_click = (!right && on_lane_row).then_some((now_s, pos));
                    1
                };
                view.pressing = true;
                view.press_at = Some((ms, pos.y));
                actions.push(pointer(dawsu_application::PointerPhase::Down, clicks, right));
                // A click whose press and release land in one frame (a quick tap) still ends its stroke;
                // otherwise the editor waits for an Up that never comes and ignores the next press.
                if released {
                    view.pressing = false;
                    view.press_right = false;
                    view.press_at = None;
                    actions.push(pointer(dawsu_application::PointerPhase::Up, clicks, right));
                }
            } else if view.pressing && (released || !any_down) {
                let up = pointer(dawsu_application::PointerPhase::Up, 1, right);
                view.pressing = false;
                view.volume_stroke = false;
                view.press_right = false;
                view.press_at = None;
                actions.push(up);
            } else if view.pressing && moved {
                actions.push(pointer(dawsu_application::PointerPhase::Move, 1, right));
            }
        }
    }
    // Record lane drop geometry and handle Browser SampleDrag, OS audio hover, and lane drag-reorder.
    view.drop_geom = crate::timeline_dnd::LaneDropGeometry {
        timeline: rect,
        outer: Rect::from_min_max(Pos2::new(rect.left(), lanes.top()), main.max),
        time_left,
        rows_top,
        row_h: ROW_H,
        first_slot,
        last_slot,
    };
    let picked_rows = crate::lane_select::selected_rows(app);
    if keys.is_none() {
        let merge_overlay = view.cache.set_merges.as_ref().filter(|(_, on, _)| *on).map(|c| &c.2);
        crate::timeline_dnd::handle_browser_sample_drop(ui, &view.drop_geom, lanes_data, &mut actions);
        crate::timeline_dnd::paint_os_audio_hover(ui, &view.drop_geom, lanes_data, app.drum_row_groups().is_some());
        crate::timeline_dnd::handle_lane_reorder(
            ui,
            &view.drop_geom,
            lanes_data,
            &mut view.lane_reorder,
            !song_splitter_active && !app.is_busy() && !view.pressing,
            app.drum_row_groups().is_some(),
            &picked_rows,
            merge_overlay,
            &mut actions,
        );
        let folders_on = !song_splitter_active && !app.is_busy() && app.drum_row_groups().is_none() && !view.pressing && view.lane_reorder.is_none();
        crate::folder_dnd::handle_folder_reorder(ui, &view.drop_geom, lanes_data, &mut view.folder_drag, folders_on, &mut actions);
    } else {
        view.lane_reorder = None;
        view.folder_drag = None;
    }
    view.clamp_start(song.duration_ms, width);

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.canvas);
    painter.rect_filled(Rect::from_min_max(main.min, Pos2::new(time_left, main.bottom())), 0.0, p.panel);
    // Timeline bands themed from `theme::palette()`.
    let ruler_band = Rect::from_min_max(Pos2::new(time_left, main.top()), Pos2::new(main.right(), main.top() + RULER_H));
    painter.rect_filled(ruler_band, 0.0, p.ruler);
    painter.rect_filled(song_row, 0.0, crate::timeline_ux::blend(p.canvas, p.teal, 0.08));
    let pre_drawer_actions = actions.len();
    crate::slider_lanes::show(ui, &painter, app, view, slider_drawer_rect, time_left, &mut actions);
    if song_splitter_active {
        actions.truncate(pre_drawer_actions);
    }
    // Rows across the timeline: active lane, striped canvas/alternate_row, folder group, border divider.
    if keys.is_none() {
        let rows_painter = painter.with_clip_rect(lanes);
        rows_painter.rect_filled(lanes, 0.0, p.grid_bg);
        let active = app.active_lane();
        for (i, header_row) in lanes_data.header.iter().enumerate() {
            let top = rows_top + i as f32 * ROW_H;
            if top + ROW_H < lanes.top() || top > lanes.bottom() {
                continue;
            }
            let fill = match header_row {
                HeaderRow::Folder { .. } => p.group,
                HeaderRow::Lane(lane) if lanes_data.rows[*lane].members.contains(&active) || lanes_data.rows[*lane].selected.iter().any(|&s| s) => p.active_row,
                _ if i % 2 == 1 => p.alternate_row,
                _ => p.grid_bg,
            };
            rows_painter.rect_filled(Rect::from_min_max(Pos2::new(time_left, top), Pos2::new(main.right(), top + ROW_H)), 0.0, fill);
            rows_painter.hline(time_left..=main.right(), top + ROW_H - 0.5, Stroke::new(1.0, p.border));
        }
    }
    // The timing grid over the lanes and ruler, driven by the active colour scheme's grid tokens.
    let grid_marks = if let Some(spec) = app.document().map(crate::grid::Spec::of) {
        let (start, end, zoom) = (view.start_ms, view.ms_of(width), 1.0 / view.ms_per_px);
        let marks = crate::grid::lane_marks(&spec, start, end, zoom);
        if keys.is_none() {
            crate::grid::paint_lines(&painter, lanes, &marks, time_left, p);
        }
        crate::cycle_ruler::paint_ruler(&painter, ruler_band, &spec, start, end, zoom, time_left, p);
        marks
    } else {
        Vec::new()
    };
    crate::cycle_ruler::paint_cycle_band(ui, &painter, ruler_band, lanes, app, view, time_left, p);
    painter.hline(time_left..=main.right(), main.top() + RULER_H - 0.5, Stroke::new(1.0, p.border));
    let shown_marks =
        app.document().map_or(&[][..], |d| crate::bookmark_pins::visible(d.bookmarks(), view.ms_of(-8.0), view.ms_of(main.right() - time_left + 8.0)));
    crate::bookmark_pins::paint_pins(&painter.with_clip_rect(ruler_band), ruler_band, shown_marks, |ms| time_left + view.x_of(ms), p.accent);
    crate::bookmark_pins::hover_pin(ui, ruler_band, shown_marks, |ms| time_left + view.x_of(ms));

    // The song row: the waveform, slider bodies and spinners as bands, circles and slider heads.
    // The ruler's corner in the lane column, on the active ruler colour: the column's name and the
    // lane buttons. Its zoom and lane-height buttons moved to the corner sliders (P2-02 S3).
    let tools = Rect::from_min_max(Pos2::new(rect.left(), main.top()), Pos2::new(time_left, main.top() + RULER_H));
    corner::show(ui, &painter, tools, keys.is_none(), &mut actions);
    // The song row's header (Tauri `.song-row`), adapting cleanly from 44..=220 px.
    let song_head = Rect::from_min_max(Pos2::new(rect.left(), song_row.top()), Pos2::new(time_left, song_row.bottom() - 1.0));
    crate::timeline_ux::paint_song_header(ui, &painter, app, view, song_head, &mut actions);
    crate::timeline_guide::show(
        ui,
        &painter,
        app,
        view,
        Rect::from_min_max(Pos2::new(rect.left(), slider_drawer_rect.bottom()), Pos2::new(main.right(), lanes.top())),
        time_left,
        song_splitter_active,
        &mut actions,
    );
    // The waveform: Cubase-style min/max/RMS in drum colors, shifted by the audio offset.
    let (x_span, show) = ((time_left, width), view.show_waveform);
    let view_span = (view.start_ms, view.ms_per_px, song.duration_ms);
    crate::timeline_paint::paint_song_row_wave(&painter, song_row, x_span, view_span, show, app, &mut view.cache.wave_mipmap, p.error);
    // While the song decodes the row has no waveform yet: it says so (UX review M4).
    if app.is_song_loading() {
        let at = Rect::from_center_size(Pos2::new((time_left + song_row.right()) / 2.0, song_row.center().y), egui::vec2(200.0, 20.0));
        ui.put(at, egui::Label::new(egui::RichText::new("Loading song…").color(p.muted)).selectable(false));
    }
    // The grid over the song row, on the waveform and under the objects (Tauri's order).
    if let Some(spec) = app.document().map(crate::grid::Spec::of) {
        let row_painter = painter.with_clip_rect(song_row);
        for mark in crate::grid::lane_marks(&spec, view.start_ms, view.ms_of(width), 1.0 / view.ms_per_px) {
            let grid_col = match mark.kind {
                crate::grid::Kind::Sub(_) => p.song_grid_sub,
                crate::grid::Kind::Beat => p.song_grid_beat,
                _ => p.song_grid_bar,
            };
            row_painter.vline(time_left + mark.x.round() + 0.5, song_row.y_range(), Stroke::new(1.0, grid_col));
        }
    }
    // The objects (Tauri `drawGameplay` without a skin): slider tracks in their combo colour's shade
    // with a white edge, spinners as a white bar, then each circle and slider node in its combo
    // colour with a 2 px white ring, and the combo number on a head the next object leaves in view.
    {
        let object_y = song_row.center().y;
        let diameter = crate::timeline_ux::song_object_diameter(song_row.height());
        let obj_scale = diameter / crate::wave::OBJECT_SIZE;
        let ring_w = (2.0 * obj_scale).clamp(1.5, 3.5);
        let reach = diameter / 2.0 + ring_w * 0.5;
        let spin_half = (2.5 * obj_scale).clamp(2.0, 6.0);
        let objects_painter = painter.with_clip_rect(song_row);
        let colour_of = |object: usize| song.colours.get(object).copied().unwrap_or(crate::wave::OBJECT_WHITE);
        let reach_ms = f64::from(reach) * view.ms_per_px;
        let (view_lo, view_hi) = (view.start_ms - reach_ms, view.ms_of(main.right() - time_left) + reach_ms);
        let spans = crate::song_cull::span_range(|i| song.gameplay_spans[i].1, song.gameplay_spans.len(), song.max_span_ms, view_lo, view_hi);
        for &(kind, start, end, object) in &song.gameplay_spans[spans.clone()] {
            let (left, right) = (time_left + view.x_of(start), time_left + view.x_of(end));
            if right < time_left - reach || left > main.right() + reach {
                continue;
            }
            if kind == "slider" {
                let track = diameter * 0.66;
                let r = Rect::from_min_max(Pos2::new(left, object_y - track / 2.0), Pos2::new(right, object_y + track / 2.0));
                objects_painter.rect_filled(r, crate::theme::radius_round(r), crate::wave::track_shade(colour_of(object)));
                let inner = r.shrink(ring_w * 0.5);
                objects_painter.rect_stroke(
                    inner,
                    crate::theme::radius_round(inner),
                    Stroke::new(ring_w, egui::Color32::from_white_alpha(217)),
                    egui::StrokeKind::Middle,
                );
            } else {
                objects_painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(left.max(time_left), object_y - spin_half),
                        Pos2::new(right.min(main.right()).max(left.max(time_left) + 1.0), object_y + spin_half),
                    ),
                    0.0,
                    crate::wave::OBJECT_WHITE,
                );
            }
        }
        crate::slider_popover::paint_song_slider_ticks_and_hit_test(
            ui,
            &objects_painter,
            song_row,
            time_left,
            view,
            song,
            spans.clone(),
            object_y,
            diameter,
            !song_splitter_active && !view.ruler_scrubbing && !view.pressing && !app.is_busy(),
            &mut actions,
        );
        let (doc_gen, pts_len, pts_fp, diam_bits) =
            (app.document_generation(), song.points.len(), crate::wave::points_fingerprint(&song.points), diameter.to_bits());
        if !view.cache.node_radii.as_ref().is_some_and(|(g, l, fp, d, _)| (*g, *l, *fp, *d) == (doc_gen, pts_len, pts_fp, diam_bits)) {
            view.cache.node_radii = Some((doc_gen, pts_len, pts_fp, diam_bits, crate::wave::node_radii(&song.points, diameter)));
        }
        let radii = &view.cache.node_radii.as_ref().expect("populated above").4;
        let digit = (diameter * 0.47).round().max(8.0);
        let shown = crate::song_cull::point_range(|i| song.points[i].1, song.points.len(), view_lo, view_hi);
        for (at, &(kind, time, object)) in song.points.iter().enumerate().take(shown.end).skip(shown.start) {
            let x = time_left + view.x_of(time);
            if x < time_left - reach || x > main.right() + reach {
                continue;
            }
            // Later objects draw on top: one under 2 px from the next is hidden by it.
            let next = song.points.get(at + 1).map(|n| (time_left + view.x_of(n.1), radii[at + 1].0));
            if next.is_some_and(|(nx, _)| nx - x < 2.0) {
                continue;
            }
            let (radius, head) = radii[at];
            let number = song.combos.get(object).copied().unwrap_or(0);
            let covered = next.is_some_and(|(nx, nr)| nx - nr < x + digit / 3.0);
            let shown_combo = if head && number > 0 && !covered { number } else { 0 };
            if !skin.piece(&objects_painter, Pos2::new(x, object_y), radius, colour_of(object), 1.0, shown_combo) {
                let outline_col = crate::song_objects_ui::circle_outline_color(app, view, kind, object, time);
                objects_painter.circle(Pos2::new(x, object_y), radius, colour_of(object), Stroke::new(ring_w, outline_col));
                if shown_combo > 0 {
                    // Laid out once, painted 5 times (P2-05): the JS strokes the digits 3 px in black at
                    // 55 %; four scaled offsets stand in for it, then the white fill.
                    let galley = ui.fonts_mut(|f| f.layout_no_wrap(shown_combo.to_string(), crate::theme::semibold(digit), egui::Color32::WHITE));
                    let at = Pos2::new(x, object_y) - galley.size() / 2.0;
                    let outline = obj_scale.clamp(1.0, 2.0);
                    for (dx, dy) in [(-outline, 0.0), (outline, 0.0), (0.0, -outline), (0.0, outline)] {
                        objects_painter.galley_with_override_text_color(at + egui::vec2(dx, dy), galley.clone(), egui::Color32::from_black_alpha(140));
                    }
                    objects_painter.galley(at, galley, egui::Color32::WHITE);
                }
            }
        }
        crate::song_objects_ui::paint_selected_song_objects(
            &painter,
            &objects_painter,
            song_row,
            lanes,
            time_left,
            main.right(),
            view,
            app,
            song,
            radii,
            shown,
            spans,
        );
    }

    let reduced_motion = app.preferences().reduced_motion || ui.style().animation_time == 0.0;
    if let Some(keys) = keys.as_mut() {
        // Keysounds mode: the track list and keys, the roll and the velocity lane.
        let objects = object_line_times(app, song);
        let roll_hovered = !view.ruler_scrubbing
            && !song_splitter_active
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos())).is_some_and(|pos| {
                let in_roll = lanes.contains(pos)
                    || volume_lane.contains(pos)
                    || (pos.x >= rect.left() && pos.x < time_left && pos.y >= lanes.top() && pos.y <= lanes.bottom());
                in_roll && ui.ctx().layer_id_at(pos).is_none_or(|l| l.order == egui::Order::Background)
            });
        let frame = crate::roll::Frame {
            side: Rect::from_min_max(Pos2::new(rect.left(), lanes.top()), Pos2::new(time_left, lanes.bottom())),
            area: lanes,
            lower: if view.mixer { Rect::NOTHING } else { volume_lane },
            start_ms: view.start_ms,
            ms_per_px: view.ms_per_px,
            marks: &grid_marks,
            objects: &objects,
            snap: keys.snap,
            playhead_ms,
            playing: app.is_playing(),
            reduced_motion,
            draw_key: keys.draw_key,
            roll_tool: keys.roll.tool,
            audition: app.preferences().audition,
        };
        actions.extend(crate::roll::show(ui, keys.roll, &frame, roll_hovered).into_iter().map(Action::Keys));
    }
    // Object lines (View › Object lines, and always in Snap mode Objects): a teal line at each hit
    // object, across the lanes, as the Tauri canvas draws them; Keysounds mode has its own in the roll.
    let mut object_xs: Vec<f32> = Vec::new();
    if keys.is_none() && crate::grid::object_lines_on(app) && width > 0.0 {
        let vis_lo_ms = view.ms_of(-0.5);
        let vis_hi_ms = view.ms_of(width + 0.5);
        let times = object_line_times(app, song);
        let lo = times.partition_point(|&t| t < vis_lo_ms);
        let hi = times.partition_point(|&t| t <= vis_hi_ms).max(lo);
        for &time in &times[lo..hi] {
            let x = (time_left + view.x_of(time)).round();
            if x >= time_left && x <= main.right() && object_xs.last() != Some(&x) {
                object_xs.push(x);
            }
        }
    }
    let object_lines = |from: f32, to: f32| {
        let line = crate::grid::object_line_colour(p);
        for &x in &object_xs {
            painter.line_segment([Pos2::new(x + 0.5, from), Pos2::new(x + 0.5, to)], Stroke::new(1.0, line));
        }
    };
    // Save problems on this difficulty: subtle 9 px amber column highlight across lanes and red
    // `#e86b72` rings around hits at those times (Tauri `canvas.js`; hidden in Sound-first mode).
    let problem_times: std::collections::HashSet<i64> = if keys.is_none() && !view.sound_first {
        let current = app.document().map(|d| d.path.as_path());
        app.output_problems()
            .iter()
            .filter(|pr| pr.time.is_finite() && current.is_some_and(|path| pr.timeline.as_path() == path))
            .map(|pr| pr.time.round() as i64)
            .collect()
    } else {
        std::collections::HashSet::new()
    };
    if !problem_times.is_empty() {
        let band_fill = egui::Color32::from_rgba_unmultiplied(245, 158, 11, 31);
        let lane_painter = painter.with_clip_rect(lanes);
        for &t in &problem_times {
            let px = time_left + view.x_of(t as f64);
            if px >= time_left - 8.0 && px <= main.right() + 8.0 {
                lane_painter.rect_filled(Rect::from_min_max(Pos2::new(px - 4.5, lanes.top()), Pos2::new(px + 4.5, lanes.bottom())), 0.0, band_fill);
            }
        }
    }
    object_lines(lanes.top(), lanes.bottom());
    crate::bookmark_pins::paint_guides(&painter.with_clip_rect(lanes), lanes, shown_marks, |ms| time_left + view.x_of(ms), p.accent);
    view.header_rects.clear();
    let mut diamond_batch = crate::timeline_paint::DiamondBatch::with_capacity(256);
    let mut custom_vol_bars: Vec<(f32, f32, f32, i32)> = Vec::new();
    let mut merge_underlines: Vec<(f32, f32, f32, f32)> = Vec::new();
    let merge_overlay = view.cache.set_merges.as_ref().filter(|(_, on, _)| *on).map(|c| &c.2);
    let hit_lighting = crate::hit_paint::HitLighting { playhead_ms, playing: app.is_playing(), reduced_motion };
    // Rows partly scrolled off are drawn, clipped to the lanes (header column included), so they
    // never paint or take clicks over the song row, the ruler or the volume lane.
    let rows_clip = Rect::from_min_max(Pos2::new(rect.left(), lanes.top()), lanes.max);
    let outer_clip = ui.clip_rect();
    ui.set_clip_rect(outer_clip.intersect(rows_clip));
    let rows_painter = painter.with_clip_rect(rows_clip);
    for (i, header_row) in lanes_data.header.iter().enumerate().filter(|_| keys.is_none()) {
        let painter = rows_painter.clone();
        let top = rows_top + i as f32 * ROW_H;
        if top + ROW_H <= lanes.top() {
            continue;
        }
        if top >= lanes.bottom() {
            break;
        }
        let mid = top + ROW_H / 2.0;
        painter.line_segment([Pos2::new(rect.left(), top + ROW_H), Pos2::new(main.right(), top + ROW_H)], Stroke::new(1.0, p.grid));
        let lane_index;
        let row = match header_row {
            HeaderRow::Folder { group, count } => {
                crate::folder_dnd::paint_folder_header(ui, &painter, rect.left(), time_left, top, ROW_H, lanes_data, group, *count, &mut actions);
                crate::folder_dnd::paint_folder_timeline_lane(&painter, time_left, main.right(), top, ROW_H, lanes_data, group);
                if let Some(colour) = crate::folder_dnd::cycled_folder_color(header_wheel, top, ROW_H, lanes_data, group) {
                    actions.push(Action::SetFolderColor { group: group.clone(), colour });
                }
                continue;
            }
            HeaderRow::Divider => {
                painter.text(Pos2::new(rect.left() + 12.0, mid), Align2::LEFT_CENTER, crate::lanes::OTHER_LANES_LABEL, FontId::proportional(13.0), p.muted);
                continue;
            }
            HeaderRow::Drum { name, index } => {
                if let Some((row_index, step)) =
                    header_layout::paint_unassigned_drum_header(ui, &painter, rect.left(), time_left, top, ROW_H, i, name, *index, header_wheel, &mut actions)
                {
                    actions.push(Action::CycleDrumRowColor { row_index, step });
                }
                continue;
            }
            HeaderRow::Lane(index) => {
                lane_index = *index;
                &lanes_data.rows[*index]
            }
        };
        // The header in the lane's shades (grey until the mapper picks a colour, ADR 0068), lit when
        // active or holding selected hits, with its colour strip; drawn first, so buttons stay on top.
        let shades = crate::colour::lane_shades(row.colour.as_deref());
        let active = row.members.contains(&app.active_lane()) || row.selected.iter().any(|&s| s);
        let header_rect = Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(time_left, top + ROW_H - 1.0));
        let hovered = ui.input(|i| i.pointer.hover_pos()).is_some_and(|h| header_rect.contains(h));
        view.header_rects.push((lane_index, header_rect));
        // Right-click anywhere on the header, its buttons and name included, opens the lane menu
        // (Tauri `openLaneMenu`); not under a popup or window drawn over it.
        if !was_pressing
            && let Some(at) = ui.input(|i| i.pointer.secondary_clicked().then(|| i.pointer.interact_pos()).flatten())
            && header_rect.contains(at)
            && ui.input(|i| i.pointer.press_origin()).is_none_or(|o| header_rect.contains(o))
            && ui.ctx().layer_id_at(at).is_none_or(|layer| layer == ui.layer_id())
        {
            actions.push(Action::LaneMenu { row: lane_index, at });
        }
        painter.rect_filled(
            header_rect,
            0.0,
            crate::colour::colour32(
                if active {
                    &shades.selected
                } else if hovered {
                    &shades.hover
                } else {
                    &shades.header
                },
                255,
            ),
        );
        // A selected lane's header acts on every selected lane (P2-04 S2): colour, M/S and remove.
        let row_picked = row.members.iter().any(|m| picked_rows.contains(m));
        let colour_keys = if row_picked { crate::lane_select::picked_colour_keys(lanes_data, &picked_rows) } else { row.member_colour_keys.clone() };
        if row_picked {
            crate::lane_select::paint_selected(&painter, header_rect);
        }
        // Tauri's row start: the folder's grey spine, the lane number on the lane's strip colour, then
        // (a numbered layer aside) the tile with the lane's kind: a target for a skin sound, a file.
        let strip = crate::colour::colour32(&shades.strip, 255);
        if row.group.is_some() {
            painter.rect_filled(Rect::from_min_size(header_rect.min, egui::vec2(4.0, header_rect.height())), 0.0, if active { p.accent } else { strip });
        }
        let number = lanes_data.header[..i].iter().filter(|h| matches!(h, HeaderRow::Lane(_))).count() + 1;
        // Declutter (owner, 2026-12-13): the number shows on hover or when the lane is active or picked.
        let num = Rect::from_min_size(Pos2::new(rect.left() + 6.0, top), egui::vec2(24.0, header_rect.height()));
        let reveal = hovered || active || row_picked;
        painter.text(
            num.center(),
            Align2::CENTER_CENTER,
            number.to_string(),
            crate::theme::semibold(11.),
            if reveal { p.secondary } else { egui::Color32::TRANSPARENT },
        );
        let num_resp = ui.interact(num, ui.scope_id().with(("lane-strip", row.scene_row)), Sense::click());
        num_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Track color strip {number} {}", row.name)));
        let num_resp = num_resp.on_hover_text("Alt-click to choose lane color, Ctrl+Alt+wheel to cycle it\nDouble-click to hear the sample");
        if num_resp.double_clicked() {
            actions.push(Action::AuditionLane(row.scene_row));
        }
        if num_resp.clicked() {
            if ui.input(|i| i.modifiers.alt) {
                actions.push(Action::OpenTrackColor {
                    keys: colour_keys.clone(),
                    label: row.name.clone(),
                    current: row.colour.clone(),
                    at: num.right_bottom(),
                });
            } else {
                actions.push(Action::SelectLane {
                    members: row.members.clone(),
                    click: crate::lane_select::click_of(ui),
                    shown: crate::lane_select::shown_rows(lanes_data),
                });
            }
        }
        // Every lane and sample layer shows its kind; additions get a "+" badge (owner, 2026-12-12).
        let tile = crate::lanes::lane_tile_rect(rect.left(), mid, ROW_H, row.layer);
        let tile_ink = if row.layer { strip.gamma_multiply(0.8) } else { strip };
        crate::lanes::paint_lane_tile(&painter, tile, row.icon, crate::colour::colour32(&shades.tile, 255), tile_ink);
        if let Some(tip) = crate::lanes::lane_tile_tip(row.icon) {
            ui.interact(tile, ui.scope_id().with(("lane-tile", row.scene_row)), Sense::hover()).on_hover_text(tip);
        }
        // The row across the timeline takes the picked colour at 8 %, 16 % when active (v3),
        // or a softer tint inherited from its coloured sample-set folder when uncoloured.
        if let Some(tint) = crate::folder_dnd::resolved_lane_timeline_tint(row.colour.as_deref(), row.group, lanes_data, active) {
            painter.rect_filled(Rect::from_min_max(Pos2::new(time_left, top), Pos2::new(main.right(), top + ROW_H)), 0.0, tint);
            object_lines(top, top + ROW_H);
        }
        if let Some((_, step)) = header_wheel.filter(|(y, _)| (top..top + ROW_H).contains(y)) {
            actions.push(Action::Colour { keys: colour_keys.clone(), colour: crate::colour::cycle_lane_colour(row.colour.as_deref(), step) });
        }
        // Mute (lit in the accent) and Solo (in the warning yellow), as Tauri's; one layout places
        // them and the header's end (−, +, fold arrow, VST), so nothing covers M or S.
        let row_merges = merge_overlay.and_then(|ov| ov.row_merges(row));
        let merge_layout = header_layout::header_slots_with_merge(rect.left(), time_left, row, row_merges.as_ref().map_or(0, |m| m.times.len()));
        let slots = merge_layout.slots;
        if let (Some(span), Some(merges)) = (merge_layout.merge_badge, row_merges.as_ref()) {
            crate::timeline_merges::paint_header_badge(ui, &painter, span, mid, row, merges, playhead_ms, &mut actions);
        }
        let side = header_layout::mute_solo_side(ROW_H);
        if header_layout::mute_solo(ui, Pos2::new(slots.mute, mid), side, "M", row.muted, p.accent, &format!("Mute {}", row.name), row.scene_row) {
            actions.push(if row.members.len() == 1 {
                Action::HeaderMix { row: row.scene_row, mute: true }
            } else {
                Action::RowMix { keys: row.keys.clone(), mute: true }
            });
        }
        if header_layout::mute_solo(ui, Pos2::new(slots.solo, mid), side, "S", row.solo, p.warning, &format!("Solo {}", row.name), row.scene_row) {
            actions.push(if row.members.len() == 1 {
                Action::HeaderMix { row: row.scene_row, mute: false }
            } else {
                Action::RowMix { keys: row.keys.clone(), mute: false }
            });
        }
        let collapsed = row.family.as_ref().is_some_and(|family| !lanes_data.rows.iter().any(|r| r.layer && r.family.as_ref() == Some(family)));
        let end = header_layout::EndControls { row, slots, mid, bulk: row_picked && picked_rows.len() > 1, collapsed, reveal };
        header_layout::paint_end_controls(ui, &painter, app, &end, &mut actions);
        let name_left = slots.name_left;
        let name_rect = Rect::from_min_max(Pos2::new(name_left, top), Pos2::new(slots.name_right, top + ROW_H));
        let name_tip = match &row.caption {
            Some(sample) => format!("{}\n{sample}", row.name),
            None => row.name.clone(),
        };
        let name_resp = ui
            .interact(name_rect, ui.scope_id().with(("lane-name", row.scene_row)), Sense::click())
            .on_hover_text(format!("{name_tip}\nDouble-click to hear the sample"));
        if name_resp.double_clicked() {
            actions.push(Action::AuditionLane(row.scene_row));
        }
        if name_resp.clicked() {
            if ui.input(|i| i.modifiers.alt) {
                actions.push(Action::OpenTrackColor {
                    keys: colour_keys.clone(),
                    label: row.name.clone(),
                    current: row.colour.clone(),
                    at: name_rect.left_bottom(),
                });
            } else {
                actions.push(Action::SelectLane {
                    members: row.members.clone(),
                    click: crate::lane_select::click_of(ui),
                    shown: crate::lane_select::shown_rows(lanes_data),
                });
            }
        }
        // The name gives way to the buttons at the header's end (hidden when View › Lane names is off).
        // One line (declutter, owner 2026-12-13): the sample file name is in the name's tooltip.
        if app.preferences().lane_names {
            let ink = if row.muted { p.muted } else { p.text };
            let mut job = egui::text::LayoutJob::simple_singleline(row.name.clone(), crate::theme::semibold(13.0), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width((name_rect.width() - 6.0).max(8.0));
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            ui.painter_at(name_rect).galley(Pos2::new(name_left + 4.0, mid - galley.size().y / 2.0), galley, ink);
        }
        crate::hit_paint::paint_row_hits(
            &mut diamond_batch,
            &mut custom_vol_bars,
            &mut merge_underlines,
            row,
            view,
            time_left,
            main.right(),
            mid,
            top,
            ROW_H,
            &problem_times,
            row_merges.as_ref().map(|m| &m.rounded_times),
            hit_lighting,
        );
    }
    let lanes_painter = painter.with_clip_rect(lanes);
    diamond_batch.finish(&lanes_painter);
    crate::timeline_merges::paint_hit_underlines(&lanes_painter, &merge_underlines);
    for (x, mid, top, vol) in custom_vol_bars {
        crate::event_color::paint_hit_volume_bar(&lanes_painter, x, mid, top, ROW_H, vol);
    }

    // 'Show N default lanes' (Tauri `show-default-skin-lanes`) when the map hides some of osu!'s
    // default lanes, then the lane column's last row: Add lane (Tauri `LaneHeaders`' add-lane row).
    let show_top = rows_top + lanes_data.header.len() as f32 * ROW_H;
    // Tauri's text rows under the lanes: a 14 px + at 23 px, the 13 px label from 38 px.
    let busy = app.is_busy();
    let row_button = |ui: &mut egui::Ui, top: f32, label: &str, tip: &str| {
        let r = Rect::from_min_size(Pos2::new(rect.left() + 4.0, top + 2.0), egui::vec2(HEADER_W - 8.0, ROW_H - 4.0));
        let response = ui.interact(r, ui.scope_id().with(("lane-text-row", label)), if busy { Sense::hover() } else { Sense::click() });
        if response.hovered() && !busy {
            ui.painter().rect_filled(r, crate::theme::RADIUS_SMALL, p.hover);
        }
        let ink = if busy { p.disabled } else { p.secondary };
        if let Some(t) = crate::chrome::icon(ui.ctx(), "Plus") {
            ui.painter().image(
                t.id(),
                Rect::from_center_size(Pos2::new(rect.left() + 23.0, r.center().y), egui::vec2(14.0, 14.0)),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                ink,
            );
        }
        ui.painter().text(
            Pos2::new(rect.left() + 38.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            if busy { p.disabled } else { p.text },
        );
        response.on_hover_text(tip).clicked()
    };
    if keys.is_none()
        && lanes_data.hidden_skin > 0
        && !app.default_hitsound_mode()
        && show_top + ROW_H > lanes.top()
        && show_top < lanes.bottom()
        && row_button(ui, show_top, &header_layout::show_default_lanes_label(lanes_data.hidden_skin), "Reveal osu!'s default skin lanes in one undoable step")
    {
        actions.push(Action::ShowDefaultLanes);
    }
    let add_top = show_top + if lanes_data.hidden_skin > 0 { ROW_H } else { 0.0 };
    if keys.is_none()
        && add_top + ROW_H > lanes.top()
        && add_top < lanes.bottom()
        && row_button(ui, add_top, "Add lane", "Add a lane for a sample in the map folder, or show a hidden lane")
    {
        actions.push(Action::AddLane);
    }
    ui.set_clip_rect(outer_clip);
    if let Some((rect, colour)) = thumb {
        painter.rect_filled(rect, crate::theme::RADIUS_SMALL, colour);
    }

    // The hit card: the hit nearest the pointer on its lane, within the diamond's reach (Tauri `hitCardAt`), while
    // nothing is being pressed or dragged.
    let hovered_hit =
        ui.input(|i| i.pointer.hover_pos()).filter(|pos| response.hovered() && !view.pressing && keys.is_none() && lanes.contains(*pos)).and_then(|pos| {
            let index = ((pos.y - rows_top) / ROW_H).floor() as usize;
            if index < first_slot || index > last_slot {
                return None;
            }
            let HeaderRow::Lane(lane) = lanes_data.header.get(index)? else { return None };
            let row = &lanes_data.rows[*lane];
            let ms = view.ms_of(pos.x - time_left);
            let reach = crate::timeline_paint::hit_reach_ms(view.ms_per_px);
            let lo = row.hits_ms.partition_point(|&t| t < ms - reach);
            let hi = row.hits_ms.partition_point(|&t| t <= ms + reach);
            let (hit, time) = (lo..hi).map(|i| (i, &row.hits_ms[i])).min_by(|a, b| (a.1 - ms).abs().total_cmp(&(b.1 - ms).abs()))?;
            let on_object = row.on_object.get(hit).copied().unwrap_or(false);
            let object = crate::hit_card::object_name(*time, on_object, &song.points, &song.combos);
            let set = row.group.map(crate::lanes::folder_name).filter(|_| row.set.as_str() != "");
            let at = Pos2::new(time_left + view.x_of(*time), rows_top + index as f32 * ROW_H + ROW_H / 2.0);
            let merge_note = merge_overlay.and_then(|ov| ov.note_for_row(row, *time));
            Some((
                (row.scene_row, *time),
                crate::hit_card::Card::new(&row.name, set, *time, row.gains.get(hit).copied().unwrap_or(0), &object, on_object, at).with_merge_note(merge_note),
            ))
        });
    let (hit, card) = hovered_hit.unzip();
    crate::hit_card::show(ui.ctx(), &mut view.card, hit, card);

    // The bottom split above Overview: shared left column with Volume/Velocity | Mixer segmented
    // control, plus either the Volume lane (Hitsounds), Velocity lane (Keysounds, drawn in roll.rs),
    // or the docked Mixer (drawn by main.rs inside view.mixer_rect).
    if app.preferences().show_controller && lower_h > 0.0 {
        let volume_header = Rect::from_min_max(Pos2::new(rect.left(), volume_lane.top()), Pos2::new(time_left, volume_lane.bottom()));
        painter.rect_filled(volume_header, 0.0, p.panel);
        if view.mixer {
            painter.rect_filled(volume_lane, 0.0, p.canvas);
            view.mixer_rect = Some(volume_lane);
        } else if keys.is_none() {
            painter.rect_filled(volume_lane, 0.0, p.canvas);
        }
        painter.hline(rect.left()..=rect.right(), volume_lane.top() + 0.5, crate::panel_sizes::edge_stroke(lower_grip, p));
        painter.vline(time_left - 0.5, volume_lane.top()..=volume_lane.bottom(), Stroke::new(1.0, p.border));
        volume_line::show_panel_header(ui, &painter, app, view, keys.as_ref(), rect.left(), HEADER_W, volume_lane, line_mode, &mut actions);
        if !view.mixer && keys.is_none() {
            // Tauri's guides: 100, 50 and 0 in #2b2b30, 75 and 25 fainter, each numbered under its line in
            // 10 px #a3a3a3 (0 above it).
            let lane_h = volume_lane.height();
            let y_of = |volume: f32| volume_lane.top() + lane_h - 1.0 - volume.clamp(0.0, 100.0) * (lane_h - 3.0) / 100.0;
            let volume_painter = painter.with_clip_rect(volume_lane);
            volume_painter.rect_filled(volume_lane, 0.0, p.volume);
            for percent in [100.0f32, 75.0, 50.0, 25.0, 0.0] {
                let y = y_of(percent);
                let major = percent == 100.0 || percent == 50.0 || percent == 0.0;
                volume_painter.hline(volume_lane.x_range(), y, Stroke::new(1.0, if major { p.border } else { p.grid_sub }));
                if if major { lane_h >= 64.0 } else { lane_h >= 96.0 } {
                    let (at, align) = if percent == 0.0 { (y - 1.0, Align2::LEFT_BOTTOM) } else { (y + 2.0, Align2::LEFT_TOP) };
                    volume_painter.text(Pos2::new(time_left + 5.0, at), align, format!("{percent}"), FontId::proportional(10.0), p.muted);
                }
            }
            if line_mode {
                let bars = view.cache.volume_bars.as_ref().expect("populated above").2.clone();
                volume_line::paint_and_interact_line(ui, &volume_painter, app, view, volume_lane, time_left, &bars, &y_of, &mut actions);
            } else {
                // Pass 1 (M5): ghost pre-drag bars behind live bars; then bars + Pass 2 smart handles overlay.
                crate::volume_handles::paint_ghosts(&volume_painter, &view.vol_handles, volume_lane, true, |ms| time_left + view.x_of(ms), y_of);
                let shown = &view.cache.volume_bars.as_ref().expect("populated above").2;
                let mut previous: Option<Pos2> = None;
                // Bars come in time order; draw the visible ones plus one each side for the edge lines (P2-05).
                let r = crate::song_cull::point_range(|i| shown[i].ms, shown.len(), view.ms_of(-8.0), view.ms_of(volume_lane.right() - time_left + 8.0));
                for bar in &shown[r.start.saturating_sub(1)..(r.end + 1).min(shown.len())] {
                    let x = time_left + view.x_of(bar.ms);
                    let top = y_of(bar.volume as f32);
                    let point = Pos2::new(x, top);
                    if let Some(from) = previous
                        && from.x <= volume_lane.right() + 8.0
                        && x >= time_left - 8.0
                    {
                        volume_painter.line_segment([from, point], Stroke::new(1.25, egui::Color32::from_white_alpha(56)));
                    }
                    previous = Some(point);
                    if x < time_left - 8.0 || x > volume_lane.right() + 8.0 {
                        continue;
                    }
                    let colour = crate::event_color::resolve_volume_stem_color(bar.volume, bar.color);
                    volume_painter.rect_filled(Rect::from_min_max(Pos2::new(x - 2.5, top), Pos2::new(x + 2.5, volume_lane.bottom())), 0.0, colour);
                    volume_painter.rect_filled(
                        Rect::from_min_size(Pos2::new(x - 2.5, (top - 2.0).max(volume_lane.top())), egui::vec2(5.0, 5.0)),
                        0.0,
                        if bar.selected { egui::Color32::WHITE } else { colour },
                    );
                    for &other in &bar.others {
                        volume_painter.rect_filled(
                            Rect::from_min_size(Pos2::new(x - 3.0, y_of(other as f32) - 0.5), egui::vec2(6.0, 1.5)),
                            0.0,
                            egui::Color32::WHITE,
                        );
                    }
                }
                let bars: Vec<(f64, i32)> = shown.iter().map(|b| (b.ms, b.volume)).collect();
                let vh_cfg = crate::volume_handles::Config {
                    id_salt: "hitsounds-vol",
                    lane: volume_lane,
                    bounds: dawsu_editor::volume_transform::ValueBounds::HITSOUNDS,
                    suffix: "%",
                    bar_reach_px: 10.0,
                    ramp_active: matches!(app.tool(), dawsu_editor::tools::ToolKind::Ramp | dawsu_editor::tools::ToolKind::Draw)
                        || ui.input(|i| i.modifiers.shift),
                    backend_stroke_open: Some(app.is_stroke_open()),
                    mean_override: app.active_volume_transform_mean(),
                    scope_rows: &volume_scope,
                    allow_marquee: !app.is_busy() && !view.pressing && app.tool() != dawsu_editor::tools::ToolKind::Draw,
                };
                let (vstart, vscale) = (view.start_ms, view.ms_per_px);
                let vh_events = crate::volume_handles::show_overlay(
                    ui,
                    &volume_painter,
                    &mut view.vol_handles,
                    &vol_handle_bars,
                    &vh_cfg,
                    |ms| time_left + ((ms - vstart) / vscale) as f32,
                    y_of,
                );
                crate::volume_handles::push_timeline_actions(vh_events, &volume_scope, |x| view.ms_of(x - time_left), &mut actions);
                // The volume bubble: suppressed while smart handles or a volume stroke are active (C4).
                let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| {
                    volume_lane.contains(*p) && response.hovered() && !view.pressing && !view.vol_handles.is_active() && !view.vol_handles.contains_handle(*p)
                });
                let double = hover.is_some() && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
                if let Some((ms, value)) = crate::volume_bubble::show(
                    ui,
                    &bars,
                    volume_lane,
                    view.ms_per_px,
                    |ms| time_left + view.x_of(ms),
                    |x| view.ms_of(x - time_left),
                    hover,
                    double,
                ) {
                    actions.push(Action::MomentVolume { ms, value, lanes: volume_scope.clone() });
                }
            }
        }
    }

    // Overview: every moment of the song as a dot in its volume band, and the clamped part in view.
    let strip_w = (overview.right() - 8.0 - time_left).max(0.0);
    let columns = OVERVIEW_COLUMNS.min((strip_w / 3.0) as usize).max(1);
    if song.duration_ms > 0.0 {
        let token = app.view_state_token().without_transport();
        let (doc_gen, pts_len, pts_fp, dur_bits) =
            (app.document_generation(), song.points.len(), crate::wave::points_fingerprint(&song.points), song.duration_ms.to_bits());
        if overview.height() >= 28.0 {
            let dots_cached = view.cache.overview_dots.as_ref().is_some_and(|(t, c, d, _)| *t == token && *c == columns && *d == dur_bits);
            if !dots_cached {
                view.cache.overview_dots = Some((token, columns, dur_bits, overview_dots(&lanes_data.overview, song.duration_ms, columns)));
            }
        }
        if !view.cache.overview_bins.as_ref().is_some_and(|(g, l, fp, d, _)| (*g, *l, *fp, *d) == (doc_gen, pts_len, pts_fp, dur_bits)) {
            view.cache.overview_bins = Some((doc_gen, pts_len, pts_fp, dur_bits, overview_bins(&song.points, song.duration_ms)));
        }
    }
    let dots: &[OverviewDot] =
        if song.duration_ms > 0.0 && overview.height() >= 28.0 { view.cache.overview_dots.as_ref().map_or(&[], |c| c.3.as_slice()) } else { &[] };
    let bins: &[OverviewBin] = if song.duration_ms > 0.0 { view.cache.overview_bins.as_ref().map_or(&[], |c| c.4.as_slice()) } else { &[] };
    crate::timeline_ux::paint_overview_strip(
        &painter,
        overview,
        time_left,
        width,
        view,
        song.duration_ms,
        playhead_ms,
        bins,
        dots,
        OVERVIEW_COLUMNS,
        columns,
        p,
    );
    // The Cubase-style corner sliders (P2-02 S3): time zoom beside the overview, lane height on the
    // lanes' right edge. The time zoom keeps the playhead where it is when it is on screen.
    let strip = Rect::from_min_max(Pos2::new(overview.right(), overview.top()), rect.max);
    let steps = std::mem::take(&mut view.zoom_steps);
    let asked = crate::zoom_sliders::time_strip(ui, strip, view.ms_per_px, zoom_cap)
        .or_else(|| (steps != 0).then(|| crate::zoom_sliders::TimeAsk::Factor(crate::zoom_sliders::STEP_IN.powi(steps))));
    match asked {
        Some(crate::zoom_sliders::TimeAsk::Factor(factor)) => {
            let at = view.x_of(playhead_ms);
            crate::follow_ui::zoom_timeline(view, if (0.0..=width).contains(&at) { at } else { width / 2.0 }, width, playhead_ms, factor, zoom_cap);
        }
        Some(crate::zoom_sliders::TimeAsk::Fit) => actions.push(Action::Fit),
        None => {}
    }
    if let Some(height) = lane_slider.and_then(|r| crate::zoom_sliders::lane_slider(ui, r, ROW_H)) {
        actions.push(Action::RowHeight(height));
    }

    // The box-select (and Range) rectangle while the editor's tool draws one, from the press to the
    // pointer, as the Tauri canvas draws it.
    // The bottom panel's tabs: the lane shown here, or the Mixer in its place.

    let marquee = keys.is_none()
        && matches!(
            app.document().map(|d| d.composer.preview),
            Some(dawsu_editor::tools::ToolPreview::Marquee { .. } | dawsu_editor::tools::ToolPreview::RangeBand { .. })
        );
    if let (true, Some((ms, y)), Some(to)) = (marquee && view.pressing, view.press_at, view.last_pointer) {
        let from = Pos2::new(time_left + view.x_of(ms), y);
        if from.distance(to) > 3.0 {
            let boxed = Rect::from_two_pos(from, to).intersect(lanes);
            painter.rect_filled(boxed, 0.0, p.accent.gamma_multiply(0.08));
            painter.rect_stroke(boxed, 0.0, Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
        }
    }

    // Active tool cursor icon and floating cursor tool indicator over the lanes (honoring live Alt).
    if keys.is_none()
        && !song_splitter_active
        && view.lane_reorder.is_none()
        && !egui::DragAndDrop::has_any_payload(ui.ctx())
        && response.hovered()
        && let Some(hover) = ui.input(|i| i.pointer.hover_pos())
        && lanes.contains(hover)
        && ui.ctx().layer_id_at(hover).is_none_or(|l| l.order == egui::Order::Background)
    {
        let alt = ui.input(|i| i.modifiers.alt);
        let eff = crate::timeline_ux::effective_tool(app.tool(), alt);
        ui.ctx().set_cursor_icon(crate::timeline_ux::tool_cursor_icon(eff));
        crate::timeline_ux::paint_tool_cursor_badge(ui.ctx(), hover, eff, alt && app.tool() != dawsu_editor::tools::ToolKind::Draw, p);
    }

    if wave_controls {
        crate::timeline_paint::paint_drum_legend(&painter, song_row);
        if let Some(g) = crate::timeline_paint::wave_gain_control(ui, song_row, app.wave_gain()) {
            actions.push(Action::WaveGain(g));
        }
    }
    crate::timeline_ux::paint_song_bar_splitter(&painter, song_row.bottom(), rect.left(), rect.right(), song_splitter_active, p);
    crate::timeline_ux::paint_playheads(
        &painter,
        main,
        time_left,
        view,
        playhead_ms,
        app.return_position_ms(),
        app.preferences().return_on_stop,
        app.is_playing(),
        reduced_motion,
        ui.input(|i| i.time),
        p,
    );
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(name: &str, objects: &str) -> (dawsu_test_support::Scratch, Application) {
        let scratch = dawsu_test_support::Scratch::new(name);
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(
            &map,
            format!("osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{objects}"),
        )
        .unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (scratch, app)
    }

    fn shown(app: &Application) -> Vec<String> {
        let scene = dawsu_application::view::snapshot_view(app, true).scene.unwrap();
        lanes_with(&scene, &crate::popovers::LaneOptions::default()).rows.iter().map(|r| r.colour_key.clone()).collect()
    }

    /// Tauri `savedLaneRows`: a saved lane order (lane moves) orders the shown rows; without one
    /// the rows keep the scene's order.
    #[test]
    fn a_saved_lane_order_orders_the_shown_lanes() {
        // Hitnormal and whistle at 1000 ms, a clap at 2000 ms.
        let (_scratch, mut app) = opened("native-lane-order", "256,192,1000,1,2,0:0:0:0:\n256,192,2000,1,8,0:0:0:0:\n");
        let before = shown(&app);
        assert!(before.len() >= 3, "{before:?}");
        let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
        layout.lane_order = vec![before[2].clone(), before[0].clone()];
        app.set_lane_layout(layout).unwrap();
        let after = shown(&app);
        let mut want = vec![before[2].clone(), before[0].clone()];
        want.extend(before.iter().filter(|k| **k != before[0] && **k != before[2]).cloned());
        assert_eq!(after, want);
    }

    /// Build 3 findings 73, 40: in default hitsound mode, a lane with hits that is not a skin lane
    /// shows under the "Other lanes in this map" divider, even with its folder folded.
    #[test]
    fn default_mode_lists_other_lanes_with_hits_under_a_divider() {
        // An index-2 hitnormal at 1000 ms.
        let (_scratch, mut app) = opened("native-other-lanes-divider", "256,192,1000,1,0,0:0:2:0:\n");
        app.set_default_hitsound_mode(true);
        let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
        layout.collapsed_folders = ["normal".into()].into();
        app.set_lane_layout(layout).unwrap();
        let scene = dawsu_application::view::snapshot_view(&app, true).scene.unwrap();
        let lanes = lanes_with(&scene, &crate::popovers::LaneOptions::default());
        let divider = lanes.header.iter().position(|h| *h == HeaderRow::Divider).expect("the divider row");
        let below: Vec<&Row> = lanes.header[divider + 1..]
            .iter()
            .filter_map(|h| match h {
                HeaderRow::Lane(i) => Some(&lanes.rows[*i]),
                _ => None,
            })
            .collect();
        assert!(
            below.iter().any(|r| scene.lanes[r.scene_row].index == Some(2) && r.hits_ms.len() == 1),
            "the index-2 lane and its hit show under the divider: {:?}",
            below.iter().map(|r| &r.colour_key).collect::<Vec<_>>()
        );
    }

    /// `familyOrder` after `saved_order`: moving a main lane carries its numbered layers with it.
    #[test]
    fn a_saved_lane_order_keeps_numbered_layers_under_their_main_lane() {
        let scratch = dawsu_test_support::Scratch::new("native-lane-order-layers");
        let defaults = scratch.path("skin");
        std::fs::create_dir_all(&defaults).unwrap();
        let tone = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
        std::fs::write(defaults.join("normal-hitclap.wav"), tone).unwrap();
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n256,192,2000,1,8,0:0:0:0:\n").unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.update_preferences(|p| p.default_samples = defaults);
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let scene = dawsu_application::view::snapshot_view(&app, true).scene.unwrap();
        let clap_row = scene.lanes.iter().position(|l| l.colour_key == "Skin|normal-hitclap").unwrap();
        app.set_error(None);
        app.set_active_lane(clap_row);
        app.command("addNumberedLayer");
        assert!(app.error().is_none(), "{:?}", app.error());
        let before = shown(&app);
        let clap_idx = before.iter().position(|k| k == "Skin|normal-hitclap").unwrap();
        assert_eq!(before.get(clap_idx + 1).map(String::as_str), Some("Standard|normal-hitclap2.wav"));

        let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
        layout.lane_order = vec!["Skin|normal-hitclap".into(), "Skin|normal-hitnormal".into()];
        app.set_lane_layout(layout).unwrap();
        let after = shown(&app);
        assert_eq!(after.first().map(String::as_str), Some("Skin|normal-hitclap"));
        assert_eq!(after.get(1).map(String::as_str), Some("Standard|normal-hitclap2.wav"));
        assert_eq!(after.get(2).map(String::as_str), Some("Skin|normal-hitnormal"));
    }

    /// Gap 1b: Select + right-click 25 ms off a hit's centre snaps to the hit within 10 px and
    /// erases it (Undo restores it), and a right-drag sweeps multiple hits.
    #[test]
    fn select_right_click_off_centre_erases_with_undo_and_right_drag_sweeps() {
        use dawsu_application::PointerPhase::{Down, Move, Up};
        let (_scratch, mut app) = opened("native-select-right-snap", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
        let lanes_data = super::lanes(&app);
        let row = lanes_data.rows[0].scene_row;
        let scope = [row];
        app.set_tool(dawsu_editor::tools::ToolKind::Select);
        let none = egui::Modifiers::NONE;
        let down_ms = grid_hit_ms(&lanes_data, 1025.0, &scope, 5.0, Down, dawsu_editor::tools::ToolKind::Select, true);
        assert_eq!(down_ms, 1000.0);
        crate::tools::pointer(&mut app, Down, down_ms, row as i32, (0.0, 0.0), true, 1, none, (&scope, &[]), None);
        crate::tools::pointer(&mut app, Up, 1025.0, row as i32, (0.0, 0.0), true, 1, none, (&scope, &[]), None);
        assert_eq!(super::lanes(&app).rows[0].hits_ms, [2000.0]);
        app.command("undo");
        assert_eq!(super::lanes(&app).rows[0].hits_ms, [1000.0, 2000.0]);

        let lanes_data = super::lanes(&app);
        let down_ms = grid_hit_ms(&lanes_data, 1020.0, &scope, 5.0, Down, dawsu_editor::tools::ToolKind::Select, true);
        let move_ms = grid_hit_ms(&lanes_data, 2020.0, &scope, 5.0, Move, dawsu_editor::tools::ToolKind::Select, true);
        let up_ms = grid_hit_ms(&lanes_data, 2020.0, &scope, 5.0, Up, dawsu_editor::tools::ToolKind::Select, true);
        assert_eq!((down_ms, move_ms), (1000.0, 2000.0));
        crate::tools::pointer(&mut app, Down, down_ms, row as i32, (0.0, 0.0), true, 1, none, (&scope, &[]), None);
        crate::tools::pointer(&mut app, Move, move_ms, row as i32, (0.0, 0.0), true, 1, none, (&scope, &[]), None);
        crate::tools::pointer(&mut app, Up, up_ms, row as i32, (0.0, 0.0), true, 1, none, (&scope, &[]), None);
        assert!(super::lanes(&app).rows.is_empty());
        app.command("undo");
        assert_eq!(super::lanes(&app).rows[0].hits_ms, [1000.0, 2000.0]);
    }

    /// Drives `timeline::show` end-to-end: a same-frame right-click 20 ms off a hit on the grid
    /// emits both Down and Up (`right = true`), erases the hit, and leaves no open stroke; a
    /// header right-click emits only `Action::LaneMenu`, and dragging from the grid onto the
    /// header never opens the menu.
    #[test]
    fn same_frame_grid_right_click_erases_and_header_right_click_opens_menu_only() {
        let (_scratch, mut app) = opened("native-timeline-right-click", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
        app.set_tool(dawsu_editor::tools::ToolKind::Select);
        let mut view = View { start_ms: 0.0, ms_per_px: 5.0, ..View::default() };
        let mut skin = crate::skin::Skin::default();
        let ctx = egui::Context::default();
        let frame =
            |events| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), events, ..Default::default() };
        let run_frame = |app: &Application, view: &mut View, skin: &mut crate::skin::Skin, events| {
            let scene = dawsu_application::view::snapshot_view(app, true).scene.unwrap();
            let lanes_data = lanes_with(&scene, &crate::popovers::LaneOptions::default());
            let song_data = song(app);
            let mut actions = Vec::new();
            ctx.run_ui(frame(events), |ui| {
                actions = show(ui, app, &lanes_data, &song_data, view, 0.0, None, skin);
            })
            .textures_delta
            .clear();
            actions
        };
        let apply_pointers = |app: &mut Application, actions: &[Action]| {
            for action in actions {
                if let Action::Pointer { phase, ms, row, x, y, right, clicks, visible_rows, value, volume_lanes } = action {
                    crate::tools::pointer(app, *phase, *ms, *row, (*x, *y), *right, *clicks, egui::Modifiers::NONE, (visible_rows, volume_lanes), *value);
                }
            }
        };

        let _ = run_frame(&app, &mut view, &mut skin, vec![egui::Event::PointerMoved(Pos2::new(400.0, 200.0))]);
        assert!(!view.header_rects.is_empty());
        let (lane_idx, header_rect) = view.header_rects[0];
        let grid_pos = Pos2::new(header_rect.right() + view.x_of(1020.0), header_rect.center().y);
        let header_pos = header_rect.center();

        let actions = run_frame(
            &app,
            &mut view,
            &mut skin,
            vec![
                egui::Event::PointerMoved(grid_pos),
                egui::Event::PointerButton { pos: grid_pos, button: egui::PointerButton::Secondary, pressed: true, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos: grid_pos, button: egui::PointerButton::Secondary, pressed: false, modifiers: egui::Modifiers::NONE },
            ],
        );
        assert!(!view.pressing);
        assert!(!actions.iter().any(|a| matches!(a, Action::LaneMenu { .. })));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, Action::Pointer { phase: dawsu_application::PointerPhase::Down, ms, right: true, .. } if (*ms - 1000.0).abs() < 1e-6))
        );
        assert!(actions.iter().any(|a| matches!(a, Action::Pointer { phase: dawsu_application::PointerPhase::Up, right: true, .. })));
        apply_pointers(&mut app, &actions);
        assert!(!app.is_stroke_open());
        assert_eq!(super::lanes(&app).rows[0].hits_ms, [2000.0]);

        let actions = run_frame(
            &app,
            &mut view,
            &mut skin,
            vec![
                egui::Event::PointerMoved(header_pos),
                egui::Event::PointerButton { pos: header_pos, button: egui::PointerButton::Secondary, pressed: true, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos: header_pos, button: egui::PointerButton::Secondary, pressed: false, modifiers: egui::Modifiers::NONE },
            ],
        );
        assert!(actions.iter().any(|a| matches!(a, Action::LaneMenu { row, .. } if *row == lane_idx)));
        assert!(!actions.iter().any(|a| matches!(a, Action::Pointer { .. })));
        assert_eq!(super::lanes(&app).rows[0].hits_ms, [2000.0]);

        let drag_down = run_frame(
            &app,
            &mut view,
            &mut skin,
            vec![
                egui::Event::PointerMoved(grid_pos),
                egui::Event::PointerButton { pos: grid_pos, button: egui::PointerButton::Secondary, pressed: true, modifiers: egui::Modifiers::NONE },
            ],
        );
        apply_pointers(&mut app, &drag_down);
        let drag_up = run_frame(
            &app,
            &mut view,
            &mut skin,
            vec![
                egui::Event::PointerMoved(header_pos),
                egui::Event::PointerButton { pos: header_pos, button: egui::PointerButton::Secondary, pressed: false, modifiers: egui::Modifiers::NONE },
            ],
        );
        apply_pointers(&mut app, &drag_up);
        assert!(!drag_up.iter().any(|a| matches!(a, Action::LaneMenu { .. })), "right-drag from grid onto header must not open lane menu");
        assert!(!view.pressing);
        assert!(!app.is_stroke_open());
    }

    /// Renders one frame and returns its actions plus every bookmark pin (5-point accent flag) drawn.
    fn pins_frame(app: &Application, view: &mut View, ctx: &egui::Context, events: Vec<egui::Event>) -> (Vec<Action>, Vec<Rect>) {
        let mut skin = crate::skin::Skin::default();
        let frame = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), events, ..Default::default() };
        let mut actions = Vec::new();
        let mut output = ctx.run_ui(frame, |ui| actions = show(ui, app, &lanes(app), &song(app), view, 0.0, None, &mut skin));
        output.textures_delta.clear();
        let accent = crate::theme::palette().accent;
        let pins = output
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Path(path) if path.closed && path.points.len() == 5 && path.fill == accent => Some(c.shape.visual_bounding_rect()),
                _ => None,
            })
            .collect();
        (actions, pins)
    }

    /// FIX-08: a press on a bookmark's ruler pin seeks to the bookmark's exact time, unsnapped.
    #[test]
    fn bookmark_pin_click_seeks() {
        // `pins_frame` compares against the process-global palette: a smoke test switching the
        // scheme mid-test would hide the pin (F-201).
        let _palette = crate::smoke_tests::palette_lock();
        let (_scratch, mut app) = opened("native-bookmark-pin-seek", "256,192,1000,1,0,0:0:0:0:\n256,192,3000,1,0,0:0:0:0:\n");
        app.add_bookmark_at(1037.0, None).expect("bookmark inside the map");
        let ctx = egui::Context::default();
        let mut view = View { start_ms: 0.0, ms_per_px: 5.0, ..View::default() };
        let (_, pins) = pins_frame(&app, &mut view, &ctx, vec![egui::Event::PointerMoved(Pos2::new(400.0, 300.0))]);
        assert_eq!(pins.len(), 1, "one pin for one bookmark");
        let at = pins[0].center();
        assert!((at.x - (view.drop_geom.time_left + view.x_of(1037.0))).abs() <= 1.0, "pin sits on the bookmark's time");
        let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        let _ = pins_frame(&app, &mut view, &ctx, vec![egui::Event::PointerMoved(at)]);
        let (actions, _) = pins_frame(&app, &mut view, &ctx, vec![press]);
        let seeks: Vec<f64> = actions.iter().filter_map(|a| if let Action::Seek(ms) = a { Some(*ms) } else { None }).collect();
        assert_eq!(seeks, [1037.0], "exactly one seek, to the bookmark, not snapped to the grid");
        assert!(!view.ruler_scrubbing, "a pin press does not start a ruler scrub");
        app.seek_timeline(seeks[0]);
        assert_eq!(app.position_ms(), 1037.0);
    }

    /// FIX-08: a map without bookmarks draws no pins.
    #[test]
    fn no_bookmarks_draws_no_pins() {
        let (_scratch, app) = opened("native-bookmark-none", "256,192,1000,1,0,0:0:0:0:\n");
        let mut view = View { start_ms: 0.0, ms_per_px: 5.0, ..View::default() };
        let (_, pins) = pins_frame(&app, &mut view, &egui::Context::default(), Vec::new());
        assert!(pins.is_empty());
    }

    /// FIX-07: zoomed in, the diamond grows to 14 px each side yet stays clipped out of the lane header.
    #[test]
    fn zoomed_hit_diamonds_grow_and_stay_clipped_at_the_lane_header() {
        let (_scratch, app) = opened("native-zoomed-hit-clip", "256,192,1000,1,0,0:0:0:0:\n");
        let ctx = egui::Context::default();
        let mut view = View { start_ms: 1000.0, ms_per_px: 1.0, ..View::default() };
        let mut skin = crate::skin::Skin::default();
        let frame = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), ..Default::default() };
        let mut output = ctx.run_ui(frame, |ui| {
            show(ui, &app, &lanes(&app), &song(&app), &mut view, 0.0, None, &mut skin);
        });
        output.textures_delta.clear();
        let time_left = view.drop_geom.time_left;
        let fills = output
            .shapes
            .iter()
            .find(|clipped| {
                let egui::Shape::Mesh(mesh) = &clipped.shape else { return false };
                mesh.vertices.len() == 4 && (mesh.vertices[0].pos.x - time_left).abs() < 0.5
            })
            .expect("the hit's diamond fill at the lane's left edge");
        let egui::Shape::Mesh(mesh) = &fills.shape else { unreachable!() };
        assert_eq!(mesh.vertices[1].pos.x - mesh.vertices[0].pos.x, 14.0, "zoomed-in diamond is 14 px wide each side");
        assert_eq!(fills.clip_rect.left(), time_left, "the diamond must stay out of the lane header");
    }

    /// Tauri `timeline.js` grid pointer: a right press, or a Select/Erase/Mute/Ramp press, lands on
    /// the lane's nearest hit within 10 px; drags snap only for the right button, Erase and Mute.
    #[test]
    fn grid_presses_land_on_the_nearest_hit_within_ten_pixels() {
        use dawsu_application::PointerPhase::{Down, Move, Up};
        use dawsu_editor::tools::ToolKind::{Draw, Erase, Select};
        let (_scratch, app) = opened("native-grid-snap", "256,192,1000,1,0,0:0:0:0:\n");
        let lanes = super::lanes(&app);
        let scope = [lanes.rows[0].scene_row];
        // FIX-07: at 1 ms/px the 14 px diamond reaches past the old 10 px target.
        assert_eq!(grid_hit_ms(&lanes, 1012.0, &scope, 1.0, Down, Select, false), 1000.0);
        // 5 ms/px: 10 px is 50 ms.
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, 5.0, Down, Select, false), 1000.0);
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, 5.0, Down, Draw, true), 1000.0, "right press");
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, 5.0, Down, Draw, false), 1020.0, "Draw places where pressed");
        assert_eq!(grid_hit_ms(&lanes, 1060.0, &scope, 5.0, Down, Select, false), 1060.0, "beyond 10 px");
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, 5.0, Move, Select, false), 1020.0, "Select drags box");
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, 5.0, Move, Erase, false), 1000.0);
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, 5.0, Up, Select, true), 1020.0);
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &[], 5.0, Down, Select, true), 1020.0, "no lane, no snap");
    }

    /// `familyMains`: lane 1 is the main lane, else the first lane 0; no family, no main.
    #[test]
    fn a_family_s_main_lane_is_its_lane_1_else_its_first_lane_0() {
        let mains = family_mains(&[
            (Some("clap"), Some(0)),
            (Some("clap"), Some(2)),
            (Some("clap"), Some(1)),
            (None, Some(1)),
            (Some("finish"), Some(0)),
            (Some("finish"), Some(0)),
            (Some("whistle"), Some(3)),
        ]);
        assert_eq!(mains, vec![("clap".to_string(), 2), ("finish".to_string(), 4)]);
    }

    /// Tauri's drum-vst3 test: a routed lane shows the tag lit, a bypassed one dim, any other none
    /// (no note, or no instrument loaded).
    #[test]
    fn the_vst_tag_is_lit_when_routed_dim_when_bypassed() {
        assert_eq!(vst_tag(Some(true), Some(false)), Some(true));
        assert_eq!(vst_tag(Some(false), Some(true)), Some(false));
        assert_eq!(vst_tag(Some(false), Some(false)), None);
        assert_eq!(vst_tag(None, None), None);
    }
    use dawsu_test_support::Scratch;

    #[test]
    fn a_time_and_its_x_round_trip_and_zoom_keeps_the_time_under_the_pointer() {
        let mut view = View { start_ms: 1000.0, ms_per_px: 4.0, ..View::default() };
        assert_eq!(view.x_of(1400.0), 100.0);
        assert_eq!(view.ms_of(100.0), 1400.0);
        view.zoom_at(100.0, 0.5, 200.0);
        assert_eq!(view.ms_per_px, 2.0);
        assert_eq!(view.ms_of(100.0), 1400.0, "the time under the pointer stays put");
        view.zoom_at(0.0, 1e9, 200.0);
        assert_eq!(view.ms_per_px, 200.0, "zoom is clamped");
        view.zoom_at(0.0, 1e9, View::zoom_out_cap(9000.0, 1000.0));
        assert_eq!(view.ms_per_px, 10.0, "zoom out stops once -1000 ms..9000 ms fills 1000 px");
        // FIX-05: a 30-minute song still fits 1000 px, past the old 200 ms/px limit.
        let cap = View::zoom_out_cap(1_800_000.0, 1000.0);
        view.zoom_at(0.0, 1e9, cap);
        assert_eq!(view.ms_per_px, cap, "zoom out reaches the song-end cap");
        view.zoom_at(0.0, 0.99, cap);
        assert!(view.ms_per_px > 1000.0, "a small step from the fit stays near it, at {}", view.ms_per_px);
    }

    #[test]
    fn panning_stops_at_the_lead_in_and_at_the_song_end() {
        let mut view = View { start_ms: 80_000.0, ms_per_px: 10.0, ..View::default() };
        view.clamp_start(60_000.0, 1000.0);
        assert_eq!(view.start_ms, 50_000.0, "the song end sits at the right edge");
        view.start_ms = -5000.0;
        view.clamp_start(60_000.0, 1000.0);
        assert_eq!(view.start_ms, MIN_START_MS, "the lead-in is the left limit");
        // A view wider than the song keeps its start and never panics.
        view.start_ms = 0.0;
        view.clamp_start(5000.0, 1000.0);
        assert_eq!(view.start_ms, 0.0);
    }

    #[test]
    fn rows_list_the_lanes_with_hits_and_their_times() {
        let scratch = Scratch::new("native-rows");
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        // A whistle object at 1000 ms (hitnormal + hitwhistle) and a plain one at 1500 ms.
        std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n").unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        assert!(lanes(&app).rows.is_empty(), "no map open: no rows");
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let Lanes { rows, header, .. } = lanes(&app);
        let names: Vec<(&str, &str, LaneIcon)> = rows.iter().map(|r| (r.name.as_str(), r.set.as_str(), r.icon)).collect();
        assert_eq!(names, [("Normal", "Normal · skin", LaneIcon::Normal), ("Whistle", "Normal · skin", LaneIcon::Whistle)], "{rows:?}");
        assert_eq!(rows[0].caption, None, "skin sample has no file caption");
        assert_eq!(rows[0].hits_ms, [1000.0, 1500.0]);
        assert_eq!(rows[1].hits_ms, [1000.0]);
        assert_eq!(header, [HeaderRow::Folder { group: "normal".into(), count: 2 }, HeaderRow::Lane(0), HeaderRow::Lane(1)]);
    }

    #[test]
    fn lane_rows_populate_sample_caption_and_draw_all_seven_icons() {
        let scratch = Scratch::new("native-lane-caption-icons");
        let tone = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
        std::fs::write(scratch.path("soft-hitclap.wav"), tone).unwrap();
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,2,1,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n").unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let rows = lanes(&app).rows;
        let clap = rows.iter().find(|r| r.name == "Clap").expect("Clap lane present");
        assert_eq!(clap.icon, LaneIcon::Clap);
        assert_eq!(clap.caption.as_deref(), Some("soft-hitclap.wav"));

        // Smoke-render all 7 vector icons to verify none panic or produce empty geometry.
        let ctx = egui::Context::default();
        let frame = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 40.0))), ..Default::default() };
        let mut output = ctx.run_ui(frame, |ui| {
            let painter = ui.painter();
            for (i, icon) in
                [LaneIcon::Normal, LaneIcon::Whistle, LaneIcon::Finish, LaneIcon::Clap, LaneIcon::Slide, LaneIcon::Tick, LaneIcon::File].into_iter().enumerate()
            {
                let rect = Rect::from_min_size(Pos2::new(4.0 + i as f32 * 24.0, 4.0), egui::vec2(14.0, 14.0));
                draw_lane_icon(painter, rect, icon, egui::Color32::WHITE);
            }
        });
        assert!(!output.shapes.is_empty());
        output.textures_delta.clear();
    }

    fn open_test_map(name: &str) -> (Scratch, Application) {
        let scratch = Scratch::new(name);
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(
            &map,
            "osu file format v14

[General]
Mode:0

[Metadata]
Version:Hard

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,2,0:0:0:0:
256,192,1500,1,0,0:0:0:0:
",
        )
        .unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (scratch, app)
    }

    #[test]
    fn ticks_fall_on_beats_and_number_the_bars() {
        let (_scratch, app) = open_test_map("native-ticks");
        // 120 BPM 4/4 from 0 ms; 5 ms a pixel puts a beat every 100 px, so every beat is a tick.
        let ticks = ticks(&app, &View { start_ms: 0.0, ms_per_px: 5.0, ..View::default() }, 1000.0);
        let times: Vec<f64> = ticks.iter().map(|t| t.0).collect();
        assert_eq!(times, [0.0, 500.0, 1000.0, 1500.0, 2000.0, 2500.0, 3000.0, 3500.0, 4000.0, 4500.0, 5000.0]);
        let bars: Vec<(f64, i64)> = ticks.iter().filter_map(|&(t, bar)| bar.map(|b| (t, b))).collect();
        assert_eq!(bars, [(0.0, 1), (2000.0, 2), (4000.0, 3)]);
        assert!(super::ticks(&Application::with_data_root(_scratch.path("other")), &View::default(), 500.0).is_empty(), "no map: no ticks");
    }

    #[test]
    fn the_song_row_has_the_objects_and_the_overview_every_moment() {
        let (_scratch, app) = open_test_map("native-song");
        let song = song(&app);
        assert_eq!(song.objects, [("circle", 1000.0), ("circle", 1500.0)]);
        assert_eq!(song.moments, [(1000.0, 100), (1500.0, 100)]);
        assert!(song.duration_ms >= 1500.0);
    }

    /// A click on the overview finds the time where that dot is drawn; the header cell finds none.
    #[test]
    fn an_overview_click_maps_like_its_dots() {
        assert_eq!(overview_time(100.0, 180.0, 600.0, 1000.0), None);
        assert_eq!(overview_time(180.0, 180.0, 600.0, 1000.0), Some(0.0));
        assert_eq!(overview_time(480.0, 180.0, 600.0, 1000.0), Some(500.0));
        assert_eq!(overview_time(800.0, 180.0, 600.0, 1000.0), Some(1000.0));
        assert_eq!(overview_time(480.0, 180.0, 600.0, 0.0), None);
    }

    /// The three bands of `overviewVolumeHex` (ui/src/editor/canvas.js), at their edges.
    #[test]
    fn overview_dots_take_the_js_volume_bands() {
        use egui::Color32;
        let (pink, purple, blue) = (Color32::from_rgb(0xff, 0x6b, 0x81), Color32::from_rgb(0xb3, 0x88, 0xff), Color32::from_rgb(0x64, 0xb5, 0xf6));
        for (volume, colour) in [(100, pink), (75, pink), (74, purple), (45, purple), (44, blue), (5, blue), (0, blue)] {
            assert_eq!(overview_colour(volume), colour, "volume {volume}");
        }
    }

    /// `overviewLaneDots`: lanes take rows in the order they first sound, one dot per row and
    /// column; `overviewBins`: each object counted once, at its first point.
    #[test]
    fn overview_dots_and_bins_follow_the_js() {
        let moments = vec![(0.0, 100, vec![7]), (10.0, 50, vec![7, 3]), (990.0, 30, vec![3]), (2000.0, 100, vec![7])];
        // Lane 7 sounds first: row 0; lane 3 row 1. The two hits of lane 7 in column 0 are one dot;
        // the moment past the song's end draws nothing.
        assert_eq!(overview_dots(&moments, 1000.0, 10), vec![(0, 0, 2, 100), (0, 1, 2, 50), (9, 1, 2, 30)]);
        assert_eq!(overview_dots(&moments, 1000.0, 0), Vec::new());
        let points = [("circle", 0.0, 0), ("head", 500.0, 1), ("tail", 900.0, 1), ("circle", 501.0, 2)];
        assert_eq!(overview_bins(&points, 1000.0), vec![(0, 0.65), (150, 1.0)]);
    }

    /// End to end on a map: a volume click 15 ms beside the active lane's bar snaps onto it and
    /// changes only that lane's hit; where the active lane has no hit, nothing changes.
    #[test]
    fn a_volume_click_edits_only_the_shown_lane() {
        let (_scratch, mut app) = open_test_map("native-volume-scope");
        let lanes = super::lanes(&app);
        let (normal, whistle) = (lanes.rows[0].scene_row, lanes.rows[1].scene_row);
        app.set_active_lane(normal);
        let lanes = super::lanes(&app);
        let scope = volume_rows(&lanes, normal);
        assert_eq!(scope, vec![normal]);
        // 15 ms off at 0.2 px/ms (10 px is 50 ms): the press lands on the hit at 1000 ms.
        let at = nearest_hit_ms(&lanes, 1015.0, &scope, 10.0 * 5.0).unwrap_or(1015.0);
        assert_eq!(at, 1000.0);
        assert!(app.set_moment_volume_at_scoped(at, 40, Some(&scope)));
        let lanes = super::lanes(&app);
        assert_eq!((lanes.rows[0].volumes[0], lanes.rows[1].volumes[0]), (Some(40), Some(100)), "the whistle keeps its volume");
        // The whistle lane active: it has no hit at 1500, so a click there changes nothing.
        app.set_active_lane(whistle);
        let scope = volume_rows(&super::lanes(&app), whistle);
        assert_eq!(nearest_hit_ms(&super::lanes(&app), 1500.0, &scope, 50.0), None);
        assert!(!app.set_moment_volume_at_scoped(1500.0, 40, Some(&scope)));
        assert_eq!(super::lanes(&app).rows[0].volumes[1], Some(100));
        // Without the snap, the raw time misses: the backend looks only 5 ms around it.
        assert!(!app.set_moment_volume_at_scoped(1015.0, 20, Some(&[normal])));
        assert!(on_volume_press(true, false) && !on_volume_press(true, true) && !on_volume_press(false, false));
    }

    /// `visibleVolumeLanes`: the active lane's bars; a selected hit shows its lanes' bars instead.
    /// At a moment the active lane's hit is the bar, another shown volume a tick.
    #[test]
    fn the_volume_panel_shows_the_active_or_selected_lanes() {
        let lane = |scene_row: usize, hits: &[(f64, i32, bool)]| Row {
            scene_row,
            key: String::new(),
            members: vec![scene_row],
            keys: Vec::new(),
            colour_key: String::new(),
            member_colour_keys: Vec::new(),
            colour: None,
            name: String::new(),
            caption: None,
            set: String::new(),
            icon: LaneIcon::File,
            group: None,
            muted: false,
            solo: false,
            family: None,
            family_head: false,
            layer: false,
            can_add_layer: false,
            remove: None,
            can_replace: false,
            default_name: String::new(),
            hit_count: 0,
            source_key: String::new(),
            vst: None,
            gains: hits.iter().map(|h| h.1).collect(),
            on_object: vec![false; hits.len()],
            hits_ms: hits.iter().map(|h| h.0).collect(),
            volumes: hits.iter().map(|h| Some(h.1)).collect(),
            selected: hits.iter().map(|h| h.2).collect(),
            hit_colors: vec![None; hits.len()],
        };
        let bar = |ms: f64, volume: i32, selected: bool, others: Vec<i32>| VolumeBar { ms, volume, selected, others, color: None };
        let mut lanes = Lanes { rows: vec![lane(0, &[(0.0, 80, false), (100.0, 60, false)]), lane(1, &[(0.0, 50, false)])], ..Lanes::default() };
        assert_eq!(volume_bars(&lanes, 0), vec![bar(0.0, 80, false, vec![]), bar(100.0, 60, false, vec![])]);
        assert_eq!(volume_bars(&lanes, 5), Vec::new());
        // Clicks and strokes edit the shown lanes: the active one, even with no row of its own.
        assert_eq!((volume_rows(&lanes, 0), volume_rows(&lanes, 5)), (vec![0], vec![5]));
        lanes.rows[1].selected = vec![true];
        assert_eq!(volume_bars(&lanes, 0), vec![bar(0.0, 50, true, vec![])]);
        assert_eq!(volume_rows(&lanes, 0), vec![1]);
        lanes.rows[0].selected = vec![true, false];
        assert_eq!(volume_bars(&lanes, 0), vec![bar(0.0, 80, true, vec![50]), bar(100.0, 60, false, vec![])]);
        assert_eq!(volume_rows(&lanes, 0), vec![0, 1]);
        // Tauri's pointer scale, `(height - y) / (height - 3)`: 3 px from the top is 100, the bottom the floor of 5.
        assert_eq!((volume_at(3.0, 0.0, 103.0), volume_at(53.0, 0.0, 103.0), volume_at(103.0, 0.0, 103.0)), (100, 50, 5));
    }

    #[test]
    fn lane_rows_maps_hits_by_scene_row_with_reordered_and_hidden_lanes() {
        let (_scratch, app) = opened("native-lane-rows-index", "256,192,1000,1,2,0:0:0:0:\n256,192,2000,1,8,0:0:0:0:\n");
        let mut scene = dawsu_application::view::snapshot_native_scene(&app).expect("native scene");
        // Keep only the clap and whistle rows in reversed order (dropping hitnormal row 0).
        let clap_row = scene.lanes.iter().position(|l| l.colour_key == "Skin|normal-hitclap").unwrap();
        let whistle_row = scene.lanes.iter().position(|l| l.colour_key == "Skin|normal-hitwhistle").unwrap();
        scene.lane_order = vec![clap_row, whistle_row];

        let rows = lane_rows(&scene, true);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].scene_row, clap_row);
        assert_eq!(rows[0].hits_ms, vec![2000.0]);
        assert_eq!(rows[1].scene_row, whistle_row);
        assert_eq!(rows[1].hits_ms, vec![1000.0]);

        // Also confirm RenderCache keeps node_radii and overview_bins across clear_cache().
        let mut view = View::default();
        let mut skin = crate::skin::Skin::default();
        let lanes_data = lanes_with(&scene, &crate::popovers::LaneOptions::default());
        let song_data = song(&app);
        let ctx = egui::Context::default();
        let raw = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), ..Default::default() };
        ctx.run_ui(raw(), |ui| {
            let _ = show(ui, &app, &lanes_data, &song_data, &mut view, 0.0, None, &mut skin);
        })
        .textures_delta
        .clear();
        assert!(view.cache.node_radii.is_some());
        assert!(view.cache.overview_bins.is_some());
        view.clear_cache();
        assert!(view.cache.node_radii.is_some(), "clear_cache must preserve document-generation-keyed node_radii");
        assert!(view.cache.overview_bins.is_some(), "clear_cache must preserve document-generation-keyed overview_bins");
    }

    #[test]
    fn node_radii_and_overview_bins_invalidate_when_song_points_grow_within_same_doc_gen() {
        let (_scratch, mut app) = opened("native-hs-points-growth", "256,192,1000,1,2,0:0:0:0:\n");
        app.set_hs_mode(true);
        let doc_gen = app.document_generation();

        let scene = dawsu_application::view::snapshot_native_scene(&app).expect("native scene");
        let lanes_data = lanes_with(&scene, &crate::popovers::LaneOptions::default());
        let mut song_before = song(&app);
        song_before.duration_ms = 60_000.0;
        assert_eq!(song_before.points.len(), 1);

        let mut view = View::default();
        let mut skin = crate::skin::Skin::default();
        let ctx = egui::Context::default();
        let raw = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), ..Default::default() };
        ctx.run_ui(raw(), |ui| {
            let _ = show(ui, &app, &lanes_data, &song_before, &mut view, 0.0, None, &mut skin);
        })
        .textures_delta
        .clear();
        let bins_before = view.cache.overview_bins.as_ref().unwrap().4.clone();

        // Draw a new HS hit at an empty time (same document_generation and same audio duration),
        // then rebuild Song as happens when async song/stem waveform arrives.
        assert!(app.toggle_step_hit(0, 20_000.0));
        assert_eq!(app.document_generation(), doc_gen);
        let mut song_after = song(&app);
        song_after.duration_ms = 60_000.0;
        assert_eq!(song_after.points.len(), 2, "HS mode adds a point for the drawn hit");

        view.clear_cache();
        ctx.run_ui(raw(), |ui| {
            let _ = show(ui, &app, &lanes_data, &song_after, &mut view, 0.0, None, &mut skin);
        })
        .textures_delta
        .clear();
        assert_eq!(view.cache.node_radii.as_ref().unwrap().4.len(), 2);
        assert_ne!(view.cache.overview_bins.as_ref().unwrap().4, bins_before, "overview_bins must update when song.points changes at same duration");
    }
}
