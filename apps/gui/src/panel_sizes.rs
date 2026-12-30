//! Resizable workspace panels (app redesign): the Left Inspector and Side Panel widths and the
//! bottom Volume / Mixer and Objects overview heights.
//!
//! - Drag a panel's inner edge to resize it; double-click the edge for the default size.
//! - Each size is clamped to its own range, and the side panels together always leave the
//!   timeline at least [`MIN_TIMELINE_W`] px.
//! - Sizes are UI settings, not map data: they are saved once per drag (on release) to
//!   `<data_root>/panel-sizes.json` with `safe_write`, next to `colour-scheme.json`.

use dawsu_application::Application;
use eframe::egui::{self, Pos2, Rect, Sense, Stroke};
use serde::{Deserialize, Serialize};

/// Left Inspector width range and default, in px.
pub const INSPECTOR: (f32, f32, f32) = (220.0, 440.0, 264.0);
/// Side Panel (Media | History | Bookmarks | Difficulty) width range and default, in px.
pub const SIDE: (f32, f32, f32) = (236.0, 480.0, 268.0);
/// Docked Mixer height range, in px (its default follows the window).
pub const MIXER: (f32, f32) = (160.0, 560.0);
/// Volume / Velocity lane height range and default, in px.
pub const VOLUME: (f32, f32, f32) = (96.0, 360.0, 160.0);
/// Short enough for one hit lane, tall enough for fifty at full size.
pub(crate) const OVERVIEW: (f32, f32, f32) = (27.0, 205.0, 45.0);
/// Space for time after the lane header and any docked panels.
pub const MIN_TIMELINE_W: f32 = 420.0;
const COMPACT_DOCK: f32 = 195.0;
pub(crate) const MIN_DOCK_WIDTH: f32 = COMPACT_DOCK + MIN_TIMELINE_W + 140.0;
pub(crate) const MINI_MIXER_HEIGHT: f32 = 58.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct DockState {
    inset: f32,
    previous: Option<(bool, bool)>,
    prefer_right: bool,
    compact_choice: Option<(bool, bool)>,
}

/// Shared by the View menu, ribbon and fold buttons for this editor viewport.
/// Compact choices never overwrite the desktop panel preferences.
#[derive(Clone, Copy, Debug)]
struct CompactPanels {
    visible: (bool, bool),
    overlay: bool,
    opener: Option<egui::Id>,
}

fn compact_id() -> egui::Id {
    egui::Id::unique("editor-compact-panels")
}

pub(crate) fn compact_visible(ctx: &egui::Context, id: &str) -> Option<bool> {
    let panels = ctx.data(|d| d.get_temp::<CompactPanels>(compact_id()))?;
    match id {
        "inspector" => Some(panels.visible.0),
        "browser" => Some(panels.visible.1),
        _ => None,
    }
}

pub(crate) fn toggle_compact(ctx: &egui::Context, id: &str, opener: Option<egui::Id>) -> bool {
    let Some(open) = compact_visible(ctx, id) else { return false };
    ctx.data_mut(|d| {
        let Some(mut panels) = d.get_temp::<CompactPanels>(compact_id()) else { return };
        if open && id == "browser" {
            d.insert_temp(compact_id().with("close-media"), true);
        }
        panels.visible = (!open && id == "inspector", !open && id == "browser");
        panels.opener = opener;
        d.insert_temp(compact_id(), panels);
    });
    ctx.request_repaint();
    true
}

/// Explicit dismissals stop docked preview. Automatic folds while resizing do not.
pub(crate) fn take_media_dismissal(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(compact_id().with("close-media")).unwrap_or_default())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Workspace {
    pub left: f32,
    pub right: f32,
    pub grid: f32,
    pub compact: bool,
}

pub(crate) fn header_width(width: f32) -> f32 {
    // Both default panels first fit at 1092. Grow the header gradually from there.
    egui::remap_clamp(width, 1092.0..=1400.0, 140.0..=250.0).round()
}
/// The file the sizes are kept in, under the data folder.
pub const FILE: &str = "panel-sizes.json";

/// Which edge a drag resizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Inspector,
    Side,
    Lower,
    Overview,
}

/// A drag in progress: the edge, the size when it started and the pointer's start coordinate.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    edge: Edge,
    start: f32,
    origin: f32,
    moved: bool,
}

