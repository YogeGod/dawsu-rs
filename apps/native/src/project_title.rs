//! The window title: the project file while one is open, with a dot for unsaved work.

use dawsu_application::Application;
use eframe::egui;

const PLAIN: &str = "dawsu!";

pub(crate) fn title(app: &Application) -> String {
    match app.project_name() {
        Some(project) => format!("{project}{} - {PLAIN}", if app.is_dirty() { " •" } else { "" }),
        None => PLAIN.into(),
    }
}

/// Tells the window its title when that changed.
pub(crate) fn update(ctx: &egui::Context, app: &Application) {
    let id = egui::Id::unique("window title");
    let shown = ctx.data(|data| data.get_temp::<String>(id)).unwrap_or_else(|| PLAIN.into());
    let title = title(app);
    if title != shown {
        ctx.data_mut(|data| data.insert_temp(id, title.clone()));
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }
}
