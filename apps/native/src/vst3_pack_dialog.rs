//! "Make hitsound pack from kit" (R-VST3-PACK-MAKER): the kit's sounds on the left, with
//! multi-selection, and the Sample Editor on the right. A change applies to every selected sound.

use dawsu_application::{
    Application,
    bounce_plan::vst3_pack::{self, PackExportSettings, PackFile, PackNormalizeMode, PackRequest, PackRow, TARGET_PEAK_MAX_DBFS, TARGET_PEAK_MIN_DBFS},
    drum_view::{DrumView, RebuildKitGroup, instrument_groups},
    sample_editor::SampleEditRecipe,
};
use eframe::egui::{self, RichText};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[path = "vst3_pack_review.rs"]
mod review;
#[path = "vst3_pack_editor.rs"]
mod vst3_pack_editor;
#[path = "vst3_pack_list.rs"]
mod vst3_pack_list;

use vst3_pack_editor::{EditorKey, PreviewCache, RenderRequest};

const MAX_UNDO: usize = 100;

#[derive(Debug, Clone, PartialEq)]
struct Edited {
    rows: Vec<PackRow>,
    edits: BTreeMap<String, SampleEditRecipe>,
}

pub struct PackDialog {
    pub name: String,
    pub rows: Vec<PackRow>,
    /// The sound the Sample Editor shows.
    pub selected_row: Option<usize>,
    /// Every selected sound, the shown one included.
    pub selected: BTreeSet<usize>,
    /// Sample Editor edits by output file, shared by the sounds layered into it.
    pub edits: BTreeMap<String, SampleEditRecipe>,
    /// Pack-level normalization mode and target sample-peak ceiling.
    pub export_settings: PackExportSettings,
    exporting: bool,
    preview_cache: PreviewCache,
    rendering: Option<RenderRequest>,
    /// The last failed render and its message.
    failed: Vec<(RenderRequest, String)>,
    /// A text field or value had the keyboard in the last frame, so Escape only leaves it.
    typing: bool,
    editor_key: Option<EditorKey>,
    /// Length of the sound in the editor, before its edits.
    source_frames: usize,
    editor_ui: crate::sample_editor::SampleEditorUiState,
    play_when_ready: bool,
    scroll_to: Option<usize>,
    /// The kit's articulations by drum, for extra lanes.
    kit: Vec<RebuildKitGroup>,
    /// Drums that show their extra lanes, counted without the extra lanes.
    expanded: BTreeSet<usize>,
    last: Edited,
    undo: Vec<Edited>,
    redo: Vec<Edited>,
    review: Option<review::Review>,
    error: Option<String>,
}

impl PackDialog {
    /// The dialog for the active drum map `map_name`, its rows pre-filled.
    pub fn new(map_name: &str, rows: Vec<PackRow>) -> Self {
        let selected_row = rows.iter().position(|r| r.note.is_some() && r.target.is_some()).or_else(|| (!rows.is_empty()).then_some(0));
        let mut dialog = PackDialog {
            name: map_name.to_owned(),
            last: Edited { rows: rows.clone(), edits: BTreeMap::new() },
            rows,
            selected_row,
            selected: selected_row.into_iter().collect(),
            edits: BTreeMap::new(),
            export_settings: PackExportSettings::default(),
            exporting: false,
            preview_cache: PreviewCache::default(),
            rendering: None,
            failed: Vec::new(),
            typing: false,
            editor_key: None,
            source_frames: 0,
            editor_ui: Default::default(),
            play_when_ready: false,
            scroll_to: None,
            kit: Vec::new(),
            expanded: BTreeSet::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            review: None,
            error: None,
        };
        dialog.show_lanes(selected_row);
        dialog
    }

    /// The dialog for the loaded Drum VST3; `None` without one.
    pub fn open(app: &Application, drums: &DrumView) -> Option<Self> {
        let (name, rows) = app.vst3_pack_rows(drums)?;
        Some(PackDialog { kit: instrument_groups(app), ..Self::new(&name, rows) })
    }

    pub fn live_plan(&self) -> Vec<PackFile> {
        vst3_pack::plan_pack_with_edits(&self.rows, &self.edits)
    }

    /// The output file of row `i`; `None` when it is skipped or has no note.
    fn file_of(&self, i: usize) -> Option<String> {
        let row = self.rows.get(i).filter(|r| r.note.is_some())?;
        row.target.as_ref().and_then(vst3_pack::target_file_name)
    }

    fn current_file(&self) -> Option<PackFile> {
        let name = self.file_of(self.selected_row?)?;
        self.live_plan().into_iter().find(|f| f.file_name == name)
    }

    /// Keeps a finished render; an earlier failure of that file no longer counts.
    fn rendered(&mut self, file_name: String, signature: Vec<(u8, u8, u8)>, raw_layers: Vec<Vec<f32>>) {
        self.failed.retain(|(failed, _)| failed.file_name != file_name);
        let in_use = self.current_file().map(|file| vst3_pack_editor::with_siblings(self, &file)).unwrap_or_default();
        self.preview_cache.make_room(&file_name, &in_use);
        self.preview_cache.insert(file_name, signature, raw_layers);
    }

