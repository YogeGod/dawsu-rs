use super::*;
use crate::{chrome, theme};
use egui::{Align2, FontId, Rect, RichText, pos2, vec2};

fn timeline(ui: &mut egui::Ui, r: &Reminder) {
    let p = theme::palette();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 55.), egui::Sense::hover());
    let paint = ui.painter();
    paint.rect_filled(rect, theme::CONTROL, p.canvas);
    let wave = rect.shrink(5.);
    let y = wave.center().y;
    paint.hline(wave.x_range(), y, egui::Stroke::new(1., p.major));
    let step = wave.width() / r.peaks.len().max(1) as f32;
    let max = r.peaks.iter().copied().max().unwrap_or(0).max(1) as f32;
    for (i, peak) in r.peaks.iter().enumerate() {
        let x = wave.left() + step * (i as f32 + 0.5);
        let a = wave.height() * 0.49 * (*peak as f32 / max);
        paint.vline(x, y - a..=y + a, egui::Stroke::new((step - 0.8).max(1.), p.teal));
    }
    let ms = r.hit.anchor.ms;
    let x = wave.left() + wave.width() * (ms as f32 / r.duration_ms.max(1) as f32).min(1.);
    paint.vline(x, rect.y_range(), egui::Stroke::new(1.5, p.clap));
    let badge = Rect::from_center_size(pos2(x.clamp(rect.left() + 27., rect.right().max(rect.left() + 54.) - 27.), y), vec2(48., 19.));
    paint.rect_filled(badge, theme::RADIUS_MARK, p.kick);
    paint.text(
        badge.center(),
        Align2::CENTER_CENTER,
        format!("{}:{:02}", ms / 60000, ms / 1000 % 60),
        FontId::monospace(11.),
        crate::schemes::text_on(p.canvas, p.kick),
    );
}
impl Feedback {
    pub(crate) fn reminders(&mut self, ui: &mut egui::Ui, app: &mut Application) {
        if !self.write_failed() && (self.error.is_some() || self.message.is_some()) {
            self.status(ui);
        }
        if !self.book.copies.iter().any(|c| c.reminder.is_some()) {
            return;
        }
        let p = theme::palette();
        let mut resume = None;
        let enabled = self.job.is_none() && !self.dirty && !app.is_busy() && self.jump.is_none() && self.error.is_none();
        let height = (ui.available_height() * 0.42).clamp(128., 305.);
        egui::ScrollArea::vertical().id_salt("start-reminders").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            for c in &mut self.book.copies {
                let Some(r) = &mut c.reminder else { continue };
                let mut clear = false;
                ui.push_id(input_id("reminder", &c.key), |ui| {
                    egui::Frame::new()
                        .outer_margin(10)
                        .inner_margin(13)
                        .stroke(egui::Stroke::new(1., p.major))
                        .fill(p.panel)
                        .corner_radius(theme::RADIUS_PANEL)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let song = |ui: &mut egui::Ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(if r.song.is_empty() { "Next time" } else { &r.song }).font(theme::semibold(18.)))
                                        .on_hover_text(c.key.path.display().to_string());
                                    ui.colored_label(p.accent_text(), &r.hit.diff);
                                    ui.label(
                                        RichText::new(format!("{}:{:02}", r.duration_ms / 60000, r.duration_ms / 1000 % 60)).monospace().color(p.secondary),
                                    );
                                });
                                ui.add_space(8.);
                                timeline(ui, r);
                            };
                            let wide = ui.available_width() >= 800.;
                            let mut save = None;
                            let mut details = |ui: &mut egui::Ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new("Pick up here").font(theme::semibold(14.)).color(p.secondary));
                                    ui.colored_label(p.clap, "◆");
                                    ui.label(&r.hit.label);
                                    ui.label(RichText::new(clock(r.hit.anchor.ms as f64)).monospace().color(p.focus_text()));
                                });
                                ui.add_space(3.);
                                if let Some((_, text)) = self.editing.as_mut().filter(|(key, _)| key == &c.key) {
                                    ui.add(
                                        egui::TextEdit::singleline(text).id(input_id("edit-reminder", &c.key)).char_limit(1024).desired_width(f32::INFINITY),
                                    );
                                    let mut cancel = false;
                                    ui.horizontal_wrapped(|ui| {
                                        if chrome::primary_button(ui, "Save reminder", enabled && !text.trim().is_empty()).clicked() {
                                            save = Some(text.clone());
                                        }
                                        cancel = chrome::secondary_button(ui, "Cancel", true).clicked();
                                    });
                                    if cancel || save.is_some() {
                                        self.editing = None;
                                    }
                                } else {
                                    ui.add(egui::Label::new(RichText::new(&r.text).font(theme::semibold(17.))).wrap());
                                    ui.add_space(6.);
                                    ui.horizontal_wrapped(|ui| {
                                        let active = enabled && self.editing.is_none();
                                        if chrome::primary_button(ui, "Resume hit", active).clicked() {
                                            resume = Some((c.key.clone(), r.hit.clone()));
                                        }
                                        if chrome::secondary_button(ui, "Edit reminder", active).clicked() {
                                            self.editing = Some((c.key.clone(), r.text.clone()));
                                            ui.memory_mut(|m| m.request_focus(input_id("edit-reminder", &c.key)));
                                        }
                                        clear = confirm_clear(chrome::secondary_button(ui, "Clear", active), "reminder");
                                    });
                                }
                            };
                            if wide {
                                ui.scope(|ui| {
                                    ui.spacing_mut().item_spacing.x = 32.;
                                    ui.columns(2, |cols| {
                                        for col in &mut *cols {
                                            col.spacing_mut().item_spacing.x = 8.;
                                        }
                                        song(&mut cols[0]);
                                        details(&mut cols[1]);
                                        let x = cols[0].max_rect().right() + 16.;
                                        let y = cols[0].min_rect().union(cols[1].min_rect()).y_range();
                                        cols[0].painter().vline(x, y, egui::Stroke::new(1., p.major));
                                    });
                                });
                            } else {
                                song(ui);
                                ui.separator();
                                details(ui);
                            }
                            if let Some(text) = save {
                                r.text = text;
                                self.dirty = true;
                            }
                        });
                });
                if clear {
                    c.reminder = None;
                    self.dirty = true;
                }
            }
        });
        if let Some((key, t)) = resume {
            self.begin(app, key, t);
        }
    }
}
