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

/// `importToast`'s body: how many hits were added and skipped, and how to undo.
pub fn import_message(added: usize, skipped: usize) -> String {
    let skipped = if skipped > 0 { format!(" ({skipped} skipped)") } else { String::new() };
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
    follow_volume: bool,
    error: String,
}

impl MidiImport {
    /// `openMidiImport`: a file to pick, then its tracks read (all picked) and the default options.
    pub fn open(&mut self, app: &Application, drums: &DrumView) {
        let Some(document) = app.document() else { return };
        let Some(file) = rfd::FileDialog::new().add_filter("MIDI", &["mid", "midi"]).pick_file() else { return };
        *self = MidiImport { open: true, use_beatmap_tempo: true, offset_ms: "0".into(), snap: true, ..MidiImport::default() };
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

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application, drums: &DrumView) {
        if !self.open {
            return;
        }
        let mut open = true;
        let mut import = false;
        let title = self.info.as_ref().map_or("Import MIDI".to_string(), |i| format!("Import MIDI · {}", i.name));
        egui::Window::new(title).id(egui::Id::unique("midi-import")).open(&mut open).collapsible(false).resizable(false).default_width(420.0).show(ctx, |ui| {
            if !self.error.is_empty() {
                ui.label(RichText::new(&self.error).color(crate::theme::palette().warning));
            }
            let Some(info) = &self.info else { return };
            ui.label(format!("{} notes · {} BPM in file · {} matched to the drum map", info.note_count, info.bpm.round(), info.mapped_count));
            ui.separator();
            ui.label(RichText::new("Tracks").strong());
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                for track in &info.tracks {
                    let mut on = self.selected.contains(&track.index);
                    ui.horizontal(|ui| {
                        let name = if track.name.is_empty() { format!("Track {}", track.index + 1) } else { track.name.clone() };
                        if ui.checkbox(&mut on, name).changed() {
                            if on { self.selected.push(track.index) } else { self.selected.retain(|&i| i != track.index) }
                        }
                        ui.label(RichText::new(if track.is_drum { "Drums (Ch 10)".to_string() } else { format!("Ch {}", track.channel + 1) }).weak());
                        ui.label(RichText::new(format!("{} notes", track.note_count)).weak());
                    });
                }
            });
            ui.separator();
            ui.checkbox(&mut self.use_beatmap_tempo, "Use the beatmap's tempo");
            ui.horizontal(|ui| {
                ui.label("Offset (ms)");
                ui.add(egui::TextEdit::singleline(&mut self.offset_ms).desired_width(64.0));
            });
            ui.checkbox(&mut self.snap, "Snap to the grid");
            ui.checkbox(&mut self.follow_volume, "Follow note velocity as volume");
            ui.add_space(6.0);
            if ui.add_enabled(!self.selected.is_empty() && !app.is_busy(), egui::Button::new("Import")).clicked() {
                import = true;
            }
        });
        if import && let Some(info) = &self.info {
            let options = import_args(&info.path, &self.selected, self.use_beatmap_tempo, &self.offset_ms, self.snap, self.follow_volume);
            match app.apply_midi_import(&options, drums.active_map(app).cloned().as_ref()) {
                Ok(outcome) => {
                    crate::toasts::show(crate::toasts::Input { tone: "success", title: "MIDI imported".into(), body: import_message(outcome.added, outcome.skipped), ..Default::default() });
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
        assert_eq!(import_message(0, 0), "Added 0 hits. Press Ctrl+Z to undo.");
    }
}
