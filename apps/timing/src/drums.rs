//! Optional local monitor. Timing and the overview always use the mix.
use super::{TimingApp, theme::*};
use dawsu_timing_session::{DrumStatus, Filter, Session};
use eframe::egui::{self, Button, Ui};

fn listen_mix(s: &mut Session, current: &mut Filter, filter: Filter) {
    *current = filter;
    s.player.set_filter(filter);
    if let Err(e) = s.set_drum_solo(false) {
        s.error = Some(e);
    }
}

pub(super) fn preview_monitor(ui: &mut Ui, s: &mut Session, filter: &mut Filter) {
    let solo = s.song.as_ref().is_some_and(|doc| doc.drum_solo());
    ui.horizontal(|ui| {
        ui.colored_label(DIM, "Listen to");
        if ui.add(toggle("Mix", !solo && *filter == Filter::All)).accessible_name("Preview mix").clicked() {
            listen_mix(s, filter, Filter::All);
        }
        if ui.add(toggle("Drums", solo)).accessible_name("Preview drums").clicked()
            && let Err(e) = s.set_drum_solo(true)
        {
            s.error = Some(e);
        }
        if !solo && *filter != Filter::All {
            ui.label(if *filter == Filter::Bass { "Bass drum filter" } else { "Snare + hats filter" });
        }
        ui.colored_label(CYAN, "Timing always uses the original mix.");
    });
}

impl TimingApp {
    pub(super) fn monitor_controls(&mut self, ui: &mut Ui) {
        let Some(doc) = &self.session.song else { return };
        let solo = doc.drum_solo();
        let demo = doc.is_demo;
        let status = self.session.drum_status();
        let mix = if status == DrumStatus::Ready { "Mix" } else { "All" };
        for (filter, label) in [(Filter::All, mix), (Filter::Bass, "Bass drum"), (Filter::High, "Snare + hats")] {
            if ui.add(Button::new(label).selected(!solo && self.filter == filter)).clicked() {
                listen_mix(&mut self.session, &mut self.filter, filter);
            }
        }
        if status == DrumStatus::Ready {
            if ui.add(toggle("Drums", solo)).on_hover_text("Hear and see isolated drums. Timing still uses the mix.").clicked()
                && let Err(e) = self.session.set_drum_solo(true)
            {
                self.session.error = Some(e);
            }
            return;
        }
        let label = match status {
            DrumStatus::Running(p) => format!("Drums {:.0}%...", p * 100.),
            DrumStatus::NeedsDownload => "Drum model...".into(),
            DrumStatus::Failed(_) => "Retry drums...".into(),
            _ => "Drums (AI)...".into(),
        };
        if add_enabled(ui, !demo, Button::new(label))
            .on_disabled_hover_text("Open a song or map to isolate drums.")
            .on_hover_text("Isolate drums on this computer for listening and viewing only.")
            .clicked()
        {
            self.drum_dialog = true;
        }
    }

    pub(super) fn show_drums(&mut self, ctx: &egui::Context) {
        if !self.drum_dialog {
            return;
        }
        let status = self.session.drum_status();
        let response = modal(egui::Id::unique("drum monitor")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.heading("Isolate drums");
            ui.label("Use local AI to hear the drums and see them in the detailed waveform. Your song stays on this computer. No drum file is saved.");
            ui.colored_label(CYAN, "Automatic timing, Re-time, snapping and export always use the original mix.");
            ui.separator();
            let action = match &status {
                DrumStatus::Off => {
                    ui.label("Timing will check for an installed model first. It will ask before downloading anything.");
                    "Separate drums"
                }
                DrumStatus::Running(p) => {
                    ui.label("Preparing drums… You can keep editing.");
                    ui.add(egui::ProgressBar::new(*p).show_percentage());
                    "Stop separation"
                }
                DrumStatus::NeedsDownload => {
                    ui.label("No verified model is installed. Download up to 287 MB to Timing’s own folder and separate this song?");
                    "Download and separate"
                }
                DrumStatus::Ready => {
                    ui.label("Drums are ready. Switch between Mix and Drums in the toolbar. The overview keeps showing the mix.");
                    "Use drums"
                }
                DrumStatus::Failed(message) => {
                    egui::ScrollArea::vertical().max_height(120.).show(ui, |ui| {
                        ui.colored_label(AMBER, message);
                    });
                    "Retry"
                }
            };
            ui.add_space(6.);
            // Keep network consent away from the previous button, even on a double click.
            let layout = if status == DrumStatus::NeedsDownload {
                egui::Layout::right_to_left(egui::Align::Center)
            } else {
                egui::Layout::left_to_right(egui::Align::Center)
            };
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), BUTTON_H), layout, |ui| {
                if primary(ui, action).clicked() {
                    let result = match status {
                        DrumStatus::Running(_) => {
                            self.session.cancel_drums();
                            return true;
                        }
                        DrumStatus::Ready => self.session.set_drum_solo(true),
                        _ => self.session.start_drums(status == DrumStatus::NeedsDownload),
                    };
                    if let Err(e) = result {
                        self.session.error = Some(e);
                        return true;
                    }
                    return status == DrumStatus::Ready;
                }
                ui.button(if matches!(status, DrumStatus::Running(_)) { "Hide" } else { "Cancel" }).clicked()
            })
            .inner
        });
        if response.inner || response.should_close() {
            self.drum_dialog = false;
        }
    }
}
