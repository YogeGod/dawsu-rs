use super::{TimingApp, theme::*, timeline::Timeline};
use eframe::egui::{self, Frame, RichText, Ui, vec2};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

pub(super) enum Pick {
    Song,
    Folder,
    Archive,
    Map,
}
pub(super) struct Picked {
    kind: Pick,
    path: Option<PathBuf>,
}

impl TimingApp {
    pub(super) fn pick(&mut self, ctx: &egui::Context, kind: Pick) {
        if self.picker.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let source = self.session.song.as_ref().map(|d| d.source.clone());
        let spawn = std::thread::Builder::new().name("Timing file picker".into()).spawn(move || {
            let picker = rfd::FileDialog::new();
            let path = match kind {
                Pick::Song => picker.add_filter("Song or osu! map", &["mp3", "ogg", "wav", "flac", "osu"]).pick_file(),
                Pick::Folder => picker.pick_folder(),
                Pick::Map => source.as_deref().and_then(|src| {
                    let (folder, name) = map_target(src.map_path.as_deref(), &src.audio_path)?;
                    picker.add_filter("New osu! difficulty", &["osu"]).set_directory(folder).set_file_name(name).save_file()
                }),
                Pick::Archive => source.as_deref().and_then(|src| {
                    let path = src.map_path.as_deref().unwrap_or(&src.audio_path);
                    let stem = src.audio_path.file_stem()?.to_string_lossy();
                    picker.add_filter("New osu! beatmap", &["osz"]).set_directory(path.parent()?).set_file_name(format!("{stem} [Timing].osz")).save_file()
                }),
            };
            let _ = tx.send(Picked { kind, path });
            ctx.request_repaint();
        });
        match spawn {
            Ok(_) => self.picker = Some(rx),
            Err(e) => self.session.error = Some(e.to_string()),
        }
    }

