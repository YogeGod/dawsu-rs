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
pub(crate) mod tests {
    use super::*;
    use crate::smoke_tests::open_without_window;

    pub(crate) fn opened(name: &str, objects: &str) -> (dawsu_test_support::Scratch, Application) {
        let scratch = dawsu_test_support::Scratch::new(name);
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(
            &map,
            format!("osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{objects}"),
        )
        .unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        open_without_window(&mut app, map);
        (scratch, app)
    }

    fn shown(app: &Application) -> Vec<String> {
        let scene = dawsu_application::view::snapshot_scene(app, true).unwrap();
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
        let scene = dawsu_application::view::snapshot_scene(&app, true).unwrap();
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
        open_without_window(&mut app, map);
        let scene = dawsu_application::view::snapshot_scene(&app, true).unwrap();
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

    /// Gap 1b: a Select right-drag sweeps multiple hits, and Undo restores them.
    #[test]
    fn select_right_click_off_centre_erases_with_undo_and_right_drag_sweeps() {
        use dawsu_application::PointerPhase::{Down, Move, Up};
        let (_scratch, mut app) = opened("native-select-right-snap", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
        let lanes_data = super::lanes(&app);
        let row = lanes_data.rows[0].scene_row;
        let scope = [row];
        app.set_tool(dawsu_editor::tools::ToolKind::Select);
        let none = egui::Modifiers::NONE;
        let reach = crate::timeline_paint::hit_reach_ms(app.row_height(), 5.);
        let down_ms = grid_hit_ms(&lanes_data, 1020.0, &scope, reach, Down, dawsu_editor::tools::ToolKind::Select, true);
        let move_ms = grid_hit_ms(&lanes_data, 2020.0, &scope, reach, Move, dawsu_editor::tools::ToolKind::Select, true);
        let up_ms = grid_hit_ms(&lanes_data, 2020.0, &scope, reach, Up, dawsu_editor::tools::ToolKind::Select, true);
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
            let scene = dawsu_application::view::snapshot_scene(app, true).unwrap();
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

        // No intermediate frame between starting the erase and releasing on the next hit.
        let end = Pos2::new(header_rect.right() + view.x_of(2020.0), grid_pos.y);
        for (pos, pressed) in [(grid_pos, true), (end, false)] {
            let events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE },
            ];
            let actions = run_frame(&app, &mut view, &mut skin, events);
            apply_pointers(&mut app, &actions);
        }
        assert!(!app.is_stroke_open());
        assert!(super::lanes(&app).rows.is_empty(), "release frame missed the second hit");
        app.command("undo");
        assert_eq!(super::lanes(&app).rows[0].hits_ms, [1000.0, 2000.0]);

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

    /// Horizontal zoom leaves the diamond at its lane size, still clipped out of the header.
    #[test]
    fn zoomed_hit_diamonds_stay_clipped_at_the_lane_header() {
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
                mesh.vertices.first().is_some_and(|v| v.color == egui::Color32::BLACK && (v.pos.x - time_left).abs() <= 0.5)
            })
            .expect("the hit's diamond fill at the lane's left edge");
        let egui::Shape::Mesh(mesh) = &fills.shape else { unreachable!() };
        assert_eq!(mesh.vertices[1].pos.x - mesh.vertices[0].pos.x, 10.0, "zoomed-in diamond keeps the standard radius");
        assert_eq!(fills.clip_rect.left(), time_left, "the diamond must stay out of the lane header");
    }

    /// Tauri `timeline.js` grid pointer: a right press, or a Select/Erase/Mute/Ramp press, lands on
    /// the lane's nearest hit within its reach; drags snap only for the right button, Erase and Mute.
    #[test]
    fn grid_presses_land_on_the_nearest_hit_within_the_diamond_and_padding() {
        use dawsu_application::PointerPhase::{Down, Move, Up};
        use dawsu_editor::tools::ToolKind::{Draw, Erase, Select};
        let (_scratch, app) = opened("native-grid-snap", "256,192,1000,1,0,0:0:0:0:\n");
        let lanes = super::lanes(&app);
        let scope = [lanes.rows[0].scene_row];
        let reach = crate::timeline_paint::hit_reach_ms(app.row_height(), 1.);
        assert_eq!(grid_hit_ms(&lanes, 1011.0, &scope, reach, Down, Select, false), 1000.0);
        let reach = crate::timeline_paint::hit_reach_ms(app.row_height(), 5.);
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Down, Select, false), 1000.0);
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Down, Draw, true), 1000.0, "right press");
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Down, Draw, false), 1020.0, "Draw places where pressed");
        assert_eq!(grid_hit_ms(&lanes, 1060.0, &scope, reach, Down, Select, false), 1060.0, "at the 12 px limit");
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Move, Select, false), 1020.0, "Select drags box");
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Move, Erase, false), 1000.0);
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Up, Select, true), 1020.0);
        assert_eq!(grid_hit_ms(&lanes, 1020.0, &[], reach, Down, Select, true), 1020.0, "no lane, no snap");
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
        let (scratch, app) = open_test_map("native-rows");
        assert!(lanes(&Application::with_data_root(scratch.path("other"))).rows.is_empty(), "no map open: no rows");
        let Lanes { rows, header, .. } = lanes(&app);
        let names: Vec<(&str, &str, LaneIcon)> = rows.iter().map(|r| (r.name.as_str(), r.set.as_str(), r.icon)).collect();
        assert_eq!(names, [("Normal", "Normal · skin", LaneIcon::Normal), ("Whistle", "Normal · skin", LaneIcon::Whistle)], "{rows:?}");
        assert_eq!(rows[0].caption, None, "skin sample has no file caption");
        assert_eq!(rows[0].hits_ms, [1000.0, 1500.0]);
        assert_eq!(rows[1].hits_ms, [1000.0]);
        assert_eq!(header, [HeaderRow::Folder { group: "normal".into(), count: 2 }, HeaderRow::Lane(0), HeaderRow::Lane(1)]);
    }

    #[test]
    fn lane_rows_populate_sample_caption() {
        let scratch = Scratch::new("native-lane-caption-icons");
        let tone = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
        std::fs::write(scratch.path("soft-hitclap.wav"), tone).unwrap();
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,2,1,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n").unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        open_without_window(&mut app, map);
        let rows = lanes(&app).rows;
        let clap = rows.iter().find(|r| r.name == "Clap").expect("Clap lane present");
        assert_eq!(clap.icon, LaneIcon::Clap);
        assert_eq!(clap.caption.as_deref(), Some("soft-hitclap.wav"));
    }

    /// A whistle object at 1000 ms (hitnormal + hitwhistle) and a plain one at 1500 ms.
    fn open_test_map(name: &str) -> (Scratch, Application) {
        opened(name, "256,192,1000,1,2,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n")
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
            piece: None,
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
