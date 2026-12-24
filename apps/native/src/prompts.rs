//! The editor's own questions as dialogs (MAP.md W4-1, Tauri `modal.js`'s state dialogs): an error,
//! the save problems, Review Save, unsaved changes before opening another map, Revert, the files an
//! action will write, Generate hitsound difficulty options, and the first launch's keyboard preset.
//! One shows at a time, in the Tauri order; each answer is the call the Tauri `act` action makes.

mod cut_off;
mod moved;

use crate::export::default_copies::{Asked, section_with};
use dawsu_application::{Application, DefaultCopy};
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

mod keep_edits;

/// The first line of the review's Default sound copies section.
const COPIES_INTRO: &str = "These files would hold only osu!'s default sounds. They are left out unless you choose Write the copy.";

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| display_path(&path.to_string_lossy()), |n| n.to_string_lossy().into_owned())
}

/// Strips Windows extended-length path prefixes (`\\?\` and `\\?\UNC\`) for UI display.
pub fn display_path(raw: &str) -> String {
    dawsu_foundation::display_path(raw)
}

/// Map › Generate hitsound difficulty… (Tauri `openGenerate` in `editor/dialogs-copy.js`): makes a
/// `[Hitsounds]` copy of the saved difficulty that plays exactly like it, with no mixes and no review.
/// Unsaved edits ask to save first.
#[derive(Default)]
pub struct GenerateDialog {
    pub open: bool,
    source: PathBuf,
}

impl GenerateDialog {
    pub fn open(&mut self, app: &Application) {
        if app.is_busy() {
            return;
        }
        if let Some(doc) = app.document() {
            self.open = true;
            self.source = doc.path.clone();
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application) {
        if !self.open {
            return;
        }
        if app.document().map(|d| d.path.as_path()) != Some(self.source.as_path()) {
            self.open = false;
            return;
        }
        let busy = app.is_busy();
        let unsaved = app.has_dirty_beatmap();
        let mut open = self.open;
        let mut submit = false;
        let mut spec = crate::chrome::ModalSpec::new("generate-options", "Generate hitsound difficulty", 460.0);
        spec.max_height = 280.0;
        let source_name = name_of(&self.source);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.label(format!("Generate from {source_name}"));
                ui.add_space(4.0);
                ui.label("The Hitsounds difficulty plays exactly like this one and uses the same samples. No new sound files are written.");
                if unsaved {
                    ui.add_space(4.0);
                    ui.label("Save your changes first: the Hitsounds difficulty is a copy of the saved difficulty.");
                }
            });
            let mut cancel = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if crate::chrome::primary_button(ui, if unsaved { "Save" } else { "Generate" }, !busy)
                        .on_disabled_hover_text("Wait for the current task to finish")
                        .clicked()
                    {
                        submit = true;
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        cancel = true;
                    }
                });
            });
            if cancel {
                m.close();
            }
        });
        if !submit && open && !busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            submit = true;
        }
        if submit && unsaved {
            // Save, then the dialog stays open and offers Generate once the save lands.
            self.open = open;
            app.save();
        } else if submit {
            self.open = false;
            app.generate_hitsound_diff();
        } else {
            self.open = open;
        }
    }
}

/// Target `.osz` path chosen by the native Save File dialog, or the test's queued path.
pub(crate) fn pick_export_osz_file(suggested: &str) -> Option<PathBuf> {
    #[cfg(test)]
    {
        EXPORT_OSZ_LAST_SUGGESTED.with(|slot| *slot.borrow_mut() = Some(suggested.to_string()));
        EXPORT_OSZ_PICK_FOR_TEST.with(|slot| slot.borrow_mut().take())
    }
    #[cfg(not(test))]
    rfd::FileDialog::new().set_title("Export .osz").add_filter("osu! Beatmap Archive", &["osz"]).set_file_name(suggested).save_file()
}

