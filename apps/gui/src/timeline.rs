//! The hitsound timeline (MAP.md W0-1, W1-1): the bar ruler, the song row (waveform and the map's
//! objects), one row per lane that has hits with each hit a diamond in its volume's colour, the
//! overview strip of the whole song, and the playhead.

use crate::lanes::HeaderRow;
pub use crate::lanes::{LaneIcon, draw_lane_icon};
use dawsu_application::Application;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Stroke};

pub(crate) mod corner;
pub(crate) mod drum_rows;
pub(crate) mod header_layout;
pub(crate) mod overview;
#[cfg(test)]
pub use overview::overview_dots;
mod song_data;
pub use song_data::{Song, object_line_times, song};
mod song_row;
#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/timeline/ux_smoke.rs"]
mod ux_smoke;
mod velocity_hints;
mod view_default;
pub(crate) mod volume_line;

mod lane_data;
mod navigation;
mod paint;
mod paint_rows;
mod pointer;
mod volume;
#[cfg(test)]
pub use self::{
    lane_data::{family_mains, lanes, lanes_of, vst_tag},
    pointer::{grid_hit_ms, nearest_hit_ms},
    volume::volume_bars,
};
pub use crate::lanes::{family_order, saved_order};
pub use drum_rows::{PieceHits, drum_lanes_with};
pub use lane_data::{Lanes, Row, lanes_with};
use lane_data::{lane_rows, others_folded};
pub(crate) use navigation::wheel_px;
use volume::{Volume, on_volume_press};
pub use volume::{VolumeBar, volume_at, volume_rows};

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
    /// Where a press on the lanes started (its time, and how far below the first row), for the box-select rectangle.
    pub press_at: Option<(f64, f32)>,
    /// The last lane the held press passed over: the row that Draw and Erase get on a folder.
    pub last_row: Option<i32>,
    /// The slot where the held press of Select, Range or Ramp started: a box counts its lanes from there.
    pub press_slot: Option<usize>,
    /// The Mixer tab is open in the bottom panel, in the volume (or velocity) lane's place.
    pub mixer: bool,
    pub mixer_expanded: bool,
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
    /// Cached per-frame flag: true while Follow + Center (`StationaryCursor`) is active so zoom anchors on the centered playhead.
    pub(crate) center_on_playhead: bool,
    /// Zoom in/out steps (G/H, View menu, palette) still to apply, like the corner − / + buttons.
    pub(crate) zoom_steps: i32,
    /// Per-window UI state for the collapsible `SliderSamples` drawer below `Song · objects`.
    pub(crate) slider_lanes: crate::slider_lanes::SliderLanesState,
    /// Point-level song-object selection (`(object_index, time_ms.round() as i64)`) so clicking a
    /// specific slider head/repeat/tail highlights only that circle in yellow.
    pub selected_song_points: std::collections::BTreeSet<(usize, i64)>,
    /// Exact slider point for entering Step through parts, even at sub-millisecond spacing.
    pub(crate) clicked_slider_part: Option<(usize, usize)>,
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
    overview_dots: Option<(dawsu_application::ViewStateToken, usize, u64, overview::Dots)>,
    overview_bins: Option<(u64, usize, u64, u64, Vec<OverviewBin>)>,
    pub(crate) wave_mipmap: crate::timeline_paint::WaveMipmapSlot,
    set_merges: Option<(dawsu_application::ViewStateToken, bool, crate::timeline_merges::SetMergeOverlay)>,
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

