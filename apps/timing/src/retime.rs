//! One comparison per scope and focus. Only Apply commits a grid.
use super::{TimingApp, theme::*};
use dawsu_timing_session::{Comparison, FitStats, Focus, Line, Method, Session};
use eframe::egui::{self, Button, RichText, Ui, vec2};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Dialog {
    selection: Option<(f64, f64)>,
    pub(super) focus: Focus,
    chosen: Option<Method>,
    listening: Option<Method>,
    error: Option<String>,
}

fn name(method: Method) -> &'static str {
    match method {
        Method::Auto => "Auto",
        Method::Tight => "Tight",
        Method::Flexible => "Flexible",
        Method::Steady => "Steady",
    }
}

impl TimingApp {
    pub(super) fn open_retime(&mut self) {
        let mut dialog = Dialog { selection: self.timeline.selection, ..Default::default() };
        dialog.scan(&mut self.session);
        self.retime = Some(dialog);
    }

    pub(super) fn show_retime(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.retime.take() else { return };
        let s = &mut self.session;
        let mut close = false;
        let response = modal(egui::Id::unique("re-time")).show(ctx, |ui| {
            ui.set_width(812.);
            ui.horizontal(|ui| {
                ui.heading("Re-time");
                ui.separator();
                let range = s.comparison().map(|c| c.range).or(dialog.selection);
                if let Some((a, b)) = range {
                    ui.monospace(format!("{} – {}", clock(a), clock(b)));
                }
                if dialog.selection.is_some() {
                    ui.colored_label(DIM, "First and last beats inside the selection stay fixed.");
                } else {
                    ui.colored_label(DIM, "Shift + drag on the timeline to select a passage.");
                }
            });
            if dialog.controls(ui, self.timeline.selection) {
                dialog.scan(s);
            }
            ui.separator();
            let monitor = s.drum_status() == dawsu_timing_session::DrumStatus::Ready;
            if monitor {
                super::drums::preview_monitor(ui, s, &mut self.filter);
            }
            let height = (ctx.content_rect().height() - if monitor { 244. } else { 208. }).clamp(180., 386.);
            egui::ScrollArea::vertical().max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                if let Some(p) = s.retime_progress() {
                    ui.label("Finding hits and comparing grids…");
                    ui.add(egui::ProgressBar::new(p).show_percentage());
                    ctx.request_repaint_after(Duration::from_millis(33));
                } else if let Some(c) = s.comparison() {
                    let listen = dialog.results(ui, c, s);
                    if let Some(method) = listen {
                        dialog.audition_result(method, s.audition_retime(method));
                    }
                } else {
                    ui.colored_label(AMBER, s.retime_error().or(dialog.error.as_deref()).unwrap_or("Timing changed. Scan again to compare."));
                    if ui.button("Scan again").clicked() {
                        dialog.scan(s);
                    }
                }
            });
            if s.comparison().is_some()
                && let Some(message) = &dialog.error
            {
                ui.add(egui::Label::new(RichText::new(message).color(AMBER)).truncate()).on_hover_text(message);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if add_enabled(ui, s.retime_playing(), Button::new("Stop preview")).clicked() {
                    s.stop_retime_audio();
                }
                if s.retime_playing() {
                    ui.colored_label(PLAY, format!("Listening to {}", dialog.listening.map_or("Current", name)));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let selected = dialog.chosen.filter(|m| s.comparison().is_some_and(|c| c.choices.iter().any(|o| o.method == *m && o.sheet.is_some())));
                    if enabled_ui(ui, selected.is_some(), |ui| primary(ui, "Apply")).inner.clicked()
                        && let Some(method) = selected
                    {
                        match s.apply_retime(method) {
                            Ok(()) => close = true,
                            Err(e) => dialog.error = Some(e),
                        }
                    }
                    close |= ui.button("Cancel").clicked();
                    ui.colored_label(
                        DIM,
                        selected.map_or_else(|| "Choose a grid to apply".to_owned(), |m| format!("{}  ·  One undo restores your grid", name(m))),
                    );
                });
            });
        });
        if close || response.should_close() {
            s.cancel_retime();
        } else {
            self.retime = Some(dialog);
        }
    }
}