#[cfg(test)]
thread_local! {
    /// The file `pick_export_osz_file` answers in a test.
    pub(crate) static EXPORT_OSZ_PICK_FOR_TEST: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    /// The suggested filename last passed to `pick_export_osz_file` in a test.
    pub(crate) static EXPORT_OSZ_LAST_SUGGESTED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// File › Export .osz…: opens the save dialog immediately when clean, or prompts about unsaved
/// edits (`Save & Export…`, `Export saved files as-is…`, `Cancel`) when dirty.
#[derive(Default)]
pub struct ExportOszDialog {
    pub open: bool,
    source: PathBuf,
    pending_after_save: Option<(PathBuf, PathBuf)>,
    budget_probe: crate::budget_bar::MapsetBytesProbe,
}

impl ExportOszDialog {
    pub fn open(&mut self, app: &mut Application) {
        if app.is_busy() {
            return;
        }
        let Some(source) = app.document().map(|d| d.path.clone()) else {
            return;
        };
        if !app.is_dirty() {
            self.open = false;
            self.pending_after_save = None;
            Self::pick_and_export(app);
        } else {
            self.open = true;
            self.source = source;
            self.budget_probe.clear();
        }
    }

    fn pick_and_export(app: &mut Application) {
        let suggested = app.suggested_osz_filename().unwrap_or_else(|| "beatmap.osz".into());
        if let Some(target) = pick_export_osz_file(&suggested) {
            app.request_export_osz(target);
        }
    }

    fn advance_pending(&mut self, ctx: &egui::Context, app: &mut Application) {
        let Some((source, _)) = &self.pending_after_save else {
            return;
        };
        if app.document().map(|d| d.path.as_path()) != Some(source.as_path()) {
            self.pending_after_save = None;
            return;
        }
        if app.is_busy() || app.has_disk_write_in_flight() || app.save_problem_review() || app.save_review_files().is_some() {
            return;
        }
        let target = self.pending_after_save.take().expect("pending_after_save checked").1;
        if !app.is_dirty() && app.error().is_none() {
            app.request_export_osz(target);
            ctx.request_repaint();
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application) {
        self.advance_pending(ctx, app);
        if !self.open {
            return;
        }
        if app.document().map(|d| d.path.as_path()) != Some(self.source.as_path()) {
            self.open = false;
            self.budget_probe.clear();
            return;
        }
        let what = match (app.has_dirty_beatmap(), app.has_dirty_keysounds()) {
            (true, _) => "This difficulty has unsaved changes.",
            (_, true) => "Your Keysound project has unsaved changes.",
            _ => "Your project has unsaved changes.",
        };
        let probed_bytes = self.budget_probe.poll(ctx, self.source.parent(), app.document_generation());
        let bancho_limit = app.bancho_osz_limit_bytes();
        let (picked, _) = modal_sized(
            ctx,
            "Unsaved changes before exporting .osz",
            540.0,
            320.0,
            |ui| {
                ui.label(what);
                ui.add_space(4.0);
                ui.label("Save your changes before exporting the .osz archive, or export the files currently saved on disk.");
                ui.add_space(8.0);
                crate::budget_bar::show_bancho_budget_bar(
                    ui,
                    "Mapset size (est. uncompressed)",
                    probed_bytes,
                    bancho_limit,
                    Some("Final .osz is ZIP-compressed on export."),
                );
            },
            &["Cancel", "Export saved files as-is…", "Save & Export…"],
        );
        match picked {
            Some(2) if !app.is_busy() => {
                self.open = false;
                let suggested = app.suggested_osz_filename().unwrap_or_else(|| "beatmap.osz".into());
                if let Some(target) = pick_export_osz_file(&suggested) {
                    self.pending_after_save = Some((self.source.clone(), target));
                    app.clear_error();
                    app.save();
                    self.advance_pending(ctx, app);
                }
            }
            Some(1) if !app.is_busy() => {
                self.open = false;
                Self::pick_and_export(app);
            }
            Some(_) => {
                self.open = false;
            }
            None => {}
        }
    }
}

/// "5 minutes ago", for a question about older work.
fn age_text(age: std::time::Duration) -> String {
    let minutes = age.as_secs() / 60;
    let (count, unit) = match minutes {
        0 => return "just now".into(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

/// A modal window with `title`, explicit width/max_height, its body and its buttons (the last one is the default).
fn modal_sized(
    ctx: &egui::Context,
    title: &str,
    width: f32,
    max_height: f32,
    body: impl FnOnce(&mut egui::Ui),
    buttons: &[&str],
) -> (Option<usize>, egui::Rect) {
    let mut picked = None;
    let mut open = true;
    let modal_id = format!("prompt:{title}");
    let mut spec = crate::chrome::ModalSpec::new(&modal_id, title, width);
    spec.max_height = max_height;
    spec.close_on_backdrop = false;
    spec.close_on_escape = buttons.len() == 1 || buttons.contains(&"Cancel");
    spec.show_close = spec.close_on_escape;
    let scroll_h = (max_height - 28.0).max(160.0);
    let rect = crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let inner_w = ui.available_width();
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            egui::ScrollArea::vertical().id_salt((&modal_id, "scroll")).max_height(scroll_h).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);
                body(ui);
            });
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (i, label) in buttons.iter().enumerate().rev() {
                    let is_primary = i + 1 == buttons.len();
                    let is_danger = matches!(*label, "Discard" | "Revert" | "Drop it");
                    let resp = if is_danger && is_primary {
                        crate::chrome::danger_button(ui, label, true, true)
                    } else if is_danger {
                        crate::chrome::danger_button(ui, label, false, true)
                    } else if is_primary {
                        crate::chrome::primary_button(ui, label, true)
                    } else {
                        crate::chrome::secondary_button(ui, label, true)
                    };
                    if resp.clicked() {
                        picked = Some(i);
                    }
                }
            });
        });
    });
    if !open && picked.is_none() {
        picked = buttons.iter().position(|b| *b == "Cancel").or(Some(0));
    }
    if picked.is_none() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        picked = Some(buttons.len() - 1);
    }
    (picked, rect)
}