    /// Why `file` could not be rendered with its current instruments and velocities.
    fn render_error(&self, file: &PackFile) -> Option<&str> {
        let request = RenderRequest::new(file);
        self.failed.iter().find(|(failed, _)| *failed == request).map(|(_, error)| error.as_str())
    }

    fn selected_files(&self) -> BTreeSet<String> {
        self.selected.iter().filter_map(|&i| self.file_of(i)).collect()
    }

    /// Gives every selected file the change the Sample Editor made to the shown one. Gain counts from
    /// the start of the drag, so a sound that hits its limit gets its balance back.
    fn apply_edit(&mut self, old: &SampleEditRecipe, new: &SampleEditRecipe) {
        let Some(shown) = self.selected_row.and_then(|i| self.file_of(i)) else { return };
        let start_gain = |file: &String| self.last.edits.get(file).map_or(0.0, |r| r.gain_db);
        let moved = new.gain_db - start_gain(&shown);
        let mut changed = Vec::new();
        for file in self.selected_files() {
            let recipe = if file == shown {
                new.clone()
            } else {
                let current = self.edits.get(&file).cloned().unwrap_or_default();
                let mut recipe = vst3_pack::apply_recipe_change(&current, old, new);
                if new.gain_db != old.gain_db {
                    recipe.gain_db = start_gain(&file) + moved;
                }
                recipe.sanitized()
            };
            changed.push((file, recipe));
        }
        for (file, recipe) in changed {
            if recipe.is_default() {
                self.edits.remove(&file);
            } else {
                self.edits.insert(file, recipe);
            }
        }
    }

    /// Drops the edits of files no sound uses, so a later sound cannot inherit them.
    fn drop_unused_edits(&mut self) {
        let used: BTreeSet<String> = (0..self.rows.len()).filter_map(|i| self.file_of(i)).collect();
        self.edits.retain(|file, _| used.contains(file));
    }

    fn reset_selected_edits(&mut self) {
        for file in self.selected_files() {
            self.edits.remove(&file);
        }
    }

    /// One undo step per finished change: a drag or a typed number counts once.
    fn checkpoint(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input() {
            return;
        }
        self.commit();
    }

    fn commit(&mut self) {
        if self.rows == self.last.rows && self.edits == self.last.edits {
            return;
        }
        let now = Edited { rows: self.rows.clone(), edits: self.edits.clone() };
        self.undo.push(std::mem::replace(&mut self.last, now));
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn step_history(&mut self, back: bool) {
        // A value still being typed is a step too.
        self.commit();
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some(state) = from.pop() else { return };
        let shown = self.selected_row.and_then(|i| self.rows.get(i)).cloned();
        let count_before = self.rows.len();
        to.push(std::mem::replace(&mut self.last, state));
        self.rows = self.last.rows.clone();
        self.edits = self.last.edits.clone();
        let count = self.rows.len();
        self.selected.retain(|&i| i < count);
        self.selected_row = self.selected_row.filter(|&i| i < count).or(self.selected.first().copied()).or((count > 0).then_some(0));
        self.selected.extend(self.selected_row);
        // A lane that came or went can put another sound in the editor.
        if count != count_before && self.selected_row.and_then(|i| self.rows.get(i)) != shown.as_ref() {
            self.play_when_ready = false;
        }
        self.show_lanes(self.selected.clone());
    }

    /// The pack maker's keys, while no text field or value has the keyboard.
    fn keys(&mut self, ctx: &egui::Context, app: &mut Application) {
        if ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx) {
            return;
        }
        use egui::{Key, Modifiers};
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(Modifiers::COMMAND, Key::Y) {
            self.step_history(false);
        } else if pressed(Modifiers::COMMAND, Key::Z) {
            self.step_history(true);
        } else if pressed(Modifiers::COMMAND, Key::A) {
            self.select_all(true);
        } else if pressed(Modifiers::NONE, Key::ArrowDown) {
            self.step_row(true);
        } else if pressed(Modifiers::NONE, Key::ArrowUp) {
            self.step_row(false);
        } else if pressed(Modifiers::NONE, Key::Space) {
            if self.editor_key.is_some() {
                app.sample_editor_toggle_play();
            } else {
                vst3_pack_editor::audition(app, self);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn seed_preview_cache(&mut self, file_name: &str, sig: Vec<(u8, u8, u8)>, raw_layers: Vec<Vec<f32>>) {
        self.rendered(file_name.to_owned(), sig, raw_layers);
    }
}

fn pick_folder() -> Option<PathBuf> {
    rfd::FileDialog::new().set_title("Folder for the hitsound pack").pick_folder()
}

fn body_contents(ui: &mut egui::Ui, app: &mut Application, dialog: &mut PackDialog) {
    let p = crate::theme::palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let name_lbl = ui.label("Preset name").id;
        ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(220.0)).labelled_by(name_lbl);
        ui.add_space(8.0);
        let norm_lbl = ui.label("Normalize").id;
        crate::controls::combo("vst3-pack-normalize")
            .selected_text(dialog.export_settings.normalize_mode.label())
            .width(136.0)
            .show_ui(ui, |ui| {
                for mode in PackNormalizeMode::ALL {
                    ui.selectable_value(&mut dialog.export_settings.normalize_mode, mode, mode.label());
                }
            })
            .response
            .labelled_by(norm_lbl);
        if dialog.export_settings.normalize_mode != PackNormalizeMode::Off {
            let ceil_lbl = ui.label("Ceiling").id;
            ui.add(
                egui::DragValue::new(&mut dialog.export_settings.target_peak_dbfs)
                    .range(TARGET_PEAK_MIN_DBFS..=TARGET_PEAK_MAX_DBFS)
                    .speed(0.1)
                    .max_decimals(1)
                    .suffix(" dBFS"),
            )
            .labelled_by(ceil_lbl)
            .on_hover_text(
                "The peak each file is brought to before your edits. Sounds on one lane that unfolds keep their balance: the loudest gets this peak.",
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::controls::add_enabled(ui, !dialog.redo.is_empty(), egui::Button::new("Redo")).on_hover_text("Ctrl+Shift+Z").clicked() {
                dialog.step_history(false);
            }
            let changed = dialog.rows != dialog.last.rows || dialog.edits != dialog.last.edits;
            if crate::controls::add_enabled(ui, changed || !dialog.undo.is_empty(), egui::Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
                dialog.step_history(true);
            }
        });
    });
    ui.add_space(10.0);

