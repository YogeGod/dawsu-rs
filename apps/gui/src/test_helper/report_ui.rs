//! "Report a bug" and "Share an idea" for public beta testers (plan `2026-12-12-public-beta-helper`,
//! task 5): one text box, a tick box per item that goes in, a preview of the exact text, and
//! the ways out: save a zip file, copy the text, open a prefilled GitHub issue, and (when this
//! build has them, `send_ui.rs`) send it to GitHub signed in or without an account.
//!
//! Slow work stays off the egui thread: the crash log is read, and the picture is encoded and the
//! zip file written, on short-lived threads. The window's picture is taken in a pass that draws
//! no part of the helper (as the "UI ideas" box picture is).

use super::floral;
use super::recorder::{Deliver, Recorder, Shot};
use super::send_ui::{self, Happened, Route, Sender};
use dawsu_test_helper::report::{self, Kind, LOG_LINES, Redactor, Report};
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

pub(crate) const BUG_LABEL: &str = "Report a bug";
pub(crate) const IDEA_LABEL: &str = "Share an idea";
pub(crate) const TEXT_LABEL: &str = "Your report";
pub(crate) const SHOT_LABEL: &str = "Screenshot of the window";
pub(crate) const SHARE_SHOT_LABEL: &str = "Upload my screenshot publicly (it may show private info)";
pub(crate) const VERSION_LABEL: &str = "App version";
pub(crate) const SYSTEM_LABEL: &str = if cfg!(windows) { "Windows version" } else { "System version" };
pub(crate) const LOG_LABEL: &str = "Crash log";
pub(crate) const PREVIEW_LABEL: &str = "Show what goes in";
pub(crate) const SAVE_LABEL: &str = "Save report";
pub(crate) const COPY_LABEL: &str = "Copy report";
pub(crate) const ISSUE_LABEL: &str = "Open GitHub issue";
pub(crate) const SHOW_FILE_LABEL: &str = "Show the file";
pub(crate) const COPIED: &str = "Copied. Paste it where you talk to the developer (GitHub, Discord).";
pub(crate) const ISSUE_NOTE: &str = "Your browser opens a new GitHub issue. Drag the zip file into it to attach the screenshot.";
/// The folder (in the data folder) the zip files go to.
pub(crate) const REPORTS_FOLDER: &str = "reports";

/// What opens outside the app; tests swap it to see what would open.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Open<'a> {
    Url(&'a str),
    Folder(&'a Path),
}

fn open_for_real(what: Open<'_>) -> Result<(), String> {
    match what {
        Open::Url(url) => dawsu_application::folders::open_external_url(url),
        Open::Folder(dir) => dawsu_application::folders::open_directory(dir),
    }
}

/// What to do once the zip file is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Nothing,
    OpenIssue,
    Send(Route),
}

#[derive(Default)]
enum Picture {
    #[default]
    Off,
    /// The next pass draws no helper and asks for the window's picture.
    Due(Then),
    Waiting(Then, Receiver<Shot>),
}

enum LogState {
    Unread,
    Reading(Receiver<Option<String>>),
    /// The log's last lines; `None`: there is no crash log.
    Read(Option<String>),
}

/// A save's result: the zip file and the report in it (with its picture), for sending.
type Saved = Result<(PathBuf, Report), String>;