/// A modal window with `title`, its body and its buttons (the last one is the default).
fn modal(ctx: &egui::Context, title: &str, body: impl FnOnce(&mut egui::Ui), buttons: &[&str]) -> Option<usize> {
    modal_sized(ctx, title, 520.0, 420.0, body, buttons).0
}

/// The review's first line. Copy hitsounds writes other difficulties than the open one, so it
/// names both sides: "Copy from Normal to Hard" (build 3 finding 90); other reviews say "Editing <map>".
fn review_heading(review: &serde_json::Value, map: &str) -> String {
    if review["label"].as_str() != Some("Copy hitsounds") {
        return format!("Editing {map}");
    }
    let targets: Vec<String> = review["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| file["path"].as_str())
        .map(std::path::Path::new)
        .filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")))
        .map(crate::strip::label)
        .collect();
    format!("Copy from {} to {}", crate::strip::label(std::path::Path::new(map)), targets.join(", "))
}

fn draw_output_review(
    ctx: &egui::Context,
    review: &serde_json::Value,
    map: Option<&str>,
    copies: (&[DefaultCopy], &BTreeSet<String>),
) -> (Option<usize>, Option<usize>, egui::Rect, Asked) {
    let p = &crate::theme::palette();
    let mut audition = None;
    let mut asked = Asked::default();
    let label = review["label"].as_str().unwrap_or("Files this action will write").to_string();
    let (picked, rect) = modal_sized(
        ctx,
        &label,
        680.0,
        520.0,
        |ui| {
            if let Some(map) = map {
                ui.label(review_heading(review, map));
            }
            ui.label(RichText::new("Files this action will write").strong());
            for file in review["files"].as_array().into_iter().flatten() {
                let verb = if file["replace"].as_bool().unwrap_or(false) { "Replace" } else { "Create" };
                let shown = display_path(file["path"].as_str().unwrap_or(""));
                ui.add(egui::Label::new(RichText::new(format!("{verb}: {shown}")).monospace().small()).wrap_mode(egui::TextWrapMode::Wrap));
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{} objects changed · {} added · {} removed · {} timing lines affected",
                            file["changed"], file["added"], file["removed"], file["timing"]
                        ))
                        .small()
                        .color(p.secondary),
                    )
                    .wrap_mode(egui::TextWrapMode::Wrap),
                );
            }
            // New and reused .wav files apart, each mix keeping its audition index (`reviewMixSections`).
            let (sections, volumes, details) = review_mix_sections(review);
            for (title, rows) in sections {
                ui.add_space(4.0);
                ui.label(RichText::new(title).strong());
                for (path, index) in rows {
                    let shown = display_path(&path);
                    ui.horizontal(|ui| {
                        ui.set_max_width(ui.available_width());
                        if let Some(index) = index
                            && ui.small_button("Audition mix").clicked()
                        {
                            audition = Some(index);
                        }
                        ui.add(egui::Label::new(RichText::new(&shown).small()).wrap_mode(egui::TextWrapMode::Wrap));
                    });
                }
            }
            if !volumes.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new("Volumes").strong());
                for line in &volumes {
                    ui.add(egui::Label::new(RichText::new(line).small()).wrap_mode(egui::TextWrapMode::Wrap));
                }
            }
            // True-peak and other sample warnings (`reviewSampleWarnings`).
            for warning in review_sample_warnings(review) {
                ui.add(egui::Label::new(RichText::new(format!("⚠ {warning}")).small().color(p.warning)).wrap_mode(egui::TextWrapMode::Wrap));
            }
            for line in details {
                ui.add(egui::Label::new(RichText::new(line).small().color(p.secondary)).wrap_mode(egui::TextWrapMode::Wrap));
            }
            // Default sound copies: Leave it out unless chosen (R-DEFAULT-COPY-COPY-GENERATE).
            if !copies.0.is_empty() {
                ui.add_space(4.0);
                asked = section_with(ui, copies.0, copies.1, COPIES_INTRO);
            }
        },
        &["Cancel", "Write files"],
    );
    (picked, audition, rect, asked)
}

/// Cached JSON payload for the output review modal, keyed by `ViewStateToken` so 60 Hz redraws
/// do not re-serialize `SceneSnapshot` every frame.
#[derive(Default)]
pub struct PromptCache {
    review: Option<(dawsu_application::ViewStateToken, serde_json::Value)>,
    first_launch: crate::workspace_preset::FirstLaunchState,
}

