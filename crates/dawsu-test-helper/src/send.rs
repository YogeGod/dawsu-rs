//! Sending a public beta report to GitHub (owner, 2026-12-12: "everything on the GitHub"). Two
//! routes, both started only by a click in the report form:
//!
//! - **Signed in**: the tester signs in with GitHub's device flow (the app shows a code, the tester
//!   types it on github.com). The app only knows the public client id of the owner's GitHub App;
//!   there is no secret in the app. The issue is then made in the tester's name.
//! - **Without an account**: the report goes to the owner's small relay (`tools/report-relay`),
//!   which holds its own GitHub token and makes the issue with the label `anonymous`.
//!
//! The client id and the relay address are public values set at build time
//! (`DAWSU_GITHUB_CLIENT_ID`, `DAWSU_REPORT_RELAY`). When they are empty the routes are off and the
//! form keeps its zip file and prefilled-link fallback. No token, secret or key is ever built in.
//!
//! The HTTP calls go through [`Transport`], so the tests answer them without a network.

use crate::report::{Kind, Report};
use serde::Deserialize;
use std::time::Duration;

pub mod token_store;

/// The public client id of the owner's GitHub App (device flow on). Empty: no sign-in.
pub const GITHUB_CLIENT_ID: &str = match option_env!("DAWSU_GITHUB_CLIENT_ID") {
    Some(id) => id,
    None => "",
};
/// The address of the owner's report relay (a Cloudflare Worker). Empty: no "Send without an account".
pub const RELAY_URL: &str = match option_env!("DAWSU_REPORT_RELAY") {
    Some(url) => url,
    None => "",
};
/// The repository the issues go to.
pub const REPO: &str = "YogeGod/dawsu-rs";
/// The label every helper issue asks for (GitHub keeps labels only from people who may set them;
/// the repository's labelling workflow adds them from the marker line).
pub const FROM_HELPER_LABEL: &str = "from-helper";
/// GitHub refuses issue bodies over 65,536 characters; above this the log stays out.
pub const BODY_CAP: usize = 60_000;
pub use crate::report::SCREENSHOT_CAP;

/// Where the calls go. Tests point it at nothing real.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub client_id: String,
    pub relay_url: String,
    pub github_web: String,
    pub github_api: String,
}

impl Config {
    /// The values built into this exe.
    pub fn built_in() -> Config {
        Config {
            client_id: GITHUB_CLIENT_ID.trim().to_owned(),
            relay_url: RELAY_URL.trim().trim_end_matches('/').to_owned(),
            github_web: "https://github.com".into(),
            github_api: "https://api.github.com".into(),
        }
    }

    pub fn can_sign_in(&self) -> bool {
        !self.client_id.is_empty()
    }

    pub fn can_relay(&self) -> bool {
        !self.relay_url.is_empty()
    }
}

/// One HTTP call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    /// A form body (`application/x-www-form-urlencoded`) or a JSON body.
    pub body: Option<Body>,
    /// The tester's GitHub token, sent as `Authorization: Bearer`. Never logged or shown.
    pub token: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Form(String),
    Json(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

pub trait Transport: Send + Sync {
    fn send(&self, request: Request) -> Result<Response, String>;
}

/// The real transport: `reqwest` blocking, made on first use (call it off the egui thread).
#[derive(Default)]
pub struct Http {
    client: std::sync::OnceLock<reqwest::blocking::Client>,
}

impl Transport for Http {
    fn send(&self, request: Request) -> Result<Response, String> {
        let client = match self.client.get() {
            Some(client) => client,
            None => {
                let client = reqwest::blocking::Client::builder()
                    .user_agent(concat!("dawsu-test-helper/", env!("CARGO_PKG_VERSION")))
                    .timeout(Duration::from_secs(40))
                    .build()
                    .map_err(|e| format!("No connection could be set up: {e}"))?;
                self.client.get_or_init(|| client)
            }
        };
        let mut req = match request.method {
            "GET" => client.get(&request.url),
            _ => client.post(&request.url),
        };
        req = req.header("Accept", "application/json").header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(token) = &request.token {
            req = req.bearer_auth(token);
        }
        req = match request.body {
            Some(Body::Form(form)) => req.header("Content-Type", "application/x-www-form-urlencoded").body(form),
            Some(Body::Json(json)) => req.header("Content-Type", "application/json").body(json),
            None => req,
        };
        // The error text names the host only: no token or body can end up in it.
        let response = req.send().map_err(|e| format!("No answer from {}: {}", host(&request.url), short_error(&e)))?;
        let status = response.status().as_u16();
        let body = response.text().unwrap_or_default();
        Ok(Response { status, body })
    }
}

fn short_error(e: &reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "it took too long"
    } else if e.is_connect() {
        "no connection (are you online?)"
    } else {
        "the connection failed"
    }
}

