//! The Inspector's sections in the mapper's order, and floating ones (MAP.md W5-1, Tauri
//! `lib/inspectorDock.js` and `InspectorHead.svelte`): a section's grip drags it up or down the
//! Inspector, or out past its edge to float over the editor; the order is kept between runs.

use crate::colour::js_round;
use eframe::egui;

/// `DRAG_THRESHOLD_PX` and `DETACH_MARGIN_PX`.
pub const DRAG_THRESHOLD: f32 = 6.0;
pub const DETACH_MARGIN: f32 = 24.0;

/// `normalizeOrder`: the saved ids still known, in their order, without repeats, then the rest.
pub fn normalize_order(saved: &[String], available: &[&str]) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for id in saved.iter().chain(available.iter().map(|s| s.to_string()).collect::<Vec<_>>().iter()) {
        if available.contains(&id.as_str()) && !result.contains(id) {
            result.push(id.clone());
        }
    }
    result
}

/// `reorderIds`: `dragged` moved to `target` (rounded, kept in the list).
pub fn reorder_ids<T: PartialEq + Clone>(ids: &[T], dragged: &T, target: f64) -> Vec<T> {
    let mut list = ids.to_vec();
    let Some(from) = list.iter().position(|id| id == dragged) else { return list };
    let to = js_round(target).clamp(0.0, (list.len() - 1) as f64) as usize;
    if from != to {
        let item = list.remove(from);
        list.insert(to, item);
    }
    list
}

/// `computeDropIndex`: the first section whose middle is below the pointer, else the last.
pub fn drop_index(rects: &[(f32, f32)], pointer_y: f32, current: usize) -> usize {
    if rects.len() <= 1 {
        return current;
    }
    rects.iter().position(|&(top, bottom)| pointer_y < (top + bottom) / 2.0).unwrap_or(rects.len() - 1)
}

/// `shouldDetach`: the pointer is more than the margin left or right of the Inspector.
pub fn should_detach(pointer_x: f32, sidebar: Option<(f32, f32)>) -> bool {
    sidebar.is_some_and(|(left, right)| right - left > 0.0 && (pointer_x < left - DETACH_MARGIN || pointer_x > right + DETACH_MARGIN))
}

/// `clampFloatingPosition`: a floating section's top left, its header kept on screen (8 px in).
pub fn clamp_floating(x: f64, y: f64, width: f64, viewport: (f64, f64)) -> (f64, f64) {
    let pad = 8.0;
    let or = |v: f64, d: f64| if v.is_finite() && v > 0.0 { v } else { d };
    let (vw, vh) = (or(viewport.0, 1280.0), or(viewport.1, 720.0));
    // `Number(x) || pad`: zero or no number falls back to the padding.
    let nonzero = |v: f64| if v.is_nan() || v == 0.0 { pad } else { v };
    let w = (if width.is_nan() || width == 0.0 { 260.0 } else { width }).max(120.0).min((vw - pad * 2.0).max(120.0));
    let max_left = pad.max(vw - w - pad);
    let max_top = pad.max(vh - 40.0);
    (js_round(pad.max(max_left.min(nonzero(x)))), js_round(pad.max(max_top.min(nonzero(y)))))
}

/// The Inspector's sections, as Tauri names them (no map preview in native yet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Selection,
    Lane,
    Difficulty,
    Bookmarks,
    History,
}

impl Section {
    pub const ALL: [Section; 5] = [Section::Selection, Section::Lane, Section::Difficulty, Section::Bookmarks, Section::History];
    /// Sections docked in the Wave 2 Left Inspector (Difficulty, Bookmarks, and History live in the Right Zone).
    pub const LEFT_INSPECTOR: [Section; 2] = [Section::Selection, Section::Lane];

