use super::*;
use crate::mailbox::{MessageName, pending_names};
use dawsu_test_support::Scratch;

struct Run {
    code: i32,
    out: String,
    err: String,
}

fn cli(dirs: &HelperDirs, args: &[&str], stdin: &str) -> Run {
    let mut all = vec!["--data-dir".to_owned(), dirs.root().to_string_lossy().into_owned()];
    all.extend(args.iter().map(|a| (*a).to_owned()));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&all, &mut stdin.as_bytes(), &mut out, &mut err);
    Run { code, out: String::from_utf8(out).unwrap(), err: String::from_utf8(err).unwrap() }
}

fn setup(name: &str) -> (Scratch, HelperDirs) {
    let scratch = Scratch::new(name);
    let dirs = HelperDirs::new(scratch.path("test-helper"));
    dirs.ensure().unwrap();
    (scratch, dirs)
}

fn app_says(dirs: &HelperDirs, session: &str, message: Message) {
    Sender::new(dirs.outbox(), Some(crate::OUTBOX_CAP)).send(&Envelope::new(session, message)).unwrap();
}

fn app_receives(dirs: &HelperDirs) -> Vec<Envelope> {
    Receiver::new(dirs.inbox(), Direction::ToApp).take(100).unwrap().messages.into_iter().map(|r| r.envelope).collect()
}

#[test]
fn read_prints_outbox_messages_once_and_reply_answers_that_session() {
    let (_s, dirs) = setup("cli-read-reply");
    app_says(&dirs, "appsession1", Message::Chat { text: "Save flickers".into(), element: None, bug_id: None });

    let first = cli(&dirs, &["read"], "");
    assert_eq!(first.code, EXIT_OK, "{}", first.err);
    let lines: Vec<serde_json::Value> = first.out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["message"]["kind"], "chat");
    assert_eq!(lines[0]["message"]["text"], "Save flickers");
    assert!(MessageName::parse(lines[0]["file"].as_str().unwrap()).is_some());
    assert_eq!(cli(&dirs, &["read"], "").out, "", "never printed twice");

    let r = cli(&dirs, &["reply", "Looks", "like", "a", "layout", "shift"], "");
    assert_eq!(r.code, EXIT_OK, "{}", r.err);
    let got = app_receives(&dirs);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].session, "appsession1");
    assert_eq!(got[0].message, Message::Reply { text: "Looks like a layout shift".into() });
}

#[test]
fn reply_before_any_read_needs_a_session() {
    let (_s, dirs) = setup("cli-no-session");
    let r = cli(&dirs, &["reply", "hi"], "");
    assert_eq!(r.code, EXIT_NO_SESSION, "{}", r.err);
    assert!(pending_names(&dirs.inbox()).unwrap().is_empty());
    let r = cli(&dirs, &["reply", "--session", "given1", "hi"], "");
    assert_eq!(r.code, EXIT_OK, "{}", r.err);
    assert_eq!(app_receives(&dirs)[0].session, "given1");
    let r = cli(&dirs, &["reply", "--session", r"..\x", "hi"], "");
    assert_eq!(r.code, EXIT_USAGE, "a path-shaped session is refused");
}

