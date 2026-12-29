use super::{TimingApp, theme::*};
use dawsu_timing_session::{Count, Edit, Scope};
use eframe::egui::{self, Button, DragValue, RichText, Ui};

fn card(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    ui.add_space(2.);
    ui.label(RichText::new(title).font(semibold(13.)));
    egui::Frame::NONE.fill(CARD).stroke(egui::Stroke::new(1., EDGE)).corner_radius(RADIUS_PANEL).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
}

impl TimingApp {
    pub(super) fn inspector(&mut self, ui: &mut Ui) {
        let at_ms = self.session.player.position_ms();
        card(ui, "What I found", |ui| self.findings(ui, at_ms));
        card(ui, "Is this the right speed?", |ui| self.tempo(ui, at_ms));
        card(ui, "This beat", |ui| {
            ui.horizontal(|ui| {
                for (label, edit, help) in [
                    ("Confirm", Edit::Confirm { at_ms }, "Mark this beat as checked   Enter"),
                    ("Lock", Edit::Lock { at_ms }, "Lock or unlock   L"),
                    ("Split", Edit::Split { at_ms }, "Start a new red line here"),
                    ("Delete", Edit::Delete { at_ms }, "Remove the selected timing edit"),
                ] {
                    if ui.button(label).on_hover_text(help).clicked() {
                        self.session.edit(edit);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Move all");
                ui.add(DragValue::new(&mut self.nudge).range(1..=999).suffix(" ms"));
                for (label, delta_ms) in [("Earlier", -self.nudge), ("Later", self.nudge)] {
                    if ui.button(label).clicked() {
                        self.session.edit(Edit::Shift { delta_ms });
                    }
                }
            });
        });
        card(ui, "Marked stretch", |ui| {
            if let Some((start_ms, end_ms)) = self.timeline.selection {
                ui.horizontal(|ui| {
                    ui.monospace(format!("{} - {}", clock(start_ms), clock(end_ms)));
                    if ui.button("Clear").clicked() {
                        self.timeline.selection = None;
                    }
                });
                if ui.button("Make this one red line").clicked() {
                    self.session.edit(Edit::Straighten { start_ms, end_ms });
                }
                ui.horizontal(|ui| {
                    ui.add(DragValue::new(&mut self.tolerance).range(3.0..=15.0).speed(0.1).suffix(" ms"))
                        .on_hover_text("How close the beats should be to the drums");
                    if ui.button("Fit closer to drums").clicked() {
                        self.session.edit(Edit::Tighten { start_ms, end_ms, tolerance_ms: self.tolerance });
                    }
                });
            } else {
                ui.colored_label(DIM, "Shift + drag across the song to straighten a passage or fit it closer to the drums.");
            }
        });
        card(ui, "osu! time", |ui| {
            ui.horizontal(|ui| {
                ui.label("Sound minus");
                let mut shift = self.shift_drag.unwrap_or(self.session.shift_ms);
                let r = ui.add(DragValue::new(&mut shift).speed(0.1).suffix(" ms").update_while_editing(false));
                if r.dragged() {
                    self.shift_drag = Some(shift);
                } else if r.drag_stopped() || r.changed() {
                    self.shift_drag = None;
                    if shift != self.session.shift_ms {
                        self.session.set_shift(shift);
                    }
                }
            });
            ui.colored_label(DIM, "This moves the exported lines. The click stays on the sound.");
        });
    }

    fn findings(&mut self, ui: &mut Ui, at_ms: f64) {
        let Some(doc) = &self.session.song else { return };
        let lines = &doc.sheet.lines;
        let mut seek = None;
        let mut map = false;
        let mut auto = false;
        if doc.source.map_path.is_some() {
            ui.horizontal(|ui| {
                map = ui.button("Use map timing").clicked();
                auto = add_enabled(ui, !doc.analysis.lines.is_empty(), Button::new("Use detected")).clicked();
            });
            if doc.source.different > 0 {
                ui.colored_label(AMBER, format!("{} difficulties have other timing.", doc.source.different));
            }
        } else if !doc.analysis.lines.is_empty() && ui.button("Use detected timing").on_hover_text("Return to the timing found in the song").clicked() {
            auto = true;
        }
        if lines.is_empty() {
            ui.colored_label(AMBER, "No beat grid yet");
            ui.label("Tap along or type the BPM. Seek to the first drum and press 1.");
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} red line{}", lines.len(), if lines.len() == 1 { "" } else { "s" })).font(semibold(15.)));
                ui.colored_label(DIM, format!("{} to check", doc.checks.len()));
            });
            let current = lines.partition_point(|l| l.time_ms <= at_ms).saturating_sub(1);
            egui::ScrollArea::vertical().id_salt("lines").max_height(84.).show_rows(ui, 23., lines.len(), |ui, range| {
                for i in range {
                    let line = lines[i];
                    let label = format!("{}   {:>7.2}   {}/4", clock(line.time_ms), line.bpm(), line.meter);
                    if ui.selectable_label(i == current, RichText::new(label).monospace().color(if current == i { CYAN } else { INK })).clicked() {
                        seek = Some(line.time_ms);
                    }
                }
            });
            let next = doc.checks.partition_point(|c| c.time_ms < at_ms - 1.);
            if let Some(check) = doc.checks.get(next).or_else(|| doc.checks.first()) {
                let label = format!("{}   {}", clock(check.time_ms), check.reason);
                ui.add(egui::Label::new(RichText::new(&label).color(AMBER)).truncate()).on_hover_text(label);
            }
        }
        let has_checks = !doc.checks.is_empty();
        if map {
            self.session.use_map();
        }
        if auto {
            self.session.use_analysis();
        }
        if let Some(ms) = seek {
            self.session.seek(ms);
            self.timeline.follow();
        }
        enabled_ui(ui, has_checks, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Worst spot").clicked() {
                    self.check(true);
                }
                if primary(ui, "Next to check   N").on_hover_text("Listen every fourth bar and at doubtful spots").clicked() {
                    self.check(false);
                }
            });
        });
    }

    fn tempo(&mut self, ui: &mut Ui, at_ms: f64) {
        let beat = self.session.song.as_ref().and_then(|d| d.beat_at(at_ms));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.scope, Scope::Song, "Whole song");
            ui.selectable_value(&mut self.scope, Scope::FromHere, "From here");
        });
        let scope = self.scope;
        ui.horizontal(|ui| {
            let mut bpm = self.bpm.unwrap_or_else(|| beat.map_or(120., |b| 60000. / b.beat_ms));
            if ui.add(DragValue::new(&mut bpm).speed(0.05).range(30.0..=600.0).fixed_decimals(3).suffix(" BPM")).changed() {
                self.bpm = Some(bpm);
            }
            if ui.button("Set BPM").clicked() {
                self.session.edit(Edit::Tempo { at_ms, bpm, scope });
                self.bpm = None;
            }
        });
        if let Some(bpm) = self.hint
            && ui.button(format!("Use tap   {bpm:.2} BPM")).clicked()
        {
            self.session.edit(Edit::Tempo { at_ms, bpm, scope });
            self.hint = None;
            self.bpm = None;
        }
        ui.horizontal(|ui| {
            let mut meter = self.meter.unwrap_or_else(|| beat.map_or(4, |b| b.meter));
            if ui.add(DragValue::new(&mut meter).range(1..=32).suffix(" beats / bar")).changed() {
                self.meter = Some(meter);
            }
            if ui.button("Set meter").clicked() {
                self.session.edit(Edit::Meter { at_ms, meter, scope });
                self.meter = None;
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, count) in [
                ("Half", Count::Half),
                ("Double", Count::Double),
                ("3:2", Count::ThreeForTwo),
                ("2:3", Count::TwoForThree),
                ("Half a beat later", Count::Later),
            ] {
                if ui.button(label).clicked() {
                    self.session.edit(Edit::Count { at_ms, count, scope });
                    self.bpm = None;
                }
            }
        });
    }
}
