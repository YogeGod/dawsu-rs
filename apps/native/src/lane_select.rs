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