    fn poll_picker(&mut self) {
        let Some(rx) = &self.picker else { return };
        let result = rx.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return;
        }
        self.picker = None;
        match result {
            Ok(Picked { kind: kind @ (Pick::Archive | Pick::Map), path: Some(mut path) }) => {
                if let Some(preview) = &self.preview {
                    if self.session.song.as_ref().is_none_or(|d| !preview.matches(d, self.session.shift_ms)) {
                        self.session.error = Some("The timing changed. Check the preview and save again.".into());
                        return;
                    }
                    let map = matches!(kind, Pick::Map);
                    if path.extension().is_none() {
                        path.set_extension(if map { "osu" } else { "osz" });
                    }
                    if map {
                        self.session.save_as_osu(path, preview.artist.clone(), preview.title.clone());
                    } else {
                        self.session.export(path, preview.artist.clone(), preview.title.clone());
                    }
                    self.preview = None;
                }
            }
            Ok(Picked { path: Some(path), .. }) => self.session.open(path),
            Ok(_) => {}
            Err(_) => self.session.error = Some("The file picker closed unexpectedly.".into()),
        }
    }

    pub(super) fn sync_song(&mut self) {
        if let Some(doc) = &self.session.song
            && !self.source.ptr_eq(&Arc::downgrade(&doc.source))
        {
            self.source = Arc::downgrade(&doc.source);
            self.preview = None;
            self.timeline = Timeline::default();
            self.shift_drag = None;
            self.tolerance = doc.sheet.tolerance_ms;
            self.hint = None;
            self.bpm = None;
            self.meter = None;
        }
    }

    pub(super) fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let close = ctx.input(|i| i.viewport().close_requested());
        let was_saving = self.session.saving();
        self.session.poll();
        if close && (was_saving || self.session.saving()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
        }
        if self.closing {
            if self.session.error.is_some() {
                self.closing = false;
            } else if !self.session.saving() {
                self.closing = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        self.sync_song();
        self.poll_picker();
        if self.picker.is_none() && self.preview.is_none() && !self.help {
            if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
                self.session.open(path);
            }
            if !ctx.egui_wants_keyboard_input() && !egui::Popup::is_any_open(&ctx) {
                self.shortcuts(&ctx);
            }
        }
        let busy = self.session.progress().is_some() || self.session.saving() || self.picker.is_some();
        if self.session.player.is_playing() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(if busy { 33 } else { 250 }));
        }

        let top = egui::Panel::top("transport")
            .frame(Frame::NONE.fill(TOP).inner_margin(egui::Margin::symmetric(12, 7)))
            .show(ui, |ui| {
                self.header(ui);
            })
            .response
            .rect;
        ui.painter().hline(top.x_range(), top.bottom() - 0.5, (1., TOP_EDGE));
        if self.session.song.is_some() {
            let bar = egui::Panel::top("audition")
                .frame(Frame::NONE.fill(TOOLBAR).inner_margin(egui::Margin::symmetric(12, 6)))
                .show(ui, |ui| self.audition(ui))
                .response
                .rect;
            ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, (1., TOOLBAR_EDGE));
        }
        let status = egui::Panel::bottom("status")
            .frame(Frame::NONE.fill(STATUS).inner_margin(egui::Margin::symmetric(12, 4)))
            .show(ui, |ui| self.status(ui))
            .response
            .rect;
        ui.painter().hline(status.x_range(), status.top() + 0.5, (1., STATUS_EDGE));
        if self.session.song.is_some() {
            egui::Panel::right("details")
                .resizable(false)
                .exact_size(if ui.available_width() >= 1400. { 310. } else { 288. })
                .frame(Frame::NONE.fill(PANEL).inner_margin(10))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.inspector(ui));
                });
        }
        egui::CentralPanel::default().frame(Frame::NONE.fill(BG)).show(ui, |ui| {
            if self.session.song.is_some() {
                if self.preview.is_some() || self.help || self.picker.is_some() {
                    ui.disable();
                }
                self.timeline.show(ui, &mut self.session);
            } else {
                self.start(ui);
            }
        });
        if self.help {
            let response = modal(egui::Id::unique("keys")).show(&ctx, |ui| {
                ui.heading("Timing shortcuts");
                ui.add_space(6.);
                egui::Grid::new("bindings").spacing([24., 6.]).show(ui, |ui| {
                    for (key, action) in [
                        ("Space", "Play or pause"),
                        ("Left / Right", "Previous or next beat"),
                        ("Up / Down", "Previous or next bar"),
                        ("T", "Tap tempo"),
                        ("1", "Set beat 1 here"),
                        ("N", "Check the next bar on the list"),
                        ("Enter", "Confirm this beat"),
                        ("L", "Lock or unlock this beat"),
                        ("Drag", "Move a beat • snaps within 8 ms"),
                        ("Alt + drag", "Place exactly and lock"),
                        ("Shift + drag", "Select a passage"),
                        ("Wheel / Ctrl + wheel", "Scroll bars / zoom"),
                        ("Ctrl + Z / Y", "Undo / redo"),
                        ("Ctrl + O / S", "Open / export"),
                    ] {
                        ui.colored_label(CYAN, key);
                        ui.label(action);
                        ui.end_row();
                    }
                });
                ui.button("Close").clicked()
            });
            if response.inner || response.should_close() {
                self.help = false;
            }
        }
        self.show_preview(&ctx);
    }

    fn status(&mut self, ui: &mut Ui) {
        if let Some((label, fraction)) = self.session.progress() {
            ui.horizontal(|ui| {
                ui.add(egui::ProgressBar::new(fraction).desired_width(165.).show_percentage());
                if ui.button("Cancel").clicked() {
                    self.session.cancel();
                }
                ui.add(egui::Label::new(label).truncate());
            });
        }
        if let Some(error) = self.session.error.as_deref() {
            let dismiss = ui
                .horizontal(|ui| {
                    let dismiss = ui.button("Dismiss").clicked();
                    ui.add(egui::Label::new(RichText::new(error).color(RED)).truncate()).on_hover_text(error);
                    dismiss
                })
                .inner;
            if dismiss {
                self.session.error = None;
            }
        }
        ui.horizontal(|ui| {
            if let Some(error) = self.session.player.error() {
                ui.colored_label(AMBER, "Audio unavailable").on_hover_text(error);
                ui.separator();
            }
            if self.session.saving() {
                ui.colored_label(CYAN, "Saving...");
            }
            let text = if self.session.message.is_empty() {
                "Drag a beat onto a drum. Alt locks it in place. Shift selects a passage."
            } else {
                &self.session.message
            };
            ui.add(egui::Label::new(RichText::new(text).color(DIM)).truncate()).on_hover_text(text);
        });
    }

    fn start(&mut self, ui: &mut Ui) {
        ui.add_space((ui.available_height() * 0.43 - 100.).max(10.));
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(252., 60.), egui::Sense::hover());
            for n in 0..63 {
                let x = r.left() + n as f32 * 4.;
                let h = if n % 16 == 0 { 29. } else { 3. + ((n * 17 % 11) as f32 + 10.) * (1. - (n % 16) as f32 / 16.) };
                ui.painter().vline(x, r.center().y - h..=r.center().y + h, egui::Stroke::new(2., if n % 16 == 0 { RED } else { CYAN }));
            }
            ui.add_space(13.);
            ui.label(RichText::new("Drop a song or map here").font(semibold(26.)));
            ui.colored_label(DIM, "MP3, OGG, WAV, FLAC, .osu or a mapset folder");
            ui.add_space(16.);
            if primary(ui, "Open song or map").clicked() {
                self.pick(ui.ctx(), Pick::Song);
            }
            if ui.button("Open folder").clicked() {
                self.pick(ui.ctx(), Pick::Folder);
            }
            ui.add_space(9.);
            if ui.link("Try example").clicked() {
                self.session.demo();
                self.sync_song();
            }
        });
    }
}

fn map_target<'a>(map: Option<&'a std::path::Path>, audio: &'a std::path::Path) -> Option<(&'a std::path::Path, String)> {
    let path = map.unwrap_or(audio);
    let folder = path.parent()?;
    let stem = path.file_stem()?.to_string_lossy();
    Some((folder, map_name(&stem, |name| folder.join(name).exists())))
}

fn map_name(stem: &str, exists: impl Fn(&str) -> bool) -> String {
    let mut name = format!("{stem} [Timing].osu");
    for number in 2..=10000 {
        if !exists(&name) {
            break;
        }
        name = format!("{stem} [Timing {number}].osu");
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_uses_the_difficulty_folder_even_for_nested_audio() {
        let root = std::env::temp_dir().join(format!("timing-picker-{}", std::process::id()));
        let map = root.join("Song [Hard].osu");
        let audio = root.join("audio").join("track.mp3");
        assert_eq!(map_target(Some(&map), &audio), Some((root.as_path(), "Song [Hard] [Timing].osu".into())));
        assert_eq!(map_target(None, &audio), Some((audio.parent().unwrap(), "track [Timing].osu".into())));
    }
    #[test]
    fn suggests_a_new_difficulty_beside_existing_copies() {
        assert_eq!(map_name("曲", |_| false), "曲 [Timing].osu");
        assert_eq!(map_name("曲", |name| matches!(name, "曲 [Timing].osu" | "曲 [Timing 2].osu")), "曲 [Timing 3].osu");
    }
}
