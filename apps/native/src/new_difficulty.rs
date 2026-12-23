//! Named hitsound starter. Instrument browsing uses a disposable, non-persisting
//! session so cancelling cannot replace the instrument on the source difficulty.
use super::Inspector;
use dawsu_application::{Application, HsStarterMode, drum_view::DrumView};
use eframe::egui;
use std::path::PathBuf;

pub(super) struct NewDifficultyModal {
    path: PathBuf,
    name: String,
    focus: bool,
    mode: Option<HsStarterMode>,
    preview: Option<Box<KitPreview>>,
    detecting: Option<std::sync::mpsc::Receiver<Box<KitPreview>>>,
    cached: Option<(String, dawsu_hitsounding::drums::DrumMap)>,
}

enum KitChoice {
    Detect,
    Manual,
    Import(PathBuf),
}

fn manual_kit(app: &mut Application, drums: &mut DrumView, path: &std::path::Path) -> Result<(), String> {
    let action = dawsu_application::drum_view::DrumMapAction::LoadBuiltin { name: "General MIDI".into() };
    drums.apply_action_and_sync(app, path, action)
}

fn assign_note(app: &mut Application, drums: &mut DrumView, path: &std::path::Path, index: usize, note: Option<u8>) -> Result<(), String> {
    drums.set_midi_note(app, path, index, note)?;
    drums.open_or_toggle_and_sync(app, path, None, true)
}

struct KitPreview {
    importing: bool,
    app: Application,
    drums: DrumView,
    pending: Option<(PathBuf, Option<String>)>,
    loading: Option<u64>,
    error: Option<String>,
}

impl KitPreview {
    fn new(map: PathBuf, path: PathBuf, uid: Option<String>) -> Box<Self> {
        let mut app = Application::headless();
        app.request_open(map);
        Box::new(Self { importing: false, app, drums: DrumView::for_editor(), pending: Some((path, uid)), loading: None, error: None })
    }

    fn show(&mut self, ui: &mut egui::Ui) -> Option<KitChoice> {
        let mut choice = None;
        self.app.poll();
        if self.importing {
            if let Some(result) = self.drums.finish_import(&mut self.app) {
                self.importing = false;
                self.error = result.err();
            } else {
                ui.label("Reading drum map…");
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
                return None;
            }
        }
        if !self.app.is_busy()
            && let Some((path, uid)) = self.pending.take()
        {
            if let Some(error) = self.app.error() {
                self.error = Some(error.to_owned());
            } else {
                self.loading = Some(self.app.spawn_load_drum_vst(path, uid));
            }
        }
        if let Some(token) = self.loading
            && let Some(result) = self.app.poll_drum_vst_load(token)
        {
            self.loading = None;
            self.error = result.and_then(|_| self.app.open_drum_vst_editor()).err();
        }
        if self.pending.is_some() || self.loading.is_some() {
            ui.label("Loading instrument…");
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        } else if self.app.drum_vst().is_some() {
            ui.horizontal(|ui| {
                if ui.button("Open instrument").clicked() {
                    self.error = self.app.open_drum_vst_editor().err();
                    self.drums = DrumView::for_editor();
                }
                if ui.button("Detect kit").clicked() {
                    choice = Some(KitChoice::Detect);
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Import drum map…").clicked()
                    && let Some(file) = rfd::FileDialog::new().add_filter("Drum map", &["dawsudrum", "drm", "nka"]).pick_file()
                {
                    choice = Some(KitChoice::Import(file));
                }
                if ui.button("Map notes manually").on_hover_text("Start with General MIDI and change the notes for this preset.").clicked() {
                    choice = Some(KitChoice::Manual);
                }
            });
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::theme::palette().error, error);
            ui.label("Choose a preset and retry detection, or browse to another instrument.");
        }
        choice
    }

    fn prepare(&mut self, choice: KitChoice) -> Result<(), String> {
        let path = self.app.document().ok_or("Reopen the source difficulty.")?.path.clone();
        self.app.drum_vst_state_b64()?;
        match choice {
            KitChoice::Detect => self.drums.build_from_instrument(&mut self.app, &path, None, false, Some(true), true).map(|_| ()),
            KitChoice::Manual => manual_kit(&mut self.app, &mut self.drums, &path),
            KitChoice::Import(file) => {
                self.drums.request_import(&mut self.app, &path, &file, false)?;
                self.importing = true;
                Ok(())
            }
        }
    }
}

