//! New folder: the button in both views, the small form for the name, and opening the folder once
//! the list has it. The folder is made on a worker (`media_pool_folders`).

use super::{Browser, state};
use dawsu_application::Application;
use dawsu_application::media_pool_folders::{FolderPlace, NewFolderJob, folder_name_problem, new_folder_block};
use eframe::egui::{self, RichText};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct NewFolder {
    form: Option<Form>,
    made: Option<Made>,
}

struct Form {
    place: FolderPlace,
    /// Opened in the browser's own window, so only that one draws it.
    wide: bool,
    name: String,
    error: Option<String>,
    focus: bool,
    /// The folder being made, and the one it goes in.
    job: Option<(NewFolderJob, String)>,
}

/// A folder that is made and waits for the list to have it.
struct Made {
    place: FolderPlace,
    parent: String,
    path: String,
}

impl NewFolder {
    /// Another place is shown: a name being typed goes. A folder already being made is finished.
    pub(super) fn leave(&mut self) {
        self.made = None;
        self.form = self.form.take().filter(|form| form.job.is_some());
    }

    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        self.form.as_ref()?.error.as_deref()
    }
}

/// The picked folder's path, empty for the place itself.
fn picked(state: &Browser) -> String {
    state.query.folder.clone().unwrap_or_default()
}

/// Whether the picked folder is there and holds no samples at any depth.
pub(super) fn is_empty(state: &Browser) -> bool {
    let folder = state.query.folder.as_deref().filter(|f| !f.is_empty());
    folder.zip(state.source.as_ref()).and_then(|(folder, source)| source.tree.find(folder)).is_some_and(|node| node.file_count == 0)
}

/// Follows a running job and opens the new folder. Called by each view after [`state::refresh`].
pub(super) fn poll(ctx: &egui::Context, app: &mut Application, state: &mut Browser, scanning: bool) {
    open_made(ctx, app, state, scanning);
    let Some(mut form) = state.new_folder.form.take() else { return };
    let current = form.place.is_current(app, &state.location);
    if let Some((job, parent)) = &form.job {
        match job.try_take() {
            None => ctx.request_repaint_after(Duration::from_millis(16)),
            Some(Ok(path)) => {
                if current {
                    state.new_folder.made = Some(Made { place: form.place, parent: parent.clone(), path });
                    ctx.request_repaint();
                }
                return;
            }
            Some(Err(error)) if current => {
                form.error = Some(error);
                form.job = None;
                form.focus = true;
            }
            Some(Err(error)) => {
                app.set_error(Some(error));
                return;
            }
        }
    } else if !current {
        app.set_error(Some("The sample folder changed, so no folder was made. Open New folder again.".into()));
        return;
    } else if !state::shows_folders(state) || (form.wide && !state.window_open) {
        return;
    }
    state.new_folder.form = Some(form);
}

fn open_made(ctx: &egui::Context, app: &mut Application, state: &mut Browser, scanning: bool) {
    let Some(made) = state.new_folder.made.take() else { return };
    // The mapper went elsewhere meanwhile: stay there.
    if !made.place.is_current(app, &state.location) || picked(state) != made.parent {
        return;
    }
    let Some(tree) = state.source.as_ref().map(|s| std::sync::Arc::clone(&s.tree)) else {
        state.new_folder.made = Some(made);
        return;
    };
    if let Some(node) = tree.find(&made.path) {
        let parents = node.path.match_indices('/').filter_map(|(at, _)| tree.find(&node.path[..at]));
        state.tree_expanded.extend(parents.map(|parent| parent.path.clone()));
        state.filters.packs.clear();
        state.query.folder = Some(node.path.clone());
        ctx.request_repaint();
    } else if scanning || !state::source_current(state) {
        state.new_folder.made = Some(made);
    } else {
        app.set_error(Some(format!("The folder {} is made, but the list does not show it. Press Refresh.", made.path)));
    }
}

