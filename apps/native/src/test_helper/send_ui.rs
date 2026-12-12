//! "Send to GitHub" in the report form (owner, 2026-12-12: every report ends up on GitHub, also
//! from testers without an account). Holds the sign-in state and runs the network calls on short
//! threads; the form draws it. Nothing is sent without a click.
//!
//! With `DAWSU_HELPER_DRY_RUN=1` both routes show but nothing leaves the PC: the calls are answered
//! in the app and listed in `<data>\reports\dry-run.log`.

use dawsu_test_helper::report::Report;
use dawsu_test_helper::send::token_store::{CredentialStore, MemoryStore, SignIn, TokenStore};
use dawsu_test_helper::send::{self, Config, DeviceCode, DryRun, Http, Poll, SendError, Sent, Transport};
use eframe::egui;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender as Tx, TryRecvError, channel};
use std::time::{Duration, Instant};

pub(crate) const SEND_HEADING: &str = "Send it to GitHub";
pub(crate) const SIGN_IN_LABEL: &str = "Sign in with GitHub";
pub(crate) const SEND_LABEL: &str = "Send to GitHub";
pub(crate) const NO_ACCOUNT_LABEL: &str = "Send without an account";
pub(crate) const SIGN_OUT_LABEL: &str = "Sign out";
pub(crate) const CANCEL_LABEL: &str = "Cancel";
pub(crate) const OPEN_PAGE_LABEL: &str = "Open the GitHub page";
pub(crate) const OPEN_SENT_LABEL: &str = "Open it on GitHub";
pub(crate) const PUBLIC_NOTE: &str = "Sent reports are public on GitHub: everyone can read them. Look at the text first.";
pub(crate) const NOT_SET_UP: &str =
    "Sending straight to GitHub is not set up in this build yet. Save the report, then click \"Open GitHub issue\" and drag the zip file in.";
pub(crate) const DRY_RUN_NOTE: &str = "Dry run: nothing is sent. The calls are listed in reports\\dry-run.log.";

/// How a report goes to GitHub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// In the tester's name (signed in).
    Account,
    /// Through the owner's relay, label `anonymous`.
    NoAccount,
}

pub(crate) enum Account {
    /// The Credential Manager is not read yet.
    Unloaded,
    SignedOut,
    /// Asking GitHub for a code.
    Starting,
    /// The tester types this code on GitHub.
    Code(DeviceCode),
    SignedIn(SignIn),
}

enum Event {
    Code(Result<DeviceCode, String>),
    SignedIn(Result<SignIn, String>),
    Sent(Result<Sent, SendError>),
}

/// What the form reacts to.
pub(crate) enum Happened {
    /// The code is ready: copy it and open the page.
    CodeReady {
        user_code: String,
        url: String,
    },
    SignedIn(String),
    SignInFailed(String),
    Sent(Sent),
    SendFailed(SendError),
}

pub(crate) struct Sender {
    pub(crate) cfg: Config,
    pub(crate) transport: Arc<dyn Transport>,
    pub(crate) store: Arc<dyn TokenStore>,
    pub(crate) account: Account,
    pub(crate) dry_run: bool,
    events: Option<Receiver<Event>>,
    cancel: Arc<AtomicBool>,
    pub(crate) sending: bool,
    pub(crate) sent: Option<Sent>,
}

impl Default for Sender {
    fn default() -> Self {
        if send::dry_run_wanted() {
            return Sender::with(Config::dry_run(), Arc::new(DryRun::new(None)), Arc::new(MemoryStore::default()), true);
        }
        Sender::with(Config::built_in(), Arc::new(Http::default()), Arc::new(CredentialStore::github()), false)
    }
}

impl Sender {
    pub(crate) fn with(cfg: Config, transport: Arc<dyn Transport>, store: Arc<dyn TokenStore>, dry_run: bool) -> Sender {
        Sender {
            cfg,
            transport,
            store,
            account: Account::Unloaded,
            dry_run,
            events: None,
            cancel: Arc::new(AtomicBool::new(false)),
            sending: false,
            sent: None,
        }
    }

    /// Sends the dry run's log to `<data>\reports\dry-run.log`.
    pub(crate) fn log_dry_run_to(&mut self, reports: &Path) {
        if self.dry_run {
            self.transport = Arc::new(DryRun::new(Some(reports.join("dry-run.log"))));
        }
    }

    pub(crate) fn any_route(&self) -> bool {
        self.cfg.can_sign_in() || self.cfg.can_relay()
    }