fn host(url: &str) -> &str {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url)
}

/// The code the tester types on GitHub.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default = "five")]
    pub interval: u64,
    #[serde(default = "fifteen_minutes")]
    pub expires_in: u64,
}

fn five() -> u64 {
    5
}

fn fifteen_minutes() -> u64 {
    900
}

/// One answer while the tester types the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Poll {
    Pending,
    /// Ask less often (GitHub adds 5 seconds).
    SlowDown,
    Token(String),
    Expired,
    Denied,
    Failed(String),
}

/// Why a send failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendError {
    /// The token is no longer good: the tester signs in again.
    SignedOut,
    /// Too many reports from this network in a short time (the relay).
    TooMany,
    Other(String),
}

impl SendError {
    pub fn plain(&self) -> String {
        match self {
            SendError::SignedOut => "GitHub signed you out. Sign in again, then send.".into(),
            SendError::TooMany => "Too many reports from your network just now. Wait a minute, then send again.".into(),
            SendError::Other(e) => e.clone(),
        }
    }
}

/// A sent report: the issue on GitHub.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Sent {
    #[serde(alias = "html_url")]
    pub url: String,
    pub number: u64,
}

/// Step 1 of the sign-in: asks GitHub for a code.
pub fn start_sign_in(t: &dyn Transport, cfg: &Config) -> Result<DeviceCode, String> {
    let form = format!("client_id={}", form_encode(&cfg.client_id));
    let res = t.send(Request { method: "POST", url: format!("{}/login/device/code", cfg.github_web), body: Some(Body::Form(form)), token: None })?;
    if res.status != 200 {
        return Err(format!("GitHub did not give a sign-in code (error {}).", res.status));
    }
    serde_json::from_str(&res.body).map_err(|_| "GitHub gave an answer the helper does not understand.".to_owned())
}

/// Step 2, every `interval` seconds: has the tester typed the code?
pub fn poll_sign_in(t: &dyn Transport, cfg: &Config, device_code: &str) -> Poll {
    #[derive(Deserialize)]
    struct Answer {
        access_token: Option<String>,
        error: Option<String>,
    }
    let form = format!(
        "client_id={}&device_code={}&grant_type={}",
        form_encode(&cfg.client_id),
        form_encode(device_code),
        form_encode("urn:ietf:params:oauth:grant-type:device_code")
    );
    let res = match t.send(Request { method: "POST", url: format!("{}/login/oauth/access_token", cfg.github_web), body: Some(Body::Form(form)), token: None }) {
        Ok(res) => res,
        Err(e) => return Poll::Failed(e),
    };
    let Ok(answer) = serde_json::from_str::<Answer>(&res.body) else {
        return Poll::Failed(format!("GitHub gave an answer the helper does not understand (error {}).", res.status));
    };
    match (answer.access_token, answer.error.as_deref()) {
        (Some(token), _) if !token.is_empty() => Poll::Token(token),
        (_, Some("authorization_pending")) => Poll::Pending,
        (_, Some("slow_down")) => Poll::SlowDown,
        (_, Some("expired_token")) => Poll::Expired,
        (_, Some("access_denied")) => Poll::Denied,
        (_, Some(other)) => Poll::Failed(format!("GitHub said no to the sign-in ({other}).")),
        _ => Poll::Failed("GitHub gave no sign-in answer.".into()),
    }
}