/// Saved panel sizes are independent of temporary folds on small screens.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelSizes {
    pub inspector: f32,
    pub side: f32,
    /// `None`: 60 % of the timeline, 210-300 px (the size before panels were resizable).
    pub mixer: Option<f32>,
    pub volume: f32,
    overview: f32,
    #[serde(skip)]
    drag: Option<Drag>,
    #[serde(skip)]
    docks: DockState,
}

impl Default for PanelSizes {
    fn default() -> Self {
        Self { inspector: INSPECTOR.2, side: SIDE.2, mixer: None, volume: VOLUME.2, overview: OVERVIEW.2, drag: None, docks: DockState::default() }
    }
}

fn clamp(v: f32, (lo, hi): (f32, f32), default: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { default }
}

impl PanelSizes {
    /// Reads `<data_root>/panel-sizes.json`; a missing or broken file gives the defaults.
    pub fn read(data_root: &std::path::Path) -> Self {
        let read = std::fs::read_to_string(data_root.join(FILE)).ok().and_then(|s| serde_json::from_str::<Self>(&s).ok()).unwrap_or_default();
        read.sanitized()
    }

    fn sanitized(self) -> Self {
        Self {
            inspector: clamp(self.inspector, (INSPECTOR.0, INSPECTOR.1), INSPECTOR.2),
            side: clamp(self.side, (SIDE.0, SIDE.1), SIDE.2),
            mixer: self.mixer.filter(|v| v.is_finite()).map(|v| v.clamp(MIXER.0, MIXER.1)),
            volume: clamp(self.volume, (VOLUME.0, VOLUME.1), VOLUME.2),
            overview: clamp(self.overview, (OVERVIEW.0, OVERVIEW.1), OVERVIEW.2),
            drag: None,
            docks: DockState::default(),
        }
    }

    /// Writes the sizes atomically to `<data_root>/panel-sizes.json`.
    pub fn write(&self, data_root: &std::path::Path) -> Result<(), String> {
        std::fs::create_dir_all(data_root).map_err(|e| e.to_string())?;
        let json = serde_json::to_vec_pretty(&self.sanitized()).map_err(|e| e.to_string())?;
        dawsu_foundation::safe_write::write_new(&data_root.join(FILE), &json).map_err(|e| e.to_string())
    }

    fn save(&self, app: &Application) {
        static FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        crate::prefs::save_result(&FAILING, "Panel sizes", self.write(app.data_root()));
    }

