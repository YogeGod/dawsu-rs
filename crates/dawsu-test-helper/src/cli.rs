//! The `dawsu-helper` CLI, the Claude Code side of the channel (plan 3.3, 3.8).
//!
//! ```text
//! dawsu-helper --data-dir <dir> wait [--timeout-secs N] [--poll-ms N]
//! dawsu-helper --data-dir <dir> read [--max N]
//! dawsu-helper --data-dir <dir> reply [--session S] (<text> | --stdin)
//! dawsu-helper --data-dir <dir> highlight [--session S] (--node-id N | --label L [--role R] | --rect x0,y0,x1,y1) [--seconds S]
//! dawsu-helper --data-dir <dir> queue-claim <idea_id>
//! dawsu-helper --data-dir <dir> checklist build --repo <repo> [--runs <vault>\agents\runs] [--build <id>]
//! dawsu-helper --data-dir <dir> checklist reload [--session S]
//! dawsu-helper --data-dir <dir> tokens-css [--out <file>]
//! dawsu-helper --data-dir <dir> mockup-ready [--session S] [--html-only] <idea_id>
//! dawsu-helper --data-dir <dir> queued [--session S] <idea_id> <task_id>
//! ```
//!
//! `--data-dir` is the helper folder (`%LOCALAPPDATA%\dawsu-rs\test-helper`). `read` prints one
//! JSON line per message (`{"file":..,"message":{..}}`, or `{"file":..,"skipped":..}`) and
//! remembers the app session, which `reply` and `highlight` then use. `wait` and the commands in
//! `CLAUDE_COMMANDS` write `listener.json` (`listener.rs`).

use crate::checklist::builder::{BuildInput, build};
use crate::ideas::{QUEUE_CLAIM_FILE, QueueClaim, queue_claim, resolve_idea_dir};
use crate::mailbox::{HelperDirs, Receiver, SendOutcome, Sender, wait_for_pending_beating};
use crate::protocol::{Direction, Envelope, HighlightTarget, Message, Rect, split_reply};
use dawsu_foundation::safe_write;
use std::io::{Read, Write};
use std::time::Duration;

pub const EXIT_OK: i32 = 0;
pub const EXIT_ERROR: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_TIMEOUT: i32 = 3;
pub const EXIT_ALREADY_CLAIMED: i32 = 4;
pub const EXIT_NO_SESSION: i32 = 5;

const USAGE: &str = "usage: dawsu-helper --data-dir <dir> (wait [--timeout-secs N] [--poll-ms N] | read [--max N] | reply [--session S] (<text> | --stdin) | highlight [--session S] (--node-id N | --label L [--role R] | --rect x0,y0,x1,y1) [--seconds S] | queue-claim <idea_id> | checklist build --repo <repo> [--runs <dir>] [--build <id>] | checklist reload [--session S] | tokens-css [--out <file>] | mockup-ready [--session S] [--html-only] <idea_id> | queued [--session S] <idea_id> <task_id>)";

/// Longest highlight, in seconds (plan 3.4).
const MAX_HIGHLIGHT_SECONDS: f32 = 10.0;

struct Args {
    command: String,
    options: Vec<(String, Option<String>)>,
    positional: Vec<String>,
}

impl Args {
    fn get(&self, name: &str) -> Option<&str> {
        self.options.iter().find(|(k, _)| k == name).and_then(|(_, v)| v.as_deref())
    }
    fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(k, _)| k == name)
    }
}

const FLAGS: [&str; 2] = ["--stdin", "--html-only"];