/// Asks GitHub every `interval` seconds until the tester typed the code. Waits in 100 ms steps, so
/// `cancel` (Cancel, or the helper turned off) ends it soon. `None`: cancelled. Runs on a worker
/// thread, never on the UI thread.
pub fn wait_for_token(
    t: &dyn Transport,
    cfg: &Config,
    device_code: &str,
    interval: u64,
    expires_in: u64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Result<String, String>> {
    use std::sync::atomic::Ordering;
    use std::time::Instant;
    const RAN_OUT: &str = "The code ran out. Click \"Sign in with GitHub\" again.";
    let deadline = Instant::now() + Duration::from_secs(expires_in);
    let mut interval = interval;
    loop {
        let wake = Instant::now() + Duration::from_secs(interval);
        while Instant::now() < wake {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if Instant::now() > deadline {
            return Some(Err(RAN_OUT.to_owned()));
        }
        match poll_sign_in(t, cfg, device_code) {
            Poll::Pending => {}
            Poll::SlowDown => interval += 5,
            Poll::Token(token) => return Some(Ok(token)),
            Poll::Expired => return Some(Err(RAN_OUT.to_owned())),
            Poll::Denied => return Some(Err("The sign-in was cancelled on GitHub.".to_owned())),
            Poll::Failed(e) => return Some(Err(e)),
        }
    }
}

/// The tester's GitHub name.
pub fn user_login(t: &dyn Transport, cfg: &Config, token: &str) -> Result<String, SendError> {
    #[derive(Deserialize)]
    struct User {
        login: String,
    }
    let res =
        t.send(Request { method: "GET", url: format!("{}/user", cfg.github_api), body: None, token: Some(token.to_owned()) }).map_err(SendError::Other)?;
    match res.status {
        200 => serde_json::from_str::<User>(&res.body).map(|u| u.login).map_err(|_| SendError::Other("GitHub did not say who you are.".into())),
        401 => Err(SendError::SignedOut),
        s => Err(SendError::Other(format!("GitHub did not say who you are (error {s})."))),
    }
}

/// The last sign-in step: asks GitHub for the tester's name, then keeps the sign-in. `None` when
/// the tester clicked Cancel meanwhile: a cancelled sign-in is never kept.
pub fn finish_sign_in(
    t: &dyn Transport,
    cfg: &Config,
    store: &dyn token_store::TokenStore,
    token: String,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Result<token_store::SignIn, String>> {
    use std::sync::atomic::Ordering;
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let login = match user_login(t, cfg, &token) {
        Ok(login) => login,
        Err(e) => return Some(Err(e.plain())),
    };
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let sign_in = token_store::SignIn { login, token };
    Some(store.save(&sign_in).map(|()| sign_in))
}

/// The issue labels asked for: the kind, `from-helper`, and `anonymous` on the relay route.
pub fn labels(kind: Kind, anonymous: bool) -> Vec<&'static str> {
    let mut labels = vec![kind.label(), FROM_HELPER_LABEL];
    if anonymous {
        labels.push("anonymous");
    }
    labels
}

/// The marker line the labelling workflow reads (an HTML comment: GitHub does not show it).
pub fn marker(kind: Kind) -> String {
    format!("<!-- dawsu-helper:{} -->", kind.word())
}

/// The issue text exactly as sent: the report's own text (its Details say where the picture
/// is), a line that says how it was sent, and the marker line. The relay adds only the picture.
pub fn issue_body(report: &Report, anonymous: bool) -> String {
    let mut body = report.body();
    if body.chars().count() > BODY_CAP {
        body = Report { log: None, ..report.clone() }.body();
    }
    let how = if anonymous { "without a GitHub account" } else { "by the tester's GitHub account" };
    body.push_str(&format!("\n---\nSent from the dawsu! test helper, {how}.\n{}\n", marker(report.kind)));
    body
}

/// The signed-in route: the issue in the tester's name. The picture is never uploaded here; it
/// stays in the zip file (the tester can drag it onto the issue page).
pub fn create_issue(t: &dyn Transport, cfg: &Config, token: &str, report: &Report) -> Result<Sent, SendError> {
    let json = serde_json::json!({
        "title": report.title(),
        // Nothing is uploaded on this route, so the Details say the picture is in the zip file.
        "body": issue_body(&Report { share_screenshot: false, ..report.clone() }, false),
        "labels": labels(report.kind, false),
    });
    let url = format!("{}/repos/{REPO}/issues", cfg.github_api);
    let res = t.send(Request { method: "POST", url, body: Some(Body::Json(json.to_string())), token: Some(token.to_owned()) }).map_err(SendError::Other)?;
    match res.status {
        201 => serde_json::from_str(&res.body).map_err(|_| SendError::Other("The issue was made, but GitHub did not say where.".into())),
        401 => Err(SendError::SignedOut),
        403 | 404 => Err(SendError::Other(format!("GitHub did not let your account make the issue (error {}).", res.status))),
        s => Err(SendError::Other(format!("GitHub did not take the report (error {s})."))),
    }
}

/// The route without an account: the relay makes the issue, marked "anonymous". With the public
/// upload ticked, the relay answers with a one-use ticket, and the picture follows on `/media`,
/// where the relay adds it to that issue. A failed picture upload does not fail the report: the
/// picture is still in the zip file.
pub fn send_anonymous(t: &dyn Transport, cfg: &Config, report: &Report) -> Result<Sent, SendError> {
    send_anonymous_with_picture(t, cfg, report).map(|(sent, _)| sent)
}

/// [`send_anonymous`], and whether a picture that belongs to the report did not go up.
pub fn send_anonymous_with_picture(t: &dyn Transport, cfg: &Config, report: &Report) -> Result<(Sent, bool), SendError> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(flatten)]
        sent: Sent,
        upload_ticket: Option<String>,
    }
    let upload = report.uploads_screenshot();
    let json = serde_json::json!({
        "kind": report.kind.word(),
        "title": report.title(),
        "body": issue_body(report, true),
        "screenshot": upload,
    });
    let res = relay(t, cfg, "report", json)?;
    let answer: Answer = serde_json::from_str(&res.body).map_err(|_| SendError::Other("The report was sent, but the relay did not say where it is.".into()))?;
    let uploaded = match (upload, answer.upload_ticket, report.screenshot_png.as_deref()) {
        (true, Some(ticket), Some(png)) => relay(t, cfg, "media", serde_json::json!({ "ticket": ticket, "png": base64(png) })).is_ok(),
        _ => false,
    };
    Ok((answer.sent, upload && !uploaded))
}