    pub(crate) fn prepare(&mut self, ui: &egui::Ui, app: &Application, editor: bool, modal: bool) {
        let (left, right) = (app.preferences().show_inspector, app.preferences().show_browser);
        self.docks.inset = (ui.ctx().content_rect().width() - ui.available_width()).max(0.0);
        let changed = self.docks.previous != Some((left, right));
        if changed {
            self.docks.compact_choice = None;
        }
        if let Some((was_left, was_right)) = self.docks.previous {
            if right && !was_right && left == was_left {
                self.docks.prefer_right = true;
            } else if left && !was_left {
                self.docks.prefer_right = false;
            }
        }
        self.docks.previous = Some((left, right));
        let layout = self.workspace(ui.available_width(), left, right);
        if !editor || app.document().is_none() || !layout.compact {
            self.docks.compact_choice = None;
            ui.data_mut(|d| d.remove::<CompactPanels>(compact_id()));
            return;
        }
        let overlay = ui.available_width() < MIN_DOCK_WIDTH;
        let mut panels = ui.data(|d| d.get_temp::<CompactPanels>(compact_id())).filter(|p| p.overlay == overlay && !changed).unwrap_or(CompactPanels {
            visible: (layout.left > 0., layout.right > 0.),
            overlay,
            opener: None,
        });
        if overlay
            && panels.visible != (false, false)
            && !modal
            && !ui.ctx().text_edit_focused()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if panels.visible.1 {
                ui.data_mut(|d| d.insert_temp(compact_id().with("close-media"), true));
            }
            panels.visible = (false, false);
            if let Some(id) = panels.opener.take() {
                ui.memory_mut(|m| m.request_focus(id));
            }
        }
        ui.data_mut(|d| d.insert_temp(compact_id(), panels));
    }

    pub(crate) fn measure(&mut self, ui: &egui::Ui, left: bool, right: bool) -> Workspace {
        if let Some(panels) = ui.data(|d| d.get_temp::<CompactPanels>(compact_id()))
            && !panels.overlay
        {
            self.docks.compact_choice = Some(panels.visible);
        }
        self.workspace(ui.available_width(), left, right)
    }

    pub(crate) fn client_width(&self, ctx: &egui::Context) -> f32 {
        (ctx.content_rect().width() - self.docks.inset).max(0.0)
    }

    pub(crate) fn workspace(&self, width: f32, inspector: bool, browser: bool) -> Workspace {
        let room = width - header_width(width);
        let mut left = if inspector { self.inspector } else { 0.0 };
        let mut right = if browser { self.side } else { 0.0 };
        let compact = width < 1092.0 || room - left - right < MIN_TIMELINE_W;
        if compact {
            let (inspector, browser) = self.docks.compact_choice.unwrap_or((inspector, browser));
            let dock = if room >= COMPACT_DOCK + MIN_TIMELINE_W { COMPACT_DOCK } else { 0.0 };
            let use_right = browser && (!inspector || self.docks.prefer_right);
            left = if inspector && !use_right { dock } else { 0.0 };
            right = if use_right { dock } else { 0.0 };
        }
        Workspace { left, right, grid: (room - left - right).max(1.0), compact }
    }

    /// The bottom panel's height for a timeline `timeline_h` px tall (before the caller's fit).
    pub fn lower_height(&self, mixer: bool, expanded: bool, timeline_h: f32, client_w: f32) -> f32 {
        if !mixer {
            return self.volume;
        }
        let normal = self.mixer.unwrap_or_else(|| (timeline_h * 0.60).clamp(210., 300.));
        if expanded && client_w < 1092. {
            300.
        } else if client_w < MIN_DOCK_WIDTH {
            MINI_MIXER_HEIGHT
        } else if client_w < 1092. {
            normal.min(208.)
        } else if expanded {
            normal.max(420.)
        } else {
            normal
        }
    }

    /// Constrain a short window without replacing the user's preferred height.
    pub(crate) fn overview_height(&self, available: f32) -> f32 {
        self.overview.min(overview_limit(available))
    }

    fn set(&mut self, edge: Edge, mixer: bool, v: f32) {
        match edge {
            Edge::Inspector => self.inspector = v.clamp(INSPECTOR.0, INSPECTOR.1),
            Edge::Side => self.side = v.clamp(SIDE.0, SIDE.1),
            Edge::Lower if mixer => self.mixer = Some(v.clamp(MIXER.0, MIXER.1)),
            Edge::Lower => self.volume = v.clamp(VOLUME.0, VOLUME.1),
            Edge::Overview => self.overview = v.clamp(OVERVIEW.0, OVERVIEW.1),
        }
    }

    fn reset(&mut self, edge: Edge, mixer: bool) {
        match edge {
            Edge::Inspector => self.inspector = INSPECTOR.2,
            Edge::Side => self.side = SIDE.2,
            Edge::Lower if mixer => self.mixer = None,
            Edge::Lower => self.volume = VOLUME.2,
            Edge::Overview => self.overview = OVERVIEW.2,
        }
    }
}

/// The stroke of a resizable edge: an accent line while hovered or dragged.
pub fn edge_stroke(active: bool, p: &crate::theme::Palette) -> Stroke {
    if active { Stroke::new(2.0, p.accent) } else { Stroke::new(1.0, p.border) }
}

