mod conflict;
pub(crate) use conflict::Conflict;
#[cfg(test)]
mod layout_tests;
mod welcome;
use super::{TimingApp, theme::*};
use eframe::egui::{self, Frame, RichText, Ui};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Duration,
};

pub(super) enum Closing {
    Waiting,
    ConfirmDiscard,
    ExportFailed(String),
}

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
    #[cfg(test)]
    pub(super) fn reply_to_picker(&mut self, kind: Pick, path: PathBuf) {
        assert!(self.picker.is_none());
        let (tx, rx) = mpsc::channel();
        tx.send(Picked { kind, path: Some(path) }).unwrap();
        self.picker = Some(rx);
    }

    pub(super) fn pick(&mut self, ctx: &egui::Context, kind: Pick) {
        if self.picker.is_some() || self.meter_editor.is_some() {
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
                    let (folder, name) = archive_target(src.map_path.as_deref(), &src.audio_path);
                    let picker = picker.add_filter("New osu! beatmap", &["osz"]).set_file_name(name);
                    match folder {
                        Some(dir) => picker.set_directory(dir),
                        None => picker,
                    }
                    .save_file()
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
                if let Some(preview) = self.preview.take() {
                    if self.session.song.as_ref().is_none_or(|d| !preview.matches(d, self.session.shift_ms)) {
                        self.preview = Some(preview);
                        self.session.error = Some("The timing changed. Check the preview and save again.".into());
                        return;
                    }
                    let map = matches!(kind, Pick::Map);
                    if path.extension().is_none() {
                        path.set_extension(if map { "osu" } else { "osz" });
                    }
                    if map {
                        self.session.save_as_osu_with_meter(path, preview.artist.clone(), preview.title.clone(), preview.difficulty.clone(), preview.mode);
                    } else {
                        self.session.export_with_meter(path, preview.artist.clone(), preview.title.clone(), preview.difficulty.clone(), preview.mode);
                    }
                    self.export_metadata = Some((preview.artist, preview.title, preview.difficulty));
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
            self.conflict = self.session.draft_conflict().then(|| Conflict::new(doc));
            self.export_metadata = None;
            self.preview = None;
            self.retime = None;
            self.drum_dialog = false;
            self.timeline.reset_song();
            self.shift_drag = None;
            self.tolerance = doc.sheet.tolerance_ms;
            self.hint = None;
            self.bpm = None;
            self.meter = None;
            self.dismiss_meter();
        }
    }

    fn dismiss_meter(&mut self) {
        if self.meter_editor.take().is_some() || self.session.previewing_meter() {
            self.session.stop_meter_preview();
        }
    }

    fn close_dialog(&mut self, ctx: &egui::Context, requested: bool) {
        if matches!(self.closing, Some(Closing::Waiting)) {
            match self.session.poll_close() {
                Ok(true) => {
                    self.closing = None;
                    if !requested {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    return;
                }
                Ok(false) => {}
                Err(error) => self.closing = Some(Closing::ExportFailed(error)),
            }
        }
        if requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let dialog = modal(egui::Id::unique("close timing")).show(ctx, |ui| {
            ui.set_max_width(470.);
            if let Some(Closing::ExportFailed(reason)) = &self.closing {
                ui.heading("Export failed");
                ui.colored_label(RED, reason);
                if ui.button("Keep editing").clicked() {
                    self.closing = None;
                }
                return;
            }
            if self.session.export_running() || self.session.save_error().is_none() {
                ui.heading("Finishing saves…");
                ctx.request_repaint_after(Duration::from_millis(33));
                if ui.button("Keep editing").clicked() {
                    self.closing = None;
                }
                return;
            }
            ui.heading("Could not finish saving");
            ui.colored_label(RED, self.session.save_error().unwrap());
            let confirm = matches!(self.closing, Some(Closing::ConfirmDiscard));
            if confirm {
                ui.label("Unsaved changes will be lost. Files already saved will stay on disk.");
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Retry save").clicked() {
                    self.session.retry_save();
                    self.closing = Some(Closing::Waiting);
                }
                if ui.button("Keep editing").clicked() {
                    self.closing = None;
                }
                if confirm {
                    if ui.button(RichText::new("Discard and close").color(RED)).clicked() && self.session.discard_failed_draft() {
                        self.closing = Some(Closing::Waiting);
                        ctx.request_repaint();
                    }
                } else if ui.button("Close without saving draft…").clicked() {
                    self.closing = Some(Closing::ConfirmDiscard);
                }
            });
        });
        if dialog.should_close() {
            self.closing = None;
        }
    }

    fn poll_session(&mut self) {
        if !self.session.export_running() {
            self.session.poll();
            return;
        }
        // An earlier error can still be displayed while a retry succeeds.
        let previous_error = self.session.error.take();
        self.session.poll();
        if self.session.error.is_none() {
            self.session.error = previous_error;
            if !self.session.export_running()
                && let Some((_, _, difficulty)) = &mut self.export_metadata
            {
                difficulty.clear();
            }
        }
    }

    pub(super) fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let close = ctx.input(|i| i.viewport().close_requested());
        if close {
            if self.picker.is_some() {
                // A native picker may still return an export destination.
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else {
                self.closing.get_or_insert(Closing::Waiting);
            }
        }
        // Suspend input and song changes while deciding which snapshot to close with.
        if self.closing.is_some() {
            self.dismiss_meter();
            self.drum_dialog = false;
            if self.retime.take().is_some() {
                self.session.cancel_retime();
            }
            self.close_dialog(&ctx, close);
            return;
        }
        self.poll_session();
        self.sync_song();
        self.poll_picker();
        if self.picker.is_none() && self.preview.is_none() && self.retime.is_none() && self.meter_editor.is_none() && !self.help && !self.drum_dialog {
            if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
                self.session.open(path);
            }
            if !ctx.egui_wants_keyboard_input() && !egui::Popup::is_any_open(&ctx) {
                self.shortcuts(&ctx);
            }
        }
        let progress = self.session.progress();
        let busy = progress.is_some()
            || self.session.saving()
            || self.picker.is_some()
            || matches!(self.session.drum_status(), dawsu_timing_session::DrumStatus::Running(_));
        if self.session.player.is_playing() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(if busy { 33 } else { 250 }));
        }

        if self.retime.is_some() || self.drum_dialog || self.meter_editor.is_some() {
            ui.disable();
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
            if self.session.draft_conflict()
                && let Some(prompt) = &self.conflict
            {
                match prompt.show(ui) {
                    Some(conflict::Choice::Keep) => self.session.keep_draft(),
                    Some(conflict::Choice::Map) => self.session.use_map(),
                    None => {}
                }
            }
        }
        let status = egui::Panel::bottom("status")
            .frame(Frame::NONE.fill(STATUS).inner_margin(egui::Margin::symmetric(12, 4)))
            .show(ui, |ui| self.status(ui, progress))
            .response
            .rect;
        ui.painter().hline(status.x_range(), status.top() + 0.5, (1., STATUS_EDGE));
        if self.session.song.is_some() {
            egui::Panel::right("details")
                .resizable(false)
                .exact_size(if ui.available_width() >= 1400. { 310. } else { 288. })
                .frame(Frame::NONE.fill(PANEL).inner_margin(egui::Margin { right: 2, ..egui::Margin::same(10) }))
                .show(ui, |ui| {
                    // Use the outer padding for the thumb. Keep nested lists on their own style.
                    let original = ui.spacing().scroll;
                    let inactive = ui.visuals().widgets.inactive.bg_fill;
                    ui.visuals_mut().widgets.inactive.bg_fill = DIM;
                    let scroll = &mut ui.spacing_mut().scroll;
                    scroll.floating = false;
                    scroll.foreground_color = false;
                    scroll.bar_width = 5.;
                    scroll.bar_inner_margin = 3.;
                    scroll.bar_outer_margin = 0.;
                    // Clear any in-flight passage scroll as well as the offset when the song changes.
                    let salt = "inspector";
                    let id = ui.make_persistent_id(egui::IdSalt::new(salt));
                    ui.data_mut(|data| {
                        let source = data.get_temp_mut_or_default::<std::sync::Weak<crate::Source>>(id);
                        if !source.ptr_eq(&self.source) {
                            source.clone_from(&self.source);
                            data.remove::<egui::scroll_area::State>(id);
                        }
                    });
                    egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
                        ui.spacing_mut().scroll = original;
                        ui.visuals_mut().widgets.inactive.bg_fill = inactive;
                        self.inspector(ui);
                    });
                });
        }
        egui::CentralPanel::default().frame(Frame::NONE.fill(BG)).show(ui, |ui| {
            if self.session.song.is_some() {
                if self.preview.is_some() || self.retime.is_some() || self.meter_editor.is_some() || self.help || self.picker.is_some() || self.drum_dialog {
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
                egui::Grid::new("bindings").min_row_height(18.).spacing([18., 1.]).show(ui, |ui| {
                    for (key, action) in [
                        ("Space", "Play or pause"),
                        ("Left / Right", "Step one beat, or one tick with grid snap"),
                        ("Up / Down", "Previous or next bar"),
                        ("M", "Edit time signature and accents"),
                        ("Shift + M", "Choose and audition click sounds"),
                        ("G", "Toggle grid snap on the timeline"),
                        ("Shift + 1–9", "Snap to 1/1 through 1/9 • 1/3 for triplets"),
                        ("[ / ]", "Previous or next division, up to 1/16"),
                        ("T", "Tap tempo"),
                        ("1", "Set beat 1 here"),
                        ("N", "Check the next bar on the list"),
                        ("Enter", "Confirm this beat"),
                        ("L", "Lock or unlock this beat"),
                        ("Drag", "Move a beat to the grid or a nearby attack"),
                        ("Beat detail", "Pause and drag the center marker • ignores grid"),
                        ("Alt", "Bypass snap • drag a beat to place and lock"),
                        ("Shift + drag", "Select a passage"),
                        ("Wheel", "Scroll bars, pan zoomed overview or zoom detail"),
                        ("Alt or Ctrl + wheel", "Zoom time under the pointer"),
                        ("Shift + wheel", "Scale waveform height without changing volume"),
                        ("Ctrl + Left / Right", "Zoom time out / in"),
                        ("Ctrl + Down / Up", "Decrease / increase waveform height"),
                        ("Ctrl + 0", "Reset hovered view, or stacked bars by default"),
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
        self.show_retime(&ctx);
        self.show_meter(&ctx);
        if self.meter_editor.is_none() && self.session.previewing_meter() {
            self.session.stop_meter_preview();
        }
        self.show_drums(&ctx);
    }

    fn status(&mut self, ui: &mut Ui, progress: Option<(String, f32)>) {
        if let Some(error) = self.session.error.as_deref() {
            let dismiss = ui
                .horizontal(|ui| {
                    let dismiss = ui.button("Dismiss").clicked();
                    ui.add(egui::Label::new(RichText::new(error).color(RED)).truncate().show_tooltip_when_elided(false)).on_hover_text(error);
                    dismiss
                })
                .inner;
            if dismiss {
                self.session.error = None;
            }
        }
        ui.horizontal(|ui| {
            if self.session.song.is_some() {
                let width = ui.available_width() - 260. - ui.spacing().item_spacing.x;
                ui.allocate_ui_with_layout(egui::vec2(width, 24.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(width);
                    self.status_message(ui, progress);
                });
                self.playback_speed(ui);
            } else {
                self.status_message(ui, progress);
            }
        });
    }

    fn status_message(&mut self, ui: &mut Ui, progress: Option<(String, f32)>) {
        if let Some(error) = self.session.player.error() {
            ui.colored_label(AMBER, "Audio unavailable").on_hover_text(error);
            ui.separator();
        }
        if let Some(reason) = self.session.save_error() {
            ui.colored_label(RED, "Save failed").on_hover_text(reason);
            if ui.button("Retry save").clicked() {
                self.session.retry_save();
            }
        } else if self.session.saving() {
            ui.colored_label(CYAN, "Saving...");
        }
        if let Some((label, fraction)) = progress {
            ui.label(label);
            ui.add(egui::ProgressBar::new(fraction).desired_width(140.).desired_height(6.).fill(CYAN));
            ui.colored_label(CYAN, format!("{:.0}% complete", fraction * 100.));
            if ui.button("Cancel").clicked() {
                self.session.cancel();
            }
            return;
        }
        let text =
            if self.session.message.is_empty() { "Drag a beat onto a drum. Alt locks it in place. Shift selects a passage." } else { &self.session.message };
        ui.add(egui::Label::new(RichText::new(text).color(DIM)).truncate().show_tooltip_when_elided(false)).on_hover_text(text);
    }
}

fn archive_target<'a>(map: Option<&'a Path>, audio: &'a Path) -> (Option<&'a Path>, String) {
    // At a volume root there is no parent to suggest. Let the picker choose a location.
    let folder = map.unwrap_or(audio).parent().and_then(Path::parent).filter(|p| !p.as_os_str().is_empty());
    let stem = audio.file_stem().unwrap_or_default().to_string_lossy();
    let name = timing_name(&stem, "osz", |name| folder.is_some_and(|dir| dir.join(name).exists()));
    (folder, name)
}

fn map_target<'a>(map: Option<&'a std::path::Path>, audio: &'a std::path::Path) -> Option<(&'a std::path::Path, String)> {
    let path = map.unwrap_or(audio);
    let folder = path.parent()?;
    let stem = path.file_stem()?.to_string_lossy();
    Some((folder, map_name(&stem, |name| folder.join(name).exists())))
}

fn map_name(stem: &str, exists: impl Fn(&str) -> bool) -> String {
    timing_name(stem, "osu", exists)
}

fn timing_name(stem: &str, extension: &str, exists: impl Fn(&str) -> bool) -> String {
    let mut name = format!("{stem} [Timing].{extension}");
    for number in 2..=10000 {
        if !exists(&name) {
            break;
        }
        name = format!("{stem} [Timing {number}].{extension}");
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_after_save_failure_requires_a_second_discard_choice() {
        use dawsu_timing_session::Session;
        use egui_kittest::{Harness, kittest::Queryable};
        use std::{
            fs,
            time::{Instant, SystemTime, UNIX_EPOCH},
        };
        let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("timing-close-{}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("song.mp3");
        fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/audio-oracle/xing-tagged.mp3"), &path).unwrap();
        let mut session = Session::silent(dir.clone());
        session.open(path);
        let start = Instant::now();
        while session.song.is_none() {
            session.poll();
            assert!(session.error.is_none() && start.elapsed() < Duration::from_secs(30));
            std::thread::yield_now();
        }
        session.cancel();
        session.edit(dawsu_timing_session::Edit::Downbeat { at_ms: 500. });
        let file = dir.join("timing").join(format!("{}.json", session.song.as_ref().unwrap().source.audio_hash));
        fs::File::create_new(&file).unwrap();
        assert!(session.flush().is_err());
        let mut app = TimingApp::new(session);
        app.closing = Some(Closing::Waiting);
        let mut h =
            Harness::builder().with_size([1000., 600.]).with_context_setup(crate::theme::apply).build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), app);
        h.run();
        h.get_by_label("Close without saving draft…").click();
        h.run();
        assert!(h.state().session.saving());
        h.get_by_label("Keep editing").click();
        h.run();
        assert!(h.state().closing.is_none() && h.state().session.save_error().is_some());
        h.state_mut().closing = Some(Closing::Waiting);
        h.run();
        h.get_by_label("Close without saving draft…").click();
        h.run();
        h.get_by_label("Discard and close").click();
        h.run();
        assert!(!h.state().session.saving());
        drop(h);
        assert!(fs::read(file).unwrap().is_empty());
    }

    #[test]
    fn archive_picker_leaves_the_mapset_or_bare_audio_folder() {
        let root = std::env::temp_dir().join(format!("timing-archive-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let map = root.join("set/Hard.osu");
        let audio = root.join("set/audio/track.ogg");
        let existing = root.join("track [Timing].osz");
        std::fs::File::create_new(&existing).unwrap();
        assert_eq!(archive_target(Some(&map), &audio), (Some(root.as_path()), "track [Timing 2].osz".into()));
        assert_eq!(archive_target(None, &audio), (map.parent(), "track [Timing].osz".into()));
        let at_root = root.ancestors().last().unwrap().join("track.ogg");
        assert_eq!(archive_target(None, &at_root), (None, "track [Timing].osz".into()));
        std::fs::remove_file(existing).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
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
