//! The editor's own questions as dialogs (MAP.md W4-1, Tauri `modal.js`'s state dialogs): an error,
//! the save problems, Review Save, unsaved changes before opening another map, Revert, the files an
//! action will write, and the first launch's keyboard preset. One shows at a time, in the Tauri
//! order; each answer is the call the Tauri `act` action makes.

use dawsu_application::Application;
use eframe::egui::{self, RichText};
use std::path::Path;

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

/// A modal window with `title`, its body and its buttons (the last one is the default).
fn modal(ctx: &egui::Context, title: &str, body: impl FnOnce(&mut egui::Ui), buttons: &[&str]) -> Option<usize> {
    let mut picked = None;
    egui::Modal::new(egui::Id::unique(("prompt", title))).show(ctx, |ui| {
        ui.set_max_width(520.0);
        ui.heading(title);
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(360.0).show(ui, body);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (i, label) in buttons.iter().enumerate() {
                let button = if i + 1 == buttons.len() { egui::Button::new(RichText::new(*label).strong()) } else { egui::Button::new(*label) };
                if ui.add(button).clicked() {
                    picked = Some(i);
                }
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            picked = Some(buttons.len() - 1);
        }
    });
    picked
}

/// Shows the question the editor is waiting on, if any. True while one is open (the timeline's
/// keys wait, as Tauri's open modal holds them).
pub fn show(ctx: &egui::Context, app: &mut Application) -> bool {
    let p = &crate::theme::DARK;
    if let Some(error) = app.error().map(str::to_string) {
        if modal(ctx, "Editor message", |ui| { ui.label(&error); }, &["OK"]).is_some() {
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
        let picked = modal(ctx, &title, |ui| {
            ui.label(RichText::new(format!("Difficulty  {}", name_of(&map))).strong());
            ui.label(RichText::new(note).small().color(p.secondary));
            for (index, problem) in problems.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(&problem.message);
                    if problem.target != map {
                        ui.label(RichText::new(name_of(&problem.target)).small().color(p.muted));
                    }
                    let time = format!("{}{}", if problem.time < 0.0 { "−" } else { "" }, crate::transport::clock(problem.time.abs()));
                    ui.label(RichText::new(&time).monospace());
                    if ui.small_button("Show").on_hover_text(format!("Show the problem at {time}")).clicked() {
                        show_at = Some(index);
                    }
                });
            }
        }, buttons);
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
    if let Some(files) = app.save_review_files().map(|f| f.into_iter().map(|(op, path)| format!("{op} · {}", path.display())).collect::<Vec<_>>()) {
        let map = app.document().map(|d| name_of(&d.path)).unwrap_or_default();
        let last = if files.is_empty() { "Done" } else { "Save" };
        match modal(ctx, "Review Save", |ui| {
            ui.label(format!("Editing {map}"));
            if files.is_empty() {
                ui.label("No files need to change.");
            }
            for file in &files {
                ui.label(RichText::new(file).monospace().small());
            }
        }, &["Cancel", last]) {
            Some(1) => app.answer_save_review(true),
            Some(_) => app.answer_save_review(false),
            None => {}
        }
        return true;
    }
    if app.has_pending_open() {
        match modal(ctx, "Save changes before opening?", |ui| { ui.label("The open difficulty has unsaved changes."); }, &["Cancel", "Discard", "Save"]) {
            Some(2) => app.save(),
            Some(1) => app.discard_and_open(),
            Some(_) => app.clear_pending_open(),
            None => {}
        }
        return true;
    }
    if app.revert_requested() {
        match modal(ctx, "Revert to saved difficulty?", |ui| { ui.label("This reloads the saved difficulty from disk."); }, &["Cancel", "Revert"]) {
            Some(1) => app.confirm_revert(),
            Some(_) => app.cancel_revert(),
            None => {}
        }
        return true;
    }
    if app.output_review().is_some() {
        let view = dawsu_application::view::snapshot_view(app, false);
        let review = serde_json::to_value(&view.review).unwrap_or_default();
        let map = app.document().map(|d| name_of(&d.path));
        let mut audition = None;
        let label = review["label"].as_str().unwrap_or("Files this action will write").to_string();
        match modal(ctx, &label, |ui| {
            if let Some(map) = &map {
                ui.label(format!("Editing {map}"));
            }
            ui.label(RichText::new("Files this action will write").strong());
            for file in review["files"].as_array().into_iter().flatten() {
                let verb = if file["replace"].as_bool().unwrap_or(false) { "Replace" } else { "Create" };
                ui.label(RichText::new(format!("{verb}: {}", file["path"].as_str().unwrap_or(""))).monospace().small());
                ui.label(RichText::new(format!("{} objects changed · {} added · {} removed · {} timing lines affected", file["changed"], file["added"], file["removed"], file["timing"])).small().color(p.secondary));
            }
            let mixes: Vec<&str> = review["mixes"].as_array().into_iter().flatten().filter_map(|m| m.as_str()).collect();
            if !mixes.is_empty() {
                ui.label(RichText::new("Mixes").strong());
                for (index, mix) in mixes.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(*mix).small());
                        if ui.small_button("Audition mix").clicked() {
                            audition = Some(index);
                        }
                    });
                }
            }
            let volumes: Vec<&str> = review["volumeSummary"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect();
            if !volumes.is_empty() {
                ui.label(RichText::new("Volumes").strong());
                for line in volumes {
                    ui.label(RichText::new(line).small());
                }
            }
            for line in review["details"].as_array().into_iter().flatten().filter_map(|d| d.as_str()) {
                ui.label(RichText::new(line).small().color(p.secondary));
            }
        }, &["Cancel", "Write files"]) {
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
        let summary = |name: &str| match name {
            "osu!" => "osu! Editor: arrow keys move on snap, Space plays. Tools: 1 Select, 2 Draw, 4 Erase, 5 Mute, 6 Ramp. Alt+Wheel zooms, Ctrl+Wheel steps the snap, Wheel seeks.",
            _ => "DAW-like: the editor's default timeline shortcuts. Tools: 1 Select, 2 Grab, 3 Draw, 4 Erase, 5 Mute, 6 Ramp. Ctrl+Wheel zooms, Alt+Wheel steps the snap, Shift+Wheel pans.",
        };
        match modal(ctx, "Choose your keyboard preset", |ui| {
            ui.label(summary("osu!"));
            ui.add_space(4.0);
            ui.label(summary("DAW"));
        }, &["DAW-like", "osu! Editor"]) {
            Some(1) => app.choose_key_preset("osu!"),
            Some(_) => app.choose_key_preset("DAW"),
            None => {}
        }
        return true;
    }
    false
}
