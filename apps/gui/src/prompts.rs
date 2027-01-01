//! The editor's own questions as dialogs: an error, the save problems, Review Save, unsaved changes
//! before opening another map, Revert, the files an action will write, Generate hitsound difficulty
//! options, and the first launch's keyboard preset. One shows at a time, in the order `show` checks.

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

/// Map › Generate hitsound difficulty…: makes a `[Hitsounds]` copy of the saved difficulty that plays
/// exactly like it, with no mixes and no review. Unsaved edits ask to save first.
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

/// The same for a MIDI file.
pub(crate) fn pick_export_midi_file(suggested: &str) -> Option<PathBuf> {
    #[cfg(test)]
    return pick_export_osz_file(suggested);
    #[cfg(not(test))]
    rfd::FileDialog::new().set_title("Export MIDI").add_filter("MIDI file", &["mid"]).set_file_name(suggested).save_file()
}

#[cfg(test)]
thread_local! {
    /// The file `pick_export_osz_file` and `pick_export_midi_file` answer in a test.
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
            // Default sound copies are left out unless chosen.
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

/// Shows the question the editor is waiting on, if any. True while one is open: the timeline's keys
/// wait.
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
                        let time = if problem.time.is_finite() { crate::problems::signed_clock(problem.time) } else { "no time".into() };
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
            app.show_problem(index);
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
        let age = question.written.elapsed().map_or_else(|_| "just now".to_owned(), age_text);
        let (work, choice) = match question.difficulty() {
            Some(name) => {
                (format!("[{name}] has work from {age} that was never saved."), "Continue with it, or drop it and open the map as it was last saved.")
            }
            None => {
                let name = question.file.file_name().unwrap_or_default().to_string_lossy();
                (
                    format!("{name} has work from {age} that was never saved in the file."),
                    "Continue with it, or drop it and open the file as it was last saved.",
                )
            }
        };
        match modal(
            ctx,
            "Continue your unsaved work?",
            |ui| {
                ui.label(work);
                ui.add_space(4.0);
                ui.label(choice);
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

/// `reviewMixSections`: the .wav files as sections (new and reused apart), each with its index
/// among all mixes for audition; the volume lines, and the details without them and without the
/// sample warnings (both show on their own).
#[expect(clippy::type_complexity, reason = "the three lists the Tauri helper returns")]
pub fn review_mix_sections(review: &serde_json::Value) -> (Vec<(&'static str, Vec<(String, Option<usize>)>)>, Vec<String>, Vec<String>) {
    let strings = |key: &str| -> Vec<String> { review[key].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect() };
    let mixes = strings("mixes");
    let volumes = strings("volumeSummary");
    let warnings = strings("sampleWarnings");
    let details: Vec<String> = strings("details").into_iter().filter(|line| !volumes.contains(line) && !warnings.contains(line)).collect();
    let rows = |paths: Vec<String>| -> Vec<(String, Option<usize>)> {
        paths
            .into_iter()
            .map(|path| {
                let index = mixes.iter().position(|m| *m == path);
                (path, index)
            })
            .collect()
    };
    let sections =
        [("New .wav files dawsu! creates", rows(strings("createdMixes"))), ("Existing .wav files reused (left as they are)", rows(strings("reusedMixes")))];
    (sections.into_iter().filter(|(_, rows)| !rows.is_empty()).collect(), volumes, details)
}

/// `reviewSampleWarnings`: the review's sample warnings, without empty ones.
pub fn review_sample_warnings(review: &serde_json::Value) -> Vec<String> {
    review["sampleWarnings"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).filter(|w| !w.is_empty()).map(String::from).collect()
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/prompts_review_tests.rs"]
mod review_tests;
