//! File › Import MIDI… (MAP.md W5-1, Tauri `MidiImportModal.svelte`, `lib/midi.js`): pick a
//! `.mid`, choose its tracks and options, and the backend adds the hits to the lanes as one undo
//! step (`apply_midi_import`), matched through the drum map when one is on.

use dawsu_application::{Application, MidiImportOptions, MidiInspectResult, drum_view::DrumView};
use eframe::egui::{self, RichText};

/// `importArgs`: the picked tracks in order; an offset that is no number is 0.
pub fn import_args(path: &str, tracks: &[usize], use_beatmap_tempo: bool, offset_ms: &str, snap: bool, follow_volume: bool) -> MidiImportOptions {
    let mut tracks = tracks.to_vec();
    tracks.sort_unstable();
    let offset = offset_ms.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0);
    MidiImportOptions { path: path.into(), tracks, use_beatmap_tempo, offset_ms: offset, snap, follow_volume }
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

/// The modal's state between frames.
#[derive(Default)]
pub struct MidiImport {
    open: bool,
    info: Option<MidiInspectResult>,
    selected: Vec<usize>,
    use_beatmap_tempo: bool,
    offset_ms: String,
    snap: bool,
    /// "Follow note velocity as volume": on, the notes' velocity goes to the backend. The backend
    /// uses it only to pick the louder of two hits on one spot; hit volume does not follow it yet
    /// (owner question Q-R-UX-DRUMS-1).
    follow_velocity: bool,
    error: String,
}

impl MidiImport {
    /// `openMidiImport`: a file to pick, then its tracks read (all picked) and the default options.
    pub fn open(&mut self, app: &Application, drums: &DrumView) {
        let Some(document) = app.document() else { return };
        let Some(file) = rfd::FileDialog::new().add_filter("MIDI", &["mid", "midi"]).pick_file() else { return };
        *self = MidiImport { open: true, use_beatmap_tempo: true, offset_ms: "0".into(), snap: true, follow_velocity: true, ..MidiImport::default() };
        match dawsu_application::inspect_midi_file(&file, document.composer.hitsounds().lanes(), drums.active_map(app)) {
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

    /// The backend's options for these choices. Its `follow_volume` means the opposite of the
    /// switch's label (on = every note at full strength, velocity unused, `dawsu-application`
    /// `midi_import.rs`), so the switch is turned around here (UX review M1).
    fn options(&self, info: &MidiInspectResult) -> MidiImportOptions {
        import_args(&info.path, &self.selected, self.use_beatmap_tempo, &self.offset_ms, self.snap, !self.follow_velocity)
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
        spec.header_h = 50.0;
        spec.max_height = 540.0;
        spec.body_margin = egui::Margin::symmetric(20, 18);
        let offset_ok = parse_offset(&self.offset_ms).is_some();
        let can_import = self.info.is_some() && !self.selected.is_empty() && offset_ok && !app.is_busy();
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                if !self.error.is_empty() {
                    ui.label(RichText::new(&self.error).color(p.warning));
                }
                let Some(info) = &self.info else { return };
                egui::Frame::new().fill(p.canvas).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(7).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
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
                            .corner_radius(6)
                            .inner_margin(egui::Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let name = if track.name.is_empty() { format!("Track {}", track.index + 1) } else { track.name.clone() };
                                    if ui.checkbox(&mut on, name).changed() {
                                        if on { self.selected.push(track.index) } else { self.selected.retain(|&i| i != track.index) }
                                    }
                                    if track.is_drum {
                                        egui::Frame::new()
                                            .fill(egui::Color32::from_rgba_unmultiplied(79, 168, 255, 41))
                                            .corner_radius(4)
                                            .inner_margin(egui::Margin::symmetric(6, 2))
                                            .show(ui, |ui| {
                                                ui.label(RichText::new("Drums (Ch 10)").size(11.0).family(crate::theme::semi_family()).color(p.accent));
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
                crate::chrome::switch_row(ui, &mut self.follow_velocity, "Follow note velocity as volume", true);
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
            let options = self.options(info);
            match app.apply_midi_import(&options, drums.active_map(app).cloned().as_ref()) {
                Ok(outcome) => {
                    let tone = if outcome.added == 0 { "warning" } else { "success" };
                    crate::toasts::show(crate::toasts::Input { tone, title: "MIDI imported".into(), body: import_message(outcome.added, outcome.skipped), ..Default::default() });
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
mod tests {
    use super::*;

    /// Tauri's midi test: tracks in order, the offset as a number (0 when it is none), the toast.
    #[test]
    fn the_import_sends_and_reports_as_tauri_s() {
        let args = import_args("E:/maps/song.mid", &[3, 0, 1], false, "-12", true, true);
        assert_eq!((args.tracks, args.use_beatmap_tempo, args.offset_ms, args.snap, args.follow_volume), (vec![0, 1, 3], false, -12.0, true, true));
        assert_eq!(import_args("x", &[0], true, "abc", true, false).offset_ms, 0.0);
        assert_eq!(import_message(12, 3), "Added 12 hits (3 skipped). Press Ctrl+Z to undo.");
        assert_eq!(import_message(1, 0), "Added 1 hit. Press Ctrl+Z to undo.");
        // No hit added: no undo step was made, so the toast does not offer Ctrl+Z (UX review M2).
        assert_eq!(import_message(0, 0), "No hits added.");
        assert_eq!(import_message(0, 4), "No hits added (4 skipped).");
    }

    /// UX review L2: an offset that is no number is flagged (Import waits), not read as 0.
    #[test]
    fn the_offset_must_be_a_number() {
        assert_eq!(parse_offset(" -12 "), Some(-12.0));
        assert_eq!(parse_offset(""), Some(0.0));
        assert_eq!(parse_offset("abc"), None);
        assert_eq!(parse_offset("12ms"), None);
        assert_eq!(parse_offset("NaN"), None);
    }

    /// UX review M1: "Follow note velocity as volume" on (the default) sends the notes' velocity
    /// to the backend; the backend's `follow_volume` means the opposite (every hit at full strength).
    #[test]
    fn the_velocity_switch_sends_the_velocity() {
        let info = MidiInspectResult { path: "E:/maps/song.mid".into(), name: "song".into(), bpm: 120.0, tracks: Vec::new(), note_count: 0, mapped_count: 0 };
        let mut modal = MidiImport { open: true, use_beatmap_tempo: true, offset_ms: "0".into(), snap: true, follow_velocity: true, selected: vec![0], ..MidiImport::default() };
        assert!(!modal.options(&info).follow_volume, "switch on: velocity is used");
        modal.follow_velocity = false;
        assert!(modal.options(&info).follow_volume, "switch off: velocity is not used");
    }
}
