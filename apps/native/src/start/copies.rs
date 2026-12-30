//! Search is ephemeral. Each new job owns its receiver, so stale answers cannot enter a newer list.
use dawsu_application::{
    Application,
    working_copies::{Query, Results, Row, scan_in},
};
use dawsu_foundation::display_path;
use eframe::egui;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

mod results;

struct Job {
    stop: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Results, String>>,
    action: Action,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}

enum Action {
    Search,
    Open(Row),
    Jump(Row, u64),
}
#[derive(Default)]
pub(crate) struct Copies {
    pub(crate) open: bool,
    title: String,
    sample: Option<PathBuf>,
    folders: Vec<PathBuf>,
    list: results::List,
    results: Option<Results>,
    job: Option<Job>,
    waiting: Option<(Row, bool)>,
    error: String,
}

impl Copies {
    #[cfg(test)]
    pub(crate) fn ready(&self) -> bool {
        self.results.is_some() && self.job.is_none()
    }
    pub(super) fn titles(&mut self) {
        self.reset();
        self.open = true;
        self.sample = None;
    }
    fn reset(&mut self) {
        self.job = None;
        self.waiting = None;
        self.results = None;
        self.error.clear();
    }
    fn roots(&self, app: &Application) -> Vec<PathBuf> {
        let prefs = app.preferences();
        let mut roots = self.folders.clone();
        if !prefs.songs_folder.as_os_str().is_empty() {
            roots.push(prefs.songs_folder.clone())
        }
        roots.extend(prefs.recent.iter().cloned());
        if let Some(path) = app.project_file().or_else(|| app.document().map(|doc| doc.path.as_path())) {
            roots.push(path.to_owned())
        }
        roots
    }
    fn begin(&mut self, app: &Application, action: Action) {
        self.error.clear();
        let roots = match &action {
            Action::Search => {
                self.list = results::List::default();
                self.results = None;
                self.roots(app)
            }
            Action::Open(row) | Action::Jump(row, _) => vec![row.path.clone()],
        };
        let query = self.sample.clone().map(Query::Sound).unwrap_or_else(|| Query::Title(self.title.clone()));
        let data = app.data_root().to_owned();
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        self.job = Some(Job { stop, rx, action });
        if let Err(e) = std::thread::Builder::new().name("find working copies".into()).spawn(move || {
            let result = scan_in(&roots, &query, Some(&data), &|| cancel.load(Ordering::Relaxed));
            let _ = tx.send(result);
        }) {
            self.job = None;
            self.error = e.to_string();
        }
    }
    fn poll(&mut self, app: &mut Application) -> bool {
        if self.waiting.is_some() {
            if app.is_busy() || app.has_pending_open() || app.project_question().is_some() || app.moved_question().is_some() {
                return false;
            }
            let (row, switched) = self.waiting.take().unwrap();
            let loaded = row.is_loaded(app);
            if !loaded
                && !switched
                && let Some(path) = row.sibling(app)
            {
                self.waiting = Some((row, true));
                app.request_open(path);
                return false;
            }
            if loaded && row.first_ms.is_some() {
                self.begin(app, Action::Jump(row, app.document_generation()));
            } else if loaded {
                return true;
            } else {
                self.open = true;
                self.error = "The selected copy did not open. Search again.".into();
            }
            return false;
        }
        let Some(job) = &self.job else { return false };
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("Search stopped unexpectedly".into()),
        };
        let job = self.job.take().unwrap();
        let found = match result {
            Ok(found) => found,
            Err(e) => {
                self.error = e;
                self.open = true;
                return false;
            }
        };
        match &job.action {
            Action::Search => self.results = Some(found),
            Action::Open(row) | Action::Jump(row, _) if !found.rows.contains(row) => {
                self.error = "This copy or sample changed. Search again.".into();
                self.open = true;
            }
            Action::Open(row) => {
                if app.is_busy() {
                    self.error = "Wait for the current operation to finish.".into();
                    return false;
                }
                if row.is_loaded(app) {
                    if row.first_ms.is_some() && app.is_dirty() {
                        self.error = "The open map has edits. Save and search again before jumping.".into();
                        return false;
                    }
                    self.open = false;
                    if let Some(ms) = row.first_ms {
                        app.seek_timeline(ms)
                    }
                    return true;
                }
                self.open = false;
                let sibling = row.sibling(app);
                self.waiting = Some((row.clone(), sibling.is_some()));
                app.request_open(sibling.unwrap_or_else(|| row.path.clone()));
            }
            Action::Jump(row, generation) => {
                if row.is_loaded(app)
                    && !app.is_dirty()
                    && app.document_generation() == *generation
                    && let Some(ms) = row.first_ms
                {
                    app.seek_timeline(ms);
                    return true;
                }
                self.open = true;
                self.error = "The open difficulty changed. Search again.".into();
            }
        }
        false
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, app: &mut Application, sample: Option<Result<PathBuf, String>>) -> bool {
        if let Some(sample) = sample {
            self.reset();
            self.open = true;
            match sample {
                Ok(path) => {
                    self.sample = Some(path);
                    self.begin(app, Action::Search)
                }
                Err(e) => {
                    self.error = e;
                    self.sample = None
                }
            }
        }
        let jump = self.poll(app);
        if self.job.is_some() || self.waiting.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40))
        }
        if !self.open {
            return jump;
        }
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let title = if self.sample.is_some() { "Where I used this sound" } else { "Find copies by song title" };
        egui::Window::new(title)
            .id(egui::Id::unique("working-copies"))
            .open(&mut open)
            .default_width(825.)
            .default_height(540.)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut enter = false;
                    if let Some(path) = &self.sample {
                        ui.strong(path.file_name().unwrap_or_default().to_string_lossy()).on_hover_text(display_path(path));
                        ui.colored_label(crate::theme::palette().accent_text(), "Media");
                    } else {
                        let width = (ui.available_width() - 212.).max(125.);
                        let edit = crate::list_filter::field(ui, None, &mut self.title, "Song title", width);
                        if edit.changed() {
                            self.reset()
                        }
                        enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    }
                    if results::search(ui) || enter {
                        self.begin(app, Action::Search)
                    }
                    if ui.button("Add folder…").clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        if !self.folders.contains(&path) {
                            self.folders.push(path)
                        }
                        self.begin(app, Action::Search)
                    }
                    if self.job.is_some() {
                        ui.spinner();
                        if ui.button("Cancel").clicked() {
                            self.job = None;
                            self.error = "Search cancelled".into()
                        }
                    }
                });
                let roots = self.roots(app);
                let mut scope = Vec::new();
                if !app.preferences().songs_folder.as_os_str().is_empty() {
                    scope.push("Songs".to_owned());
                }
                if !app.preferences().recent.is_empty() {
                    scope.push("Recent".to_owned());
                }
                if app.document().is_some() {
                    scope.push("Current map".to_owned());
                }
                if !self.folders.is_empty() {
                    scope.push(format!("Added folders ({})", self.folders.len()));
                }
                ui.weak(if scope.is_empty() {
                    "Add a folder to search saved copies".into()
                } else {
                    format!("Saved copies   ·   {}", scope.join("   ·   "))
                })
                .on_hover_text(roots.iter().map(display_path).collect::<Vec<_>>().join("\n"));
                if self.sample.is_some() {
                    ui.weak("Saved difficulties only. Skin sounds are not checked.");
                }
                if !self.folders.is_empty() && ui.small_button("Clear added folders").clicked() {
                    self.folders.clear();
                    self.reset()
                }
                if !self.error.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, &self.error);
                }
                // Keep the selected row stable while the worker rechecks it. Cancel stays available above.
                if self.job.is_some() {
                    ui.disable();
                }
                if let Some(results) = &self.results
                    && let Some(row) = self.list.show(ui, results, self.sample.as_deref(), self.job.is_none() && !app.is_busy())
                {
                    self.begin(app, Action::Open(row))
                }
            });
        if !open {
            self.open = false;
            self.reset()
        }
        jump
    }
}