impl NewDifficultyModal {
    fn kit(&mut self, ui: &mut egui::Ui, app: &Application) -> bool {
        if let Some(rx) = &self.detecting {
            match rx.try_recv() {
                Ok(preview) => self.preview = Some(preview),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ui.label("Detecting kit…");
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
                    return false;
                }
                Err(_) => {
                    ui.label("Kit detection stopped. Choose an instrument to retry.");
                }
            }
            self.detecting = None;
        }
        ui.horizontal_wrapped(|ui| {
            if app.drum_vst().is_some() && ui.selectable_label(self.preview.is_none(), "Current instrument").clicked() {
                self.preview = None;
            }
            crate::controls::submenu(ui, "Installed instruments", |ui| {
                let mut found = false;
                for vst in app.scanned_vst3_plugins().iter().filter(|v| v.is_instrument) {
                    found = true;
                    if ui.button(&vst.name).clicked() {
                        self.preview = Some(KitPreview::new(self.path.clone(), vst.path.clone(), (!vst.uid.is_empty()).then(|| vst.uid.clone())));
                        ui.close();
                    }
                }
                if !found {
                    ui.label("No scanned instruments. Use Browse.");
                }
            });
            if ui.button("Browse…").clicked()
                && let Some(path) = rfd::FileDialog::new().set_title("Choose a drum instrument").add_filter("VST3", &["vst3"]).pick_file()
            {
                self.preview = Some(KitPreview::new(self.path.clone(), path, None));
            }
        });
        if let Some(preview) = &mut self.preview {
            if let Some(choice) = preview.show(ui) {
                let mut selected = self.preview.take().unwrap();
                let (tx, rx) = std::sync::mpsc::channel();
                self.detecting = Some(rx);
                std::thread::spawn(move || {
                    selected.error = selected.prepare(choice).err();
                    let _ = tx.send(selected);
                });
                ui.ctx().request_repaint();
                return false;
            }
            if preview.importing || preview.loading.is_some() || preview.pending.is_some() || preview.error.is_some() {
                return false;
            }
        }
        let selected = self.preview.as_ref().map_or(app, |p| &p.app);
        let Some(vst) = selected.drum_vst() else {
            ui.label("Choose an instrument to preview its kit.");
            return false;
        };
        ui.strong(&vst.plugin_name);
        let map = if let Some(p) = &self.preview {
            p.drums.active_map(&p.app)
        } else {
            let raw = app.saved_drum_map().0;
            if self.cached.as_ref().map(|(key, _)| key.as_str()) != raw {
                self.cached = raw.and_then(|s| dawsu_hitsounding::drums::read_dawsudrum(s).ok().map(|map| (s.to_owned(), map)));
            }
            self.cached.as_ref().map(|(_, map)| map)
        };
        let Some(map) = map else {
            ui.label("Select a preset in the instrument, then detect the kit.");
            return false;
        };
        ui.label(format!("{} · {} rows", map.name, map.rows.len()));
        let mut change = None;
        egui::ScrollArea::vertical().max_height(160.).show(ui, |ui| {
            for (index, row) in map.rows.iter().enumerate() {
                if self.preview.is_some() {
                    ui.horizontal(|ui| {
                        let mut note = row.midi_note.map_or(-1, i32::from);
                        if ui
                            .add(egui::DragValue::new(&mut note).range(-1..=127).prefix("MIDI "))
                            .on_hover_text("Use −1 to leave this row unassigned.")
                            .changed()
                        {
                            change = Some((index, u8::try_from(note).ok()));
                        }
                        ui.label(&row.name);
                    });
                } else if let Some(note) = row.midi_note {
                    ui.label(format!("{}   MIDI {note}", row.name));
                }
            }
        });
        let ready = map.rows.iter().any(|r| r.midi_note.is_some());
        if let Some((index, note)) = change
            && let Some(preview) = &mut self.preview
        {
            let path = preview.app.document().expect("active kit has a document").path.clone();
            preview.error = assign_note(&mut preview.app, &mut preview.drums, &path, index, note).err();
            return false;
        }
        ready
    }
}