    vst3_pack_editor::sync(ui.ctx(), app, dialog);
    vst3_pack_editor::render_next(app, dialog);
    // Only a sound that waits to be heard shows a spinner; the others can be played meanwhile.
    let rendering = dialog.play_when_ready.then(|| dialog.current_file().map(|f| f.file_name)).flatten();
    let size = ui.available_size();
    let gap = 12.0;
    let left_w = (size.x * 0.4).clamp(400.0, 500.0);
    let right_w = size.x - left_w - gap;
    let card = egui::Frame::new().fill(p.panel).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(crate::theme::RADIUS_PANEL);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(egui::vec2(left_w, size.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            card.show(ui, |ui| {
                let inner = egui::vec2(left_w - 2.0, size.y - 2.0);
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(3.0);
                vst3_pack_list::selection_bar(ui, dialog);
                if let Some(i) = vst3_pack_list::show(ui, dialog, app.drum_vst().is_some(), rendering.as_deref()) {
                    // A selected sound plays without losing the selection.
                    if dialog.selected.contains(&i) {
                        dialog.selected_row = Some(i);
                    } else {
                        dialog.click(i, egui::Modifiers::NONE);
                    }
                    vst3_pack_editor::audition(app, dialog);
                    ui.ctx().request_repaint();
                }
            });
        });
        ui.allocate_ui_with_layout(egui::vec2(right_w, size.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            card.inner_margin(12.0).show(ui, |ui| {
                let inner = egui::vec2(right_w - 26.0, size.y - 26.0);
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                let mut state = std::mem::take(&mut dialog.editor_ui);
                vst3_pack_editor::show(ui, app, dialog, &mut state);
                dialog.editor_ui = state;
            });
        });
    });
    dialog.checkpoint(ui.ctx());
}

