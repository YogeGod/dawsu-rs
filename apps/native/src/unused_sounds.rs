//! Edit › Remove unused sounds…: lists the lanes without hits and the audio files nothing in the
//! mapset plays, and removes the ticked ones.

use dawsu_application::{
    Application,
    unused_sounds::{UnusedSounds, find_unused_sounds},
};
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

#[derive(Default)]
pub struct UnusedSoundsDialog {
    pub open: bool,
    map: Option<std::path::PathBuf>,
    checking: Option<Receiver<Result<UnusedSounds, String>>>,
    found: Option<UnusedSounds>,
    lanes: BTreeSet<usize>,
    files: BTreeSet<usize>,
    error: Option<String>,
}

impl UnusedSoundsDialog {
    pub fn start(&mut self, app: &Application) {
        *self = Self { open: true, map: app.document().map(|d| d.path.clone()), ..Self::default() };
        match app.unused_sounds_request() {
            Ok(request) => {
                let (send, receive) = channel();
                // A thread that cannot start drops `send`: `poll` then reports it.
                let _ = std::thread::Builder::new().name("unused-sounds".into()).spawn(move || send.send(find_unused_sounds(request)));
                self.checking = Some(receive);
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.checking else { return };
        let result = match receiver.try_recv() {
            Err(TryRecvError::Empty) => return ctx.request_repaint_after(std::time::Duration::from_millis(50)),
            Err(TryRecvError::Disconnected) => Err("The check stopped unexpectedly.".into()),
            Ok(result) => result,
        };
        self.checking = None;
        match result {
            Ok(found) => {
                self.lanes = found.lanes.iter().enumerate().filter(|(_, l)| !l.needed_to_start).map(|(i, _)| i).collect();
                self.files = found.files.iter().enumerate().filter(|(_, f)| !f.undo_only).map(|(i, _)| i).collect();
                self.found = Some(found);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application) {
        if !self.open {
            return;
        }
        if app.document().map(|d| &d.path) != self.map.as_ref() {
            *self = Self::default();
            return;
        }
        self.poll(ctx);
        let p = crate::theme::palette();
        let (mut open, mut remove, mut again) = (true, false, false);
        let busy = app.is_busy();
        let spec = crate::chrome::ModalSpec::new("unused-sounds", "Remove unused sounds", 520.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if self.checking.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking every difficulty and storyboard…");
                    });
                }
                if let Some(found) = &self.found {
                    if found.lanes.is_empty() && found.files.is_empty() {
                        ui.label("Nothing to remove. Every lane has hits and every sound is played.");
                    }
                    let lanes: Vec<_> = found
                        .lanes
                        .iter()
                        .map(|lane| (lane.label.clone(), if lane.needed_to_start { "Basic osu! lane".to_owned() } else { String::new() }))
                        .collect();
                    group(ui, "Lanes without hits in this difficulty", "Undo brings them back.", &lanes, &mut self.lanes);
                    let files: Vec<_> = found
                        .files
                        .iter()
                        .map(|file| {
                            let size = crate::drum_setup::drum_setup_presets::size_label(file.bytes);
                            (file.name.clone(), if file.undo_only { format!("{size} · Undo still plays it") } else { size })
                        })
                        .collect();
                    let note = "No difficulty or storyboard plays them. dawsu! copies each file to its own folder before removing it.";
                    group(ui, "Audio files in the mapset folder", note, &files, &mut self.files);
                    if app.is_dirty() {
                        ui.label(
                            RichText::new("You have unsaved changes. Files the saved map still plays are not listed; save first to see them.")
                                .size(12.0)
                                .color(p.muted),
                        );
                    }
                }
                if let Some(error) = &self.error {
                    ui.label(RichText::new(error).color(p.error));
                }
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.error.is_some() {
                        again = crate::chrome::secondary_button(ui, "Check again", !busy).clicked();
                    } else {
                        let count = self.lanes.len() + self.files.len();
                        let label = if count == 0 { "Remove".to_owned() } else { format!("Remove {count}") };
                        remove = crate::chrome::danger_button(ui, &label, true, count > 0 && !busy).clicked();
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        self.open = false;
                    }
                });
            });
        });
        if again {
            self.start(app);
        } else if remove && let Some(found) = &self.found {
            let lanes: Vec<_> = self.lanes.iter().map(|&i| found.lanes[i].lane.clone()).collect();
            let files: Vec<_> = self.files.iter().map(|&i| found.files[i].name.clone()).collect();
            match app.remove_unused_sounds(found, &lanes, &files) {
                Ok(()) => self.open = false,
                Err(error) => {
                    self.found = None;
                    self.error = Some(error);
                }
            }
        }
        self.open &= open;
        if !self.open {
            *self = Self::default();
        }
    }
}

/// A titled list with a checkbox for all of it and one per row.
fn group(ui: &mut egui::Ui, title: &str, note: &str, rows: &[(String, String)], on: &mut BTreeSet<usize>) {
    if rows.is_empty() {
        return;
    }
    let p = crate::theme::palette();
    let mut all = on.len() == rows.len();
    if ui.checkbox(&mut all, RichText::new(format!("{title} ({})", rows.len())).font(crate::theme::semibold(13.0))).changed() {
        *on = if all { (0..rows.len()).collect() } else { BTreeSet::new() };
    }
    ui.label(RichText::new(note).size(12.0).color(p.muted));
    egui::Frame::new().fill(p.panel).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(crate::theme::RADIUS_PANEL).inner_margin(8).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(title).max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
            for (i, (name, detail)) in rows.iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut ticked = on.contains(&i);
                    if ui.checkbox(&mut ticked, name).changed() {
                        if ticked {
                            on.insert(i)
                        } else {
                            on.remove(&i)
                        };
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(detail).size(11.0).color(p.muted));
                    });
                });
            }
        });
    });
    ui.add_space(4.0);
}