/// The end of a question about unsaved work while a recording waits: Save cannot place it.
pub fn recording_waits(app: &Application) -> &'static str {
    if !app.take_waits() {
        return "";
    }
    " Your last recording is not in it yet, because a note needs a drum row. To keep it, press Cancel and select the row."
}

/// Shows the question the editor is waiting on, if any. True while one is open (the timeline's
/// keys wait, as Tauri's open modal holds them).
pub fn show(ctx: &egui::Context, app: &mut Application, cache: &mut PromptCache) -> bool {
    let p = &crate::theme::palette();
    if cut_off::show(ctx, app) || moved::show(ctx, app) {
        return true;
    }
    if let Some(error) = app.error().map(str::to_string) {
        if modal(ctx, "Editor message", |ui| drop(ui.label(&error)), &["OK"]).is_some() {
            app.clear_error();
        }
        return true;
    }
    if app.save_problem_review() {
        let reviewed = app.save_review_files().is_some();
        let problems = app.output_problems();
        let map = app.document().map(|d| d.path.clone()).unwrap_or_default();
        let mut show_at = None;
        let note = if reviewed {
            "These parts won't sound in osu! the way they do here. You can still save; the rest is written as drawn. Left-out moments stay in dawsu! and on this list, and Revert to saved brings them back."
        } else {
            "These moments can't be written to the difficulty as drawn. Save writes nothing until they are fixed."
        };
        let title = format!("Save hitsounds · {} {}", problems.len(), if problems.len() == 1 { "problem" } else { "problems" });
        let buttons: &[&str] = if reviewed { &["Show first problem", "Cancel", "Save"] } else { &["Cancel", "Show first problem", "Continue to Save"] };
        let (picked, _) = modal_sized(
            ctx,
            &title,
            640.0,
            480.0,
            |ui| {
                ui.label(RichText::new(format!("Difficulty  {}", name_of(&map))).strong());
                ui.label(RichText::new(note).small().color(p.secondary));
                // Group identical `(message, target)` rows preserving first-seen order so 400+
                // repeated diagnostics collapse into a readable summary instead of a wall of rows.
                let mut groups: Vec<(usize, usize)> = Vec::new();
                for (index, problem) in problems.iter().enumerate() {
                    if let Some(entry) = groups
                        .iter_mut()
                        .find(|(first_idx, _)| problems[*first_idx].message == problem.message && problems[*first_idx].target == problem.target)
                    {
                        entry.1 += 1;
                    } else {
                        groups.push((index, 1));
                    }
                }
                for (first_index, count) in groups {
                    let problem = &problems[first_index];
                    ui.horizontal_wrapped(|ui| {
                        if count > 1 {
                            ui.label(RichText::new(format!("×{count}")).strong().color(p.warning));
                        }
                        ui.label(&problem.message);
                        if problem.target != map {
                            ui.label(RichText::new(name_of(&problem.target)).small().color(p.muted));
                        }
                        let time = format!("{}{}", if problem.time < 0.0 { "−" } else { "" }, crate::transport::clock(problem.time.abs()));
                        ui.label(RichText::new(&time).monospace());
                        let btn_label = if count > 1 { "Show first" } else { "Show" };
                        if ui.small_button(btn_label).on_hover_text(format!("Show the problem at {time}")).clicked() {
                            show_at = Some(first_index);
                        }
                    });
                }
            },
            buttons,
        );
        let first = |app: &mut Application, index: usize| {
            app.dismiss_save_problem_review();
            if let Some(problem) = app.output_problems().get(index) {
                app.seek(problem.time.max(0.0));
            }
        };
        match (picked, reviewed) {
            (Some(2), true) => app.answer_save_review(true),
            (Some(2), false) => app.save(),
            (Some(0), true) | (Some(1), false) => first(app, 0),
            (Some(_), _) => app.dismiss_save_problem_review(),
            (None, _) => {}
        }
        if let Some(index) = show_at {
            first(app, index);
        }
        return true;
    }
    if let Some(files) =
        app.save_review_files().map(|f| f.into_iter().map(|(op, path)| format!("{op} · {}", display_path(&path.to_string_lossy()))).collect::<Vec<_>>())
    {
        let map = app.document().map(|d| name_of(&d.path)).unwrap_or_default();
        let last = if files.is_empty() { "Done" } else { "Save" };
        match modal_sized(
            ctx,
            "Review Save",
            680.0,
            520.0,
            |ui| {
                ui.label(format!("Editing {map}"));
                if files.is_empty() {
                    ui.label("No files need to change.");
                }
                for file in &files {
                    ui.add(egui::Label::new(RichText::new(file).monospace().small()).wrap_mode(egui::TextWrapMode::Wrap));
                }
            },
            &["Cancel", last],
        )
        .0
        {
            Some(1) => app.answer_save_review(true),
            Some(_) => app.answer_save_review(false),
            None => {}
        }
        return true;
    }
    if let Some(question) = app.project_question() {
        let name = question.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let age = question.written.elapsed().map_or_else(|_| "just now".to_owned(), age_text);
        match modal(
            ctx,
            "Continue your unsaved work?",
            |ui| {
                ui.label(format!("{name} has work from {age} that was never saved in the file."));
                ui.add_space(4.0);
                ui.label("Continue with it, or drop it and open the file as it was last saved.");
            },
            &["Cancel", "Drop it", "Continue"],
        ) {
            Some(2) => app.answer_project_question(Some(true)),
            Some(1) => app.answer_project_question(Some(false)),
            Some(_) => app.answer_project_question(None),
            None => {}
        }
        return true;
    }
    if keep_edits::show(ctx, app) {
        return true;
    }
    // While a project is being saved, what opens next waits for it without a question.
    if app.has_pending_open() && !app.is_saving_project() {
        let what = match app.project_name() {
            Some(project) => format!("{project} has unsaved changes."),
            None => "The open difficulty has unsaved changes.".to_owned(),
        } + recording_waits(app);
        match modal(
            ctx,
            "Save changes before opening?",
            |ui| {
                ui.label(what);
            },
            &["Cancel", "Discard", "Save"],
        ) {
            Some(2) => app.save(),
            Some(1) => app.discard_and_open(),
            Some(_) => app.clear_pending_open(),
            None => {}
        }
        return true;
    }
    if app.revert_requested() {
        match modal(
            ctx,
            "Revert to saved difficulty?",
            |ui| {
                ui.label("This reloads the saved difficulty from disk.");
            },
            &["Cancel", "Revert"],
        ) {
            Some(1) => app.confirm_revert(),
            Some(_) => app.cancel_revert(),
            None => {}
        }
        return true;
    }
    if app.output_review().is_some() {
        let token = app.view_state_token();
        let review = match &cache.review {
            Some((cached, value)) if *cached == token => value.clone(),
            _ => {
                let review = dawsu_application::view::snapshot_output_review(app);
                let value = serde_json::to_value(&review).unwrap_or_default();
                cache.review = Some((token, value.clone()));
                value
            }
        };
        let map = app.document().map(|d| name_of(&d.path));
        let (copies, write) = app.output_default_copies();
        let (copies, write) = (copies.to_vec(), write.clone());
        let (picked, audition, _, asked) = draw_output_review(ctx, &review, map.as_deref(), (&copies, &write));
        if let Some((file, chosen)) = asked.choice {
            app.choose_output_default_copy(file.as_deref(), chosen);
        }
        if let Some(ms) = asked.seek {
            app.seek(ms.max(0.0));
        }
        match picked {
            Some(1) => app.apply_output(),
            Some(_) => app.clear_output_review(),
            None => {}
        }
        if let Some(index) = audition
            && let Err(error) = app.audition_output_mix(index)
        {
            app.set_error(Some(error));
        }
        return true;
    }
    if app.first_launch() {
        crate::workspace_preset::show_first_launch(ctx, app, &mut cache.first_launch);
        return true;
    }
    false
}