impl Dialog {
    fn audition_result(&mut self, method: Option<Method>, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.listening = method;
                self.error = None;
            }
            Err(error) => self.error = Some(format!("Could not preview {}: {error}", method.map_or("Current", name))),
        }
    }

    fn scan(&mut self, s: &mut Session) {
        self.chosen = None;
        self.listening = None;
        self.error = s.start_retime(self.selection, self.focus).err();
    }

    fn controls(&mut self, ui: &mut Ui, selection: Option<(f64, f64)>) -> bool {
        let old = (self.selection, self.focus);
        ui.horizontal(|ui| {
            if ui.add(toggle("Whole song", self.selection.is_none())).accessible_name("Scan whole song").clicked() {
                self.selection = None;
            }
            if add_enabled(ui, selection.is_some(), toggle("Selection", self.selection.is_some()))
                .on_disabled_hover_text("Shift + drag on the timeline first")
                .clicked()
            {
                self.selection = selection;
            }
            ui.separator();
            ui.colored_label(DIM, "Find hits in");
            for (focus, label) in [(Focus::All, "All sounds"), (Focus::Bass, "Bass drum"), (Focus::High, "Snare + hats")] {
                if ui.add(toggle(label, self.focus == focus)).accessible_name(format!("Scan {label}")).clicked() {
                    self.focus = focus;
                }
            }
        });
        old != (self.selection, self.focus)
    }

    fn results(&mut self, ui: &mut Ui, c: &Comparison, s: &Session) -> Option<Option<Method>> {
        let mut listen = None;
        ui.label("Hits within 5 ms of a beat, half, third or quarter beat. More matches can mean a busier grid.");
        ui.add_space(2.);
        egui::Grid::new("timing choices").spacing([14., 6.]).striped(true).show(ui, |ui| {
            for label in ["Grid", "How it fits", "Hits matched", "Beats", "Red lines", "Preview click"] {
                ui.colored_label(DIM, label);
            }
            ui.end_row();
            ui.label(RichText::new("Current").font(semibold(13.)));
            ui.label("Your grid before applying changes");
            numbers(ui, c.current, c.attacks.len());
            if ui.button("Hear current").clicked() {
                listen = Some(None);
            }
            ui.end_row();
            for choice in &c.choices {
                let method = choice.method;
                let label = name(method);
                let available = choice.sheet.is_some();
                if add_enabled(ui, available, toggle(label, self.chosen == Some(method))).clicked() {
                    self.chosen = Some(method);
                }
                ui.vertical(|ui| {
                    ui.set_width(300.);
                    ui.spacing_mut().item_spacing.y = 1.;
                    ui.label(match method {
                        Method::Auto => "S1 finds the pulse again",
                        Method::Tight => "Follows strong hits",
                        Method::Flexible => "Fits nearby thirds and quarters of a beat",
                        Method::Steady => "Spaces beats evenly between fixed beats",
                    });
                    if !choice.note.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&choice.note).size(12.).color(if available { DIM } else { AMBER })).wrap());
                    }
                });
                if available || choice.stats != FitStats::default() {
                    numbers(ui, choice.stats, c.attacks.len());
                } else {
                    for _ in 0..3 {
                        ui.colored_label(DIM, "—");
                    }
                }
                if add_enabled(ui, available, Button::new(format!("Hear {label}"))).clicked() {
                    self.chosen = Some(method);
                    listen = Some(Some(method));
                }
                ui.end_row();
            }
        });
        if let Some(doc) = &s.song
            && let Some(choice) = c.choices.iter().find(|o| Some(o.method) == self.chosen)
            && let Some(sheet) = &choice.sheet
        {
            ui.separator();
            trace(ui, "Current lines", &doc.sheet.lines, c.range, DIM);
            trace(ui, &format!("{} lines", name(choice.method)), &sheet.lines, c.range, CYAN);
        }
        listen
    }
}

fn numbers(ui: &mut Ui, stats: FitStats, total: usize) {
    ui.monospace(format!("{} / {total}", stats.matched));
    ui.monospace(stats.beats.to_string());
    ui.monospace(stats.red_lines.to_string());
}

// Skip over dense clusters in one display pixel, even on very long songs.
fn trace(ui: &mut Ui, label: &str, lines: &[Line], (start, end): (f64, f64), color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.add_sized([100., 16.], egui::Label::new(RichText::new(label).color(color)));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.), egui::Sense::hover());
        ui.painter().rect_filled(rect, RADIUS_MARK, BG);
        let width = f64::from(rect.width().max(1.));
        let ms = (end - start).max(0.001) / width;
        let mut rest = &lines[lines.partition_point(|l| l.time_ms < start)..];
        while let Some((line, tail)) = rest.split_first() {
            if line.time_ms > end {
                break;
            }
            let x = rect.left() + ((line.time_ms - start) / ms) as f32;
            ui.painter().vline(x.min(rect.right() - 1.), rect.y_range(), (1.5, color));
            rest = &tail[tail.partition_point(|l| l.time_ms < line.time_ms + ms)..];
        }
    });
}

#[test]
fn failed_audition_keeps_the_playing_grid_until_a_successful_switch() {
    let mut dialog = Dialog::default();
    dialog.audition_result(Some(Method::Steady), Ok(()));
    dialog.audition_result(Some(Method::Tight), Err("Grid unavailable".into()));
    assert_eq!(dialog.listening, Some(Method::Steady));
    assert_eq!(dialog.error.as_deref(), Some("Could not preview Tight: Grid unavailable"));
    dialog.audition_result(None, Ok(()));
    assert_eq!(dialog.listening, None);
    assert!(dialog.error.is_none());
}
