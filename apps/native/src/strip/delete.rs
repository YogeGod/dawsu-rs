//! Delete difficulty…: the menu row, the question and the message. Only a difficulty that dawsu! made
//! can go, which the application checks before it asks.

use dawsu_application::{Application, DeletePreview, DeletedDifficulty};
use dawsu_foundation::display_path;
use eframe::egui::{self, RichText};

pub(crate) const TITLE: &str = "Delete difficulty";

/// The row of a tab's right-click menu. True after a click.
pub(super) fn row(ui: &mut egui::Ui) -> bool {
    crate::theme::menu(ui);
    ui.button("Delete difficulty…").on_hover_text("Review and back up a difficulty created in dawsu! before deleting it.").clicked()
}

/// What goes, what stays and where the copy is.
fn lines(view: &DeletePreview) -> Vec<String> {
    let mut lines = vec![view.file.clone()];
    lines.push(match &view.project {
        Some(project) => format!("This removes the difficulty from {project} when you save the project. Any copy in osu! stays unchanged."),
        None => format!("This removes the file from {}.", display_path(&view.folder)),
    });
    if let Some(next) = &view.reopen {
        lines.push(format!("dawsu! will open [{next}] next."));
    }
    lines.push(format!("The remaining difficulties ({}) keep their song, samples and storyboard.", view.remaining.join(", ")));
    lines
}

fn backup_line(view: &DeletePreview) -> String {
    format!("dawsu! will back up the difficulty in {}. To restore it, copy the .osu file back into the map folder.", display_path(&view.backups))
}

fn told(done: &DeletedDifficulty) -> crate::toasts::Input {
    let save = done.project.as_ref().map_or(String::new(), |project| format!(" Save {project} to keep this change."));
    crate::toasts::Input {
        tone: "success",
        title: format!("Deleted [{}]", done.difficulty),
        body: format!("A copy is in {}.{save}", display_path(&done.backup)),
        sticky: true,
        ..Default::default()
    }
}

pub(crate) fn window(ctx: &egui::Context, app: &mut Application, drums: &mut dawsu_application::drum_view::DrumView) {
    if let Some(done) = app.take_deleted_difficulty() {
        drums.forget_deleted_difficulty(&done);
        crate::toasts::show(told(&done));
    }
    let Some(view) = app.difficulty_to_delete() else { return };
    let p = crate::theme::palette();
    let (mut open, mut answer) = (true, None);
    let spec = crate::chrome::ModalSpec::new("delete-difficulty", TITLE, 520.0);
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.label(RichText::new(format!("Delete [{}]?", view.difficulty)).strong());
            for line in lines(view) {
                ui.label(line);
            }
            ui.label(RichText::new(backup_line(view)).color(p.secondary));
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::danger_button(ui, "Delete difficulty", true, !app.is_busy()).clicked() {
                    answer = Some(true);
                }
                if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                    answer = Some(false);
                }
            });
        });
    });
    match answer {
        Some(true) => {
            if let Err(error) = app.delete_difficulty() {
                app.set_error(Some(format!("Nothing was deleted. {error}")));
            }
        }
        Some(false) => app.dismiss_difficulty_delete(),
        None if !open => app.dismiss_difficulty_delete(),
        None => {}
    }
}