/// `reviewMixSections`: the .wav files as sections (new and reused apart when the review splits
/// them, else one Sample mixes list), each with its index among all mixes for audition; the volume
/// lines, and the details without them (they show once, under Volumes).
#[expect(clippy::type_complexity, reason = "the three lists the Tauri helper returns")]
pub fn review_mix_sections(review: &serde_json::Value) -> (Vec<(&'static str, Vec<(String, Option<usize>)>)>, Vec<String>, Vec<String>) {
    let strings = |key: &str| -> Vec<String> { review[key].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect() };
    let mixes = strings("mixes");
    let volumes = strings("volumeSummary");
    let details: Vec<String> = strings("details").into_iter().filter(|line| !volumes.contains(line)).collect();
    let rows = |paths: Vec<String>| -> Vec<(String, Option<usize>)> {
        paths
            .into_iter()
            .map(|path| {
                let index = mixes.iter().position(|m| *m == path);
                (path, index)
            })
            .collect()
    };
    let split = review["createdMixes"].is_array() || review["reusedMixes"].is_array();
    let sections = if split {
        vec![("New .wav files dawsu! creates", rows(strings("createdMixes"))), ("Existing .wav files reused (left as they are)", rows(strings("reusedMixes")))]
    } else {
        vec![("Sample mixes", rows(mixes.clone()))]
    };
    (sections.into_iter().filter(|(_, rows)| !rows.is_empty()).collect(), volumes, details)
}

/// `reviewSampleWarnings`: the review's sample warnings, without empty ones.
pub fn review_sample_warnings(review: &serde_json::Value) -> Vec<String> {
    review["sampleWarnings"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).filter(|w| !w.is_empty()).map(String::from).collect()
}

#[cfg(test)]
mod review_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn display_path_strips_windows_verbatim_and_unc_prefixes() {
        assert_eq!(display_path(r"\\?\E:\Maps\Song\diff.osu"), r"E:\Maps\Song\diff.osu");
        assert_eq!(display_path(r"\\?\UNC\server\share\Songs\diff.osu"), r"\\server\share\Songs\diff.osu");
        assert_eq!(display_path(r"\\?\unc\server\share\diff.osu"), r"\\server\share\diff.osu");
        assert_eq!(display_path(r"\\?\音楽\song.osu"), r"音楽\song.osu");
        assert_eq!(display_path(r"E:\Maps\Song\diff.osu"), r"E:\Maps\Song\diff.osu");
        assert_eq!(display_path("/home/user/Songs/diff.osu"), "/home/user/Songs/diff.osu");
        assert_eq!(display_path(""), "");
    }

    #[test]
    fn generate_dialog_closes_when_document_missing() {
        let scratch = dawsu_test_support::Scratch::new("generate-dialog-stale");
        let mut app = Application::with_data_root(scratch.path("data"));
        let ctx = egui::Context::default();
        let mut dialog = GenerateDialog { open: true, source: PathBuf::from("a [Insane].osu") };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| dialog.show(ui.ctx(), &mut app));
        out.textures_delta.clear();
        assert!(!dialog.open);
    }

    #[test]
    fn output_review_modal_wraps_long_paths_without_overflowing_frame() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let long_path = format!(
            r"\\?\E:\osu\Songs\1234567_Very_Long_Artist_Name_With_Collaborators_-_Extremely_Long_Song_Title_Extended_Mix\{}_[Hitsounds].osu",
            "Long_Beatmap_File_Segment".repeat(4)
        );
        let review = json!({
            "label": "Generate hitsound difficulty",
            "files": [{ "path": long_path, "replace": true, "changed": 42, "added": 12, "removed": 0, "timing": 3 }],
            "mixes": [r"\\?\E:\osu\Songs\1234567\soft-hitclap101_very_long_mix_sample_name.wav"],
            "createdMixes": [r"\\?\E:\osu\Songs\1234567\soft-hitclap101_very_long_mix_sample_name.wav"],
            "reusedMixes": [],
            "volumeSummary": ["Per-object .osu volumes only: 42 object(s) updated, 0 new timing lines needed."],
            "details": ["All gameplay objects are removed in the generated difficulty."],
            "sampleWarnings": []
        });
        let raw = |w: f32, h: f32| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))), ..Default::default() };
        let mut rect_720 = egui::Rect::NOTHING;
        for _ in 0..2 {
            let mut out = ctx.run_ui(raw(1280.0, 720.0), |ui| {
                rect_720 = draw_output_review(ui.ctx(), &review, Some("Song [Insane].osu"), (&[], &BTreeSet::new())).2;
            });
            out.textures_delta.clear();
        }
        assert!(rect_720.width() <= 682.0, "output review overflowed 720p modal width: {:?}", rect_720);
        assert!(rect_720.height() <= 700.0, "output review overflowed 720p height: {:?}", rect_720);

        let mut rect_600 = egui::Rect::NOTHING;
        for _ in 0..2 {
            let mut out = ctx.run_ui(raw(800.0, 600.0), |ui| {
                rect_600 = draw_output_review(ui.ctx(), &review, Some("Song [Insane].osu"), (&[], &BTreeSet::new())).2;
            });
            out.textures_delta.clear();
        }
        assert!(rect_600.width() <= 682.0, "output review overflowed 600p modal width: {:?}", rect_600);
        assert!(rect_600.height() <= 580.0, "output review overflowed 600p height: {:?}", rect_600);
    }

    /// Tauri's review test cases.
    #[test]
    fn the_review_sections_read_as_tauri_s() {
        let volume = "Per-object .osu volumes only: 3 object(s) updated, 0 new timing lines needed.";
        let mixes_line = "Sample mixes: 1 new .wav created, 1 existing .wav reused.";
        let review = json!({ "details": ["Copy from Hard", volume, mixes_line], "mixes": ["soft-hitclap2.wav", "normal-hitwhistle3.wav"],
            "createdMixes": ["normal-hitwhistle3.wav"], "reusedMixes": ["soft-hitclap2.wav"], "volumeSummary": [volume, mixes_line] });
        let (sections, volumes, details) = review_mix_sections(&review);
        assert_eq!(
            sections,
            vec![
                ("New .wav files dawsu! creates", vec![("normal-hitwhistle3.wav".to_string(), Some(1))]),
                ("Existing .wav files reused (left as they are)", vec![("soft-hitclap2.wav".to_string(), Some(0))]),
            ]
        );
        assert_eq!(volumes, vec![volume.to_string(), mixes_line.to_string()]);
        assert_eq!(details, vec!["Copy from Hard".to_string()]);
        let (sections, volumes, details) = review_mix_sections(&json!({ "details": ["a"], "mixes": ["x.wav"] }));
        assert_eq!((sections, volumes, details), (vec![("Sample mixes", vec![("x.wav".to_string(), Some(0))])], vec![], vec!["a".to_string()]));
        assert_eq!(review_mix_sections(&json!({ "details": [], "mixes": [], "createdMixes": [], "reusedMixes": [] })), (vec![], vec![], vec![]));
        let warning = "hot-cymbal.wav reaches +0.5 dBTP (above -0.3 dBTP) — inter-sample clipping risk in lossy decode or playback.";
        assert_eq!(review_sample_warnings(&json!({ "sampleWarnings": [warning] })), vec![warning.to_string()]);
        assert!(review_sample_warnings(&json!({})).is_empty());
    }

    #[test]
    fn generate_dialog_enter_is_consumed_and_does_not_auto_confirm_output_review() {
        let scratch = dawsu_test_support::Scratch::new("native-prompts-enter-consume");
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let ctx = egui::Context::default();
        let mut dlg = GenerateDialog::default();
        dlg.open(&app);
        assert!(dlg.open);

        let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
            events: vec![enter],
            ..Default::default()
        };
        let mut enter_remaining = true;
        let mut out = ctx.run_ui(raw, |ui| {
            dlg.show(ui.ctx(), &mut app);
            enter_remaining = ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
            // Simulate a synchronous modal queued right after Generate/Bookmark submit.
            app.set_error(Some("Check me".into()));
            show(ui.ctx(), &mut app, &mut PromptCache::default());
        });
        out.textures_delta.clear();
        assert!(!dlg.open, "GenerateDialog should submit on Enter");
        assert!(!enter_remaining, "Key::Enter must be consumed so same-frame prompts::show cannot auto-confirm");
        assert_eq!(app.error(), Some("Check me"), "same-frame prompts::show must not auto-confirm from GenerateDialog's Enter");
    }

    /// Map › Generate hitsound difficulty on a ranked-style difficulty (R-HSDIFF-NO-MIXES).
    mod generate_menu_copies_the_source {
        use super::super::GenerateDialog;
        use dawsu_application::Application;
        use eframe::egui;
        use std::collections::BTreeSet;
        use std::path::{Path, PathBuf};

        const WAV: &[u8] = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
        const SOURCE: &str = "Artist - Song (Mapper) [Hard].osu";

        /// A copy of the ranked-style fixture (stacked additions, volume and index changes) with its samples.
        fn ranked_copy(scratch: &dawsu_test_support::Scratch) -> PathBuf {
            let folder = scratch.path("mapset");
            std::fs::create_dir_all(&folder).unwrap();
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/hs-diff-no-mixes").join(SOURCE);
            std::fs::copy(&fixture, folder.join(SOURCE)).unwrap();
            for name in ["soft-hitnormal.wav", "soft-hitwhistle.wav", "soft-hitclap.wav", "soft-hitnormal2.wav", "soft-hitwhistle2.wav", "clap-custom.wav"] {
                std::fs::write(folder.join(name), WAV).unwrap();
            }
            folder
        }

        fn names(folder: &Path) -> BTreeSet<String> {
            std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
        }

        fn settle(app: &mut Application) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while app.is_busy() {
                app.poll();
                assert!(std::time::Instant::now() < deadline, "the job finishes");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }

        fn press_enter(dialog: &mut GenerateDialog, app: &mut Application) {
            let ctx = egui::Context::default();
            let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
                events: vec![enter],
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| dialog.show(ui.ctx(), app));
            out.textures_delta.clear();
        }

        #[test]
        fn generate_writes_only_the_hitsounds_diff_and_opens_it() {
            let scratch = dawsu_test_support::Scratch::new("native-generate-no-mixes");
            let folder = ranked_copy(&scratch);
            let source = folder.join(SOURCE);
            let source_bytes = std::fs::read(&source).unwrap();
            let before = names(&folder);
            let mut app = Application::headless_with_projects(scratch.path("data"));
            app.request_open(source.clone());
            settle(&mut app);

            let mut dialog = GenerateDialog::default();
            dialog.open(&app);
            press_enter(&mut dialog, &mut app);
            settle(&mut app);

            assert!(!dialog.open, "Generate closes the dialog");
            assert_eq!(app.error(), None);
            assert!(app.output_review().is_none(), "no review step");
            let added: Vec<String> = names(&folder).difference(&before).cloned().collect();
            assert_eq!(added, vec!["Artist - Song (Mapper) [Hitsounds].osu".to_string()], "only the new .osu, no mixes or samples");
            assert_eq!(std::fs::read(&source).unwrap(), source_bytes, "the source stays byte-identical");
            let opened = app.document().map(|d| d.path.file_name().unwrap().to_string_lossy().into_owned());
            assert_eq!(opened.as_deref(), Some("Artist - Song (Mapper) [Hitsounds].osu"), "the new difficulty opens");
        }

        #[test]
        fn unsaved_edits_ask_to_save_first() {
            let scratch = dawsu_test_support::Scratch::new("native-generate-unsaved");
            let folder = ranked_copy(&scratch);
            let mut app = Application::headless_with_projects(scratch.path("data"));
            app.request_open(folder.join(SOURCE));
            settle(&mut app);
            assert!(app.toggle_step_hit(0, 1250.0), "the edit lands");

            let mut dialog = GenerateDialog::default();
            dialog.open(&app);
            press_enter(&mut dialog, &mut app);
            settle(&mut app);

            assert!(dialog.open, "the dialog stays open to Generate after the save");
            assert!(!names(&folder).iter().any(|n| n.contains("[Hitsounds]")), "nothing is generated from unsaved edits");
        }
    }

    /// Copy hitsounds in the real window: the review lists the default sound copy, leaves it out
    /// by default, and "Write the copy: <file>" then Write files puts it in the mapset
    /// (R-DEFAULT-COPY-COPY-GENERATE).
    mod default_copy_journey {
        use crate::export::default_copies::WRITE;
        use crate::smoke_tests::{build_harness, open_copied_map, step_until};
        use dawsu_foundation::safe_write::write_new;
        use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
        use dawsu_hitsounding::copy::CopyOptions;
        use dawsu_test_support::Scratch;
        use egui_kittest::kittest::Queryable;
        use std::time::Duration;

        const HEAD: &str = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Journey\nArtist:dawsu!\nCreator:Tests\nVersion:DIFF\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

        #[test]
        fn write_the_copy_in_the_copy_review_writes_the_file() {
            let scratch = Scratch::new("kittest-copy-review-default-copy");
            let mapset = scratch.path("mapset");
            std::fs::create_dir_all(&mapset).unwrap();
            let source = mapset.join("dawsu! - Journey (Tests) [Hitsounds].osu");
            let target = mapset.join("dawsu! - Journey (Tests) [Hard].osu");
            // 1000 ms: the mapset's own hitnormal at index 3; 2000 ms: a default soft clap (index 1).
            let hits = "256,192,1000,1,0,1:0:3:100:\n256,192,2000,1,8,2:2:1:100:\n";
            write_new(&source, format!("{}{hits}", HEAD.replace("DIFF", "Hitsounds")).as_bytes()).unwrap();
            let circles = "128,192,1000,1,0,0:0:0:0:\n384,192,2000,1,0,0:0:0:0:\n";
            write_new(&target, format!("{}{circles}", HEAD.replace("DIFF", "Hard")).as_bytes()).unwrap();
            let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0".to_vec();
            wav.extend([0x00, 0x20, 0x00, 0x20]);
            write_new(&mapset.join("normal-hitnormal3.wav"), &wav).unwrap();

            let mut harness = build_harness(&scratch);
            open_copied_map(&mut harness, source);
            // A default soft clap on the custom hitnormal's hit: osu! needs a sample mix.
            let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
            let row = harness.state().app.document().unwrap().composer.lanes.iter().position(|lane| *lane == clap).expect("soft clap lane");
            harness.state_mut().app.set_insert_volume(100);
            assert_eq!(harness.state_mut().app.paint_hits_on_lane(row, 1000.0, 1000.0), 1);

            let target = target.canonicalize().unwrap();
            harness.state_mut().app.copy_hitsounds(vec![target], CopyOptions { leniency: 5.0, ..CopyOptions::default() });
            step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_some());
            harness.run_steps(3);
            // Build 3 finding 90: the review names the copy's source and target, not only the open map.
            assert!(harness.query_by_label("Copy from Hitsounds to Hard").is_some(), "the review header names the target difficulty");
            let name = harness.state().app.output_default_copies().0[0].file_name.clone();
            assert!(harness.state().app.output_default_copies().1.is_empty(), "Leave it out by default");

            let button = format!("{WRITE}: {name}");
            harness.get_by_label(&button).scroll_to_me();
            harness.run_steps(10);
            harness.get_by_label(&button).click();
            harness.run_steps(2);
            assert!(harness.state().app.output_default_copies().1.contains(&name), "the click chose Write the copy");

            harness.get_by_label("Write files").click();
            step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_none());
            assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
            assert!(mapset.join(&name).is_file(), "the chosen copy is written into the mapset");
        }
    }
}