/// Draws the dialog while `slot` holds one. Called after Drum Map Setup's own modal so it sits on
/// top and receives clicks. Returns a status line for the Sample presets section.
pub fn show(ctx: &egui::Context, app: &mut Application, drums: &DrumView, slot: &mut Option<PackDialog>) -> Option<Result<String, String>> {
    let dialog = slot.as_mut()?;

    if let Some(review) = dialog.review.take() {
        review.show(ctx, app, dialog);
        return None;
    }
    if dialog.exporting {
        if !app.sample_preset_job_running() {
            // The Sample Editor session set aside comes back in the next frame.
            ctx.request_repaint();
            *slot = None;
            return None;
        }
        let (label, can_cancel) = app.vst3_pack_progress().unwrap_or_else(|| ("Refreshing sample presets…".into(), false));
        let mut open = true;
        let mut cancel = false;
        let spec = crate::chrome::ModalSpec::new("vst3-pack-export", "Making hitsound pack", 380.);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = crate::chrome::secondary_button(ui, "Cancel export", can_cancel).clicked();
                });
            });
        });
        if can_cancel && (cancel || !open) {
            app.cancel_vst3_pack();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        return None;
    }
    if let Some(outcome) = app.poll_vst3_pack_preview() {
        let request = dialog.rendering.take();
        match outcome.result {
            Ok(render) => {
                dialog.rendered(render.file_name, render.render_signature, render.raw_layers);
            }
            Err(err) => dialog.failed.extend(request.map(|request| (request, err))),
        }
    }
    dialog.keys(ctx, app);
    if app.vst3_pack_preview_running() {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    let running = app.sample_preset_job_running();
    let mut open = true;
    let mut close = false;
    let mut status = None;
    let screen = ctx.content_rect();
    let width = 1320.0f32.min((screen.width() - 32.0).max(420.0));
    let mut spec = crate::chrome::ModalSpec::new("vst3-pack-maker", "Make hitsound pack from kit", width);
    spec.max_height = 860.0f32.min((screen.height() - 32.0).max(400.0));
    // A click beside the window must not throw the edits away.
    spec.close_on_backdrop = false;
    spec.close_on_escape = !dialog.typing;
    let body_h = spec.max_height - spec.header_h - 100.0;

    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let p = crate::theme::palette();
            ui.allocate_ui(egui::vec2(ui.available_width(), body_h), |ui| body_contents(ui, app, dialog));

            if let Some(error) = &dialog.error {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(error).size(11.0).color(p.error)).wrap());
            }
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let live_plan = dialog.live_plan();
                let ready = !running && !live_plan.is_empty() && !dialog.name.trim().is_empty();
                let why = if running {
                    "Wait for the current sample preset job to finish"
                } else if live_plan.is_empty() {
                    "Pick an osu! sound for at least one instrument"
                } else {
                    "Type a preset name first"
                };
                let make = crate::chrome::primary_button(ui, "Make pack…", ready)
                    .on_hover_text("Render the sounds into a new folder in your sample library folder and save them as a sample preset")
                    .on_disabled_hover_text(why);
                // Without a usable sample library folder the user picks one.
                let mapset = app.document().and_then(|d| d.path.parent()).map(dawsu_foundation::path::plain_os_path);
                let outside = |folder: &PathBuf| mapset.as_ref().is_none_or(|mapset| !dawsu_foundation::path::plain_os_path(folder).starts_with(mapset));
                let library = app.preferences().hitsound_library.clone().filter(|folder| make.clicked() && folder.is_dir() && outside(folder));
                let new_folder = library.is_some();
                if make.clicked()
                    && let Some(folder) = library.or_else(pick_folder)
                {
                    dialog.error = None;
                    match review::Review::begin(app, dialog.request(folder), new_folder) {
                        Ok(review) => {
                            app.sample_editor_stop();
                            dialog.review = Some(review);
                        }
                        Err(error) => dialog.error = Some(error),
                    }
                    ctx.request_repaint();
                }
                let plain =
                    crate::chrome::secondary_button(ui, "Save without sounds", true).on_hover_text("Save the drum map as it is (it needs the VST3 to play)");
                if plain.clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_title("Save drum map")
                        .add_filter("Drum maps", &["dawsudrum"])
                        .set_file_name(format!("{}.dawsudrum", dialog.name.trim()))
                        .save_file()
                {
                    match drums.export_active_to_path(app, &path) {
                        Ok(()) => {
                            status = Some(Ok(format!("Saved drum map to {}.", dawsu_foundation::display_path(&path))));
                            close = true;
                        }
                        Err(e) => dialog.error = Some(e),
                    }
                }
                if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                    close = true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let noun = if live_plan.len() == 1 { "file" } else { "files" };
                    let size = dawsu_application::osz_budget::format_mb(dialog.preview_cache.estimated_wav_bytes(&live_plan));
                    let mut text = format!("{} {noun}, up to {size}. Saved outside the mapset.", live_plan.len());
                    if app.vst3_pack_preview_running() {
                        let done = live_plan.iter().filter(|f| dialog.preview_cache.fresh(f).is_some()).count();
                        text.push_str(&format!(" Loading sounds, {done} of {} ready.", live_plan.len()));
                    }
                    ui.label(RichText::new(text).size(11.5).color(crate::theme::palette().muted));
                });
            });
        });
        if close {
            m.close();
        }
    });
    dialog.typing = ctx.egui_wants_keyboard_input();
    if !dialog.exporting && (close || !open) {
        app.cancel_vst3_pack_preview();
        ctx.request_repaint();
        *slot = None;
    }
    status
}

impl PackDialog {
    fn request(&self, folder: PathBuf) -> PackRequest {
        PackRequest { preset_name: self.name.trim().to_owned(), folder, files: self.live_plan(), replace: false, export_settings: self.export_settings }
    }
}