/// The drag handle on a side panel's inner edge. `panel` is the panel's outer rect from this
/// frame; the 8 px handle sits inside it (in the gap strip), so the timeline never loses a press.
pub fn side_grip(ui: &mut egui::Ui, app: &Application, sizes: &mut PanelSizes, edge: Edge, panel: Rect) {
    let p = crate::theme::palette();
    let (x0, x1) = if edge == Edge::Inspector { (panel.right() - 8.0, panel.right()) } else { (panel.left(), panel.left() + 8.0) };
    let grip = Rect::from_min_max(Pos2::new(x0, panel.top()), Pos2::new(x1, panel.bottom()));
    let resp = ui.interact(grip, ui.scope_id().with(("panel-grip", edge as u8)), Sense::click_and_drag());
    let label = if edge == Edge::Inspector { "Resize Left Inspector" } else { "Resize Side Panel" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Splitter, true, label));
    let current = panel.width();
    if resp.double_clicked() {
        sizes.reset(edge, false);
        sizes.drag = None;
        sizes.save(app);
    } else if resp.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin()).map_or(grip.center().x, |o| o.x);
        sizes.drag = Some(Drag { edge, start: current, origin, moved: false });
    }
    if let (Some(drag), Some(pos)) = (sizes.drag.filter(|d| d.edge == edge), ui.input(|i| i.pointer.interact_pos())) {
        let dx = pos.x - drag.origin;
        sizes.set(edge, false, if edge == Edge::Inspector { drag.start + dx } else { drag.start - dx });
    }
    if resp.drag_stopped() && sizes.drag.is_some_and(|d| d.edge == edge) {
        sizes.drag = None;
        sizes.save(app);
    }
    let active = resp.hovered() || resp.dragged();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        let x = if edge == Edge::Inspector { panel.right() - 3.0 } else { panel.left() + 3.0 };
        ui.painter().vline(x, panel.y_range(), edge_stroke(true, &p));
    }
}

fn overview_limit(available: f32) -> f32 {
    (available / 3.0).clamp(OVERVIEW.0, OVERVIEW.1)
}

