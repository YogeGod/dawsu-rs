//! The panel for public beta testers (developer tools off): the intro cards on first use, then the
//! report form. No chat with Claude, no test checklist, no mockups, no "Point at it", no "Record a
//! bug": those need the developer's Claude Code session.

use super::super::intro;
use super::*;

#[cfg(feature = "test-helper")]
pub(crate) const MUTE_LABEL: &str = "Sound";
pub(crate) const TURN_OFF_LABEL: &str = "Turn off the helper";

impl Panel {
    pub(super) fn show_public(&mut self, ctx: &egui::Context, mascot_rect: egui::Rect, palette: &theme::Palette) {
        let screen = ctx.content_rect();
        let above = mascot_rect.top() > screen.center().y;
        let on_left = mascot_rect.center().x < screen.center().x;
        let (pivot, anchor) = match (above, on_left) {
            (true, true) => (Align2::LEFT_BOTTOM, mascot_rect.left_top() - vec2(0.0, 6.0)),
            (true, false) => (Align2::RIGHT_BOTTOM, mascot_rect.right_top() - vec2(0.0, 6.0)),
            (false, true) => (Align2::LEFT_TOP, mascot_rect.left_bottom() + vec2(0.0, 6.0)),
            (false, false) => (Align2::RIGHT_TOP, mascot_rect.right_bottom() + vec2(0.0, 6.0)),
        };
        let room = if above { anchor.y - screen.top() } else { screen.bottom() - anchor.y } - MARGIN;
        let page_height = (room - PUBLIC_CHROME).floor().clamp(CHAT_HEIGHT, PAGE_MAX);
        egui::Area::new(panel_area_id()).order(Order::Tooltip).pivot(pivot).fixed_pos(anchor).show(ctx, |ui| {
            floral::paper(ui).show(ui, |ui| {
                ui.set_width(PANEL_WIDTH);
                ui.horizontal(|ui| {
                    floral::header(ui);
                    #[cfg(feature = "test-helper")]
                    super::super::build_label::show(ui, palette.muted);
                    #[cfg(not(feature = "test-helper"))]
                    ui.label(RichText::new(env!("CARGO_PKG_VERSION")).small().color(palette.muted))
                        .on_hover_text(format!("Build {}", super::super::build_id()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let minimize = ui.button("—").on_hover_text("Minimize: show only the mascot. Click the mascot to open the panel again.");
                        ui.ctx().accesskit_node_builder(minimize.id, |b| b.set_label(MINIMIZE_LABEL));
                        if minimize.clicked() {
                            self.open = false;
                        }
                    });
                });
                ui.separator();
                if self.intro_seen {
                    let report = &mut self.report;
                    egui::ScrollArea::vertical()
                        .id_salt("dawsu-test-helper-report")
                        .max_height(page_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| report.show(ui, palette));
                } else if intro::show(ui, &mut self.intro, palette) {
                    self.intro_seen = true;
                    self.intro_done = true;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    #[cfg(feature = "test-helper")]
                    {
                        let mut sound = !self.muted;
                        if ui.checkbox(&mut sound, MUTE_LABEL).on_hover_text("The mascot's voice when you open the panel or save a report.").changed() {
                            self.muted = !sound;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let off = ui.small_button(TURN_OFF_LABEL).on_hover_text("Hides the helper. Turn it on again in Preferences or the Help menu.");
                        if off.clicked() {
                            self.turn_off = true;
                        }
                    });
                });
            });
        });
    }
}