fn parse(args: &[String]) -> Result<(HelperDirs, Args), String> {
    let mut data_dir = None;
    let mut command = None;
    let mut options = Vec::new();
    let mut positional = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--data-dir" {
            data_dir = Some(iter.next().ok_or("--data-dir needs a folder")?.clone());
        } else if FLAGS.contains(&arg.as_str()) {
            options.push((arg.clone(), None));
        } else if arg.starts_with("--") {
            let value = iter.next().ok_or_else(|| format!("{arg} needs a value"))?;
            options.push((arg.clone(), Some(value.clone())));
        } else if command.is_none() {
            command = Some(arg.clone());
        } else {
            positional.push(arg.clone());
        }
    }
    let data_dir = data_dir.ok_or("--data-dir is required")?;
    let command = command.ok_or("no command")?;
    Ok((HelperDirs::new(data_dir), Args { command, options, positional }))
}

fn number<T: std::str::FromStr>(args: &Args, name: &str, default: T) -> Result<T, String> {
    args.get(name).map_or(Ok(default), |v| v.parse().map_err(|_| format!("{name}: not a number: {v}")))
}

/// Runs one CLI call and returns its exit code.
pub fn run(args: &[String], stdin: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let (dirs, args) = match parse(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            let _ = writeln!(err, "{message}\n{USAGE}");
            return EXIT_USAGE;
        }
    };
    if let Err(e) = dirs.ensure() {
        let _ = writeln!(err, "cannot create {}: {e}", dawsu_foundation::display_path(dirs.root()));
        return EXIT_ERROR;
    }
    // A sign of life for the app's "Claude: listening" line (`wait` beats while it waits).
    if CLAUDE_COMMANDS.contains(&args.command.as_str()) {
        heartbeat(&dirs);
    }
    let result = match args.command.as_str() {
        "wait" => wait(&dirs, &args),
        "read" => read(&dirs, &args, out),
        "reply" => reply(&dirs, &args, stdin),
        "highlight" => highlight(&dirs, &args),
        "queue-claim" => claim(&dirs, &args, out),
        "checklist" => checklist(&dirs, &args, out),
        "tokens-css" => tokens_css(&dirs, &args, out),
        "mockup-ready" => mockup_ready(&dirs, &args),
        "queued" => queued(&dirs, &args),
        other => Err((EXIT_USAGE, format!("unknown command `{other}`\n{USAGE}"))),
    };
    match result {
        Ok(code) => code,
        Err((code, message)) => {
            let _ = writeln!(err, "{message}");
            code
        }
    }
}

type CliResult = Result<i32, (i32, String)>;

/// Commands only a Claude Code session runs; each refreshes `listener.json`. Not `checklist
/// build`: `tools/make-test-build.ps1` runs it with no session.
const CLAUDE_COMMANDS: [&str; 5] = ["read", "reply", "highlight", "mockup-ready", "queued"];

/// Writes `listener.json`. A failure only leaves the app's status at "not connected", so it
/// never changes the command's exit code.
fn heartbeat(dirs: &HelperDirs) {
    let _ = crate::listener::beat(&dirs.listener(), crate::utc_now_ms());
}

fn usage(message: String) -> (i32, String) {
    (EXIT_USAGE, format!("{message}\n{USAGE}"))
}

fn failed(message: impl std::fmt::Display) -> (i32, String) {
    (EXIT_ERROR, message.to_string())
}

fn wait(dirs: &HelperDirs, args: &Args) -> CliResult {
    let timeout =
        args.get("--timeout-secs").map(|v| v.parse::<u64>().map(Duration::from_secs)).transpose().map_err(|_| usage("--timeout-secs: not a number".into()))?;
    let poll = Duration::from_millis(number(args, "--poll-ms", 250u64).map_err(usage)?.max(10));
    // On exit `listener.json` stays: after a found message Claude is about to `read`.
    match wait_for_pending_beating(&dirs.outbox(), timeout, poll, crate::listener::BEAT_EVERY, &mut || heartbeat(dirs)) {
        Ok(true) => Ok(EXIT_OK),
        Ok(false) => Err((EXIT_TIMEOUT, "no message before the timeout".into())),
        Err(e) => Err(failed(e)),
    }
}

