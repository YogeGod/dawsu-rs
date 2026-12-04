//! Lane headers as a lane selection (P2-04 S1): Click, Ctrl/Cmd-click and Shift-click on a lane's
//! number strip or name pick lanes (`Application::select_lane`); selected lanes get an outline,
//! the active lane keeps its lit fill, so the two stay distinguishable.

use crate::lanes::HeaderRow;
use crate::timeline::Lanes;
use dawsu_application::Application;
use dawsu_application::lane_selection::LaneClick;
use eframe::egui::{self, Painter, Rect, Stroke, StrokeKind};

/// The click kind from the modifiers held now: Shift spans, Ctrl/Cmd toggles, else plain.
pub fn click_of(ui: &egui::Ui) -> LaneClick {
    ui.input(|i| if i.modifiers.shift { LaneClick::Range } else if i.modifiers.command || i.modifiers.ctrl { LaneClick::Toggle } else { LaneClick::Plain })
}

/// Every shown lane (scene rows) in header order, which Shift-click spans.
pub fn shown_rows(lanes: &Lanes) -> Vec<usize> {
    lanes.header.iter().filter_map(|h| match h {
        HeaderRow::Lane(i) => lanes.rows.get(*i).map(|row| row.members.clone()),
        _ => None,
    }).flatten().collect()
}

/// The selected lanes as scene rows (one pass per frame over the composer's lanes).
pub fn selected_rows(app: &Application) -> Vec<usize> {
    let Some(doc) = app.document() else { return Vec::new() };
    let picked = app.selected_lanes();
    doc.composer.lanes.iter().enumerate().filter(|(_, lane)| picked.contains(lane)).map(|(row, _)| row).collect()
}

/// The colour keys of every selected lane's row, for a colour change on a selected header.
pub fn picked_colour_keys(lanes: &Lanes, picked: &[usize]) -> Vec<String> {
    lanes.rows.iter().filter(|row| row.members.iter().any(|m| picked.contains(m))).flat_map(|row| row.member_colour_keys.clone()).collect()
}

/// A bulk remove waiting for its confirm: the map, the lanes, the history version shown, and the
/// summary the dialog shows (lanes, hits, and the lanes that will be skipped with why).
pub struct BulkDelete {
    pub map: std::path::PathBuf,
    pub lanes: Vec<dawsu_foundation::SampleIdentity>,
    pub revision: u64,
    pub lane_count: usize,
    pub hit_count: usize,
    pub skipped: Vec<String>,
}

impl BulkDelete {
    /// The pending remove for the selected lanes, or `None` without a map.
    pub fn for_selection(app: &Application) -> Option<Self> {
        let doc = app.document()?;
        let lanes = app.selected_lanes();
        let (mut lane_count, mut hit_count, mut skipped) = (0, 0, Vec::new());
        for lane in &lanes {
            match doc.composer.deletable(lane) {
                Ok(hits) => (lane_count, hit_count) = (lane_count + 1, hit_count + hits),
                Err(why) => skipped.push(format!("{} ({why})", dawsu_application::presentation::scene_lane_key(lane))),
            }
        }
        Some(Self { map: doc.path.clone(), lanes, revision: doc.composer.history.version(), lane_count, hit_count, skipped })
    }

    /// The confirm window; returns true once it is answered (either way).
    pub fn show(&self, ctx: &egui::Context, app: &mut Application) -> bool {
        let mut done = false;
        egui::Window::new("Remove lanes").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(format!("Remove {} lanes and {} hits? Undo brings them back.", self.lane_count, self.hit_count));
            if !self.skipped.is_empty() {
                ui.label(format!("Kept: {}", self.skipped.join(", ")));
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(self.lane_count > 0, egui::Button::new("Remove")).clicked() {
                    if let Err(error) = app.delete_lanes(&self.map, &self.lanes, self.revision) {
                        app.set_error(Some(error));
                    }
                    done = true;
                }
                if ui.button("Cancel").clicked() {
                    done = true;
                }
            });
        });
        done
    }
}

/// Applies a header click on a row standing for `members`.
pub fn apply(app: &mut Application, members: &[usize], click: LaneClick, shown: &[usize]) {
    let Some(doc) = app.document() else { return };
    let lanes = &doc.composer.lanes;
    let to_lanes = |rows: &[usize]| rows.iter().filter_map(|&r| lanes.get(r).cloned()).collect::<Vec<_>>();
    let (members, shown) = (to_lanes(members), to_lanes(shown));
    app.select_lane(&members, click, &shown);
}

/// The outline a selected lane's header gets, inside its rect so neighbours stay clean.
pub fn paint_selected(painter: &Painter, header: Rect) {
    painter.rect_stroke(header.shrink(1.0), 2.0, Stroke::new(1.5, crate::theme::palette().accent), StrokeKind::Inside);
}