const OVERVIEW_COLUMNS: usize = 300;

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
    /// The wheel picked a snap spacing (beats, divisor).
    Snap(u32, u32),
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
    /// Step through parts: go to a part of the selected slider, change its sounds, or end it.
    SliderPart(crate::song_objects_ui::parts::Ask),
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
    /// A Browser sample let go on an unmapped Drum row (assigns the sample to that drum row).
    DropDrumRowSample {
        drum_row_index: usize,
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
    /// A click or drag in the volume lane: the moment at `ms` takes `value` on the shown `lanes`.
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

pub(crate) use crate::panel_sizes::header_width;
pub(crate) const RULER_H: f32 = 40.0;
/// How far left of the song start the view may scroll.
pub(crate) const MIN_START_MS: f64 = -1000.0;

struct Layout {
    rect: Rect,
    header_w: f32,
    row_h: f32,
    time_left: f32,
    slider_drawer_h: f32,
    overview_grip: bool,
    song_splitter_active: bool,
    overview: Rect,
    lower_h: f32,
    volume_lane: Rect,
    lower_grip: bool,
    main: Rect,
    song_row: Rect,
    slider_drawer_rect: Rect,
    lanes: Rect,
    max_scroll: f32,
    width: f32,
    zoom_cap: f64,
}

struct Frame<'a, 'k> {
    app: &'a Application,
    lanes_data: &'a Lanes,
    song: &'a Song,
    playhead_ms: f64,
    keys: Option<Keys<'k>>,
    response: egui::Response,
    palette: crate::theme::Palette,
    layout: Layout,
    volume_scope: Vec<usize>,
    actions: Vec<Action>,
}

struct Scroll {
    rows_top: f32,
    first_slot: usize,
    last_slot: usize,
    lane_slider: Option<Rect>,
    scrollbar: Rect,
    thumb: Option<(Rect, egui::Color32)>,
}

struct Navigation {
    header_wheel: Option<(f32, i32)>,
    wave_controls: bool,
    ruler_blocked: bool,
    ruler_band: Rect,
}

struct LaneInput {
    was_pressing: bool,
    picked_rows: Vec<usize>,
    volume: Volume,
}

impl<'a, 'k> Frame<'a, 'k> {
    fn begin(
        ui: &mut egui::Ui,
        app: &'a Application,
        lanes_data: &'a Lanes,
        song: &'a Song,
        view: &mut View,
        playhead_ms: f64,
        keys: Option<Keys<'k>>,
    ) -> Option<Self> {
        let palette = crate::theme::palette();
        view.mixer_rect = None;
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let header_w = header_width(view.sizes.client_width(ui.ctx()));
        if rect.width() <= header_w || rect.height() <= 1.0 {
            let minimized = ui.ctx().input(|i| i.viewport().minimized == Some(true));
            if !minimized && !view.zero_rect_retried {
                view.zero_rect_retried = true;
                ui.ctx().request_repaint();
            }
            return None;
        }
        view.zero_rect_retried = false;
        let row_h = app.row_height();
        let time_left = rect.left() + header_w;
        let volume_scope = volume_rows(lanes_data, app.active_lane());
        let mut actions = Vec::new();
        let guide_h = crate::timeline_guide::height(app, keys.is_some());
        let slider_drawer_h = crate::slider_lanes::height(app, keys.is_some());
        let song_top = rect.top() + RULER_H;
        let previous = view.sizes.overview_height(rect.height());
        let overview_grip = crate::panel_sizes::horizontal_grip(ui, app, view, rect, rect.bottom() - previous, previous, crate::panel_sizes::Edge::Overview);
        let overview_h = view.sizes.overview_height(rect.height());
        let prev_song_h = crate::timeline_ux::effective_song_height(view.song_height, rect.height(), RULER_H, slider_drawer_h + guide_h, overview_h);
        let song_splitter_active =
            crate::timeline_ux::update_song_bar_splitter(ui, song_top, song_top + prev_song_h, rect.left(), rect.right(), view, &mut actions);
        let song_h = crate::timeline_ux::effective_song_height(view.song_height, rect.height(), RULER_H, slider_drawer_h + guide_h, overview_h);
        // The overview row's right end holds the time-zoom strip (P2-02 S3).
        let overview =
            Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - overview_h), Pos2::new(rect.right() - crate::zoom_sliders::STRIP_W, rect.bottom()));
        let max_lower = (rect.height() - RULER_H - song_h - slider_drawer_h - guide_h - overview_h - 40.0).max(0.0);
        let lower_h = if app.preferences().show_controller {
            view.sizes.lower_height(view.mixer, view.mixer_expanded, rect.height(), view.sizes.client_width(ui.ctx())).min(max_lower)
        } else {
            0.0
        };
        // The full mixer includes the lane header area for drawing and input routing.
        let lower_left = if view.mixer { rect.left() } else { time_left };
        let volume_lane = Rect::from_min_max(Pos2::new(lower_left, overview.top() - lower_h), Pos2::new(rect.right(), overview.top()));
        let lower_grip = crate::panel_sizes::horizontal_grip(ui, app, view, rect, volume_lane.top(), lower_h, crate::panel_sizes::Edge::Lower);
        let main = Rect::from_min_max(rect.min, Pos2::new(rect.right(), volume_lane.top()));
        let song_row = Rect::from_min_max(Pos2::new(time_left, song_top), Pos2::new(main.right(), song_top + song_h));
        let slider_drawer_rect = Rect::from_min_max(Pos2::new(rect.left(), song_row.bottom()), Pos2::new(main.right(), song_row.bottom() + slider_drawer_h));
        let lanes = Rect::from_min_max(Pos2::new(time_left, slider_drawer_rect.bottom() + guide_h), main.max);
        crate::tour_targets::record_timeline(ui.ctx(), rect, time_left, song_top, song_row, slider_drawer_rect, lanes, volume_lane, overview);
        let max_scroll =
            ((lanes_data.header.len() + usize::from(lanes_data.hidden_skin > 0 && !app.default_hitsound_mode())) as f32 * row_h - lanes.height()).max(0.0);
        let width = main.right() - time_left;
        let zoom_cap = View::zoom_out_cap(song.duration_ms, width);

        let layout = Layout {
            rect,
            header_w,
            row_h,
            time_left,
            slider_drawer_h,
            overview_grip,
            song_splitter_active,
            overview,
            lower_h,
            volume_lane,
            lower_grip,
            main,
            song_row,
            slider_drawer_rect,
            lanes,
            max_scroll,
            width,
            zoom_cap,
        };
        Some(Self { app, lanes_data, song, playhead_ms, keys, response, palette, layout, volume_scope, actions })
    }
}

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
    keys: Option<Keys<'_>>,
    skin: &mut crate::skin::Skin,
) -> Vec<Action> {
    let Some(mut frame) = Frame::begin(ui, app, lanes_data, song, view, playhead_ms, keys) else { return Vec::new() };
    let nav = frame.navigate(ui, view);
    let scroll = frame.scroll(ui, view);
    let volume = frame.prepare_volume(view);
    let was_pressing = view.pressing;
    frame.pointer(ui, view, &scroll, &volume);
    let picked_rows = frame.lane_drops(ui, view, &scroll);
    frame.paint(ui, view, skin, &nav, &scroll, LaneInput { was_pressing, picked_rows, volume });
    frame.actions
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/timeline.rs"]
pub(crate) mod tests;