#[test]
fn a_long_reply_from_stdin_is_split_over_several_messages() {
    let (_s, dirs) = setup("cli-split");
    let text = "line \"quoted\"\n".repeat(12_000);
    let r = cli(&dirs, &["reply", "--session", "s1", "--stdin"], &text);
    assert_eq!(r.code, EXIT_OK, "{}", r.err);
    let got = app_receives(&dirs);
    assert!(got.len() >= 3, "{}", got.len());
    let joined: String = got
        .iter()
        .map(|e| match &e.message {
            Message::Reply { text } => text.as_str(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(joined, text, "the pieces arrive in order");
    let claimed = dirs.inbox().join("claimed");
    let names = pending_names(&claimed).unwrap();
    assert_eq!(names.len(), got.len());
    for name in names {
        assert!(std::fs::metadata(claimed.join(name.file_name())).unwrap().len() <= crate::MAX_MESSAGE_BYTES as u64);
    }
}

#[test]
fn highlight_writes_each_target_kind_and_caps_the_seconds() {
    let (_s, dirs) = setup("cli-highlight");
    assert_eq!(cli(&dirs, &["highlight", "--session", "s1", "--label", "Save", "--role", "Button"], "").code, EXIT_OK);
    assert_eq!(cli(&dirs, &["highlight", "--session", "s1", "--node-id", "18446744073709551614", "--seconds", "60"], "").code, EXIT_OK);
    assert_eq!(cli(&dirs, &["highlight", "--session", "s1", "--rect", "10,20,110,220", "--seconds", "1.5"], "").code, EXIT_OK);
    let got: Vec<Message> = app_receives(&dirs).into_iter().map(|e| e.message).collect();
    assert_eq!(
        got,
        vec![
            Message::Highlight { target: HighlightTarget::Label { label: "Save".into(), role: Some("Button".into()) }, seconds: 3.0 },
            Message::Highlight { target: HighlightTarget::NodeId { node_id: 18_446_744_073_709_551_614 }, seconds: 10.0 },
            Message::Highlight { target: HighlightTarget::Rect { rect: Rect { min: [10.0, 20.0], max: [110.0, 220.0] } }, seconds: 1.5 },
        ]
    );
    assert_eq!(cli(&dirs, &["highlight", "--session", "s1"], "").code, EXIT_USAGE);
    assert_eq!(cli(&dirs, &["highlight", "--session", "s1", "--rect", "1,2,3"], "").code, EXIT_USAGE);
    assert_eq!(cli(&dirs, &["highlight", "--session", "s1", "--label", "x", "--seconds", "NaN"], "").code, EXIT_USAGE);
}

#[test]
fn queue_claim_twice_fails_the_second_time_and_never_takes_a_path() {
    let (_s, dirs) = setup("cli-queue-claim");
    let id = "20261211T045700123Z";
    std::fs::create_dir_all(dirs.ideas().join(id)).unwrap();
    let first = cli(&dirs, &["queue-claim", id], "");
    assert_eq!(first.code, EXIT_OK, "{}", first.err);
    assert!(first.out.starts_with("claimed "));
    assert!(!first.out.contains(r"\\?\"), "{}", first.out);
    assert_eq!(cli(&dirs, &["queue-claim", id], "").code, EXIT_ALREADY_CLAIMED);
    assert_eq!(cli(&dirs, &["queue-claim", r"..\..\Windows"], "").code, EXIT_ERROR);
    assert_eq!(cli(&dirs, &["queue-claim", "20261211T045700999Z"], "").code, EXIT_ERROR);
    assert!(!dirs.ideas().join("20261211T045700999Z").exists());
}

#[test]
fn wait_exits_at_once_while_a_message_waits_and_times_out_otherwise() {
    let (_s, dirs) = setup("cli-wait");
    assert_eq!(cli(&dirs, &["wait", "--timeout-secs", "0", "--poll-ms", "10"], "").code, EXIT_TIMEOUT);
    app_says(&dirs, "s1", Message::Hello { version: "2".into(), build: "b".into(), data_dir: "d".into() });
    assert_eq!(cli(&dirs, &["wait", "--timeout-secs", "5"], "").code, EXIT_OK);
}

fn last_seen(dirs: &HelperDirs) -> Option<u64> {
    crate::listener::read(&dirs.listener()).unwrap().map(|l| l.last_seen_ms)
}

/// Puts an old heartbeat in place, so a refresh shows as a newer `last_seen_ms`.
fn old_beat(dirs: &HelperDirs) {
    crate::listener::beat(&dirs.listener(), 1_000).unwrap();
}

#[test]
fn wait_and_the_answering_commands_refresh_the_listener_heartbeat() {
    let (_s, dirs) = setup("cli-listener");
    assert_eq!(last_seen(&dirs), None);
    let before = crate::utc_now_ms();
    assert_eq!(cli(&dirs, &["wait", "--timeout-secs", "0", "--poll-ms", "10"], "").code, EXIT_TIMEOUT);
    assert!(last_seen(&dirs).is_some_and(|ms| ms >= before), "wait writes listener.json at start");
    app_says(&dirs, "s1", Message::Chat { text: "hi".into(), element: None, bug_id: None });
    old_beat(&dirs);
    assert_eq!(cli(&dirs, &["wait", "--timeout-secs", "5"], "").code, EXIT_OK);
    assert!(last_seen(&dirs).is_some_and(|ms| ms >= before), "a wait that finds a message keeps listener.json, fresh");
    for args in [&["read"][..], &["reply", "ok"], &["highlight", "--label", "Play"]] {
        old_beat(&dirs);
        let r = cli(&dirs, args, "");
        assert_eq!(r.code, EXIT_OK, "{args:?}: {}", r.err);
        assert!(last_seen(&dirs).is_some_and(|ms| ms >= before), "{args:?} refreshes listener.json");
    }
    // `mockup-ready` and `queued` count even when they refuse (any use by Claude is a sign of life).
    for args in [&["mockup-ready", "no-such-idea"][..], &["queued", "no-such-idea", "T-1"]] {
        old_beat(&dirs);
        let _ = cli(&dirs, args, "");
        assert!(last_seen(&dirs).is_some_and(|ms| ms >= before), "{args:?} refreshes listener.json");
    }
}

#[test]
fn checklist_build_never_writes_the_heartbeat() {
    let (s, dirs) = setup("cli-listener-not");
    let repo = s.path("no-repo");
    let _ = cli(&dirs, &["checklist", "build", "--repo", repo.to_str().unwrap()], "");
    assert_eq!(last_seen(&dirs), None, "the test build script runs it with no Claude session");
}

#[test]
fn a_failed_heartbeat_write_never_changes_the_exit_code() {
    let (_s, dirs) = setup("cli-listener-fail");
    // A folder where listener.json should be: every write fails.
    std::fs::create_dir_all(dirs.listener()).unwrap();
    assert_eq!(cli(&dirs, &["wait", "--timeout-secs", "0", "--poll-ms", "10"], "").code, EXIT_TIMEOUT);
    app_says(&dirs, "s1", Message::Chat { text: "hi".into(), element: None, bug_id: None });
    assert_eq!(cli(&dirs, &["wait", "--timeout-secs", "5"], "").code, EXIT_OK);
    let r = cli(&dirs, &["read"], "");
    assert_eq!(r.code, EXIT_OK, "{}", r.err);
}

#[test]
fn checklist_reload_asks_the_last_read_session_and_checklist_build_needs_a_repo() {
    let (_s, dirs) = setup("cli-checklist");
    assert_eq!(cli(&dirs, &["checklist", "reload"], "").code, EXIT_NO_SESSION, "no session seen yet");
    app_says(&dirs, "appsession7", Message::Hello { version: "2".into(), build: "b".into(), data_dir: "d".into() });
    assert_eq!(cli(&dirs, &["read"], "").code, EXIT_OK);
    let r = cli(&dirs, &["checklist", "reload"], "");
    assert_eq!(r.code, EXIT_OK, "{}", r.err);
    let got = app_receives(&dirs);
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].session.as_str(), &got[0].message), ("appsession7", &Message::ChecklistReload));
    assert_eq!(cli(&dirs, &["checklist"], "").code, EXIT_USAGE);
    assert_eq!(cli(&dirs, &["checklist", "build"], "").code, EXIT_USAGE, "no --repo");
    assert_eq!(cli(&dirs, &["checklist", "build", "--repo", ".", "--build", r"..\x"], "").code, EXIT_USAGE, "a build id is never a path");
    assert!(!dirs.builds().exists() && !dirs.checklist().exists());
}

#[test]
fn tokens_css_embeds_the_app_fonts_and_writes_a_file_not_stdout() {
    let (_s, dirs) = setup("cli-tokens-css");
    let missing = cli(&dirs, &["tokens-css"], "");
    assert_eq!(missing.code, EXIT_ERROR);
    assert!(missing.err.contains("open the helper"), "{}", missing.err);

    let mut tokens = crate::tokens::tests::sample();
    let mut face = tokens.fonts[0].clone();
    tokens.fonts[0].role = "fallback".into();
    face.family = "Lato".into();
    face.file = "Lato-Regular.ttf".into();
    face.weights = vec![400, 500];
    tokens.fonts.push(face.clone());
    face.file = "Lato-Semibold.ttf".into();
    face.weights = vec![600, 700, 800, 900];
    tokens.fonts.push(face);
    let json = serde_json::to_string(&tokens).unwrap();
    std::fs::write(dirs.root().join(crate::tokens::TOKENS_FILE), json).unwrap();
    let r = cli(&dirs, &["tokens-css"], "");
    assert_eq!(r.code, EXIT_OK, "{}", r.err);
    assert!(r.out.len() < 400, "the base64 fonts never go to stdout: {} bytes", r.out.len());
    let path = dirs.root().join(crate::tokens::CSS_FILE);
    assert!(r.out.contains(crate::tokens::CSS_FILE), "{}", r.out);
    let css = std::fs::read_to_string(&path).unwrap();
    // A TrueType file starts with 00 01 00 00, which is "AAEAAA" in base64.
    assert_eq!(css.matches("url(data:font/ttf;base64,AAEAAA").count(), 4);
    assert!(css.contains("--dawsu-font-ui: \"Lato\", \"Inter\", sans-serif;"));
    assert!(css.contains("font-weight: 400 500;") && css.contains("font-weight: 600 900;"));
    assert!(css.contains("--dawsu-canvas: #0e0e10;"));
    assert!(crate::tokens::find_network_url(&css).is_none());

    let other = dirs.root().join("ideas").join("x.css");
    let r = cli(&dirs, &["tokens-css", "--out", other.to_str().unwrap()], "");
    assert_eq!(r.code, EXIT_OK, "{}", r.err);
    assert_eq!(std::fs::read_to_string(&other).unwrap(), css, "--out writes the same CSS elsewhere");
}

const IDEA: &str = "20261211T045700123Z";

fn idea_with(dirs: &HelperDirs, files: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = dirs.ideas().join(IDEA);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    dir
}

#[test]
fn mockup_ready_checks_the_files_and_refuses_a_network_url() {
    let (_s, dirs) = setup("cli-mockup-ready");
    assert_eq!(cli(&dirs, &["mockup-ready", "--session", "s1", r"..\x"], "").code, EXIT_ERROR, "never a path");
    let dir = idea_with(&dirs, &[("mockup.html", "<html><body>Panel</body></html>")]);
    let r = cli(&dirs, &["mockup-ready", "--session", "s1", IDEA], "");
    assert_eq!(r.code, EXIT_ERROR, "no mockup.png and no --html-only");
    assert!(r.err.contains("mockup.png"), "{}", r.err);
    assert!(app_receives(&dirs).is_empty());

    let r = cli(&dirs, &["mockup-ready", "--session", "s1", "--html-only", IDEA], "");
    assert_eq!(r.code, EXIT_OK, "{}", r.err);
    std::fs::write(dir.join("mockup.png"), b"png").unwrap();
    let r = cli(&dirs, &["mockup-ready", "--session", "s1", IDEA], "");
    assert_eq!(r.code, EXIT_OK, "{}", r.err);
    let got: Vec<Message> = app_receives(&dirs).into_iter().map(|e| e.message).collect();
    assert_eq!(got, vec![Message::MockupReady { idea_id: IDEA.into(), html_only: true }, Message::MockupReady { idea_id: IDEA.into(), html_only: false }]);

    std::fs::write(dir.join("mockup.html"), "<link href=\"https://fonts.example/x.css\">").unwrap();
    let r = cli(&dirs, &["mockup-ready", "--session", "s1", IDEA], "");
    assert_eq!(r.code, EXIT_ERROR);
    assert!(r.err.contains("https://"), "{}", r.err);
    std::fs::write(dir.join("mockup.html"), "<p>ok</p>").unwrap();
    std::fs::write(dir.join(crate::tokens::CSS_FILE), "a { background: url(//cdn/x.png) }").unwrap();
    assert_eq!(cli(&dirs, &["mockup-ready", "--session", "s1", IDEA], "").code, EXIT_ERROR, "the CSS beside it is checked too");
    assert!(app_receives(&dirs).is_empty());
}

/// The queue step of the skill with a stub in place of `ravenseat add`: claim, add (stub), then
/// `queued`; a second delivery of the same request stops at the claim.
#[test]
fn queued_needs_the_claim_and_a_repeated_request_never_adds_twice() {
    let (_s, dirs) = setup("cli-queued");
    idea_with(&dirs, &[("idea.md", "Bigger play button")]);
    let early = cli(&dirs, &["queued", "--session", "s1", IDEA, "T-12"], "");
    assert_eq!(early.code, EXIT_ERROR, "no claim yet");
    assert!(early.err.contains("queue-claim"), "{}", early.err);

    let mut added = Vec::new();
    for _delivery in 0..2 {
        let claim = cli(&dirs, &["queue-claim", IDEA], "");
        if claim.code == EXIT_ALREADY_CLAIMED {
            continue;
        }
        assert_eq!(claim.code, EXIT_OK, "{}", claim.err);
        added.push("T-12"); // stub for `ravenseat add`
        let r = cli(&dirs, &["queued", "--session", "s1", IDEA, "T-12"], "");
        assert_eq!(r.code, EXIT_OK, "{}", r.err);
    }
    assert_eq!(added.len(), 1, "added once");
    let got: Vec<Message> = app_receives(&dirs).into_iter().map(|e| e.message).collect();
    assert_eq!(got, vec![Message::Queued { idea_id: IDEA.into(), task_id: "T-12".into() }]);
    assert_eq!(cli(&dirs, &["queued", "--session", "s1", IDEA, r"..\x"], "").code, EXIT_USAGE, "a task id is never a path");
    assert_eq!(cli(&dirs, &["queued", "--session", "s1", IDEA], "").code, EXIT_USAGE);
}

#[test]
fn bad_arguments_give_usage() {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(run(&["read".to_owned()], &mut "".as_bytes(), &mut out, &mut err), EXIT_USAGE, "no --data-dir");
    let (_s, dirs) = setup("cli-usage");
    assert_eq!(cli(&dirs, &["dance"], "").code, EXIT_USAGE);
    assert_eq!(cli(&dirs, &["reply"], "").code, EXIT_USAGE);
    assert_eq!(cli(&dirs, &["read", "--max"], "").code, EXIT_USAGE);
}