/// The New folder button: only where the list is a real folder. `small` is the docked icon.
pub(super) fn button(ui: &mut egui::Ui, app: &mut Application, state: &mut Browser, small: bool) {
    let blocked = new_folder_block(app, &state.location);
    let ready = blocked.is_none() && state.new_folder.form.is_none();
    let button = match crate::chrome::icon(ui.ctx(), "Plus") {
        Some(icon) if small => egui::Button::image(egui::Image::new(&icon).fit_to_exact_size(egui::vec2(12.0, 12.0))),
        _ if small => egui::Button::new("+"),
        _ => egui::Button::new(RichText::new("New folder").size(11.0)),
    };
    let resp = crate::controls::add_enabled(ui, ready, button.min_size(egui::vec2(22.0, 20.0)));
    let clicked = resp.clicked();
    let resp = resp.on_hover_text("New folder in the folder on show");
    let resp = if let Some(why) = blocked { resp.on_disabled_hover_text(why) } else { resp };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ready, "New folder"));
    if clicked {
        match FolderPlace::now(app, &state.location) {
            Ok(place) => state.new_folder.form = Some(Form { place, wide: !small, name: String::new(), error: None, focus: true, job: None }),
            Err(error) => app.set_error(Some(error)),
        }
    }
}

/// The form, in the view it was opened from.
pub(super) fn show(ui: &mut egui::Ui, app: &mut Application, state: &mut Browser, root_name: &str, wide: bool) {
    let mine = state.new_folder.form.as_ref().is_some_and(|form| form.wide == wide && form.place.is_current(app, &state.location));
    if !mine {
        return;
    }
    let Some(mut form) = state.new_folder.form.take() else { return };
    let p = crate::theme::palette();
    let running = form.job.is_some();
    let parent = form.job.as_ref().map_or_else(|| picked(state), |(_, parent)| parent.clone());
    let (mut create, mut cancel) = (false, false);
    egui::Frame::new().fill(p.selected).corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_SMALL)).inner_margin(egui::Margin::symmetric(8, 6)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            let place = parent.rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or(root_name);
            ui.add(egui::Label::new(RichText::new(format!("New folder in {place}")).size(11.0)).truncate());
            let field = egui::TextEdit::singleline(&mut form.name).hint_text("Folder name").desired_width(f32::INFINITY);
            let edit = crate::controls::add_enabled(ui, !running, field);
            ui.ctx().accesskit_node_builder(edit.id, |node| node.set_label("Folder name"));
            if std::mem::take(&mut form.focus) {
                edit.request_focus();
            }
            if edit.changed() {
                form.error = None;
            }
            let problem = folder_name_problem(form.name.trim());
            let said = form.error.as_deref().or(problem.filter(|_| !form.name.trim().is_empty()));
            if let Some(said) = said {
                ui.label(RichText::new(said).size(11.0).color(p.error));
            }
            let ready = !running && problem.is_none() && new_folder_block(app, &state.location).is_none();
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                create = ready;
                form.focus = !ready;
            }
            cancel = !running && (edit.has_focus() || edit.lost_focus()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            ui.horizontal(|ui| {
                let label = if running { "Making it…" } else { "Create folder" };
                create |= crate::controls::add_enabled(ui, ready, egui::Button::new(RichText::new(label).size(11.0))).clicked();
                cancel |= crate::controls::add_enabled(ui, !running, egui::Button::new(RichText::new("Cancel").size(11.0))).clicked();
            });
        },
    );
    if cancel {
        return;
    }
    if create {
        let pool = state.services.pool(app.data_root());
        match NewFolderJob::start(app, &form.place, parent.clone(), form.name.trim().to_owned(), pool) {
            Ok(job) => form.job = Some((job, parent)),
            Err(error) => form.error = Some(error),
        }
        ui.ctx().request_repaint();
    }
    state.new_folder.form = Some(form);
}
