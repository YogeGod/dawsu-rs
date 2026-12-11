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
fn bad_arguments_give_usage() {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(run(&["read".to_owned()], &mut "".as_bytes(), &mut out, &mut err), EXIT_USAGE, "no --data-dir");
    let (_s, dirs) = setup("cli-usage");
    assert_eq!(cli(&dirs, &["dance"], "").code, EXIT_USAGE);
    assert_eq!(cli(&dirs, &["reply"], "").code, EXIT_USAGE);
    assert_eq!(cli(&dirs, &["read", "--max"], "").code, EXIT_USAGE);
}
