//! Resizable workspace panels (app redesign): the Left Inspector and Side Panel widths and the
//! bottom Volume / Mixer height.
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
/// The timeline keeps at least this width between the side panels.
pub const MIN_TIMELINE_W: f32 = 420.0;
/// The file the sizes are kept in, under the data folder.
pub const FILE: &str = "panel-sizes.json";

/// Which edge a drag resizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Inspector,
    Side,
    Lower,
}

/// A drag in progress: the edge, the size when it started and the pointer's start coordinate.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    edge: Edge,
    start: f32,
    origin: f32,
}

/// Preferred panel sizes. Effective sizes also fit the window (see [`PanelSizes::side_widths`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelSizes {
    pub inspector: f32,
    pub side: f32,
    /// `None`: 60 % of the timeline, 210-300 px (the size before panels were resizable).
    pub mixer: Option<f32>,
    pub volume: f32,
    #[serde(skip)]
    drag: Option<Drag>,
}

impl Default for PanelSizes {
    fn default() -> Self {
        Self { inspector: INSPECTOR.2, side: SIDE.2, mixer: None, volume: VOLUME.2, drag: None }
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
            drag: None,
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

    /// `(inspector, side)` widths that fit a window `window_w` px wide: each in its range, and
    /// both shrunk in proportion (never under their minimum) when they would leave the timeline
    /// less than [`MIN_TIMELINE_W`].
    pub fn side_widths(&self, window_w: f32) -> (f32, f32) {
        let (l, r) = (self.inspector, self.side);
        let room = (window_w - MIN_TIMELINE_W).max(INSPECTOR.0 + SIDE.0);
        if l + r <= room {
            return (l, r);
        }
        let k = room / (l + r);
        ((l * k).max(INSPECTOR.0), (r * k).max(SIDE.0))
    }

    /// The bottom panel's height for a timeline `timeline_h` px tall (before the caller's fit).
    pub fn lower_height(&self, mixer: bool, timeline_h: f32) -> f32 {
        match (mixer, self.mixer) {
            (true, Some(h)) => h,
            (true, None) => (timeline_h * 0.60).clamp(210.0, 300.0),
            (false, _) => self.volume,
        }
    }

    fn set(&mut self, edge: Edge, mixer: bool, v: f32) {
        match edge {
            Edge::Inspector => self.inspector = v.clamp(INSPECTOR.0, INSPECTOR.1),
            Edge::Side => self.side = v.clamp(SIDE.0, SIDE.1),
            Edge::Lower if mixer => self.mixer = Some(v.clamp(MIXER.0, MIXER.1)),
            Edge::Lower => self.volume = v.clamp(VOLUME.0, VOLUME.1),
        }
    }

    fn reset(&mut self, edge: Edge, mixer: bool) {
        match edge {
            Edge::Inspector => self.inspector = INSPECTOR.2,
            Edge::Side => self.side = SIDE.2,
            Edge::Lower if mixer => self.mixer = None,
            Edge::Lower => self.volume = VOLUME.2,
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
        sizes.drag = Some(Drag { edge, start: current, origin });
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

/// The drag handle on the bottom panel's top edge (a 7 px band across the timeline). Read from
/// raw input like the Song bar splitter, because the docked Mixer's own widgets sit under it.
/// Returns true while the band is hovered or dragged (the timeline then ignores the press).
pub fn lower_grip(ui: &egui::Ui, app: &Application, view: &mut crate::timeline::View, timeline: Rect, top: f32, height: f32) -> bool {
    let sizes = &mut view.sizes;
    if height <= 0.0 {
        if sizes.drag.is_some_and(|d| d.edge == Edge::Lower) {
            sizes.drag = None;
        }
        return false;
    }
    let band = Rect::from_min_max(Pos2::new(timeline.left(), top - 4.0), Pos2::new(timeline.right(), top + 3.0));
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
    let busy = view.pressing || view.song_resizing || sizes.drag.is_some_and(|d| d.edge != Edge::Lower);
    if over && double && !busy {
        sizes.reset(Edge::Lower, view.mixer);
        sizes.drag = None;
        sizes.save(app);
    } else if over && pressed && !busy && sizes.drag.is_none() {
        sizes.drag = Some(Drag { edge: Edge::Lower, start: height, origin: pos.map_or(top, |p| p.y) });
    }
    let mut active = over;
    if let Some(drag) = sizes.drag.filter(|d| d.edge == Edge::Lower) {
        active = true;
        if let Some(pt) = pos {
            sizes.set(Edge::Lower, view.mixer, drag.start - (pt.y - drag.origin));
        }
        if released || !any_down {
            sizes.drag = None;
            sizes.save(app);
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
    fn sizes_clamp_to_their_ranges_and_survive_a_broken_file() {
        let mut s = PanelSizes::default();
        s.set(Edge::Inspector, false, 10.0);
        s.set(Edge::Side, false, 9_999.0);
        s.set(Edge::Lower, true, 5.0);
        s.set(Edge::Lower, false, 1_000.0);
        assert_eq!((s.inspector, s.side, s.mixer, s.volume), (INSPECTOR.0, SIDE.1, Some(MIXER.0), VOLUME.1));
        let nan = PanelSizes { inspector: f32::NAN, side: f32::INFINITY, mixer: Some(f32::NAN), volume: -3.0, drag: None }.sanitized();
        assert_eq!((nan.inspector, nan.side, nan.mixer, nan.volume), (INSPECTOR.2, SIDE.2, None, VOLUME.0));
        let dir = dawsu_test_support::Scratch::new("panel-sizes-broken");
        std::fs::write(dir.path(FILE), b"{ not json").unwrap();
        assert_eq!(PanelSizes::read(&dir.path("")), PanelSizes::default(), "a broken file falls back to the defaults");
    }

    #[test]
    fn side_panels_always_leave_the_timeline_420_px() {
        let wide = PanelSizes { inspector: INSPECTOR.1, side: SIDE.1, ..Default::default() };
        assert_eq!(wide.side_widths(2560.0), (INSPECTOR.1, SIDE.1));
        let (l, r) = wide.side_widths(1024.0);
        assert!(l + r <= 1024.0 - MIN_TIMELINE_W + 0.5, "{l} + {r}");
        assert!(l >= INSPECTOR.0 && r >= SIDE.0);
        assert_eq!(PanelSizes::default().side_widths(1024.0), (INSPECTOR.2, SIDE.2), "the defaults fit the minimum window");
    }

    #[test]
    fn sizes_round_trip_through_the_data_folder() {
        let dir = dawsu_test_support::Scratch::new("panel-sizes-roundtrip");
        let s = PanelSizes { inspector: 300.0, side: 320.0, mixer: Some(400.0), volume: 200.0, drag: None };
        s.write(&dir.path("")).unwrap();
        assert_eq!(PanelSizes::read(&dir.path("")), s);
    }
}
