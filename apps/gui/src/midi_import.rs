//! File › Import MIDI…: pick a `.mid`, choose its tracks and options, and the backend adds the hits
//! to the lanes as one undo step (`apply_midi_import`), matched through the drum map when one is on.

use dawsu_application::{Application, MidiImportOptions, MidiInspectResult, drum_view::DrumView};
use eframe::egui::{self, RichText};
use std::collections::BTreeMap;

/// `importArgs`: the picked tracks in order; an offset that is no number is 0.
pub fn import_args(path: &str, tracks: &[usize], use_beatmap_tempo: bool, offset_ms: &str, snap: bool, velocity_as_volume: bool) -> MidiImportOptions {
    let mut tracks = tracks.to_vec();
    tracks.sort_unstable();
    let offset = offset_ms.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0);
    MidiImportOptions { path: path.into(), tracks, use_beatmap_tempo, offset_ms: offset, snap, velocity_as_volume, picked_lanes: BTreeMap::new() }
}

/// The Offset field as a number of ms: empty is 0, text that is no finite number is `None`.
pub fn parse_offset(offset_ms: &str) -> Option<f64> {
    let trimmed = offset_ms.trim();
    if trimmed.is_empty() {
        return Some(0.0);
    }
    trimmed.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// `importToast`'s body: how many hits were added and skipped, and how to undo. With no hit
/// added nothing was changed, so there is nothing to undo (UX review M2).
pub fn import_message(added: usize, skipped: usize) -> String {
    let skipped = if skipped > 0 { format!(" ({skipped} skipped)") } else { String::new() };
    if added == 0 {
        return format!("No hits added{skipped}.");
    }
    format!("Added {added} hit{}{skipped}. Press Ctrl+Z to undo.", if added == 1 { "" } else { "s" })
}

/// The notes of the picked tracks that the drum kit has no drum for, with how often each comes.
fn unmatched_notes(info: &MidiInspectResult, selected: &[usize]) -> BTreeMap<u8, usize> {
    let mut notes = BTreeMap::new();
    for (&note, count) in info.tracks.iter().filter(|t| selected.contains(&t.index)).flat_map(|t| &t.unmatched) {
        *notes.entry(note).or_insert(0) += count;
    }
    notes
}

/// The name of a drum note: the loaded instrument's own, else the General MIDI one.
fn note_label(app: &Application, note: u8) -> String {
    let own = app.cached_drum_vst_note_names().iter().find(|(n, _)| *n == note).map(|(_, name)| name.as_str());
    match own.or_else(|| dawsu_hitsounding::drums::general_midi_drum_name(note)) {
        Some(name) => format!("{name} (note {note})"),
        None => format!("Note {note}"),
    }
}

/// The modal's state between frames.
#[derive(Default)]
pub struct MidiImport {
    open: bool,
    info: Option<MidiInspectResult>,
    selected: Vec<usize>,
    use_beatmap_tempo: bool,
    offset_ms: String,
    snap: bool,
    velocity_as_volume: bool,
    /// The lane key picked for each note without a drum; a note not in here is left out.
    picked_lanes: BTreeMap<u8, String>,
    /// The lane key and the name of every drum of the kit that has a lane in this difficulty.
    drums: Vec<(String, String)>,
    error: String,
}

impl MidiImport {
    /// `openMidiImport`: a file to pick, then its tracks read (all picked) and the default options.
    pub fn open(&mut self, app: &Application, drums: &DrumView) {
        if app.document().is_none() {
            return;
        }
        let Some(file) = rfd::FileDialog::new().add_filter("MIDI", &["mid", "midi"]).pick_file() else { return };
        self.open_file(app, drums, file);
    }
    pub(crate) fn open_file(&mut self, app: &Application, drums: &DrumView, file: std::path::PathBuf) {
        let Some(document) = app.document() else { return };
        *self = MidiImport { open: true, use_beatmap_tempo: true, offset_ms: "0".into(), snap: true, ..MidiImport::default() };
        let (hits, kit) = (document.composer.hitsounds(), drums.active_map(app));
        let rows = kit.iter().flat_map(|kit| &kit.rows).filter_map(|row| Some((row.lane.clone()?, row.name.clone())));
        self.drums = rows.filter(|(lane, _)| dawsu_application::drum_lane(hits, lane).is_some()).collect();
        match dawsu_application::inspect_midi_file(&file, hits, kit) {
            Ok(info) => {
                self.selected = info.tracks.iter().map(|t| t.index).collect();
                self.info = Some(info);
            }
            Err(error) => self.error = error,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application, drums: &DrumView) {
        if !self.open {
            return;
        }
        let mut open = true;
        let mut import = false;
        let p = crate::theme::palette();
        let title = self.info.as_ref().map_or("Import MIDI".to_string(), |i| format!("Import MIDI · {}", i.name));
        let mut spec = crate::chrome::ModalSpec::new("midi-import", &title, 560.0);
        spec.max_height = 540.0;
        spec.body_margin = egui::Margin::symmetric(20, 18);
        let offset_ok = parse_offset(&self.offset_ms).is_some();
        let can_import = self.info.is_some() && !self.selected.is_empty() && offset_ok && !app.is_busy();
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                if !self.error.is_empty() {
                    ui.label(RichText::new(&self.error).color(p.error));
                }
                let Some(info) = &self.info else { return };
                egui::Frame::new()
                    .fill(p.canvas)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(crate::theme::RADIUS_PANEL)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(format!("{} notes · {} BPM in file · {} matched to the drum map", info.note_count, info.bpm.round(), info.mapped_count));
                    });
                ui.label(RichText::new("Tracks").size(13.0).family(crate::theme::semi_family()));
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for track in &info.tracks {
                        let mut on = self.selected.contains(&track.index);
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 6))
                            .corner_radius(crate::theme::RADIUS_PANEL)
                            .inner_margin(egui::Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let name = if track.name.is_empty() { format!("Track {}", track.index + 1) } else { track.name.clone() };
                                    if ui.checkbox(&mut on, name).changed() {
                                        if on { self.selected.push(track.index) } else { self.selected.retain(|&i| i != track.index) }
                                    }
                                    if track.is_drum {
                                        let tint = p.accent.gamma_multiply(0.16);
                                        egui::Frame::new()
                                            .fill(tint)
                                            .corner_radius(crate::theme::RADIUS_SMALL)
                                            .inner_margin(egui::Margin::symmetric(6, 2))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new("Drums (Ch 10)")
                                                        .size(11.0)
                                                        .family(crate::theme::semi_family())
                                                        // The chip sits on the row frame over the panel.
                                                        .color(p.accent_text_on(
                                                            p.panel.blend(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 6)).blend(tint),
                                                        )),
                                                );
                                            });
                                    } else {
                                        ui.label(RichText::new(format!("Ch {}", track.channel + 1)).size(11.5).color(p.muted));
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(format!("{} notes", track.note_count)).size(11.5).color(p.muted));
                                    });
                                });
                            });
                    }
                });
                let unmatched = unmatched_notes(info, &self.selected);
                if !unmatched.is_empty() {
                    ui.label(RichText::new("Notes without a drum").size(13.0).family(crate::theme::semi_family()));
                    ui.label(RichText::new("Your kit has no drum for these notes. Pick a drum for each, or leave it out.").size(11.5).color(p.muted));
                    egui::ScrollArea::vertical().id_salt("midi-unmatched").max_height(120.0).show(ui, |ui| {
                        for (&note, count) in &unmatched {
                            ui.horizontal(|ui| {
                                let name = note_label(app, note);
                                ui.label(format!("{name} · {count} {}", if *count == 1 { "hit" } else { "hits" }));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let picked = self.picked_lanes.get(&note).cloned();
                                    let shown = self.drums.iter().find(|(lane, _)| picked.as_ref() == Some(lane)).map_or("Leave out", |(_, drum)| drum);
                                    let combo = crate::controls::combo(("midi-note", note)).selected_text(shown).width(180.0).truncate();
                                    let resp = combo.show_ui(ui, |ui| {
                                        if ui.selectable_label(picked.is_none(), "Leave out").clicked() {
                                            self.picked_lanes.remove(&note);
                                        }
                                        for (lane, drum) in &self.drums {
                                            if ui.selectable_label(picked.as_ref() == Some(lane), drum).clicked() {
                                                self.picked_lanes.insert(note, lane.clone());
                                            }
                                        }
                                    });
                                    resp.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("Drum for {name}")));
                                });
                            });
                        }
                    });
                }
                ui.separator();
                crate::chrome::switch_row(ui, &mut self.use_beatmap_tempo, "Use the beatmap's tempo", true);
                ui.horizontal(|ui| {
                    ui.label("Offset (ms)");
                    ui.add(egui::TextEdit::singleline(&mut self.offset_ms).desired_width(64.0));
                    if !offset_ok {
                        ui.label(RichText::new("Type a number of ms, such as -12 or 30.").size(11.5).color(p.error));
                    }
                });
                crate::chrome::switch_row(ui, &mut self.snap, "Snap to the grid", true);
                crate::chrome::switch_row(ui, &mut self.velocity_as_volume, "Follow note velocity as volume", true);
            });
            let mut close_now = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, "Import", can_import).clicked() {
                        import = true;
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        close_now = true;
                    }
                });
            });
            if close_now {
                m.close();
            }
        });
        if import && let Some(info) = &self.info {
            let mut options = import_args(&info.path, &self.selected, self.use_beatmap_tempo, &self.offset_ms, self.snap, self.velocity_as_volume);
            options.picked_lanes = self.picked_lanes.clone();
            match app.apply_midi_import(&options, drums.active_map(app).cloned().as_ref()) {
                Ok(outcome) => {
                    let tone = if outcome.added == 0 { "warning" } else { "success" };
                    crate::toasts::show(crate::toasts::Input {
                        tone,
                        title: "MIDI imported".into(),
                        body: import_message(outcome.added, outcome.skipped),
                        ..Default::default()
                    });
                    self.open = false;
                }
                Err(error) => self.error = error,
            }
        }
        if !open {
            self.open = false;
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/midi_import.rs"]
mod tests;