/// The drag handle on a bottom panel's top edge (a 7 px band across the timeline). Read from
/// raw input like the Song bar splitter, because the docked Mixer's own widgets sit under it.
/// Returns true while the band is hovered or dragged (the timeline then ignores the press).
pub fn horizontal_grip(ui: &egui::Ui, app: &Application, view: &mut crate::timeline::View, timeline: Rect, top: f32, height: f32, edge: Edge) -> bool {
    let sizes = &mut view.sizes;
    if height <= 0.0 || (edge == Edge::Lower && view.mixer && (sizes.client_width(ui.ctx()) < MIN_DOCK_WIDTH || view.mixer_expanded)) {
        if sizes.drag.is_some_and(|d| d.edge == edge) {
            sizes.drag = None;
        }
        return false;
    }
    // Keep the overview handle on its own side of the divider. The volume editor
    // immediately above it accepts edits all the way down to zero.
    let (from, to) = if edge == Edge::Overview { (top, top + 5.0) } else { (top - 4.0, top + 3.0) };
    let band = Rect::from_min_max(Pos2::new(timeline.left(), from), Pos2::new(timeline.right(), to));
    let (pos, pressed, released, any_down, double) = ui.input(|i| {
        (
            i.pointer.interact_pos().or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.any_down(),
            i.pointer.button_double_clicked(egui::PointerButton::Primary),
        )
    });
    let over = pos.is_some_and(|pt| band.contains(pt)) && pos.is_none_or(|pt| ui.ctx().layer_id_at(pt).is_none_or(|l| l.order == egui::Order::Background));
    let busy = view.pressing || view.song_resizing || sizes.drag.is_some_and(|d| d.edge != edge);
    if over && double && !busy {
        sizes.reset(edge, view.mixer);
        sizes.drag = None;
        sizes.save(app);
    } else if over && pressed && !busy && sizes.drag.is_none() {
        sizes.drag = Some(Drag { edge, start: height, origin: pos.map_or(top, |p| p.y), moved: false });
    }
    let mut active = over;
    if let Some(mut drag) = sizes.drag.filter(|d| d.edge == edge) {
        active = true;
        // A click must leave the preferred height alone when the window caps the visible height.
        if let Some(pt) = pos
            && (drag.moved || pt.y != drag.origin)
        {
            drag.moved = true;
            sizes.drag = Some(drag);
            let size = drag.start - (pt.y - drag.origin);
            let size = if edge == Edge::Overview { size.min(overview_limit(timeline.height())) } else { size };
            sizes.set(edge, view.mixer, size);
        }
        if released || !any_down {
            sizes.drag = None;
            if drag.moved {
                sizes.save(app);
            }
        }
    }
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    active
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn design_c_mixer_expansion_is_temporary_and_volume_uses_its_own_height() {
        let sizes = PanelSizes { mixer: Some(275.), volume: 145., ..Default::default() };
        assert_eq!(sizes.lower_height(true, true, 850., 1920.), 420.);
        assert_eq!(sizes.lower_height(true, false, 800., 960.), 208.);
        assert_eq!(sizes.lower_height(true, false, 800., 601.), 58.);
        assert_eq!(sizes.lower_height(true, true, 800., 601.), 300.);
        assert_eq!(sizes.lower_height(false, true, 850., 1920.), 145.);
        assert_eq!(sizes.lower_height(true, false, 850., 1920.), 275.);
    }

    #[test]
    fn overview_height_defaults_on_older_layouts_and_survives_a_restart_and_small_windows() {
        let mut s: PanelSizes = serde_json::from_str(r#"{"inspector":287.0}"#).unwrap();
        assert_eq!(s.overview_height(600.), 45.);
        assert_eq!(s.inspector, 287.);
        s.set(Edge::Overview, false, 120.);
        let d = dawsu_test_support::Scratch::new("overview-size");
        s.write(&d.path("")).unwrap();
        let mut reopened = PanelSizes::read(&d.path(""));
        assert_eq!(reopened.overview_height(240.), 80.);
        assert_eq!(reopened.overview_height(600.), 120.);
        assert_eq!(reopened.volume, VOLUME.2);
        reopened.reset(Edge::Overview, false);
        assert_eq!(reopened.overview_height(600.), 45.);
    }

    #[test]
    fn sizes_clamp_to_their_ranges_and_survive_a_broken_file() {
        let mut s = PanelSizes::default();
        s.set(Edge::Inspector, false, 10.0);
        s.set(Edge::Side, false, 9_999.0);
        s.set(Edge::Lower, true, 5.0);
        s.set(Edge::Lower, false, 1_000.0);
        assert_eq!((s.inspector, s.side, s.mixer, s.volume), (INSPECTOR.0, SIDE.1, Some(MIXER.0), VOLUME.1));
        let nan = PanelSizes { inspector: f32::NAN, side: f32::INFINITY, mixer: Some(f32::NAN), volume: -3.0, ..Default::default() }.sanitized();
        assert_eq!((nan.inspector, nan.side, nan.mixer, nan.volume), (INSPECTOR.2, SIDE.2, None, VOLUME.0));
        let dir = dawsu_test_support::Scratch::new("panel-sizes-broken");
        std::fs::write(dir.path(FILE), b"{ not json").unwrap();
        assert_eq!(PanelSizes::read(&dir.path("")), PanelSizes::default(), "a broken file falls back to the defaults");
    }

    #[test]
    fn design_c_reserves_time_after_headers_and_restores_preferred_widths() {
        let wide = PanelSizes { inspector: INSPECTOR.1, side: SIDE.1, ..Default::default() };
        let sizes = PanelSizes::default();
        for (w, left, right, grid) in [
            (601., 0., 0., 461.),
            (754., 0., 0., 614.),
            (755., 195., 0., 420.),
            (756., 195., 0., 421.),
            (960., 195., 0., 625.),
            (1024., 195., 0., 689.),
            (1091., 195., 0., 756.),
            (1092., 264., 268., 420.),
            (1093., 264., 268., 421.),
            (1920., 264., 268., 1138.),
        ] {
            let layout = sizes.workspace(w, true, true);
            assert_eq!((layout.left, layout.right, layout.grid), (left, right, grid), "{w}");
        }
        assert_eq!(sizes.workspace(960., false, true).right, 195.);
        assert_eq!(sizes.workspace(960., false, false).grid, 820.);
        assert!(wide.workspace(1589., true, true).compact);
        for w in [1590., 1591., 1920.] {
            let layout = wide.workspace(w, true, true);
            assert_eq!((layout.left, layout.right), (440., 480.));
            assert!(layout.grid >= MIN_TIMELINE_W);
        }
    }

    #[test]
    fn sizes_round_trip_through_the_data_folder() {
        let dir = dawsu_test_support::Scratch::new("panel-sizes-roundtrip");
        let s = PanelSizes { inspector: 300.0, side: 320.0, mixer: Some(400.0), volume: 200.0, ..Default::default() };
        s.write(&dir.path("")).unwrap();
        assert_eq!(PanelSizes::read(&dir.path("")), s);
    }
}