#[cfg(test)]
mod tests {
    use super::vst3_pack_list::GHOST_VELOCITY;
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
    use egui::{Modifiers, accesskit::Role};
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };

    fn sample_row(name: &str, note: u8, set: SampleSet, hit: Hitsound, index: u32) -> PackRow {
        PackRow {
            name: name.into(),
            note: Some(note),
            channel: 9,
            target: Some(SampleIdentity::Standard { set, sound: Sound::Hit(hit), index: CustomIndex::new(index) }),
            velocity: 100,
            gain_db: 0.0,
            extra: false,
            piece: None,
        }
    }

    /// Kick and Sub Kick share a file; Snare and Hat have their own.
    fn kit() -> PackDialog {
        let mut dialog = PackDialog::new(
            "Test Kit",
            vec![
                sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1),
                sample_row("Snare", 38, SampleSet::Drum, Hitsound::Clap, 1),
                sample_row("Sub Kick", 35, SampleSet::Drum, Hitsound::Normal, 1),
                sample_row("Hat", 42, SampleSet::Soft, Hitsound::Whistle, 1),
            ],
        );
        for file in dialog.live_plan() {
            let layers = file.layers.iter().map(|_| vec![0.4; 4410 * 2]).collect();
            dialog.seed_preview_cache(&file.file_name, file.render_signature(), layers);
        }
        dialog
    }

    type State = (Application, PackDialog);

    fn harness(dialog: PackDialog) -> Harness<'static, State> {
        let mut h = Harness::builder().with_size(egui::vec2(1280.0, 720.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
            |ui, (app, dialog): &mut State| {
                app.poll();
                dialog.keys(ui.ctx(), app);
                body_contents(ui, app, dialog);
            },
            (Application::headless(), dialog),
        );
        h.run_steps(3);
        h
    }

    fn click(h: &mut Harness<'static, State>, name: &str, modifiers: Modifiers) {
        h.get_by_role_and_label(Role::Button, name).click_modifiers(modifiers);
        h.run_steps(3);
    }

    fn names(dialog: &PackDialog) -> Vec<&str> {
        dialog.selected.iter().map(|&i| dialog.rows[i].name.as_str()).collect()
    }

    #[test]
    fn a_changed_velocity_needs_a_new_render_and_gain_does_not() {
        let mut dialog = kit();
        assert!(dialog.preview_cache.fresh(&dialog.live_plan()[1]).is_some());
        dialog.rows[1].gain_db = -3.0;
        assert!(dialog.preview_cache.fresh(&dialog.live_plan()[1]).is_some());
        dialog.rows[1].velocity = 45;
        assert!(dialog.preview_cache.fresh(&dialog.live_plan()[1]).is_none());
        dialog.rows[1].velocity = 100;
        dialog.rows[1].note = Some(40);
        assert!(dialog.preview_cache.fresh(&dialog.live_plan()[1]).is_none());
    }

    #[test]
    fn replacement_review_keeps_the_selected_layers_and_preset() {
        let mut dialog = PackDialog::new("Reviewed", vec![sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1)]);
        let request = dialog.request(PathBuf::from("pack"));
        dialog.rows[0].velocity = 42;
        dialog.name = "Edited".into();
        assert_eq!(request.preset_name, "Reviewed");
        assert_eq!(request.files[0].layers[0].velocity, 100);
        assert_ne!(request.files, dialog.live_plan());
        assert!(!request.replace);
    }

    #[test]
    fn clicks_select_one_a_range_or_more_and_ctrl_a_selects_all() {
        let mut h = harness(kit());
        click(&mut h, "Snare", Modifiers::NONE);
        assert_eq!(names(&h.state().1), ["Snare"]);
        click(&mut h, "Hat", Modifiers::SHIFT);
        assert_eq!(names(&h.state().1), ["Snare", "Sub Kick", "Hat"]);
        assert_eq!(h.state().1.selected_row, Some(1), "the first sound stays in the editor");
        click(&mut h, "Sub Kick", Modifiers::COMMAND);
        assert_eq!(names(&h.state().1), ["Snare", "Hat"]);
        h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        assert_eq!(h.state().1.selected.len(), 4);
        click(&mut h, "Kick", Modifiers::NONE);
        h.key_press(egui::Key::ArrowDown);
        h.run_steps(2);
        assert_eq!(names(&h.state().1), ["Snare"]);
    }

    #[test]
    fn a_sample_editor_change_reaches_every_selected_file_and_undoes_in_one_step() {
        let mut dialog = kit();
        dialog.edits.insert("soft-hitwhistle.wav".into(), SampleEditRecipe { fade_in_ms: 7.0, ..Default::default() });
        dialog.last.edits = dialog.edits.clone();
        let mut h = harness(dialog);
        click(&mut h, "Snare", Modifiers::NONE);
        click(&mut h, "Hat", Modifiers::COMMAND);
        click(&mut h, "Snare", Modifiers::COMMAND);
        click(&mut h, "Snare", Modifiers::COMMAND);
        assert!(h.query_by_label("Editing 2 files").is_some());
        h.get_by_role_and_label(Role::Tab, "Fades & Trim").click();
        h.run_steps(3);
        h.get_by_label("Reverse").click();
        h.run_steps(3);
        let dialog = &h.state().1;
        assert!(dialog.edits["drum-hitclap.wav"].reverse);
        let hat = &dialog.edits["soft-hitwhistle.wav"];
        assert!(hat.reverse && hat.fade_in_ms == 7.0, "its own edit is kept");
        assert!(!dialog.edits.contains_key("drum-hitnormal.wav"), "an unselected file is left alone");
        assert!(dialog.live_plan().iter().any(|f| f.file_name == "drum-hitclap.wav" && f.recipe.reverse), "the export gets it");

        h.key_press_modifiers(Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        let (app, dialog) = h.state();
        assert!(!dialog.edits.contains_key("drum-hitclap.wav") && !dialog.edits["soft-hitwhistle.wav"].reverse);
        assert_eq!(app.kit_sound_recipe(), Some(&SampleEditRecipe::default()), "the open editor follows Undo");
        h.get_by_label("Redo").click();
        h.run_steps(3);
        assert!(h.state().1.edits["drum-hitclap.wav"].reverse);

        h.get_by_label("Reset").click();
        h.run_steps(3);
        assert!(h.state().1.edits.is_empty(), "Reset clears the selected files: {:?}", h.state().1.edits);
    }

    #[test]
    fn velocity_and_gain_move_the_selected_sounds_together() {
        let mut dialog = kit();
        dialog.rows[3].velocity = 60;
        dialog.rows[3].gain_db = -4.0;
        dialog.commit();
        dialog.selected = [1, 3].into();
        dialog.selected_row = Some(1);
        let before = dialog.rows[1].clone();
        dialog.rows[1].velocity = 90;
        dialog.rows[1].gain_db = 2.0;
        dialog.finish_row_edit(1, &before, before.target.clone());
        assert_eq!((dialog.rows[3].velocity, dialog.rows[3].gain_db), (50, -2.0));
        assert_eq!((dialog.rows[0].velocity, dialog.rows[0].gain_db), (100, 0.0), "not selected");
    }

    #[test]
    fn a_drag_past_a_limit_and_back_keeps_the_balance() {
        let mut dialog = kit();
        dialog.rows[3].velocity = 125;
        dialog.edits.insert("soft-hitwhistle.wav".into(), SampleEditRecipe { gain_db: 20.0, ..Default::default() });
        dialog.commit();
        dialog.selected = [1, 3].into();
        dialog.selected_row = Some(1);
        let recipe = |gain_db: f32| SampleEditRecipe { gain_db, ..Default::default() };
        for (velocity, gain) in [(100, 0.0), (115, 10.0), (100, 0.0)].windows(2).map(|w| (w[1].0, (w[0].1, w[1].1))) {
            let before = dialog.rows[1].clone();
            dialog.rows[1].velocity = velocity;
            dialog.finish_row_edit(1, &before, before.target.clone());
            dialog.apply_edit(&recipe(gain.0), &recipe(gain.1));
        }
        assert_eq!(dialog.rows[3].velocity, 125);
        assert_eq!(dialog.edits["soft-hitwhistle.wav"].gain_db, 20.0);
    }

    #[test]
    fn a_skipped_sounds_edits_never_reach_another_sound() {
        let edit = SampleEditRecipe { reverse: true, ..Default::default() };
        let clap = kit().rows[1].target.clone();
        for skip in
            [|d: &mut PackDialog| d.skip_selected(), |d: &mut PackDialog| d.set_target(1, None), |d: &mut PackDialog| d.set_target(1, d.rows[0].target.clone())]
        {
            let mut dialog = kit();
            dialog.edits.insert("drum-hitclap.wav".into(), edit.clone());
            dialog.click(1, Modifiers::NONE);
            skip(&mut dialog);
            dialog.set_target(3, clap.clone());
            assert_eq!(dialog.file_of(3).as_deref(), Some("drum-hitclap.wav"));
            assert!(dialog.edits.is_empty(), "{:?}", dialog.edits);
        }
    }

    #[test]
    fn undo_while_a_value_is_typed_takes_back_only_that_value() {
        let mut dialog = kit();
        dialog.rows[0].velocity = 90;
        dialog.commit();
        dialog.rows[0].velocity = 80;
        dialog.step_history(true);
        assert_eq!(dialog.rows[0].velocity, 90);
        dialog.step_history(false);
        assert_eq!(dialog.rows[0].velocity, 80);
    }

    #[test]
    fn a_failed_render_counts_only_for_the_velocity_it_was_made_with() {
        let mut dialog = kit();
        dialog.preview_cache = PreviewCache::default();
        let file = dialog.current_file().unwrap();
        dialog.failed.push((RenderRequest::new(&file), "Silent".into()));
        let mut h = harness(dialog);
        assert!(h.query_by_label("Silent").is_some());
        h.state_mut().1.rows[0].velocity = 120;
        h.run_steps(2);
        assert!(h.query_by_label("Silent").is_none());
    }

    #[test]
    fn the_picked_sound_renders_first_then_the_rest_of_the_list_once() {
        let mut dialog = kit();
        dialog.preview_cache = PreviewCache::default();
        let files: Vec<_> = dialog.live_plan().into_iter().map(|f| f.file_name).collect();
        let last = dialog.rows.len() - 1;
        dialog.click(last, Modifiers::NONE);
        let mut order = Vec::new();
        while let Some(file) = vst3_pack_editor::next_render(&dialog) {
            assert!(order.len() < files.len(), "{order:?}");
            // The second sound fails: it is not tried again and the others still come.
            if order.len() == 1 {
                dialog.failed.push((RenderRequest::new(&file), "Silent".into()));
            } else {
                dialog.preview_cache.insert(file.file_name.clone(), file.render_signature(), vec![vec![0.5; 200]; file.layers.len()]);
            }
            order.push(file.file_name);
        }
        assert_eq!(order[0], dialog.file_of(last).unwrap());
        assert_eq!(order.iter().collect::<BTreeSet<_>>(), files.iter().collect());
    }

    #[test]
    fn a_drum_with_49_sounds_keeps_all_its_renders() {
        let snare = |n: u32| PackRow { piece: Some("Snare".into()), ..sample_row(&format!("Snare {n}"), 38, SampleSet::Drum, Hitsound::Clap, n) };
        let mut rows: Vec<_> = (1..=49).map(snare).collect();
        rows.insert(1, sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1));
        let mut dialog = PackDialog::new("Large Kit", rows);
        for file in dialog.live_plan() {
            dialog.seed_preview_cache(&file.file_name, file.render_signature(), vec![vec![0.4; 200]]);
        }
        let plan = dialog.live_plan();
        let missing: Vec<_> = plan.iter().filter(|f| dialog.preview_cache.fresh(f).is_none()).map(|f| f.names[0].as_str()).collect();
        assert_eq!(missing, ["Kick"], "only the sound of the other drum makes room");
    }

    #[test]
    fn a_sound_waits_for_the_others_of_its_drum_and_is_as_loud_as_in_the_pack() {
        let mut dialog = kit();
        // The snare and the hat become two sounds of one drum; the hat is four times softer.
        dialog.rows[1].piece = Some("Snare".into());
        dialog.rows[3].piece = Some("Snare".into());
        dialog.preview_cache = PreviewCache::default();
        dialog.click(3, Modifiers::NONE);
        let mut h = harness(dialog);
        let amp = |file: &PackFile| if file.names[0] == "Hat" { 0.1 } else { 0.4 };
        for expected in ["Hat", "Snare"] {
            let dialog = &mut h.state_mut().1;
            assert!(dialog.editor_key.is_none(), "it waits for the {expected}");
            let file = vst3_pack_editor::next_render(dialog).unwrap();
            assert_eq!(file.names, [expected]);
            dialog.preview_cache.insert(file.file_name.clone(), file.render_signature(), vec![vec![amp(&file); 4410 * 2]]);
            h.run_steps(3);
        }
        let (app, dialog) = h.state();
        assert!(dialog.editor_key.is_some());
        let plan = dialog.live_plan();
        let raw: Vec<_> = plan.iter().map(|f| vec![vec![amp(f); 4410 * 2]; f.layers.len()]).collect();
        let pack = vst3_pack::shape_pack_clips(&plan, &raw, vst3_pack::PACK_SAMPLE_RATE, dialog.export_settings).unwrap();
        let hat = plan.iter().position(|f| f.names == ["Hat"]).unwrap();
        let waveform = app.sample_editor_snapshot().unwrap().source_waveform;
        let heard = waveform.columns.iter().fold(0.0f32, |peak, (low, high)| peak.max(high.abs()).max(low.abs()));
        let exported = vst3_pack::clip_peak(&pack.clips[hat]);
        assert!((heard - exported).abs() < 2e-3 && exported < 0.3, "{heard} {exported}");
    }

    #[test]
    fn a_drum_opens_to_add_a_ghost_note_and_its_other_articulations() {
        use dawsu_application::drum_view::RebuildKitItem;
        let mut dialog = kit();
        let item = |name: &str, note, is_choke| RebuildKitItem { is_choke, ..RebuildKitItem::new(name, note) };
        dialog.kit = vec![
            RebuildKitGroup::new("Kicks", vec![item("Kick", 36, false)]),
            RebuildKitGroup::new("Snare", vec![item("Snare", 38, false), item("Rimshot", 40, false), item("Snare Choke", 41, true)]),
        ];
        let mut h = harness(dialog);
        click(&mut h, "Show extra lanes of Snare", Modifiers::NONE);
        click(&mut h, "Ghost note", Modifiers::NONE);
        let dialog = &h.state().1;
        let ghost = &dialog.rows[2];
        assert_eq!((ghost.name.as_str(), ghost.note, ghost.velocity, ghost.extra), ("Snare ghost", Some(38), GHOST_VELOCITY, true));
        assert_eq!(dialog.file_of(2).as_deref(), Some("drum-hitclap2.wav"), "a file of its own");
        assert_eq!((names(dialog), dialog.rows[1].velocity), (vec!["Snare ghost"], 100));

        click(&mut h, "Articulation…", Modifiers::NONE);
        assert!(h.query_by_label("Snare Choke").is_none());
        click(&mut h, "Rimshot", Modifiers::NONE);
        let dialog = &h.state().1;
        assert_eq!((dialog.rows[3].name.as_str(), dialog.rows[3].note, dialog.live_plan().len()), ("Rimshot", Some(40), 5));

        // Closed, the lanes stay in the pack and the arrow keys pass over them.
        click(&mut h, "Hide extra lanes of Snare", Modifiers::NONE);
        assert!(h.query_by_role_and_label(Role::Button, "Rimshot").is_none());
        let dialog = &mut h.state_mut().1;
        assert_eq!(names(dialog), ["Snare"]);
        dialog.step_row(true);
        assert_eq!((names(dialog), dialog.live_plan().len()), (vec!["Sub Kick"], 5));

        // A range over the closed drum leaves its hidden lanes alone, and closing one drops them.
        dialog.click(0, Modifiers::NONE);
        dialog.click(4, Modifiers::SHIFT);
        assert_eq!(names(dialog), ["Kick", "Snare", "Sub Kick"]);
        dialog.select_all(true);
        assert_eq!(names(dialog).len(), 6);
        h.run_steps(2);
        click(&mut h, "Hide extra lanes of Snare", Modifiers::NONE);
        assert_eq!(names(&h.state().1), ["Kick", "Snare", "Sub Kick", "Hat"]);

        click(&mut h, "Show extra lanes of Snare", Modifiers::NONE);
        click(&mut h, "Remove Snare ghost", Modifiers::NONE);
        let dialog = &mut h.state_mut().1;
        assert_eq!((dialog.rows.len(), names(dialog)), (5, vec!["Snare"]));
        assert_eq!(dialog.last.rows, dialog.rows, "a step of its own");
        dialog.step_history(true);
        assert_eq!(dialog.rows[2].name, "Snare ghost");
    }

    #[test]
    fn group_file_actions_keep_the_edits_with_their_sounds() {
        let mut dialog = kit();
        let edit = SampleEditRecipe { reverse: true, ..Default::default() };
        dialog.edits.insert("drum-hitnormal.wav".into(), edit.clone());
        let files = |d: &PackDialog| (0..d.rows.len()).map(|i| d.file_of(i).unwrap_or_default()).collect::<Vec<_>>();

        dialog.select_all(true);
        dialog.separate_files();
        assert_eq!(files(&dialog), ["drum-hitnormal.wav", "drum-hitclap.wav", "drum-hitnormal2.wav", "soft-hitwhistle.wav"]);
        assert_eq!(dialog.edits["drum-hitnormal2.wav"], edit);

        dialog.click(0, Modifiers::NONE);
        dialog.set_sample_set(SampleSet::Soft);
        assert_eq!(files(&dialog)[0], "soft-hitnormal.wav");
        assert!(dialog.edits.contains_key("soft-hitnormal.wav") && !dialog.edits.contains_key("drum-hitnormal.wav"));

        dialog.add_take();
        // The copy sits under its own sound.
        assert_eq!((dialog.rows.len(), dialog.selected_row, dialog.rows[1].extra), (5, Some(1), true));
        assert_eq!(files(&dialog)[1], "soft-hitnormal2.wav");
        dialog.skip_selected();
        assert_eq!(dialog.live_plan().len(), 4);
    }

    #[test]
    fn one_file_each_moves_the_upper_sound_away_from_an_unselected_one() {
        let files = |d: &PackDialog| (d.file_of(0).unwrap(), d.file_of(2).unwrap());
        let mut dialog = kit();
        dialog.click(0, Modifiers::NONE);
        dialog.separate_files();
        assert_eq!(files(&dialog), ("drum-hitnormal2.wav".into(), "drum-hitnormal.wav".into()));

        let mut dialog = kit();
        dialog.selected = [0, 2].into();
        dialog.separate_files();
        assert_eq!(files(&dialog), ("drum-hitnormal.wav".into(), "drum-hitnormal2.wav".into()), "the first selected sound keeps the file");
    }

    #[test]
    fn the_sound_picked_at_the_start_shows_in_the_list() {
        let drum = PackRow { note: None, ..sample_row("Snare", 38, SampleSet::Drum, Hitsound::Clap, 1) };
        let ghost = PackRow { extra: true, ..sample_row("Snare ghost", 38, SampleSet::Drum, Hitsound::Clap, 2) };
        let h = harness(PackDialog::new("Test Kit", vec![drum, ghost]));
        assert_eq!(names(&h.state().1), ["Snare ghost"]);
        assert!(h.query_by_role_and_label(Role::Button, "Snare ghost").is_some(), "the list shows the selected sound");
    }

    #[test]
    fn add_take_ends_a_play_that_waits_for_its_sound() {
        let mut dialog = kit();
        dialog.click(1, Modifiers::NONE);
        dialog.edits.insert("drum-hitclap.wav".into(), SampleEditRecipe { reverse: true, ..Default::default() });
        vst3_pack_editor::audition(&mut Application::headless(), &mut dialog);
        assert!(dialog.play_when_ready, "Play waits for the edited snare");
        dialog.add_take();
        assert_eq!(dialog.selected_row, Some(2), "the copy is in the editor");
        assert!(!dialog.play_when_ready, "nobody pressed Play for the copy");
    }

    #[test]
    fn each_sound_shows_its_pre_filled_file_and_the_file_can_be_changed() {
        let mut h = harness(PackDialog::new("Kit", vec![sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1)]));
        let file = |n: &egui_kittest::Node<'_>| n.accesskit_node().role() == Role::ComboBox && n.accesskit_node().value().as_deref() == Some("drum-hitnormal");
        h.query_all_by_role(Role::ComboBox).find(file).expect("its pre-filled file").click();
        h.run_steps(2);
        h.get_by_label("soft-hitclap").click();
        h.run_steps(2);
        assert_eq!(h.state().1.live_plan()[0].file_name, "soft-hitclap.wav");
        assert!(h.query_by_label_contains("Load a Drum VST3 instrument").is_some(), "nothing rendered yet");
    }
}
