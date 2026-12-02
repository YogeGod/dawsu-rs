//! The edit dialogs (Tauri `showTimelineEdit` in `editor/dialogs-edit.js`): Quantize…, Repeat…,
//! Pattern stamp…, Edit range… and Scale by volume…. The editor asks for one by name
//! (`requested_edit`) when its command runs; Apply sends the edit (`apply_timeline_edit`, or
//! `pattern_stamp`), Cancel or closing drops the request (`cancel_timeline_edit`).

use crate::inspector::{active_bar_ms, rhythm_presets};
use dawsu_application::{Application, PatternStampOptions, RangeOperation, TimelineEdit, VolumeScope, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::path::PathBuf;

/// The open dialog's fields, as Tauri's inputs start them.
#[derive(Default)]
pub struct EditDialog {
    kind: Option<&'static str>,
    path: PathBuf,
    strength: f64,
    copies: u32,
    gap: u32,
    count: u32,
    step_ms: f64,
    preset: &'static str,
    snap_to_objects: bool,
    quantize_volumes: bool,
    operation: usize,
    offset: f64,
    scope: usize,
    low: u32,
    high: u32,
    percent: f64,
    fail: String,
}

const OPERATIONS: [(&str, RangeOperation); 3] = [("Copy", RangeOperation::Copy), ("Move", RangeOperation::Move), ("Delete", RangeOperation::Delete)];
const SCOPES: [(&str, VolumeScope); 3] = [("Selected hits", VolumeScope::Selected), ("Lanes of selected hits", VolumeScope::SelectedLanes), ("All hits", VolumeScope::All)];

/// What Apply sends, or the message when a field is out of range (Tauri's checks).
enum Apply {
    Edit(TimelineEdit),
    Stamp(PatternStampOptions),
}

impl EditDialog {
    fn start(kind: &'static str, app: &Application, scene: &SceneSnapshot) -> Option<Self> {
        let path = scene.path.clone();
        let bar = active_bar_ms(scene.pattern_stamp_step, None, None);
        let base = EditDialog { kind: Some(kind), path, ..EditDialog::default() };
        Some(match kind {
            "quantize" => EditDialog { strength: app.quantize_strength(), ..base },
            "repeat" => EditDialog { copies: 1, gap: scene.repeat_gap.unwrap_or(1), ..base },
            "pattern_stamp" => EditDialog { count: 4, step_ms: (bar * 1000.0).round() / 1000.0, preset: "bar", snap_to_objects: true, ..base },
            "range" => {
                let [start, end] = scene.range?;
                EditDialog { offset: ((end - start) * 1000.0).round() / 1000.0, ..base }
            }
            "scale" => EditDialog { scope: if scene.selection.as_ref().is_some_and(|s| s.count > 0) { 0 } else { 2 }, low: 1, high: 100, percent: 100.0, ..base },
            _ => return None,
        })
    }

    fn check(&self) -> Result<Apply, &'static str> {
        Ok(match self.kind {
            Some("quantize") if (1.0..=100.0).contains(&self.strength) => Apply::Edit(TimelineEdit::Quantize(self.strength)),
            Some("quantize") => return Err("Enter a strength from 1% to 100%."),
            Some("repeat") if (1..=64).contains(&self.copies) && (1..=1024).contains(&self.gap) => Apply::Edit(TimelineEdit::Repeat { copies: self.copies, gap_steps: self.gap }),
            Some("repeat") => return Err("Enter 1–64 copies and a gap of 1–1024 steps."),
            Some("pattern_stamp") if (1..=64).contains(&self.count) && self.step_ms.is_finite() && self.step_ms > 0.0 => {
                Apply::Stamp(PatternStampOptions { repeat_count: self.count as usize, step_ms: self.step_ms, snap_to_objects: self.snap_to_objects, quantize_volumes: self.quantize_volumes, ..PatternStampOptions::default() })
            }
            Some("pattern_stamp") => return Err("Enter 1–64 repeats and a positive step in milliseconds."),
            Some("range") => {
                let (_, operation) = OPERATIONS[self.operation];
                let offset = if matches!(operation, RangeOperation::Delete) { 0.0 } else { self.offset };
                if !offset.is_finite() {
                    return Err("Enter a time offset in milliseconds.");
                }
                Apply::Edit(TimelineEdit::Range { operation, offset, rows: None })
            }
            Some("scale") if self.low <= 100 && self.high <= 100 && self.percent.is_finite() && self.percent >= 0.0 => {
                Apply::Edit(TimelineEdit::Scale { scope: SCOPES[self.scope].1, low: self.low as i32, high: self.high as i32, percent: self.percent })
            }
            Some("scale") => return Err("Enter volumes from 0% to 100% and a scale of at least 0%."),
            _ => return Err(""),
        })
    }

    /// Opens the dialog the editor asks for and draws it.
    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application, scene: Option<&SceneSnapshot>) {
        if self.kind.is_none()
            && let (Some(kind), Some(scene)) = (app.requested_edit(), scene)
        {
            match EditDialog::start(kind, app, scene) {
                Some(dialog) => *self = dialog,
                None => app.cancel_timeline_edit(),
            }
        }
        let Some(kind) = self.kind else { return };
        let (title, button) = match kind {
            "quantize" => ("Quantize", "Quantize"),
            "repeat" => ("Repeat", "Repeat"),
            "pattern_stamp" => ("Pattern stamp", "Stamp"),
            "range" => ("Edit range", "Apply"),
            _ => ("Scale by volume", "Scale"),
        };
        let mut open = true;
        let (mut apply, mut cancel) = (false, false);
        let spec = crate::chrome::ModalSpec::new("timeline-edit", title, 440.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                let row = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui, egui::Id)| {
                    ui.horizontal(|ui| {
                        let label_id = ui.add_sized([150.0, 18.0], egui::Label::new(label)).id;
                        add(ui, label_id);
                    });
                };
                match kind {
                    "quantize" => row(ui, "Strength (%)", &mut |ui, label_id| {
                        ui.add(egui::DragValue::new(&mut self.strength).range(1.0..=100.0)).labelled_by(label_id);
                    }),
                    "repeat" => {
                        row(ui, "Copies", &mut |ui, label_id| {
                            ui.add(egui::DragValue::new(&mut self.copies).range(1..=64)).labelled_by(label_id);
                        });
                        row(ui, "Gap in snap steps", &mut |ui, label_id| {
                            ui.add(egui::DragValue::new(&mut self.gap).range(1..=1024)).labelled_by(label_id);
                        });
                    }
                    "pattern_stamp" => {
                        ui.horizontal_wrapped(|ui| {
                            for preset in rhythm_presets(active_bar_ms(scene.and_then(|s| s.pattern_stamp_step), None, None), 4.0) {
                                if ui.add(egui::Button::selectable(self.preset == preset.id, preset.label)).on_hover_text(preset.title).clicked() {
                                    self.preset = preset.id;
                                    self.count = preset.count as u32;
                                    self.step_ms = preset.step_ms;
                                }
                            }
                        });
                        row(ui, "Repeats", &mut |ui, label_id| {
                            ui.add(egui::DragValue::new(&mut self.count).range(1..=64)).labelled_by(label_id);
                        });
                        row(ui, "Step (ms)", &mut |ui, label_id| {
                            ui.add(egui::DragValue::new(&mut self.step_ms).range(0.001..=f64::MAX).speed(1.0)).labelled_by(label_id);
                        });
                        crate::chrome::switch_row(ui, &mut self.snap_to_objects, "Snap to gameplay objects", true);
                        crate::chrome::switch_row(ui, &mut self.quantize_volumes, "Quantize volumes (35 / 70 / 100%)", true);
                    }
                    "range" => {
                        row(ui, "Operation", &mut |ui, label_id| {
                            egui::ComboBox::from_id_salt("range-operation").selected_text(OPERATIONS[self.operation].0).show_ui(ui, |ui| {
                                for (i, (label, _)) in OPERATIONS.iter().enumerate() {
                                    ui.selectable_value(&mut self.operation, i, *label);
                                }
                            }).response.labelled_by(label_id);
                        });
                        let delete = self.operation == 2;
                        row(ui, "Offset (ms)", &mut |ui, label_id| {
                            ui.add_enabled(!delete, egui::DragValue::new(&mut self.offset).speed(1.0)).labelled_by(label_id);
                        });
                    }
                    _ => {
                        row(ui, "Applies to", &mut |ui, label_id| {
                            egui::ComboBox::from_id_salt("scale-scope").selected_text(SCOPES[self.scope].0).show_ui(ui, |ui| {
                                for (i, (label, _)) in SCOPES.iter().enumerate() {
                                    ui.selectable_value(&mut self.scope, i, *label);
                                }
                            }).response.labelled_by(label_id);
                        });
                        row(ui, "From volume (%)", &mut |ui, label_id| {
                            ui.add(egui::DragValue::new(&mut self.low).range(0..=100)).labelled_by(label_id);
                        });
                        row(ui, "To volume (%)", &mut |ui, label_id| {
                            ui.add(egui::DragValue::new(&mut self.high).range(0..=100)).labelled_by(label_id);
                        });
                        row(ui, "Scale by (%)", &mut |ui, label_id| {
                            ui.add(egui::DragValue::new(&mut self.percent).range(0.0..=f64::MAX)).labelled_by(label_id);
                        });
                        ui.label(RichText::new("Every sound it applies to is scaled by the same factor, so their balance stays. A sound that reaches 1% or 100% stops there; a silent sound stays silent.").small().color(crate::theme::palette().muted));
                    }
                }
                if !self.fail.is_empty() {
                    ui.label(RichText::new(&self.fail).color(crate::theme::palette().error));
                }
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    apply = crate::chrome::primary_button(ui, button, !app.is_busy()).clicked();
                    cancel = crate::chrome::secondary_button(ui, "Cancel", true).clicked();
                });
            });
        });
        if apply {
            match self.check() {
                Err(message) => self.fail = message.into(),
                Ok(Apply::Edit(edit)) => {
                    let path = self.path.clone();
                    *self = EditDialog::default();
                    app.apply_timeline_edit(&path, edit);
                }
                Ok(Apply::Stamp(options)) => {
                    *self = EditDialog::default();
                    app.pattern_stamp(options);
                }
            }
        } else if cancel || !open {
            *self = EditDialog::default();
            app.cancel_timeline_edit();
        }
    }

    pub fn is_open(&self) -> bool {
        self.kind.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's Apply checks: each dialog's fields within their ranges, else its message.
    #[test]
    fn apply_checks_the_fields_as_tauri_does() {
        let d = |kind, f: &dyn Fn(&mut EditDialog)| {
            let mut dialog = EditDialog { kind: Some(kind), copies: 1, gap: 1, count: 4, step_ms: 500.0, strength: 100.0, high: 100, percent: 100.0, ..EditDialog::default() };
            f(&mut dialog);
            dialog.check().err()
        };
        assert_eq!(d("quantize", &|x| x.strength = 50.0), None);
        assert_eq!(d("quantize", &|x| x.strength = 0.5), Some("Enter a strength from 1% to 100%."));
        assert_eq!(d("repeat", &|x| x.copies = 65), Some("Enter 1–64 copies and a gap of 1–1024 steps."));
        assert_eq!(d("repeat", &|x| x.gap = 0), Some("Enter 1–64 copies and a gap of 1–1024 steps."));
        assert_eq!(d("pattern_stamp", &|x| x.step_ms = 0.0), Some("Enter 1–64 repeats and a positive step in milliseconds."));
        assert_eq!(d("range", &|x| x.offset = f64::NAN), Some("Enter a time offset in milliseconds."));
        assert_eq!(d("range", &|x| { x.offset = f64::NAN; x.operation = 2 }), None, "Delete needs no offset");
        assert_eq!(d("scale", &|x| x.high = 101), Some("Enter volumes from 0% to 100% and a scale of at least 0%."));
        assert_eq!(d("scale", &|x| x.percent = -1.0), Some("Enter volumes from 0% to 100% and a scale of at least 0%."));
    }
}
