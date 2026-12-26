//! The Mixer's "Write into sounds…" window: the sounds that the Mixer changes, each one before and
//! after, and the button that puts the new versions in the map.

use crate::timeline::{Lanes, Row};
use dawsu_application::Application;
use dawsu_application::mixer_write::{MixerWriteSound, MixerWriteState};
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct WriteWindow {
    open: bool,
    /// The sounds the user unticked.
    left_out: BTreeSet<usize>,
}

/// What the Mixer does to a sound: `80 % volume · EQ, Reverb`.
fn change(sound: &MixerWriteSound) -> String {
    let volume = ((sound.volume - 1.0).abs() >= 1e-3).then(|| format!("{:.0} % volume", sound.volume * 100.0));
    let effects = (!sound.effects.is_empty()).then(|| sound.effects.join(", "));
    volume.into_iter().chain(effects).collect::<Vec<_>>().join(" · ")
}

impl WriteWindow {
    pub(super) fn open(&mut self, app: &mut Application) {
        match app.start_mixer_write() {
            Ok(()) => *self = Self { open: true, ..Self::default() },
            Err(why) => app.set_error(Some(why)),
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, app: &mut Application, lanes: &Lanes) {
        if !self.open {
            return;
        }
        let busy = app.is_busy();
        let Some(sounds) = app.mixer_write() else {
            self.open = false;
            return;
        };
        let p = crate::theme::palette();
        let waiting = sounds.iter().filter(|sound| sound.state == MixerWriteState::Waiting).count();
        let (mut open, mut write, mut listen) = (true, false, None);
        let spec = crate::chrome::ModalSpec::new("mixer-write", "Write the Mixer into your sounds", 540.0);
        let mut picked = Vec::new();
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label("osu! plays your sounds without the Mixer. This makes new versions with the volume and effects in them.");
                if waiting > 0 {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Rendering sound {} of {}…", sounds.len() - waiting + 1, sounds.len()));
                    });
                }
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    for (i, sound) in sounds.iter().enumerate() {
                        // A folded layer keeps its own name; a merged drum gives its lanes one.
                        let own = |row: &&Row| row.members.contains(&sound.row) && (row.scene_row == sound.row || !row.family_head || row.piece.is_some());
                        let name = lanes.rows.iter().find(own).map_or(sound.label.as_str(), |row| row.name.as_str());
                        let ready = matches!(sound.state, MixerWriteState::Ready { .. });
                        let mut on = !self.left_out.contains(&i);
                        ui.horizontal(|ui| {
                            if crate::controls::add_enabled(ui, ready, egui::Checkbox::new(&mut on, name)).changed() && !self.left_out.remove(&i) {
                                self.left_out.insert(i);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                for (label, written, enabled) in [("▶ After", true, ready), ("▶ Before", false, true)] {
                                    let resp = crate::controls::add_enabled(ui, enabled, egui::Button::new(label));
                                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("{label} {name}")));
                                    if resp.clicked() {
                                        listen = Some((i, written));
                                    }
                                }
                            });
                        });
                        if ready && on {
                            picked.push(i);
                        }
                        let (line, color) = match &sound.state {
                            MixerWriteState::Failed(why) => (format!("{} · {why}", change(sound)), p.warning),
                            MixerWriteState::Ready { lowered_db } if *lowered_db >= 0.05 => {
                                (format!("{} · too loud for a file, so {lowered_db:.1} dB quieter", change(sound)), p.warning)
                            }
                            _ => (change(sound), p.muted),
                        };
                        ui.label(RichText::new(line).size(11.5).color(color));
                    }
                });
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = format!("Write {} {}", picked.len(), if picked.len() == 1 { "sound" } else { "sounds" });
                    write = crate::chrome::primary_button(ui, &label, !picked.is_empty() && waiting == 0 && !busy).clicked();
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        self.open = false;
                    }
                });
            });
        });
        if waiting > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if let Some((i, written)) = listen {
            app.listen_mixer_write(i, written);
        }
        if write {
            self.open = false;
            if let Err(why) = app.write_mixer_sounds(&picked) {
                app.set_error(Some(why));
            }
        }
        self.open &= open;
        if !self.open {
            app.cancel_mixer_write();
        }
    }
}