fn relay(t: &dyn Transport, cfg: &Config, path: &str, json: serde_json::Value) -> Result<Response, SendError> {
    let res = t
        .send(Request { method: "POST", url: format!("{}/{path}", cfg.relay_url), body: Some(Body::Json(json.to_string())), token: None })
        .map_err(SendError::Other)?;
    match res.status {
        200 | 201 => Ok(res),
        429 if is_daily_limit(&res.body) => Err(SendError::Other("The dawsu! report relay has reached its limit for today. Try again tomorrow.".into())),
        429 => Err(SendError::TooMany),
        413 => Err(SendError::Other("The report is too big to send. Untick the crash log or the screenshot.".into())),
        s => Err(SendError::Other(format!("The report relay did not take it (error {s})."))),
    }
}

/// The relay answers 429 for its limit per minute and for the one of the day; its `error` says which.
fn is_daily_limit(answer: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(answer).is_ok_and(|a| a["error"].as_str().is_some_and(|e| e.contains("daily")))
}

/// `application/x-www-form-urlencoded` value encoding.
fn form_encode(value: &str) -> String {
    crate::report::percent_encode(value)
}

/// Standard base64 with padding.
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Turns on the dry run (`DAWSU_HELPER_DRY_RUN=1`): both routes show, nothing leaves the PC.
pub const DRY_RUN_ENV: &str = "DAWSU_HELPER_DRY_RUN";
/// The GitHub name a dry-run sign-in gets.
pub const DRY_RUN_LOGIN: &str = "dry-run-tester";

/// Whether this run is a dry run.
pub fn dry_run_wanted() -> bool {
    std::env::var(DRY_RUN_ENV).is_ok_and(|v| !v.trim().is_empty() && v.trim() != "0")
}

impl Config {
    /// The dry run's values: both routes on, nowhere real.
    pub fn dry_run() -> Config {
        Config {
            client_id: "dry-run".into(),
            relay_url: "https://relay.dry-run.invalid".into(),
            github_web: "https://github.dry-run.invalid".into(),
            github_api: "https://api.dry-run.invalid".into(),
        }
    }
}

/// A transport that sends nothing: it answers every call as GitHub or the relay would, and
/// writes one line per call (method, address, body size, never the token) to `log`.
pub struct DryRun {
    pub log: Option<std::path::PathBuf>,
    pub calls: std::sync::Mutex<Vec<String>>,
}

impl DryRun {
    pub fn new(log: Option<std::path::PathBuf>) -> DryRun {
        DryRun { log, calls: std::sync::Mutex::new(Vec::new()) }
    }
}

impl Transport for DryRun {
    fn send(&self, request: Request) -> Result<Response, String> {
        let size = match &request.body {
            Some(Body::Form(b) | Body::Json(b)) => b.len(),
            None => 0,
        };
        let line = format!("{} {} ({size} bytes{})", request.method, request.url, if request.token.is_some() { ", signed in" } else { "" });
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(line.clone());
        }
        if let Some(log) = &self.log {
            use std::io::Write as _;
            if let Some(dir) = log.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                let _ = writeln!(file, "{line}");
            }
        }
        let issue = r#"{"html_url":"https://github.com/YogeGod/dawsu-rs/issues","number":0,"upload_ticket":"dry-run"}"#;
        let (status, body) = match request.url.rsplit('/').next().unwrap_or("") {
            "code" => {
                (200, r#"{"device_code":"dry","user_code":"DRY-RUN0","verification_uri":"https://github.com/login/device","interval":1,"expires_in":900}"#)
            }
            "access_token" => (200, r#"{"access_token":"dry-run-token","token_type":"bearer"}"#),
            "user" => (200, r#"{"login":"dry-run-tester"}"#),
            "media" => (201, r#"{"url":"https://github.com/YogeGod/dawsu-rs"}"#),
            "issues" | "report" => (201, issue),
            _ => (404, "{}"),
        };
        Ok(Response { status, body: body.to_owned() })
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-test-helper/unit/send/tests.rs"]
mod tests;
