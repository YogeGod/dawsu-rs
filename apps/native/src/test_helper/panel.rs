//! The helper's mascot and chat panel (plan S2). Both are `Order::Tooltip` areas drawn at the
//! end of the app's ROOT pass (`end_frame`), so they sit above the app's windows and modals (S0) and the app's
//! `layer_id_at(..) == Background` guards see them. Popups opened from the panel use
//! `Order::Debug`: egui puts menus and combo boxes at `Order::Foreground`, under the panel.

use super::mascot;
use super::worker::{Author, ChatLine, FromWorker, HISTORY_KEEP, ToWorker, WorkerHandle};
use crate::theme;
use eframe::egui::{self, Align2, Order, Pos2, RichText, vec2};
use std::collections::VecDeque;

pub(crate) const MASCOT_LABEL: &str = "Test helper";
pub(crate) const MESSAGE_LABEL: &str = "Message to Claude";
pub(crate) const MORE_LABEL: &str = "More";
pub(crate) const CLEAR_LABEL: &str = "Clear chat";
pub(crate) const PANEL_WIDTH: f32 = 320.0;
const CHAT_HEIGHT: f32 = 220.0;
const MARGIN: f32 = 12.0;

pub(crate) fn mascot_area_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-mascot")
}
pub(crate) fn panel_area_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-panel")
}
pub(crate) fn more_area_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-more")
}

/// The panel's state. Lives in the plugin; only the egui thread touches it.
#[derive(Default)]
pub(crate) struct Panel {
    pub(crate) open: bool,
    /// Top-left of the mascot, set when the owner drags it; `None`: bottom-right corner.
    pub(crate) mascot_at: Option<Pos2>,
    pub(crate) draft: String,
    pub(crate) lines: VecDeque<ChatLine>,
    /// One line about a problem, for example "Claude is not reading".
    pub(crate) notice: Option<String>,
    /// Why the channel is off for this run (another window owns it).
    pub(crate) channel_off: Option<String>,
    pub(crate) more_open: bool,
    /// When the last reply arrived (egui time), for the 1 s bounce.
    pub(crate) bounce_from: Option<f64>,
    reply_arrived: bool,
    focus_draft: bool,
}

impl Panel {
    /// Takes news from the worker. Runs once per pass; a repeated pass finds nothing new.
    pub(crate) fn apply(&mut self, news: FromWorker) {
        match news {
            FromWorker::History(saved) => {
                // Lines added before the history arrived stay after it.
                let newer = std::mem::take(&mut self.lines);
                self.lines = saved.into_iter().chain(newer).collect();
                self.trim();
            }
            FromWorker::Line(line) => {
                self.reply_arrived |= line.author == Author::Claude;
                self.lines.push_back(line);
                self.trim();
            }
            FromWorker::Notice(text) => self.notice = Some(text),
            FromWorker::ChannelOff(text) => self.channel_off = Some(text),
        }
    }

    fn trim(&mut self) {
        while self.lines.len() > HISTORY_KEEP {
            self.lines.pop_front();
        }
    }

