//! Private checklist and Start reminders. No clipboard access outside a focused text edit.
mod list;
mod resume;
use crate::{Native, transport::clock};
use dawsu_application::{
    Application,
    feedback::{Review, Scan},
    local_notes::{Book, CopyKey, Decision, Notes, Reminder, Target},
};
use eframe::egui;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

pub(crate) fn input_id(name: &str, key: &CopyKey) -> egui::Id {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    egui::Id::unique(name).with(hash.finish())
}

enum Done {
    Loaded(Result<Book, &'static str>),
    Saved(Result<Book, &'static str>),
    Checked(Option<Review>),
}
struct Job {
    rx: mpsc::Receiver<Done>,
    cancel: Arc<AtomicBool>,
    scanning: bool,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
struct Jump {
    key: CopyKey,
    target: Target,
    switched: bool,
}

#[derive(Default)]
pub(super) struct Feedback {
    paste: String,
    note: String,
    open: bool,
    loaded: bool,
    book: Book,
    job: Option<Job>,
    dirty: bool,
    error: Option<&'static str>,
    message: Option<&'static str>,
    review: Option<Review>,
    jump: Option<Jump>,
    draft: Option<CopyKey>,
    selected: usize,
    compose: bool,
    editing: Option<(CopyKey, String)>,
}

impl Feedback {
    pub(super) fn unsaved(&self) -> bool {
        self.dirty
    }
    pub(super) fn write_failed(&self) -> bool {
        self.unsaved() && self.error.is_some()
    }
    pub(super) fn before_close(&mut self, ctx: &egui::Context, app: &Application, closing: &mut crate::closing::Closing) -> bool {
        self.poll(app, ctx);
        if !self.unsaved() {
            return false;
        }
        let waiting = closing.wait_for_notes(ctx);
        if self.write_failed() {
            egui::Window::new("Private notes were not saved").collapsible(false).resizable(false).show(ctx, |ui| {
                self.status(ui);
                if waiting && ui.button("Cancel quit").clicked() {
                    closing.pending_close_after_save = false;
                }
            });
        }
        waiting
    }
    #[cfg(test)]
    pub(super) fn ready(&self) -> bool {
        self.loaded && self.job.is_none() && !self.dirty && (!self.open || self.review.is_some())
    }
    fn spawn(&mut self, run: impl FnOnce(Arc<AtomicBool>) -> Done + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        self.job = Some(Job { rx, cancel, scanning: false });
        if std::thread::Builder::new()
            .name("local-notes".into())
            .spawn(move || {
                let _ = tx.send(run(flag));
            })
            .is_err()
        {
            self.job = None;
            self.error = Some("Cannot start the notes worker. Retry.");
        }
    }
    fn check(&mut self, scan: Scan) {
        self.spawn(move |flag| Done::Checked(scan.run(&|| flag.load(Ordering::Relaxed))));
        if let Some(job) = &mut self.job {
            job.scanning = true;
        }
    }
    fn poll(&mut self, app: &Application, ctx: &egui::Context) {
        if let Some(job) = &self.job {
            ctx.request_repaint_after(Duration::from_millis(30));
            let result = job.rx.try_recv();
            if matches!(result, Err(mpsc::TryRecvError::Empty)) {
                return;
            }
            self.job = None;
            match result {
                Ok(Done::Loaded(Ok(book)) | Done::Saved(Ok(book))) => {
                    self.loaded = true;
                    self.dirty = false;
                    self.book = book;
                }
                Ok(Done::Loaded(Err(e)) | Done::Saved(Err(e))) => self.error = Some(e),
                Ok(Done::Checked(Some(r))) if app.notes_revision().as_ref() == Some(&r.revision) && app.note_selection() == r.selection => {
                    self.dirty |= r.reopen(self.book.notes(r.revision.key.clone()));
                    self.review = Some(r);
                }
                Ok(Done::Checked(_)) => {}
                Err(_) => self.error = Some("The notes worker stopped. Retry."),
            }
        }
        if self.error.is_some() {
            return;
        }
        let path = app.local_notes_path();
        if !self.loaded {
            self.spawn(move |_| Done::Loaded(Book::load(&path)));
        } else if self.dirty {
            let mut book = self.book.clone();
            self.spawn(move |_| Done::Saved(book.save(&path).map(|()| book)));
        } else if self.open
            && !app.is_busy()
            && let Some(key) = app.notes_copy()
        {
            if self.draft.as_ref() != Some(&key) && self.note.is_empty() && self.paste.is_empty() {
                self.draft = Some(key.clone());
                self.selected = 0;
                self.compose = false;
            }
            if self.review.as_ref().is_none_or(|r| Some(&r.revision) != app.notes_revision().as_ref() || r.selection != app.note_selection()) {
                self.review = None;
                if let Some(scan) = app.note_scan(self.book.notes(key)) {
                    self.check(scan);
                }
            }
        }
        if self.job.is_some() {
            ctx.request_repaint();
        }
    }
    pub(super) fn button(&mut self, ui: &mut egui::Ui, chip_max: f32) {
        let pill = crate::chrome::Pill::new(Some("Pencil"), "Notes", self.open);
        if crate::chrome::pill_compact(ui, pill, chip_max < 200.).on_hover_text("Notes · Private modding comments and reminders").clicked() {
            self.open = true;
            self.review = None;
            self.message = None;
        }
    }
    fn begin(&mut self, app: &mut Application, key: CopyKey, target: Target) {
        self.message = None;
        self.review = None;
        self.open = true;
        if app.notes_copy().as_ref() != Some(&key) {
            app.request_open(key.open_path(&target.diff));
        }
        self.jump = Some(Jump { key, target, switched: false });
    }
    fn advance(&mut self, app: &mut Application) -> bool {
        if app.is_busy() || app.has_pending_open() || app.project_question().is_some() || app.moved_question().is_some() {
            return false;
        }
        let Some(jump) = &mut self.jump else { return false };
        if app.notes_copy().as_ref() != Some(&jump.key) {
            self.message = Some("Copy unavailable or opening cancelled. Open the right copy and relink.");
            self.jump = None;
            return false;
        }
        let Some(d) = app.document() else { return false };
        if d.path.file_name() != Some(std::ffi::OsStr::new(&jump.target.diff)) {
            if !jump.switched
                && let Some(path) = d.difficulties.iter().find(|p| p.file_name() == Some(std::ffi::OsStr::new(&jump.target.diff)))
            {
                jump.switched = true;
                app.switch_difficulty(path.clone(), 0., app.zoom());
                return false;
            }
            self.message = Some("Difficulty missing or switch cancelled. Select a hit and relink.");
            self.jump = None;
            return false;
        }
        let Some(r) = &self.review else { return false };
        if app.notes_revision().as_ref() != Some(&r.revision) {
            return false;
        }
        self.message = app.jump_note(r, &jump.target).err();
        self.open = self.message.is_some();
        self.jump = None;
        true
    }
    fn status(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = self.error {
            ui.horizontal_wrapped(|ui| {
                ui.label(err);
                if ui.button("Retry").clicked() {
                    self.error = None;
                }
                if self.dirty && ui.button("Discard unsaved notes and reload").clicked() {
                    self.loaded = false;
                    self.dirty = false;
                    self.error = None;
                    self.review = None;
                }
            });
        } else if self.job.is_some() || self.dirty {
            ui.weak(if self.dirty { "Saving locally…" } else { "Checking notes…" });
        }
        if let Some(msg) = self.message {
            ui.label(msg);
        }
    }
    fn window(&mut self, ctx: &egui::Context, app: &mut Application) {
        if !self.open {
            return;
        }
        let mut visible = true;
        egui::Window::new("Private notes")
            .id(egui::Id::unique("modding-notes"))
            .default_pos(egui::pos2(34., 82.))
            .default_width((ctx.content_rect().width() - 60.).clamp(280., 740.))
            .default_height((ctx.content_rect().height() - 110.).clamp(300., 720.))
            .open(&mut visible)
            .vscroll(true)
            .show(ctx, |ui| {
                let p = crate::theme::palette();
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(p.accent_text(), "Feedback");
                    if let Some(d) = app.document() {
                        ui.strong(d.map_title());
                        ui.weak("/");
                        ui.label(d.version());
                    }
                    ui.label(egui::RichText::new(clock(app.position_ms())).monospace().color(p.focus_text()));
                });
                ui.separator();
                if !self.write_failed() {
                    self.status(ui);
                }
                let Some(key) = app.notes_copy() else { return };
                if let Some(previous) = &self.draft
                    && previous != &key
                {
                    ui.label(format!("An unsubmitted draft belongs to {}. Return to that copy to finish it.", previous.path.display()));
                    if ui.button("Discard previous draft").clicked() {
                        self.paste.clear();
                        self.note.clear();
                        self.draft = Some(key);
                    }
                    return;
                }
                let enabled = self.job.is_none() && !self.dirty && self.error.is_none() && !app.is_busy() && self.jump.is_none();
                let Some(review) = &self.review else { return };
                if Some(&review.revision) != app.notes_revision().as_ref() {
                    return;
                }
                let mut action = None;
                crate::controls::enabled_ui(ui, enabled, |ui| {
                    if self.book.copies.iter().any(|c| c.key != key && (!c.comments.is_empty() || c.reminder.is_some())) {
                        ui.collapsing("Relink a moved copy", |ui| {
                            ui.label("Move all private notes from a previous location to this copy.");
                            let mut source = None;
                            for c in &self.book.copies {
                                if c.key != key
                                    && (!c.comments.is_empty() || c.reminder.is_some())
                                    && ui.button(format!("Move from {}", c.key.path.display())).clicked()
                                {
                                    source = Some(c.key.clone());
                                }
                            }
                            if let Some(from) = source {
                                match self.book.relink(&from, key.clone()) {
                                    Ok(()) => {
                                        self.message = None;
                                        self.dirty = true;
                                        action = Some(Action::Refresh);
                                    }
                                    Err(e) => self.message = Some(e),
                                }
                            }
                        });
                    }
                    let notes = self.book.notes(key.clone());
                    let show_note = notes.comments.is_empty() || notes.reminder.is_some() || review.selected().is_some();
                    if show_note {
                        ui.label(egui::RichText::new("Next time").font(crate::theme::semibold(15.)));
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.note)
                                    .id(input_id("private-note", &key))
                                    .hint_text("Select one hit and leave a reminder")
                                    .desired_width((ui.available_width() - 140.).clamp(130., 440.))
                                    .char_limit(1024),
                            );
                            if crate::controls::add_enabled(ui, review.selected().is_some() && !self.note.trim().is_empty(), egui::Button::new("Pin reminder"))
                                .clicked()
                            {
                                notes.reminder = Some(app.pin_note(std::mem::take(&mut self.note), review.selected().unwrap().clone()));
                                self.dirty = true;
                            }
                        });
                        if let Some(t) = review.selected() {
                            ui.weak(format!("Selected · {}  {}  {}", t.diff, clock(t.anchor.ms as f64), t.label));
                        } else {
                            ui.weak("Select one hit in the timeline to pin or relink.");
                        }
                        if let Some(r) = &mut notes.reminder {
                            ui.label(&r.text);
                            let mut clear = false;
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Resume hit").clicked() {
                                    action = Some(Action::Jump(r.hit.clone()));
                                }
                                ui.label(format!("{}  {}  {}", r.hit.diff, clock(r.hit.anchor.ms as f64), r.hit.label));
                                if let Some(t) = review.selected()
                                    && ui.button("Relink reminder").clicked()
                                {
                                    *r = app.pin_note(r.text.clone(), t.clone());
                                    self.dirty = true;
                                }
                                clear = confirm_clear(ui.button("Clear reminder"), "reminder");
                            });
                            if clear {
                                notes.reminder = None;
                                self.dirty = true;
                            }
                        }
                        ui.separator();
                    }
                    if !notes.comments.is_empty() {
                        list::checklist(ui, notes, review, &mut action, &mut self.dirty, &mut self.selected);
                    }
                    ui.add_space(5.);
                    if notes.comments.is_empty() || self.compose {
                        ui.label(egui::RichText::new("Modding conversation").font(crate::theme::semibold(15.)));
                        ui.add(
                            egui::TextEdit::multiline(&mut self.paste)
                                .id(input_id("private-conversation", &key))
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .hint_text("Paste comments here with Ctrl+V"),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Add comments").clicked() {
                                match notes.add(&self.paste) {
                                    Ok(()) => {
                                        self.paste.clear();
                                        self.compose = false;
                                        self.dirty = true;
                                        action = Some(Action::Refresh);
                                        self.message = None;
                                    }
                                    Err(e) => self.message = Some(e),
                                }
                            }
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        if !notes.comments.is_empty() && ui.button(if self.compose { "Hide input" } else { "Paste more" }).clicked() {
                            self.compose = !self.compose;
                        }
                        if !notes.comments.is_empty() && ui.button("Check sounds").clicked() {
                            action = Some(Action::Refresh);
                        }
                        if !notes.comments.is_empty() && confirm_clear(ui.button("Clear conversation"), "conversation") {
                            notes.comments.clear();
                            self.dirty = true;
                            action = Some(Action::Refresh);
                        }
                    });
                    ui.weak("Only on this computer · Kept out of projects and exports");
                });
                match action {
                    Some(Action::Jump(t)) => self.begin(app, key, t),
                    Some(Action::Refresh) => self.review = None,
                    Some(Action::Switch(diff)) => {
                        if let Some(path) = app.document().and_then(|d| d.difficulties.iter().find(|p| p.file_name() == Some(std::ffi::OsStr::new(&diff)))) {
                            app.switch_difficulty(path.clone(), 0., app.zoom());
                        }
                    }
                    None => {}
                }
            });
        if !visible {
            self.open = false;
            self.jump = None;
            if self.job.as_ref().is_some_and(|job| job.scanning) {
                self.job = None;
            }
        }
    }
}
enum Action {
    Jump(Target),
    Refresh,
    Switch(String),
}
impl Native {
    pub(super) fn feedback_frame(&mut self, ctx: &egui::Context, modal: bool) {
        if modal {
            return;
        }
        if self.feedback.advance(&mut self.app) {
            self.start.home = false;
            self.overview.screen = crate::overview_screen::Screen::Editor;
            self.keys_mode = false;
        }
        if !self.start.home && self.app.document().is_some() {
            self.feedback.editing = None;
            self.feedback.window(ctx, &mut self.app);
        }
    }
}

fn target_label(t: &Target) -> String {
    let part = t.anchor.node.map(|node| format!(" · node {}", node + 1)).unwrap_or_default();
    format!("{} · #{}{} · {}", t.diff, t.anchor.combo, part, t.label)
}

fn confirm_clear(button: egui::Response, what: &str) -> bool {
    let mut confirmed = false;
    egui::Popup::menu(&button).show(|ui| {
        ui.label(format!("Permanently clear this {what}?"));
        if ui.button(format!("Keep {what}")).clicked() {
            ui.close();
        }
        if crate::controls::add_enabled(ui, button.enabled(), egui::Button::new("Clear permanently")).clicked() {
            confirmed = true;
            ui.close();
        }
    });
    confirmed
}