/// The report form's state. Lives in the panel; only the egui thread touches it.
pub(crate) struct ReportView {
    pub(crate) kind: Kind,
    pub(crate) text: String,
    pub(crate) keep_shot: bool,
    /// "Upload my screenshot publicly": off by default, and only for "Send without an account".
    pub(crate) share_shot: bool,
    pub(crate) keep_version: bool,
    pub(crate) keep_system: bool,
    pub(crate) keep_log: bool,
    preview: bool,
    /// The app's data folder: the crash log is read from it, the zip files go in its `reports`.
    pub(crate) data_root: Option<PathBuf>,
    log: LogState,
    picture: Picture,
    saving: Option<(Then, Receiver<Saved>)>,
    /// What the box held when the report that goes out was made.
    sent_text: String,
    /// The issue link of "Open GitHub issue", opened once the zip file is saved.
    last_url: Option<String>,
    pub(crate) saved: Option<PathBuf>,
    /// One line about the last action, and whether it is an error.
    pub(crate) status: Option<(String, bool)>,
    pub(crate) open: fn(Open<'_>) -> Result<(), String>,
    system: String,
    redactor: Redactor,
    /// "Send to GitHub" and "Send without an account".
    pub(crate) sender: Sender,
}

impl Default for ReportView {
    fn default() -> Self {
        ReportView {
            kind: Kind::Bug,
            text: String::new(),
            keep_shot: true,
            share_shot: false,
            keep_version: true,
            keep_system: true,
            keep_log: true,
            preview: false,
            data_root: None,
            log: LogState::Unread,
            picture: Picture::Off,
            saving: None,
            sent_text: String::new(),
            last_url: None,
            saved: None,
            status: None,
            open: open_for_real,
            system: report::system_line(),
            redactor: Redactor::from_env(),
            sender: Sender::default(),
        }
    }
}

/// "2.0.0-beta.3 (build abc1234)".
fn version_line() -> String {
    format!("{} (build {})", env!("CARGO_PKG_VERSION"), super::build_id())
}

impl ReportView {
    /// The report as it goes out, user name taken out. `png` is the picture, when there is one;
    /// `upload` is true only for "Send without an account" with the public upload ticked.
    fn report(&self, png: Option<Vec<u8>>, upload: bool) -> Report {
        let log = match &self.log {
            LogState::Read(Some(log)) if self.keep_log => Some(log.clone()),
            _ => None,
        };
        Report {
            kind: self.kind,
            text: self.text.trim().to_owned(),
            version: self.keep_version.then(version_line),
            system: self.keep_system.then(|| self.system.clone()),
            log,
            screenshot_png: png,
            share_screenshot: upload && self.keep_shot && self.share_shot,
        }
        .redacted(&self.redactor)
    }

    /// The exact text that goes out (the preview, "Copy report", the zip file's `report.md`).
    pub(crate) fn preview_text(&self) -> String {
        // An empty picture stands for the one taken on Save: the text only names it.
        self.report(self.keep_shot.then(Vec::new), false).body()
    }

    /// The exact issue text a send button sends (`send::issue_body` of the same report). The
    /// picture is not taken yet, so an empty one stands for it.
    pub(crate) fn sent_preview(&self, route: Route) -> String {
        let report = self.report(self.keep_shot.then(Vec::new), route == Route::NoAccount);
        match route {
            Route::Account => dawsu_test_helper::send::issue_body(&Report { share_screenshot: false, ..report }, false),
            Route::NoAccount => dawsu_test_helper::send::issue_body(&report, true),
        }
    }

    /// The routes whose send button shows now, with the words the preview puts above their text.
    fn sent_previews(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        if self.sender.cfg.can_sign_in() && matches!(self.sender.account, send_ui::Account::SignedIn(_)) {
            out.push(("Sent with Send to GitHub:", self.sent_preview(Route::Account)));
        }
        if self.sender.cfg.can_relay() {
            out.push(("Sent with Send without an account:", self.sent_preview(Route::NoAccount)));
        }
        out
    }

    fn busy(&self) -> bool {
        // A sign-in (it can wait minutes for the code) blocks only the send buttons, in `send_ui::show`.
        self.saving.is_some() || !matches!(self.picture, Picture::Off) || self.sender.sending
    }

    /// Starts reading the crash log once (a short thread: the file can be large).
    fn read_log(&mut self) {
        let (LogState::Unread, Some(root)) = (&self.log, &self.data_root) else { return };
        let path = root.join("crash.log");
        let (tx, rx) = sync_channel(1);
        std::thread::spawn(move || {
            let text = std::fs::read(&path).ok().map(|bytes| report::tail(&String::from_utf8_lossy(&bytes), LOG_LINES));
            let _ = tx.send(text.filter(|t| !t.trim().is_empty()));
        });
        self.log = LogState::Reading(rx);
    }