    pub fn id(self) -> &'static str {
        match self {
            Section::Selection => "inspector-selection",
            Section::Lane => "inspector-lane",
            Section::Difficulty => "inspector-difficulty",
            Section::Bookmarks => "inspector-bookmarks",
            Section::History => "inspector-history",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Section::Selection => "Selection",
            Section::Lane => "Sample & Routing",
            Section::Difficulty => "Difficulty",
            Section::Bookmarks => "Bookmarks",
            Section::History => "History",
        }
    }

    fn of(id: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.id() == id)
    }
}

/// Where the order is kept (Tauri keeps it in localStorage under `dawsu.inspectorOrder`).
fn order_file() -> std::path::PathBuf {
    dawsu_application::data_folder().join("inspector-order.json")
}

/// Normalizes a persisted `inspector-order.json` list to the Wave 2 Left Inspector sections,
/// gracefully dropping legacy Difficulty/Bookmarks/History entries while preserving Selection/Lane order.
pub fn normalize_left_inspector_order(saved: &[String]) -> Vec<Section> {
    let ids: Vec<&str> = Section::LEFT_INSPECTOR.iter().map(|s| s.id()).collect();
    normalize_order(saved, &ids).iter().filter_map(|id| Section::of(id)).collect()
}

/// `readSavedOrder` and `normalizeOrder`: the kept Left Inspector order, or default when absent.
fn read_order() -> Vec<Section> {
    let saved: Vec<String> = std::fs::read_to_string(order_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    normalize_left_inspector_order(&saved)
}

/// Computes the slim `10×18` drag-reorder grip placed just left of the Cubase header's right icon,
/// staying clear of both the left disclosure chevron and the right section icon.
fn grip_rect(max_rect: egui::Rect, top: f32) -> egui::Rect {
    let x = (max_rect.right() - 34.0).max(max_rect.left() + 24.0);
    egui::Rect::from_min_size(egui::pos2(x, top + 5.0), egui::vec2(10.0, 18.0))
}

/// `writeSavedOrder`: a failed write keeps the order for this run only.
fn write_order(order: &[Section]) {
    if let Ok(text) = serde_json::to_string(&order.iter().map(|s| s.id()).collect::<Vec<_>>()) {
        let _ = dawsu_foundation::safe_write::write_new(&order_file(), text.as_bytes());
    }
}

/// A grip being dragged: which section, where the press was, and whether it moved far enough.
#[derive(Clone, Copy, Debug)]
struct Drag {
    section: Section,
    grab: egui::Vec2,
    moved: bool,
}

/// The order, the floating sections (and where), and the drag under way.
#[derive(Default)]
pub struct Dock {
    order: Option<Vec<Section>>,
    floating: Vec<(Section, egui::Pos2)>,
    drag: Option<Drag>,
    /// The docked sections' tops and bottoms as last drawn.
    rects: Vec<(Section, f32, f32)>,
}

impl Dock {
    /// Creates a `Dock` seeded with the default Left Inspector section list (`[Selection, Lane]`).
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self { order: Some(Section::LEFT_INSPECTOR.to_vec()), ..Self::default() }
    }

    /// The docked Left Inspector sections in order (persisted order read once and filtered to `LEFT_INSPECTOR`).
    pub fn docked(&mut self) -> Vec<Section> {
        let floating: Vec<Section> = self.floating.iter().map(|f| f.0).collect();
        self.order
            .get_or_insert_with(read_order)
            .iter()
            .copied()
            .filter(|s| Section::LEFT_INSPECTOR.contains(s) && !floating.contains(s))
            .collect()
    }

    pub fn floating(&self) -> Vec<(Section, egui::Pos2)> {
        self.floating.clone()
    }

    pub fn begin_frame(&mut self) {
        self.rects.clear();
    }

    /// After a docked section is drawn from `top` down to `bottom`: places a slim `10×18` drag-reorder
    /// grip just left of the Cubase header's right icon so it never overlaps the left chevron.
    pub fn grip(&mut self, ui: &mut egui::Ui, section: Section, top: f32, bottom: f32) {
        self.rects.push((section, top, bottom));
        let grip = grip_rect(ui.max_rect(), top);
        let response = ui
            .interact(grip, ui.scope_id().with(("dock-grip", section.id())), egui::Sense::drag())
            .on_hover_text("Drag to move this section, or out of the Inspector to float it")
            .on_hover_cursor(egui::CursorIcon::Grab);
        let p = crate::theme::palette();
        let colour = if response.hovered() || response.dragged() { p.text } else { p.disabled };
        ui.painter().text(grip.center(), egui::Align2::CENTER_CENTER, "⠿", egui::FontId::proportional(10.5), colour);
        if response.drag_started()
            && let Some(press) = ui.input(|i| i.pointer.press_origin())
        {
            self.drag = Some(Drag { section, grab: press - egui::pos2(ui.max_rect().left(), top), moved: false });
        }
    }

    /// Follows the drag: past the Inspector's edge the section floats; on release inside, it takes
    /// the slot under the pointer and the order is kept.
    pub fn follow(&mut self, ui: &egui::Ui) {
        let Some(mut drag) = self.drag else { return };
        let (pointer, down, origin) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.pointer.press_origin()));
        let Some(pointer) = pointer else { return };
        if !drag.moved && origin.is_some_and(|o| o.distance(pointer) >= DRAG_THRESHOLD) {
            drag.moved = true;
        }
        let sidebar = ui.max_rect();
        // The sections drawn this frame, which the slots are (Selection draws nothing in Keysounds mode).
        let docked: Vec<Section> = self.rects.iter().map(|r| r.0).collect();
        let current = docked.iter().position(|s| *s == drag.section).unwrap_or(0);
        let rects: Vec<(f32, f32)> = self.rects.iter().map(|r| (r.1, r.2)).collect();
        let target = drop_index(&rects, pointer.y, current);
        if drag.moved && should_detach(pointer.x, Some((sidebar.left(), sidebar.right()))) {
            let screen = ui.ctx().content_rect();
            let at = pointer - drag.grab;
            let (left, top) = clamp_floating(f64::from(at.x), f64::from(at.y), f64::from(sidebar.width().max(240.0)), (f64::from(screen.width()), f64::from(screen.height())));
            self.floating.push((drag.section, egui::pos2(left as f32, top as f32)));
            self.drag = None;
            return;
        }
        if drag.moved && let Some(&(_, top, bottom)) = self.rects.get(target) {
            // Where the section would go: a line above (or below, for the last slot) that section.
            let y = if target > current { bottom } else { top };
            ui.painter().hline(sidebar.x_range(), y, egui::Stroke::new(2.0, ui.visuals().selection.bg_fill));
        }
        if down {
            self.drag = Some(drag);
            return;
        }
        self.drag = None;
        if drag.moved && target != current {
            let order = self.order.get_or_insert_with(read_order);
            // The slot is among the docked sections; floating ones keep their place in the order.
            let Some(&anchor) = docked.get(target) else { return };
            let to = order.iter().position(|s| *s == anchor).unwrap_or(0);
            *order = reorder_ids(order, &drag.section, to as f64);
            write_order(order);
        }
    }

    /// `dockBack`: the floating section goes back into the Inspector at its place in the order.
    pub fn dock_back(&mut self, section: Section) {
        self.floating.retain(|f| f.0 != section);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn the_dock_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/inspector-dock.json")).unwrap();
        let strings = |v: &Value| -> Vec<String> { v.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap().to_string()).collect()).unwrap_or_default() };
        let ids: Vec<&str> = Section::ALL.iter().map(|s| s.id()).collect();
        for x in c["normalize"].as_array().unwrap() {
            assert_eq!(normalize_order(&strings(&x[0]), &ids), strings(&x[1]), "{x}");
        }
        let abcd: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        for x in c["reorder"].as_array().unwrap() {
            assert_eq!(reorder_ids(&abcd, &x[0].as_str().unwrap().to_string(), x[1].as_f64().unwrap()), strings(&x[2]), "{x}");
        }
        for x in c["drop"].as_array().unwrap() {
            let rects: Vec<(f32, f32)> = x[0].as_array().unwrap().iter().map(|r| (r[0].as_f64().unwrap() as f32, r[1].as_f64().unwrap() as f32)).collect();
            assert_eq!(drop_index(&rects, x[1].as_f64().unwrap() as f32, x[2].as_u64().unwrap() as usize) as u64, x[3].as_u64().unwrap(), "{x}");
        }
        for x in c["detach"].as_array().unwrap() {
            assert_eq!(should_detach(x[0].as_f64().unwrap() as f32, Some((1000.0, 1260.0))), x[1].as_bool().unwrap(), "{x}");
        }
        assert!(!should_detach(500.0, None));
        for x in c["clamp"].as_array().unwrap() {
            let a: Vec<f64> = x[0].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
            let got = clamp_floating(a[0], a[1], a[2], (a[4], a[5]));
            assert_eq!(got, (x[1]["left"].as_f64().unwrap(), x[1]["top"].as_f64().unwrap()), "{x}");
        }
        assert_eq!((c["margin"].as_f64().unwrap() as f32, c["threshold"].as_f64().unwrap() as f32), (DETACH_MARGIN, DRAG_THRESHOLD));
    }

    #[test]
    fn legacy_five_section_order_migrates_cleanly_to_left_inspector() {
        let to_strings = |items: &[&str]| -> Vec<String> { items.iter().map(|s| (*s).to_string()).collect() };

        // Empty or default 5-section order migrates to [Selection, Lane].
        assert_eq!(normalize_left_inspector_order(&[]), vec![Section::Selection, Section::Lane]);
        let legacy_default = to_strings(&[
            "inspector-selection",
            "inspector-lane",
            "inspector-difficulty",
            "inspector-bookmarks",
            "inspector-history",
        ]);
        assert_eq!(normalize_left_inspector_order(&legacy_default), vec![Section::Selection, Section::Lane]);

        // Reordered legacy 5-section order preserves Lane-before-Selection while dropping Right Zone tabs.
        let legacy_swapped = to_strings(&[
            "inspector-bookmarks",
            "inspector-lane",
            "inspector-history",
            "inspector-selection",
            "inspector-difficulty",
        ]);
        assert_eq!(normalize_left_inspector_order(&legacy_swapped), vec![Section::Lane, Section::Selection]);

        // Unknown & duplicated entries are ignored and missing sections appended cleanly.
        let corrupt = to_strings(&["unknown-id", "inspector-difficulty", "inspector-lane", "inspector-lane"]);
        assert_eq!(normalize_left_inspector_order(&corrupt), vec![Section::Lane, Section::Selection]);

        // Dock::docked filters out any legacy sections even if injected directly.
        let mut dock = Dock { order: Some(Section::ALL.to_vec()), ..Dock::default() };
        assert_eq!(dock.docked(), vec![Section::Selection, Section::Lane]);
        assert_eq!(Dock::new().docked(), vec![Section::Selection, Section::Lane]);
    }

    #[test]
    fn dock_grip_stays_clear_of_cubase_chevron_and_right_icon() {
        let header = egui::Rect::from_min_size(egui::pos2(8.0, 40.0), egui::vec2(210.0, 28.0));
        let grip = grip_rect(header, header.top());
        let chevron_zone = egui::Rect::from_min_size(egui::pos2(header.left() + 6.0, header.top()), egui::vec2(12.0, 28.0));
        let icon_zone = egui::Rect::from_min_size(egui::pos2(header.right() - 20.5, header.top()), egui::vec2(13.0, 28.0));
        assert!(!grip.intersects(chevron_zone), "grip {grip:?} must not overlap chevron {chevron_zone:?}");
        assert!(!grip.intersects(icon_zone), "grip {grip:?} must not overlap right icon {icon_zone:?}");
        assert!(grip.top() >= header.top() && grip.bottom() <= header.bottom(), "grip must fit inside 28 px header");
    }
}