    pub(crate) fn busy(&self) -> bool {
        self.sending
    }

    /// Reads the kept sign-in once (a fast local call).
    pub(crate) fn load(&mut self) {
        if matches!(self.account, Account::Unloaded) {
            self.account = match self.cfg.can_sign_in().then(|| self.store.load()).flatten() {
                Some(sign_in) => Account::SignedIn(sign_in),
                None => Account::SignedOut,
            };
        }
    }

    pub(crate) fn sign_in(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let (tx, rx) = channel();
        let (t, store, cfg) = (self.transport.clone(), self.store.clone(), self.cfg.clone());
        std::thread::spawn(move || sign_in_thread(&*t, &*store, &cfg, &cancel, &tx));
        self.events = Some(rx);
        self.account = Account::Starting;
    }

    pub(crate) fn cancel_sign_in(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if matches!(self.account, Account::Starting | Account::Code(_)) {
            self.events = None;
            self.account = Account::SignedOut;
        }
    }

    pub(crate) fn sign_out(&mut self) {
        self.store.clear();
        self.account = Account::SignedOut;
    }

    /// Sends `report` (the picture in it, when kept) on a short thread.
    pub(crate) fn send(&mut self, route: Route, report: Report) {
        let token = match (&self.account, route) {
            (Account::SignedIn(s), Route::Account) => Some(s.token.clone()),
            (_, Route::Account) => return,
            (_, Route::NoAccount) => None,
        };
        let (tx, rx) = channel();
        let (t, cfg) = (self.transport.clone(), self.cfg.clone());
        std::thread::spawn(move || {
            let result = match token {
                Some(token) => {
                    // The picture goes through the relay when there is one; else it stays in the zip.
                    let url = match &report.screenshot_png {
                        Some(png) if cfg.can_relay() => send::upload_screenshot(&*t, &cfg, png).ok(),
                        _ => None,
                    };
                    send::create_issue(&*t, &cfg, &token, &report, url.as_deref())
                }
                None => send::send_anonymous(&*t, &cfg, &report),
            };
            let _ = tx.send(Event::Sent(result));
        });
        self.events = Some(rx);
        self.sending = true;
        self.sent = None;
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Option<Happened> {
        let rx = self.events.as_ref()?;
        let event = match rx.try_recv() {
            Ok(event) => event,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return None;
            }
            Err(TryRecvError::Disconnected) => {
                self.events = None;
                let was_sending = std::mem::take(&mut self.sending);
                if matches!(self.account, Account::Starting | Account::Code(_)) {
                    self.account = Account::SignedOut;
                }
                return was_sending.then(|| Happened::SendFailed(SendError::Other("The send stopped.".into())));
            }
        };
        Some(match event {
            Event::Code(Ok(code)) => {
                let happened = Happened::CodeReady { user_code: code.user_code.clone(), url: code.verification_uri.clone() };
                self.account = Account::Code(code);
                happened
            }
            Event::Code(Err(e)) | Event::SignedIn(Err(e)) => {
                self.events = None;
                self.account = Account::SignedOut;
                Happened::SignInFailed(e)
            }
            Event::SignedIn(Ok(sign_in)) => {
                self.events = None;
                let login = sign_in.login.clone();
                self.account = Account::SignedIn(sign_in);
                Happened::SignedIn(login)
            }
            Event::Sent(result) => {
                self.events = None;
                self.sending = false;
                match result {
                    Ok(sent) => {
                        self.sent = Some(sent.clone());
                        Happened::Sent(sent)
                    }
                    Err(SendError::SignedOut) => {
                        self.sign_out();
                        Happened::SendFailed(SendError::SignedOut)
                    }
                    Err(e) => Happened::SendFailed(e),
                }
            }
        })
    }
}