    /// True in the pass that must draw no helper and ask for the window's picture.
    pub(crate) fn shot_due(&self) -> bool {
        matches!(self.picture, Picture::Due(_))
    }

    /// Asks for one picture of the window (call in a pass that draws no helper).
    pub(crate) fn take_shot(&mut self, ctx: &egui::Context, rec: &mut Recorder) {
        let Picture::Due(then) = self.picture else { return };
        let (tx, shots) = sync_channel(1);
        rec.source.request(ctx, Deliver::single(tx, ctx.pixels_per_point()));
        self.picture = Picture::Waiting(then, shots);
        ctx.request_repaint();
    }

    /// Takes the log, the picture and the save result when they arrive. Returns the saved file
    /// on the frame it is saved.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        if let Some(happened) = self.sender.poll(ctx) {
            self.on_send(ctx, happened);
        }
        if let LogState::Reading(rx) = &self.log {
            match rx.try_recv() {
                Ok(text) => self.log = LogState::Read(text),
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
                Err(TryRecvError::Disconnected) => self.log = LogState::Read(None),
            }
        }
        if let Picture::Waiting(then, shots) = &self.picture {
            match shots.try_recv() {
                Ok(shot) => {
                    let then = *then;
                    self.picture = Picture::Off;
                    self.save(then, Some(shot));
                }
                // The callback runs a few frames after the request; an idle app would not draw them.
                Err(TryRecvError::Empty) => ctx.request_repaint(),
                Err(TryRecvError::Disconnected) => {
                    let then = *then;
                    self.picture = Picture::Off;
                    self.save(then, None);
                }
            }
        }
        let (then, rx) = self.saving.as_ref()?;
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
                return None;
            }
            Err(TryRecvError::Disconnected) => Err("The report could not be saved.".into()),
        };
        let then = *then;
        self.saving = None;
        match result {
            Ok((path, report)) => {
                self.status = Some((format!("Saved: {}", dawsu_foundation::display_path(&path)), false));
                self.saved = Some(path.clone());
                match then {
                    // The text stays, so "Open GitHub issue" and "Copy report" stay enabled with it.
                    Then::Nothing => {}
                    Then::OpenIssue => self.open_issue_after_save(),
                    // The text stays until GitHub has it: a failed send can be tried again.
                    Then::Send(route) => self.sender.send(route, report),
                }
                Some(path)
            }
            Err(e) => {
                self.status = Some((e, true));
                None
            }
        }
    }

    fn on_send(&mut self, ctx: &egui::Context, happened: Happened) {
        self.status = Some(match happened {
            Happened::CodeReady { user_code, url } => {
                ctx.copy_text(user_code.clone());
                match (self.open)(Open::Url(&url)) {
                    Ok(()) => (format!("Your browser opens GitHub. Paste the code {user_code} there (it is copied), then click Authorize."), false),
                    Err(_) => (format!("Open {url} in your browser and type the code {user_code}."), false),
                }
            }
            Happened::SignedIn(login) => (format!("Signed in as @{login}. Now click \"Send to GitHub\"."), false),
            Happened::SignInFailed(e) => (e, true),
            Happened::Sent { sent, picture_missing } => {
                self.clear_sent_text();
                if sent.number == 0 {
                    ("Dry run done: nothing was sent.".into(), false)
                } else {
                    let picture = if picture_missing { " The picture did not go up. It is in the zip file." } else { "" };
                    (format!("Sent! It is issue #{} on GitHub now. Thank you!{picture}", sent.number), false)
                }
            }
            Happened::SendFailed(e) => (format!("Not sent: {} The report is saved in the zip file.", e.plain()), true),
        });
    }

    /// Empties the box, unless something was typed since the report was made.
    fn clear_sent_text(&mut self) {
        if self.text == self.sent_text {
            self.text.clear();
        }
    }

    fn open_issue_after_save(&mut self) {
        // The link comes from the saved text, so the issue and the zip file say the same.
        let Some(url) = self.last_url.take() else { return };
        match (self.open)(Open::Url(&url)) {
            Ok(()) => {
                self.clear_sent_text();
                self.status = Some((ISSUE_NOTE.into(), false));
            }
            Err(e) => self.status = Some((format!("The browser did not open: {e}"), true)),
        }
        if let Some(dir) = self.saved.as_ref().and_then(|p| p.parent()) {
            let _ = (self.open)(Open::Folder(dir));
        }
    }

    /// Saves the zip file on a short thread: the picture is encoded there, not on the egui thread.
    fn save(&mut self, then: Then, shot: Option<Shot>) {
        let Some(dir) = self.data_root.as_ref().map(|root| root.join(REPORTS_FOLDER)) else {
            self.status = Some(("The report could not be saved: no data folder.".into(), true));
            return;
        };
        self.sender.log_dry_run_to(&dir);
        let report = self.report(None, then == Then::Send(Route::NoAccount));
        if then != Then::Nothing {
            self.sent_text = self.text.clone();
        }
        if then == Then::OpenIssue {
            self.last_url = Some(self.report(self.keep_shot.then(Vec::new), false).issue_url());
        }
        let (tx, rx) = sync_channel(1);
        std::thread::spawn(move || {
            let png = shot.and_then(|shot| {
                let size = shot.image.size.map(|v| u32::try_from(v).unwrap_or(0));
                dawsu_test_helper::encode_png(shot.image.as_raw(), size[0], size[1]).ok()
            });
            let report = Report { screenshot_png: png, ..report };
            let stamp = dawsu_test_helper::ideas::store::idea_id_from_ms(dawsu_test_helper::utc_now_ms());
            let _ = tx.send(report.save(&dir, &stamp).map(|path| (path, report)));
        });
        self.saving = Some((then, rx));
        self.status = Some(("Saving…".into(), false));
    }

    /// Save (or open the issue): takes the picture first when it is ticked.
    fn start_save(&mut self, then: Then) {
        self.status = None;
        if self.keep_shot {
            self.picture = Picture::Due(then);
        } else {
            self.save(then, None);
        }
    }

    /// Draws the form. Takes the log in on its first frame.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, palette: &crate::theme::Palette) {
        self.read_log();
        ui.horizontal(|ui| {
            let bug = ui.add(egui::Button::selectable(self.kind == Kind::Bug, BUG_LABEL)).on_hover_text("Something went wrong, looks wrong or does not work.");
            if bug.clicked() {
                self.kind = Kind::Bug;
            }
            let idea =
                ui.add(egui::Button::selectable(self.kind == Kind::Idea, IDEA_LABEL)).on_hover_text("A wish: something that would make dawsu! better for you.");
            if idea.clicked() {
                self.kind = Kind::Idea;
            }
        });
        let hint = match self.kind {
            Kind::Bug => "What did you do, what happened, and what did you expect?",
            Kind::Idea => "What would you like dawsu! to do? Why would it help you?",
        };
        let edit = ui.add(egui::TextEdit::multiline(&mut self.text).hint_text(hint).desired_rows(4).desired_width(f32::INFINITY));
        ui.ctx().accesskit_node_builder(edit.id, |b| b.set_label(TEXT_LABEL));
        edit.on_hover_text("Write in your own words. A few lines are enough.");
        ui.label(RichText::new("Goes in with it (untick what you want to keep out):").small().color(palette.muted));
        let shot_tip = if self.sender.cfg.can_relay() {
            "A picture of the dawsu! window, taken when you save. It goes in the zip file on your PC. It is uploaded only if you tick the public upload below. The helper hides itself for it."
        } else {
            "A picture of the dawsu! window, taken when you save. It goes in the zip file on your PC and is never uploaded. The helper hides itself for it."
        };
        ui.checkbox(&mut self.keep_shot, SHOT_LABEL).on_hover_text(shot_tip);
        if self.sender.cfg.can_relay() {
            let tip = "Send without an account then uploads the picture to the public GitHub repository YogeGod/dawsu-report-media, \
                       where anyone can see it. It may show map names, file paths or other private things. \
                       Sign in with GitHub never uploads it: drag it onto your issue yourself if you want.";
            ui.add_enabled(self.keep_shot, egui::Checkbox::new(&mut self.share_shot, SHARE_SHOT_LABEL)).on_hover_text(tip).on_disabled_hover_text(tip);
        }
        ui.checkbox(&mut self.keep_version, VERSION_LABEL).on_hover_text(version_line());
        ui.checkbox(&mut self.keep_system, SYSTEM_LABEL).on_hover_text(self.system.clone());
        let log_tip = match &self.log {
            LogState::Read(Some(_)) => format!("The last {LOG_LINES} lines of crash.log. It helps find crashes. Your user name is taken out."),
            LogState::Read(None) => "There is no crash log on this computer: nothing to add.".into(),
            _ => "Reading the crash log…".into(),
        };
        let has_log = matches!(self.log, LogState::Read(Some(_)));
        ui.add_enabled(has_log, egui::Checkbox::new(&mut self.keep_log, LOG_LABEL)).on_hover_text(&log_tip).on_disabled_hover_text(&log_tip);
        let preview =
            ui.add(egui::Button::selectable(self.preview, PREVIEW_LABEL)).on_hover_text("The exact text of the report, with your user name taken out.");
        if preview.clicked() {
            self.preview = !self.preview;
        }
        if self.preview {
            let mut text = self.preview_text();
            egui::ScrollArea::vertical().id_salt("dawsu-helper-report-preview").max_height(140.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).interactive(false));
                // A send adds a footer (and may leave out a long log): show that exact text too.
                for (heading, mut sent) in self.sent_previews() {
                    ui.label(RichText::new(heading).small().color(palette.muted));
                    ui.add(egui::TextEdit::multiline(&mut sent).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).interactive(false));
                }
            });
        }
        let can_send = !self.text.trim().is_empty() && !self.busy();
        let form_busy = self.saving.is_some() || !matches!(self.picture, Picture::Off);
        if let Some(route) = send_ui::show(ui, &mut self.sender, can_send, form_busy, palette, self.open) {
            self.start_save(Then::Send(route));
        }
        ui.horizontal_wrapped(|ui| {
            let save_button = if self.sender.any_route() { egui::Button::new(SAVE_LABEL) } else { floral::primary(SAVE_LABEL) };
            let save = ui.add_enabled(can_send, save_button).on_hover_text("Saves a zip file in the reports folder. Nothing leaves your PC.");
            if save.clicked() {
                self.start_save(Then::Nothing);
            }
            let copy = ui.add_enabled(can_send, egui::Button::new(COPY_LABEL)).on_hover_text("Copies the report text. The screenshot is only in the zip file.");
            if copy.clicked() {
                ui.ctx().copy_text(self.preview_text());
                self.status = Some((COPIED.into(), false));
            }
            let issue = ui
                .add_enabled(can_send, egui::Button::new(ISSUE_LABEL))
                .on_hover_text("Saves the zip file, then opens a new GitHub issue with the text filled in. You need a GitHub account. You send it yourself.");
            if issue.clicked() {
                self.start_save(Then::OpenIssue);
            }
        });
        if self.text.trim().is_empty() && !self.busy() {
            ui.label(RichText::new("Write a few words first.").small().color(palette.muted));
        }
        if !self.sender.any_route() {
            ui.add(egui::Label::new(RichText::new(send_ui::NOT_SET_UP).small().color(palette.muted)).wrap());
        }
        if let Some((text, error)) = &self.status {
            ui.add(egui::Label::new(RichText::new(text.as_str()).color(if *error { palette.warning } else { palette.accent })).wrap());
        }
        if let Some(dir) = self.saved.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf)
            && ui.button(SHOW_FILE_LABEL).on_hover_text("Opens the reports folder.").clicked()
            && let Err(e) = (self.open)(Open::Folder(&dir))
        {
            self.status = Some((format!("The folder did not open: {e}"), true));
        }
    }
}
