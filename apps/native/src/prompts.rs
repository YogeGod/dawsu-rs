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
    let mut open = true;
    let modal_id = format!("prompt:{title}");
    let mut spec = crate::chrome::ModalSpec::new(&modal_id, title, 520.0);
    spec.max_height = 420.0;
    spec.close_on_backdrop = false;
    spec.close_on_escape = buttons.len() == 1 || buttons.contains(&"Cancel");
    spec.show_close = spec.close_on_escape;
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            egui::ScrollArea::vertical().max_height(360.0).show(ui, body);
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (i, label) in buttons.iter().enumerate().rev() {
                    let is_primary = i + 1 == buttons.len();
                    let is_danger = matches!(*label, "Discard" | "Revert");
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
    if picked.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
        picked = Some(buttons.len() - 1);
    }
    picked
}

/// Shows the question the editor is waiting on, if any. True while one is open (the timeline's
/// keys wait, as Tauri's open modal holds them).
pub fn show(ctx: &egui::Context, app: &mut Application) -> bool {
    let p = &crate::theme::palette();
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
            // New and reused .wav files apart, each mix keeping its audition index (`reviewMixSections`).
            let (sections, volumes, details) = review_mix_sections(&review);
            for (title, rows) in sections {
                ui.label(RichText::new(title).strong());
                for (path, index) in rows {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&path).small());
                        if let Some(index) = index
                            && ui.small_button("Audition mix").clicked()
                        {
                            audition = Some(index);
                        }
                    });
                }
            }
            if !volumes.is_empty() {
                ui.label(RichText::new("Volumes").strong());
                for line in &volumes {
                    ui.label(RichText::new(line).small());
                }
            }
            // True-peak and other sample warnings (`reviewSampleWarnings`).
            for warning in review_sample_warnings(&review) {
                ui.label(RichText::new(format!("⚠ {warning}")).small().color(p.warning));
            }
            for line in details {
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
        let summary = crate::status::preset_summary;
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

/// `reviewMixSections`: the .wav files as sections (new and reused apart when the review splits
/// them, else one Sample mixes list), each with its index among all mixes for audition; the volume
/// lines, and the details without them (they show once, under Volumes).
#[expect(clippy::type_complexity, reason = "the three lists the Tauri helper returns")]
pub fn review_mix_sections(review: &serde_json::Value) -> (Vec<(&'static str, Vec<(String, Option<usize>)>)>, Vec<String>, Vec<String>) {
    let strings = |key: &str| -> Vec<String> { review[key].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect() };
    let mixes = strings("mixes");
    let volumes = strings("volumeSummary");
    let details: Vec<String> = strings("details").into_iter().filter(|line| !volumes.contains(line)).collect();
    let rows = |paths: Vec<String>| -> Vec<(String, Option<usize>)> { paths.into_iter().map(|path| { let index = mixes.iter().position(|m| *m == path); (path, index) }).collect() };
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

    /// Tauri's review test cases.
    #[test]
    fn the_review_sections_read_as_tauri_s() {
        let volume = "Per-object .osu volumes only: 3 object(s) updated, 0 new timing lines needed.";
        let mixes_line = "Sample mixes: 1 new .wav created, 1 existing .wav reused.";
        let review = json!({ "details": ["Copy from Hard", volume, mixes_line], "mixes": ["soft-hitclap2.wav", "normal-hitwhistle3.wav"],
            "createdMixes": ["normal-hitwhistle3.wav"], "reusedMixes": ["soft-hitclap2.wav"], "volumeSummary": [volume, mixes_line] });
        let (sections, volumes, details) = review_mix_sections(&review);
        assert_eq!(sections, vec![
            ("New .wav files dawsu! creates", vec![("normal-hitwhistle3.wav".to_string(), Some(1))]),
            ("Existing .wav files reused (left as they are)", vec![("soft-hitclap2.wav".to_string(), Some(0))]),
        ]);
        assert_eq!(volumes, vec![volume.to_string(), mixes_line.to_string()]);
        assert_eq!(details, vec!["Copy from Hard".to_string()]);
        let (sections, volumes, details) = review_mix_sections(&json!({ "details": ["a"], "mixes": ["x.wav"] }));
        assert_eq!((sections, volumes, details), (vec![("Sample mixes", vec![("x.wav".to_string(), Some(0))])], vec![], vec!["a".to_string()]));
        assert_eq!(review_mix_sections(&json!({ "details": [], "mixes": [], "createdMixes": [], "reusedMixes": [] })), (vec![], vec![], vec![]));
        let warning = "hot-cymbal.wav reaches +0.5 dBTP (above -0.3 dBTP) — inter-sample clipping risk in lossy decode or playback.";
        assert_eq!(review_sample_warnings(&json!({ "sampleWarnings": [warning] })), vec![warning.to_string()]);
        assert!(review_sample_warnings(&json!({})).is_empty());
    }
}