fn read(dirs: &HelperDirs, args: &Args, out: &mut dyn Write) -> CliResult {
    let max = number(args, "--max", 50usize).map_err(usage)?;
    let mut receiver = Receiver::new(dirs.outbox(), Direction::ToClaude);
    let report = receiver.take(max).map_err(failed)?;
    for (file, reason) in &report.skipped {
        let line = serde_json::json!({ "file": file, "skipped": format!("{reason:?}") });
        writeln!(out, "{line}").map_err(failed)?;
    }
    let mut session = None;
    for received in &report.messages {
        let line = serde_json::json!({ "file": received.name.file_name(), "message": received.envelope });
        writeln!(out, "{line}").map_err(failed)?;
        session = Some(received.envelope.session.clone());
        if let Err(e) = receiver.finish(received) {
            // Stays in claimed\, so it is never printed twice.
            let _ = writeln!(out, "{}", serde_json::json!({ "file": received.name.file_name(), "warning": e.to_string() }));
        }
    }
    if let Some(session) = session {
        let state = serde_json::json!({ "session": session });
        safe_write::write_new(&dirs.cli_state(), state.to_string().as_bytes()).map_err(failed)?;
    }
    Ok(EXIT_OK)
}

/// The app session to answer: `--session`, else the one `read` saw last.
fn session(dirs: &HelperDirs, args: &Args) -> Result<String, (i32, String)> {
    if let Some(session) = args.get("--session") {
        return Ok(session.to_owned());
    }
    let missing = || (EXIT_NO_SESSION, "no app session seen yet: run `read` first (or pass --session)".to_owned());
    let bytes = std::fs::read(dirs.cli_state()).map_err(|_| missing())?;
    let state: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| missing())?;
    state.get("session").and_then(serde_json::Value::as_str).map(str::to_owned).ok_or_else(missing)
}

fn send_to_app(sender: &Sender, session: &str, message: Message) -> Result<(), (i32, String)> {
    let envelope = Envelope::new(session, message);
    envelope.validate(Direction::ToApp).map_err(|e| usage(e.to_string()))?;
    match sender.send(&envelope).map_err(failed)? {
        SendOutcome::Sent(_) => Ok(()),
        SendOutcome::DroppedFull => Err(failed("the inbox is full")),
    }
}

fn reply(dirs: &HelperDirs, args: &Args, stdin: &mut dyn Read) -> CliResult {
    let text = if args.has("--stdin") {
        let mut text = String::new();
        stdin.read_to_string(&mut text).map_err(failed)?;
        text
    } else if args.positional.is_empty() {
        return Err(usage("reply needs a text or --stdin".into()));
    } else {
        args.positional.join(" ")
    };
    let session = session(dirs, args)?;
    let sender = Sender::new(dirs.inbox(), None);
    for piece in split_reply(&text, crate::REPLY_SPLIT_BYTES) {
        send_to_app(&sender, &session, Message::Reply { text: piece })?;
    }
    Ok(EXIT_OK)
}

fn highlight(dirs: &HelperDirs, args: &Args) -> CliResult {
    let target = if let Some(id) = args.get("--node-id") {
        HighlightTarget::NodeId { node_id: id.parse().map_err(|_| usage(format!("--node-id: not a number: {id}")))? }
    } else if let Some(label) = args.get("--label") {
        HighlightTarget::Label { label: label.to_owned(), role: args.get("--role").map(str::to_owned) }
    } else if let Some(rect) = args.get("--rect") {
        let v: Vec<f32> = rect.split(',').map(|p| p.trim().parse::<f32>()).collect::<Result<_, _>>().map_err(|_| usage(format!("--rect: {rect}")))?;
        let [x0, y0, x1, y1] = v[..] else { return Err(usage(format!("--rect needs x0,y0,x1,y1: {rect}"))) };
        if !v.iter().all(|n| n.is_finite()) {
            return Err(usage(format!("--rect: {rect}")));
        }
        HighlightTarget::Rect { rect: Rect { min: [x0, y0], max: [x1, y1] } }
    } else {
        return Err(usage("highlight needs --node-id, --label or --rect".into()));
    };
    let seconds = number(args, "--seconds", 3.0f32).map_err(usage)?;
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(usage(format!("--seconds must be above 0: {seconds}")));
    }
    let session = session(dirs, args)?;
    send_to_app(&Sender::new(dirs.inbox(), None), &session, Message::Highlight { target, seconds: seconds.min(MAX_HIGHLIGHT_SECONDS) })?;
    Ok(EXIT_OK)
}