    /// The mascot's square this frame.
    pub(crate) fn mascot_rect(&self, screen: egui::Rect) -> egui::Rect {
        let size = vec2(mascot::SIZE, mascot::SIZE);
        let default = screen.right_bottom() - size - vec2(MARGIN, MARGIN);
        let at = self.mascot_at.unwrap_or(default);
        let max = (screen.right_bottom() - size).max(screen.min);
        egui::Rect::from_min_size(at.clamp(screen.min, max), size)
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, worker: Option<&WorkerHandle>) {
        let now = ctx.input(|i| i.time);
        if std::mem::take(&mut self.reply_arrived) {
            self.bounce_from = Some(now);
        }
        let palette = theme::palette();
        let screen = ctx.content_rect();
        let mascot_rect = self.mascot_rect(screen);
        egui::Area::new(mascot_area_id()).order(Order::Tooltip).fixed_pos(mascot_rect.min).show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(mascot_rect.size(), egui::Sense::click_and_drag());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, MASCOT_LABEL));
            if response.dragged() {
                self.mascot_at = Some(mascot_rect.min + response.drag_delta());
            } else if response.clicked() {
                self.open = !self.open;
                self.focus_draft = self.open;
            }
            mascot::paint(ui.painter(), rect, &palette, mascot::pose(now, self.open, self.bounce_from));
        });
        if self.open {
            self.show_panel(ctx, worker, mascot_rect, &palette);
        } else {
            self.more_open = false;
        }
        if let Some(delay) = mascot::next_repaint(now, self.open, self.bounce_from) {
            ctx.request_repaint_after(delay);
        }
    }

    fn show_panel(&mut self, ctx: &egui::Context, worker: Option<&WorkerHandle>, mascot_rect: egui::Rect, palette: &theme::Palette) {
        // Above the mascot, right edges lined up; below it when the mascot is near the top.
        let above = mascot_rect.top() > ctx.content_rect().center().y;
        let (pivot, anchor) = if above {
            (Align2::RIGHT_BOTTOM, mascot_rect.right_top() - vec2(0.0, 6.0))
        } else {
            (Align2::RIGHT_TOP, mascot_rect.right_bottom() + vec2(0.0, 6.0))
        };
        let mut more_button = None;
        egui::Area::new(panel_area_id()).order(Order::Tooltip).pivot(pivot).fixed_pos(anchor).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(PANEL_WIDTH);
                ui.horizontal(|ui| {
                    ui.strong("dawsu! TEST helper");
                    ui.label(RichText::new(super::build_id()).small().color(palette.muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let more = ui.button(MORE_LABEL);
                        if more.clicked() {
                            self.more_open = !self.more_open;
                        }
                        more_button = Some(more.rect);
                    });
                });
                if let Some(text) = self.channel_off.as_ref().or(self.notice.as_ref()) {
                    ui.label(RichText::new(text).color(palette.warning));
                }
                ui.separator();
                // A fixed height: new lines never move the header or the box (the panel grows
                // up from the mascot, so a growing chat would shift every button under the pointer).
                egui::ScrollArea::vertical().min_scrolled_height(CHAT_HEIGHT).max_height(CHAT_HEIGHT).stick_to_bottom(true).auto_shrink([false, false]).show(
                    ui,
                    |ui| {
                        if self.lines.is_empty() {
                            ui.label(RichText::new("Write what you see. Claude answers here.").color(palette.muted));
                        }
                        for line in &self.lines {
                            let who = match (line.author, line.earlier) {
                                (Author::You, _) => "You",
                                (Author::Claude, false) => "Claude",
                                (Author::Claude, true) => "Claude (earlier reply)",
                            };
                            ui.label(RichText::new(who).small().color(palette.muted));
                            ui.label(&line.text);
                        }
                    },
                );
                ui.separator();
                let can_send = self.channel_off.is_none();
                ui.horizontal(|ui| {
                    let edit =
                        ui.add_enabled(can_send, egui::TextEdit::singleline(&mut self.draft).hint_text("Write to Claude").desired_width(PANEL_WIDTH - 64.0));
                    ui.ctx().accesskit_node_builder(edit.id, |b| b.set_label(MESSAGE_LABEL));
                    if std::mem::take(&mut self.focus_draft) {
                        edit.request_focus();
                    }
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let send = ui.add_enabled(can_send && !self.draft.trim().is_empty(), egui::Button::new("Send"));
                    if send.clicked() || enter {
                        self.send_draft(worker);
                        edit.request_focus();
                    }
                });
            });
        });
        if self.more_open
            && let Some(button) = more_button
        {
            self.show_more(ctx, worker, button);
        }
    }

    fn send_draft(&mut self, worker: Option<&WorkerHandle>) {
        let text = self.draft.trim().to_owned();
        if text.is_empty() || self.channel_off.is_some() {
            return;
        }
        self.draft.clear();
        self.lines.push_back(ChatLine { author: Author::You, text: text.clone(), earlier: false });
        self.trim();
        if let Some(worker) = worker {
            worker.send(ToWorker::Chat(text));
        }
    }

    /// The "More" menu, hand-built on `Order::Debug` so it is drawn over the panel.
    fn show_more(&mut self, ctx: &egui::Context, worker: Option<&WorkerHandle>, button: egui::Rect) {
        let menu =
            egui::Area::new(more_area_id()).order(Order::Debug).pivot(Align2::RIGHT_TOP).fixed_pos(button.right_bottom() + vec2(0.0, 4.0)).show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    if ui.button(CLEAR_LABEL).clicked() {
                        self.lines.clear();
                        if let Some(worker) = worker {
                            worker.send(ToWorker::ClearHistory);
                        }
                        self.more_open = false;
                    }
                });
            });
        let clicked_outside =
            ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| !menu.response.rect.contains(p) && !button.contains(p)));
        if clicked_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.more_open = false;
        }
    }
}