impl Inspector {
    pub fn open_new_difficulty(&mut self, app: &Application) {
        if app.is_busy() {
            return;
        }
        let Some(path) = app.document().map(|d| d.path.clone()) else { return };
        self.new_diff_modal = Some(NewDifficultyModal { path, name: String::new(), focus: true, mode: None, preview: None, detecting: None, cached: None });
    }

    pub fn open_hs_starter(&mut self, app: &Application) {
        self.open_new_difficulty(app);
        if let Some(m) = &mut self.new_diff_modal {
            m.name = "HS".into();
            m.mode = Some(HsStarterMode::CustomOnly);
        }
    }

    pub(super) fn show_new_difficulty_modal(&mut self, ctx: &egui::Context, app: &mut Application) {
        let Some(mut modal) = self.new_diff_modal.take() else { return };
        if app.document().is_none_or(|d| d.path != modal.path) {
            return;
        }
        let mut open = true;
        let (mut submit, mut cancel, mut ready) = (false, false, true);
        let spec = crate::chrome::ModalSpec::new("inspector-new-diff", "New difficulty", 430.);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let resp = ui.add(egui::TextEdit::singleline(&mut modal.name).desired_width(ui.available_width()).hint_text("Difficulty name"));
                    if modal.focus {
                        resp.request_focus();
                        modal.focus = false;
                    }
                    if resp.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                        submit = true;
                    }
                });
                if let Some(mode) = &mut modal.mode {
                    let choices = [
                        (HsStarterMode::CustomOnly, "Custom samples", ""),
                        (HsStarterMode::Default12, "Default sounds", ""),
                        (HsStarterMode::Vst3Kit, "Drum VST3 kit", ""),
                    ];
                    crate::controls::pick_value(ui, crate::controls::Pick::ROW, mode, &choices);
                    if *mode == HsStarterMode::Vst3Kit {
                        ready = modal.kit(ui, app);
                    }
                    ui.label("Keep the song and timing. Start with no hits.");
                }
            });
            ready &= !app.is_busy() && !modal.name.trim().is_empty();
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if modal.mode == Some(HsStarterMode::Vst3Kit) { "Use Kit and review" } else { "Review output" };
                    submit |= crate::chrome::primary_button(ui, label, ready).clicked();
                    cancel = crate::chrome::secondary_button(ui, "Cancel", true).clicked();
                });
            });
        });
        if submit && ready && !cancel && open {
            let name = modal.name.trim().to_owned();
            if let Some(mode) = modal.mode {
                app.review_hs_starter(name, mode, modal.preview.as_ref().map(|p| &p.app));
            } else {
                app.new_diff(name);
            }
        } else if open && !cancel {
            self.new_diff_modal = Some(modal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_manual_map_and_import_keep_the_source_unchanged() {
        use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map, palette_lock};
        use dawsu_hitsounding::drums::read_dawsudrum;
        let _guard = palette_lock();
        let scratch = dawsu_test_support::Scratch::new("starter-manual");
        let (path, _) = copy_synthetic_multi_diff(&scratch);
        let initial = std::fs::read(&path).unwrap();
        let mut h = build_harness(&scratch);
        open_copied_map(&mut h, path.clone());
        let app = &mut h.state_mut().app;
        let path = app.document().unwrap().path.clone();
        assert_eq!(std::fs::read(&path).unwrap(), initial);
        let mut drums = DrumView::for_editor();
        manual_kit(app, &mut drums, &path).unwrap();
        assign_note(app, &mut drums, &path, 0, Some(99)).unwrap();
        let saved = app.saved_drum_map().0.unwrap().to_owned();
        assert_eq!(read_dawsudrum(&saved).unwrap().rows[0].midi_note, Some(99));
        let file = scratch.path("manual.dawsudrum");
        std::fs::write(&file, saved).unwrap();
        assign_note(app, &mut drums, &path, 0, None).unwrap();
        drums.request_import(app, &path, &file, false).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            app.poll();
            if let Some(result) = drums.finish_import(app) {
                result.unwrap();
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(drums.active_map(app).unwrap().rows[0].midi_note, Some(99));
        assert_eq!(std::fs::read(path).unwrap(), initial);
    }
}