fn sign_in_thread(t: &dyn Transport, store: &dyn TokenStore, cfg: &Config, cancel: &AtomicBool, tx: &Tx<Event>) {
    let code = match send::start_sign_in(t, cfg) {
        Ok(code) => code,
        Err(e) => {
            let _ = tx.send(Event::Code(Err(e)));
            return;
        }
    };
    let (device_code, mut interval, deadline) = (code.device_code.clone(), code.interval, Instant::now() + Duration::from_secs(code.expires_in));
    if tx.send(Event::Code(Ok(code))).is_err() {
        return;
    }
    let result = loop {
        // Waits in small steps so Cancel (or the helper turned off) ends the thread soon.
        let wake = Instant::now() + Duration::from_secs(interval);
        while Instant::now() < wake {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        if Instant::now() > deadline {
            break Err("The code ran out. Click \"Sign in with GitHub\" again.".to_owned());
        }
        match send::poll_sign_in(t, cfg, &device_code) {
            Poll::Pending => {}
            Poll::SlowDown => interval += 5,
            Poll::Token(token) => {
                break match send::user_login(t, cfg, &token) {
                    Ok(login) => {
                        let sign_in = SignIn { login, token };
                        store.save(&sign_in).map(|()| sign_in)
                    }
                    Err(e) => Err(e.plain()),
                };
            }
            Poll::Expired => break Err("The code ran out. Click \"Sign in with GitHub\" again.".into()),
            Poll::Denied => break Err("The sign-in was cancelled on GitHub.".into()),
            Poll::Failed(e) => break Err(e),
        }
    };
    let _ = tx.send(Event::SignedIn(result));
}

/// Draws the "Send it to GitHub" part. Returns the route the tester clicked.
pub(crate) fn show(
    ui: &mut egui::Ui,
    sender: &mut Sender,
    can_send: bool,
    palette: &crate::theme::Palette,
    open: fn(super::report_ui::Open<'_>) -> Result<(), String>,
) -> Option<Route> {
    use egui::RichText;
    sender.load();
    let muted = |text: &str| RichText::new(text.to_owned()).small().color(palette.muted);
    if !sender.any_route() {
        return None;
    }
    let mut clicked = None;
    ui.separator();
    ui.label(RichText::new(SEND_HEADING).strong());
    if sender.dry_run {
        ui.add(egui::Label::new(RichText::new(DRY_RUN_NOTE).small().color(palette.warning)).wrap());
    }
    let can_send = can_send && !sender.busy();
    if sender.cfg.can_sign_in() {
        match &sender.account {
            Account::SignedIn(sign_in) => {
                let login = sign_in.login.clone();
                ui.horizontal_wrapped(|ui| {
                    let send = ui
                        .add_enabled(can_send, super::floral::primary(SEND_LABEL))
                        .on_hover_text(format!("Makes a GitHub issue in your name (@{login}). It saves the zip file too."));
                    if send.clicked() {
                        clicked = Some(Route::Account);
                    }
                    ui.label(muted(&format!("as @{login}")));
                    if ui.small_button(SIGN_OUT_LABEL).on_hover_text("Forgets your GitHub sign-in on this PC.").clicked() {
                        sender.sign_out();
                    }
                });
            }
            Account::Starting => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(muted("Asking GitHub for a code…"));
                });
            }
            Account::Code(code) => {
                let (user_code, url) = (code.user_code.clone(), code.verification_uri.clone());
                ui.label("Type this code on the GitHub page (it is copied):");
                ui.label(RichText::new(&user_code).monospace().size(20.0).strong());
                ui.horizontal(|ui| {
                    if ui.button(OPEN_PAGE_LABEL).on_hover_text(url.as_str()).clicked() {
                        let _ = open(super::report_ui::Open::Url(&url));
                        ui.ctx().copy_text(user_code.clone());
                    }
                    if ui.button(CANCEL_LABEL).on_hover_text("Stops the sign-in.").clicked() {
                        sender.cancel_sign_in();
                    }
                });
            }
            Account::SignedOut | Account::Unloaded => {
                let sign_in = ui
                    .button(SIGN_IN_LABEL)
                    .on_hover_text("Shows a code, then opens GitHub in your browser. Type the code there and click Authorize. Only once per PC.");
                if sign_in.clicked() {
                    sender.sign_in();
                }
            }
        }
    }
    if sender.cfg.can_relay() {
        let tip = "No GitHub account needed: the dawsu! report relay puts it on GitHub for you, marked \"anonymous\".";
        if ui.add_enabled(can_send, egui::Button::new(NO_ACCOUNT_LABEL)).on_hover_text(tip).clicked() {
            clicked = Some(Route::NoAccount);
        }
    }
    if sender.busy() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(muted("Sending…"));
        });
    }
    ui.add(egui::Label::new(muted(PUBLIC_NOTE)).wrap());
    if let Some(sent) = &sender.sent
        && ui.button(OPEN_SENT_LABEL).on_hover_text(sent.url.as_str()).clicked()
    {
        let _ = open(super::report_ui::Open::Url(&sent.url));
    }
    clicked
}
