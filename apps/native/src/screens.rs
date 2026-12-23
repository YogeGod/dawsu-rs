//! Which of the three screens fills the window under the top bar: Start, the Overview or the
//! editor (moved out of `lib.rs`).

use crate::{Native, overview_screen, perf_probe, start, theme, workspace_zones};
use eframe::egui;
use std::path::PathBuf;

impl Native {
    /// Draws the screen for this frame. Returns whether the editor opened the tool picker.
    pub(crate) fn show_screen(
        &mut self,
        ui: &mut egui::Ui,
        showing_start: bool,
        overview_ask: Option<overview_screen::Ask>,
        path: &Option<PathBuf>,
        other_modal: bool,
    ) -> bool {
        if showing_start {
            let _ = self.transport.take_jumped_ms();
            self.mixer_rect = None;
            self.zones = workspace_zones::ZoneRects::default();
            self.view.mixer = false;
            let opening = self.app.is_busy() || self.app.has_pending_open();
            self.start.takes_keys = !other_modal && !self.palette.is_open() && !self.zoom.as_ref().is_some_and(crate::zoom::Zoom::covers_list);
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::palette().canvas)).show(ui, |ui| {
                let screen = ui.max_rect();
                match start::show(ui, &mut self.app, &mut self.start) {
                    Some(start::Ask::Open(path)) => self.open_from_list(ui.ctx(), path),
                    Some(start::Ask::Preferences(tab)) => self.prefs.show_tab(tab),
                    Some(start::Ask::UndoRevert) => self.revert.ask_undo(&mut self.app),
                    Some(start::Ask::OpenMapset) if self.app.preferences().open_mapset_in_overview && !self.keys_mode => {
                        self.overview.screen = overview_screen::Screen::Overview;
                    }
                    Some(start::Ask::OpenMapset) => {}
                    None => {}
                }
                self.paint_zoom(ui, screen);
            });
            if !opening && (self.app.is_busy() || self.app.has_pending_open()) {
                self.overview.arm_origin();
            }
            false
        } else if !self.overview.is_editor() {
            // The Overview screen in place of the editor body (plan § 8.2 M3, M5).
            self.mixer_rect = None;
            self.zones = workspace_zones::ZoneRects::default();
            let screen = ui.available_rect_before_wrap();
            self.show_overview(ui, overview_ask);
            self.paint_zoom(ui, screen);
            false
        } else {
            let ctx = ui.ctx().clone();
            let picker_before = self.tool_picker.is_some();
            perf_probe::probe!("show_editor");
            let screen = ui.available_rect_before_wrap();
            self.show_editor(ui, &ctx, path, other_modal);
            self.paint_zoom(ui, screen);
            !picker_before && self.tool_picker.is_some()
        }
    }
}