fn claim(dirs: &HelperDirs, args: &Args, out: &mut dyn Write) -> CliResult {
    let [idea_id] = &args.positional[..] else { return Err(usage("queue-claim needs one idea id".into())) };
    match queue_claim(&dirs.ideas(), idea_id, crate::utc_now_ms()).map_err(failed)? {
        QueueClaim::Claimed(path) => {
            writeln!(out, "claimed {}", dawsu_foundation::display_path(path)).map_err(failed)?;
            Ok(EXIT_OK)
        }
        QueueClaim::AlreadyClaimed => Err((EXIT_ALREADY_CLAIMED, format!("{idea_id} was claimed before"))),
    }
}

/// `checklist build`: run by `tools/make-test-build.ps1` after the build and the copy both
/// worked. `checklist reload`: asks a running app to read `checklist.json` again.
fn checklist(dirs: &HelperDirs, args: &Args, out: &mut dyn Write) -> CliResult {
    match args.positional.first().map(String::as_str) {
        Some("build") => {
            let repo = args.get("--repo").ok_or_else(|| usage("checklist build needs --repo".into()))?;
            let runs = args.get("--runs").map(std::path::Path::new);
            // The same rule as `apps/gui/build.rs` for the id the app shows.
            if let Some(id) = args.get("--build")
                && (id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            {
                return Err(usage(format!("--build: not a build id: {id}")));
            }
            let input = BuildInput { repo: std::path::Path::new(repo), runs, dirs, build: args.get("--build").map(str::to_owned), now_ms: crate::utc_now_ms() };
            let report = build(&input).map_err(failed)?;
            let builds = if report.same_build { "kept (same build)" } else { "added" };
            let since = if report.since_fallback { "; the last build is not in this branch, so commits are taken by time" } else { "" };
            writeln!(
                out,
                "checklist for {}: {} items ({} new test steps; developer notes: {} from CHANGELOG, {} from commits, {} from run logs; {} from an earlier build); {} run-log headings gave no items; builds.json: {builds}{since}",
                report.key, report.total, report.steps, report.changelog, report.commits, report.run_logs, report.carried, report.unmatched
            )
            .map_err(failed)?;
            Ok(EXIT_OK)
        }
        Some("reload") => {
            let session = session(dirs, args)?;
            send_to_app(&Sender::new(dirs.inbox(), None), &session, Message::ChecklistReload)?;
            Ok(EXIT_OK)
        }
        _ => Err(usage("checklist needs `build` or `reload`".into())),
    }
}

/// The app's fonts (`apps/gui/assets/fonts/`, as `theme::apply` embeds them), for the
/// `@font-face` rules of `tokens-css`.
const FONTS: [(&str, &[u8]); 4] = [
    ("Lato-Regular.ttf", include_bytes!("../../../apps/gui/assets/fonts/Lato-Regular.ttf")),
    ("Lato-Semibold.ttf", include_bytes!("../../../apps/gui/assets/fonts/Lato-Semibold.ttf")),
    ("Inter-Variable.ttf", include_bytes!("../../../apps/gui/assets/fonts/Inter-Variable.ttf")),
    ("RobotoMono-Regular.ttf", include_bytes!("../../../apps/gui/assets/fonts/RobotoMono-Regular.ttf")),
];

/// `tokens-css`: `design-tokens.json` (written by the test build) to `dawsu-tokens.css`. The CSS
/// holds the fonts as base64 (about 3 MB), so it goes to a file, never to stdout.
fn tokens_css(dirs: &HelperDirs, args: &Args, out: &mut dyn Write) -> CliResult {
    use crate::tokens::{CSS_FILE, TOKENS_FILE, read_tokens};
    let source = dirs.root().join(TOKENS_FILE);
    let bytes = std::fs::read(&source).map_err(|e| {
        failed(format!("cannot read {}: {e}; open the helper in the test build once, it writes this file", dawsu_foundation::display_path(&source)))
    })?;
    let tokens = read_tokens(&bytes).map_err(failed)?;
    let css = crate::tokens::tokens_css(&tokens, &FONTS).map_err(failed)?;
    let target = args.get("--out").map_or_else(|| dirs.root().join(CSS_FILE), std::path::PathBuf::from);
    safe_write::write_new(&target, css.as_bytes()).map_err(failed)?;
    writeln!(out, "wrote {} ({} KB)", dawsu_foundation::display_path(&target), css.len() / 1024).map_err(failed)?;
    Ok(EXIT_OK)
}

/// The idea id of `mockup-ready` / `queued`, resolved to its folder (never a path).
fn idea_dir(dirs: &HelperDirs, idea_id: &str) -> Result<std::path::PathBuf, (i32, String)> {
    resolve_idea_dir(&dirs.ideas(), idea_id).map_err(failed)
}

/// `mockup-ready`: tells the app a mockup is in the idea folder. Refuses when `mockup.html` is
/// missing, when `mockup.png` is missing without `--html-only`, or when the page (or the tokens
/// CSS beside it) names a network URL.
fn mockup_ready(dirs: &HelperDirs, args: &Args) -> CliResult {
    let [idea_id] = &args.positional[..] else { return Err(usage("mockup-ready needs one idea id".into())) };
    let dir = idea_dir(dirs, idea_id)?;
    for (name, needed) in [("mockup.html", true), (crate::tokens::CSS_FILE, false)] {
        let text = match std::fs::read(dir.join(name)) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(_) if !needed => continue,
            Err(e) => return Err(failed(format!("no {name} in {}: {e}", dawsu_foundation::display_path(&dir)))),
        };
        if let Some(url) = crate::tokens::find_network_url(&text) {
            return Err(failed(format!("{name} names a network URL ({url}); a mockup loads nothing from the network")));
        }
    }
    let html_only = args.has("--html-only");
    if !html_only && !dir.join("mockup.png").is_file() {
        return Err(failed(format!("no mockup.png in {}; pass --html-only when no browser made one", dawsu_foundation::display_path(&dir))));
    }
    let session = session(dirs, args)?;
    send_to_app(&Sender::new(dirs.inbox(), None), &session, Message::MockupReady { idea_id: idea_id.clone(), html_only })?;
    Ok(EXIT_OK)
}

/// `queued`: tells the app which queue task an idea became. Only after `queue-claim` won for
/// this idea, so the order is claim, `ravenseat add`, then `queued`.
fn queued(dirs: &HelperDirs, args: &Args) -> CliResult {
    let [idea_id, task_id] = &args.positional[..] else { return Err(usage("queued needs an idea id and a task id".into())) };
    let dir = idea_dir(dirs, idea_id)?;
    if !dir.join(QUEUE_CLAIM_FILE).is_file() {
        return Err(failed(format!("{idea_id} has no {QUEUE_CLAIM_FILE}: run queue-claim first")));
    }
    let session = session(dirs, args)?;
    send_to_app(&Sender::new(dirs.inbox(), None), &session, Message::Queued { idea_id: idea_id.clone(), task_id: task_id.clone() })?;
    Ok(EXIT_OK)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-test-helper/unit/cli/tests.rs"]
mod tests;
