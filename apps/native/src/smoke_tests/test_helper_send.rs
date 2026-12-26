//! "Send to GitHub" in the public report form (owner, 2026-12-12). A fake transport answers every
//! call, so nothing reaches GitHub; the sign-in is kept in memory, never the Credential Manager.

use super::test_helper::{build_helper_harness_with, open_panel, step_until_helper, with_helper};
use super::test_helper_report::{click, write};
use crate::Native;
use crate::debug_drawer::test_helper::{
    CANCEL_LABEL, FakeFrames, ISSUE_LABEL, NO_ACCOUNT_LABEL, NOT_SET_UP, OPEN_SENT_LABEL, Open, PREVIEW_LABEL, PUBLIC_NOTE, REPORT_SAVE, Route, SEND_LABEL,
    SHARE_SHOT_LABEL, SIGN_IN_LABEL, SIGN_OUT_LABEL, Sender,
};
use dawsu_application::HelperPreferences;
use dawsu_test_helper::send::token_store::{MemoryStore, SignIn, TokenStore};
use dawsu_test_helper::send::{Body, Config, Request, Response, Transport};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 900.0);
const TESTER: HelperPreferences = HelperPreferences { asked: true, enabled: true, developer: false, intro_seen: true };
const ISSUE_7: &str = r#"{"html_url":"https://github.com/YogeGod/dawsu-rs/issues/7","number":7}"#;

thread_local! {
    static OPENED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn fake_open(what: Open<'_>) -> Result<(), String> {
    if let Open::Url(url) = what {
        OPENED.with(|o| o.borrow_mut().push(url.to_owned()));
    }
    Ok(())
}

#[derive(Default)]
struct Fake {
    answers: Mutex<VecDeque<(u16, String)>>,
    seen: Mutex<Vec<Request>>,
}

impl Fake {
    fn answering(answers: &[(u16, &str)]) -> Arc<Fake> {
        let fake = Fake::default();
        fake.answers.lock().unwrap().extend(answers.iter().map(|(s, b)| (*s, (*b).to_owned())));
        Arc::new(fake)
    }

    fn seen(&self) -> Vec<Request> {
        self.seen.lock().unwrap().clone()
    }
}

impl Transport for Fake {
    fn send(&self, request: Request) -> Result<Response, String> {
        self.seen.lock().unwrap().push(request);
        let (status, body) = self.answers.lock().unwrap().pop_front().ok_or("no answer left")?;
        Ok(Response { status, body })
    }
}

fn cfg(sign_in: bool, relay: bool) -> Config {
    Config {
        client_id: if sign_in { "Iv1.public".into() } else { String::new() },
        relay_url: if relay { "https://relay.example".into() } else { String::new() },
        github_web: "https://gh.example".into(),
        github_api: "https://api.example".into(),
    }
}

fn tester(scratch: &Scratch, sender: Sender) -> Harness<'static, Native> {
    let (mut h, _) = build_helper_harness_with(scratch, SIZE, 1.0, TESTER);
    h.step();
    let (fake, _) = FakeFrames::new(true);
    with_helper(&h, |p| {
        p.recorder.source = Box::new(fake);
        p.panel.report.open = fake_open;
        p.panel.report.sender = sender;
    });
    open_panel(&mut h);
    with_helper(&h, |p| p.panel.bubble = None);
    h.run_steps(2);
    h
}

fn json(r: &Request) -> serde_json::Value {
    let Some(Body::Json(json)) = &r.body else { panic!("not JSON: {r:?}") };
    serde_json::from_str(json).unwrap()
}

#[test]
fn without_a_client_id_or_relay_the_form_says_so_and_keeps_the_link() {
    let scratch = Scratch::new("helper-send-off");
    let h = tester(&scratch, Sender::with(cfg(false, false), Fake::answering(&[]), Arc::new(MemoryStore::default()), false));
    assert!(h.query_by_label(NOT_SET_UP).is_some(), "plain words say sending is not set up");
    for hidden in [SIGN_IN_LABEL, NO_ACCOUNT_LABEL, SEND_LABEL] {
        assert!(h.query_by_label(hidden).is_none(), "{hidden} needs a client id or a relay");
    }
    assert!(h.query_by_label(ISSUE_LABEL).is_some(), "the prefilled link stays");
}

#[test]
fn send_without_an_account_goes_to_the_relay_and_the_picture_only_with_the_public_tick() {
    let scratch = Scratch::new("helper-send-relay");
    let fake = Fake::answering(&[
        (201, r#"{"url":"https://github.com/YogeGod/dawsu-rs/issues/8","number":8}"#),
        (201, r#"{"url":"https://github.com/YogeGod/dawsu-rs/issues/9","number":9,"upload_ticket":"t-9"}"#),
        (201, r#"{"url":"https://raw.example/a.png"}"#),
    ]);
    let mut h = tester(&scratch, Sender::with(cfg(false, true), fake.clone(), Arc::new(MemoryStore::default()), false));
    assert!(h.query_by_label(PUBLIC_NOTE).is_some(), "the form says it becomes public");
    assert!(h.get_by_label(NO_ACCOUNT_LABEL).accesskit_node().is_disabled(), "nothing to send before some text");
    write(&mut h, "The metronome clicks late");
    assert!(fake.seen().is_empty(), "nothing is sent before the click");
    click(&mut h, NO_ACCOUNT_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the report sent", |p| p.panel.report.sender.sent.is_some());
    h.run_steps(2);
    let seen = fake.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].url, "https://relay.example/report");
    assert_eq!(seen[0].token, None);
    let body = json(&seen[0]);
    assert!(body["body"].as_str().unwrap().starts_with("### What happened\n\nThe metronome clicks late"));
    assert_eq!(body["screenshot"], false, "the picture stays on the PC unless the public upload is ticked");
    assert!(!with_helper(&h, |p| p.panel.report.share_shot), "the public upload is off by default");
    assert!(with_helper(&h, |p| p.panel.report.saved.is_some()), "the zip file is saved as well");
    assert!(with_helper(&h, |p| p.panel.report.text.is_empty()), "the box is ready for the next report");
    assert!(h.query_by_label("Sent! It is issue #8 on GitHub now. Thank you!").is_some());
    click(&mut h, OPEN_SENT_LABEL);
    assert_eq!(OPENED.with(|o| o.borrow().last().cloned()).as_deref(), Some("https://github.com/YogeGod/dawsu-rs/issues/8"));

    // The form is scrolled down now; typing is covered above, so the text goes in directly.
    with_helper(&h, |p| p.panel.report.text = "Second one, with the picture".into());
    h.run_steps(2);
    click(&mut h, SHARE_SHOT_LABEL);
    assert!(with_helper(&h, |p| p.panel.report.share_shot));
    click(&mut h, NO_ACCOUNT_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the second send ended", |p| {
        p.panel.report.sender.sent.as_ref().is_some_and(|s| s.number == 9) || p.panel.report.status.as_ref().is_some_and(|s| s.1)
    });
    let status = with_helper(&h, |p| p.panel.report.status.clone());
    assert_eq!(fake.seen().len(), 3, "{status:?}");
    let body = json(&fake.seen()[1]);
    assert_eq!(body["screenshot"], true, "ticked: asks for an upload ticket");
    assert!(body["body"].as_str().unwrap().contains("uploaded with this report (public)"));
    let media = json(&fake.seen()[2]);
    assert_eq!(fake.seen()[2].url, "https://relay.example/media");
    assert_eq!(media["ticket"], "t-9");
    assert!(media["png"].as_str().is_some_and(|b64| b64.starts_with("iVBORw0KGgo")), "ticked: the PNG follows with the ticket");
}

#[test]
fn text_typed_while_a_report_is_sent_stays_in_the_box() {
    let scratch = Scratch::new("helper-send-typing");
    let fake = Fake::answering(&[(201, r#"{"url":"https://github.com/YogeGod/dawsu-rs/issues/8","number":8}"#)]);
    let mut h = tester(&scratch, Sender::with(cfg(false, true), fake.clone(), Arc::new(MemoryStore::default()), false));
    write(&mut h, "The metronome clicks late");
    // The network cannot answer while the test holds the answers.
    let answers = fake.answers.lock().unwrap();
    click(&mut h, NO_ACCOUNT_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the send started", |p| p.panel.report.sender.sending);
    // The form is scrolled down now, so the text goes in directly.
    with_helper(&h, |p| p.panel.report.text.push_str(", and Undo forgets the volume"));
    h.run_steps(2);
    drop(answers);
    step_until_helper(&mut h, Duration::from_secs(20), "the report sent", |p| p.panel.report.sender.sent.is_some());
    h.run_steps(2);
    assert!(h.query_by_label("Sent! It is issue #8 on GitHub now. Thank you!").is_some());
    assert_eq!(with_helper(&h, |p| p.panel.report.text.clone()), "The metronome clicks late, and Undo forgets the volume");
}

/// With a picture the report is made a few frames after the click, without one at the click. What is typed right after
/// the click is in the issue or still in the box.
#[test]
fn text_typed_while_the_issue_is_saved_is_not_lost() {
    for picture in [false, true] {
        let scratch = Scratch::new("helper-issue-typing");
        let mut h = tester(&scratch, Sender::with(cfg(false, false), Arc::new(Fake::default()), Arc::new(MemoryStore::default()), false));
        with_helper(&h, |p| p.panel.report.keep_shot = picture);
        write(&mut h, "The metronome clicks late");
        h.get_by_label(ISSUE_LABEL).scroll_to_me();
        h.run_steps(2);
        h.get_by_label(ISSUE_LABEL).click();
        h.step();
        with_helper(&h, |p| p.panel.report.text.push_str(", and Undo forgets the volume"));
        step_until_helper(&mut h, Duration::from_secs(20), "the report saved", |p| p.panel.report.saved.is_some());
        h.run_steps(2);
        let in_issue = OPENED.with(|o| o.borrow_mut().pop()).unwrap().contains("Undo%20forgets%20the%20volume");
        let in_box = with_helper(&h, |p| p.panel.report.text.contains("Undo forgets the volume"));
        assert_eq!((in_issue, in_box), (picture, !picture), "picture: {picture}");
    }
}

#[test]
fn the_public_upload_tick_changes_nothing_when_the_report_is_only_saved() {
    let scratch = Scratch::new("helper-send-tick-save");
    let fake = Fake::answering(&[]);
    let mut h = tester(&scratch, Sender::with(cfg(false, true), fake.clone(), Arc::new(MemoryStore::default()), false));
    write(&mut h, "Only for me");
    click(&mut h, SHARE_SHOT_LABEL);
    click(&mut h, REPORT_SAVE);
    step_until_helper(&mut h, Duration::from_secs(20), "the zip saved", |p| p.panel.report.saved.is_some());
    let path = with_helper(&h, |p| p.panel.report.saved.clone()).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut md = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("report.md").unwrap(), &mut md).unwrap();
    assert!(md.contains("screenshot.png in the zip file (not uploaded)"), "{md}");
    assert!(!md.contains("uploaded with this report"), "{md}");
    assert!(fake.seen().is_empty(), "Save sends nothing");
}

#[test]
fn a_relay_refusal_keeps_the_text_for_another_try() {
    let scratch = Scratch::new("helper-send-429");
    let fake = Fake::answering(&[(429, "")]);
    let mut h = tester(&scratch, Sender::with(cfg(false, true), fake, Arc::new(MemoryStore::default()), false));
    write(&mut h, "Crash on export");
    click(&mut h, NO_ACCOUNT_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the send failed", |p| !p.panel.report.sender.busy() && p.panel.report.saved.is_some());
    h.run_steps(2);
    assert_eq!(with_helper(&h, |p| p.panel.report.text.clone()), "Crash on export");
    let status = with_helper(&h, |p| p.panel.report.status.clone()).unwrap();
    assert!(status.1 && status.0.contains("Wait a minute"), "{status:?}");
}

#[test]
fn sign_in_shows_the_code_then_sends_in_the_testers_name() {
    let scratch = Scratch::new("helper-send-signin");
    let fake = Fake::answering(&[
        (200, r#"{"device_code":"dc","user_code":"WDJB-MJHT","verification_uri":"https://github.com/login/device","interval":0,"expires_in":900}"#),
        (200, r#"{"error":"authorization_pending"}"#),
        (200, r#"{"access_token":"ghu_test","token_type":"bearer"}"#),
        (200, r#"{"login":"tester"}"#),
        (201, ISSUE_7),
    ]);
    let store = Arc::new(MemoryStore::default());
    let mut h = tester(&scratch, Sender::with(cfg(true, false), fake.clone(), store.clone(), false));
    assert!(h.query_by_label(NO_ACCOUNT_LABEL).is_none(), "no relay in this build");
    // The fake answers at once (interval 0), so the code screen lasts a frame or two here;
    // `cancel_stops_the_sign_in` looks at it.
    click(&mut h, SIGN_IN_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "signed in", |p| {
        matches!(p.panel.report.sender.account, crate::debug_drawer::test_helper::Account::SignedIn(_))
    });
    h.run_steps(2);
    assert_eq!(OPENED.with(|o| o.borrow().first().cloned()).as_deref(), Some("https://github.com/login/device"), "the page opened for the code");
    assert_eq!(store.load(), Some(SignIn { login: "tester".into(), token: "ghu_test".into() }), "kept for the next start");
    assert!(h.query_by_label("as @tester").is_some());
    write(&mut h, "Undo forgets the volume");
    click(&mut h, SEND_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the issue made", |p| p.panel.report.sender.sent.is_some());
    let seen = fake.seen();
    let issue = seen.last().unwrap();
    assert_eq!(issue.url, "https://api.example/repos/YogeGod/dawsu-rs/issues");
    assert_eq!(issue.token.as_deref(), Some("ghu_test"));
    assert_eq!(json(issue)["labels"], serde_json::json!(["bug", "from-helper"]));
    let status = with_helper(&h, |p| p.panel.report.status.clone()).unwrap().0;
    assert!(!status.contains("ghu_test"), "the token never shows: {status}");
    click(&mut h, SIGN_OUT_LABEL);
    assert_eq!(store.load(), None, "Sign out forgets it");
    assert!(h.query_by_label(SIGN_IN_LABEL).is_some());
}

#[test]
fn the_preview_shows_the_exact_text_each_send_button_sends() {
    let scratch = Scratch::new("helper-send-preview");
    let fake = Fake::answering(&[(201, r#"{"url":"u","number":5,"upload_ticket":"t-5"}"#), (201, r#"{"url":"p"}"#), (201, ISSUE_7)]);
    let store = Arc::new(MemoryStore::default());
    store.save(&SignIn { login: "tester".into(), token: "ghu_x".into() }).unwrap();
    let mut h = tester(&scratch, Sender::with(cfg(true, true), fake.clone(), store, false));
    write(&mut h, "Preview me");
    click(&mut h, SHARE_SHOT_LABEL);
    click(&mut h, PREVIEW_LABEL);
    assert!(h.query_by_label("Sent with Send to GitHub:").is_some());
    assert!(h.query_by_label("Sent with Send without an account:").is_some());
    let anonymous = with_helper(&h, |p| p.panel.report.sent_preview(Route::NoAccount));
    let signed_in = with_helper(&h, |p| p.panel.report.sent_preview(Route::Account));
    assert!(anonymous.ends_with("without a GitHub account.\n<!-- dawsu-helper:bug -->\n"), "{anonymous}");
    assert!(signed_in.contains("screenshot.png in the zip file (not uploaded)"), "{signed_in}");

    click(&mut h, NO_ACCOUNT_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "sent without an account", |p| p.panel.report.sender.sent.is_some());
    assert_eq!(json(&fake.seen()[0])["body"].as_str().unwrap(), anonymous, "the relay got the previewed text");

    with_helper(&h, |p| p.panel.report.text = "Preview me".into());
    h.run_steps(2);
    let signed_in = with_helper(&h, |p| p.panel.report.sent_preview(Route::Account));
    click(&mut h, SEND_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "sent signed in", |p| p.panel.report.sender.sent.as_ref().is_some_and(|s| s.number == 7));
    assert_eq!(json(fake.seen().last().unwrap())["body"].as_str().unwrap(), signed_in, "GitHub got the previewed text");
}

#[test]
fn sign_in_and_send_block_each_other() {
    use crate::debug_drawer::test_helper::Account;
    let scratch = Scratch::new("helper-send-busy");
    let fake = Fake::answering(&[]);
    let mut h = tester(&scratch, Sender::with(cfg(true, true), fake.clone(), Arc::new(MemoryStore::default()), false));
    write(&mut h, "Two clicks at once");
    assert!(!h.get_by_label(SIGN_IN_LABEL).accesskit_node().is_disabled());
    // A send runs: Sign in is blocked and starts nothing.
    with_helper(&h, |p| p.panel.report.sender.sending = true);
    h.run_steps(2);
    assert!(h.get_by_label(SIGN_IN_LABEL).accesskit_node().is_disabled(), "no sign-in while a send runs");
    with_helper(&h, |p| p.panel.report.sender.sign_in());
    assert!(with_helper(&h, |p| matches!(p.panel.report.sender.account, Account::SignedOut)), "sign_in() refuses too");
    // A sign-in runs: Send without an account is blocked.
    with_helper(&h, |p| {
        p.panel.report.sender.sending = false;
        p.panel.report.sender.account = Account::Starting;
    });
    h.run_steps(2);
    assert!(with_helper(&h, |p| p.panel.report.sender.busy()));
    assert!(h.get_by_label(NO_ACCOUNT_LABEL).accesskit_node().is_disabled(), "no send while a sign-in runs");
    assert!(!h.get_by_label(REPORT_SAVE).accesskit_node().is_disabled(), "the zip file can still be saved");
    assert!(fake.seen().is_empty());
}

#[test]
fn cancel_stops_the_sign_in() {
    let scratch = Scratch::new("helper-send-cancel");
    let fake = Fake::answering(&[(200, r#"{"device_code":"dc","user_code":"AAAA-BBBB","verification_uri":"https://github.com/login/device","interval":30}"#)]);
    let mut h = tester(&scratch, Sender::with(cfg(true, false), fake.clone(), Arc::new(MemoryStore::default()), false));
    click(&mut h, SIGN_IN_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the code shows", |p| {
        matches!(p.panel.report.sender.account, crate::debug_drawer::test_helper::Account::Code(_))
    });
    h.run_steps(2);
    assert!(h.query_by_label("AAAA-BBBB").is_some(), "the code is on screen");
    click(&mut h, CANCEL_LABEL);
    assert!(h.query_by_label(SIGN_IN_LABEL).is_some());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.seen().len(), 1, "no poll after Cancel");
}

#[test]
fn a_token_github_refuses_signs_the_tester_out_and_keeps_the_text() {
    let scratch = Scratch::new("helper-send-401");
    let store = Arc::new(MemoryStore::default());
    store.save(&SignIn { login: "tester".into(), token: "ghu_old".into() }).unwrap();
    let fake = Fake::answering(&[(401, r#"{"message":"Bad credentials"}"#)]);
    let mut h = tester(&scratch, Sender::with(cfg(true, false), fake, store.clone(), false));
    write(&mut h, "Waveform is blank");
    click(&mut h, SEND_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the send failed", |p| !p.panel.report.sender.busy() && p.panel.report.saved.is_some());
    h.run_steps(2);
    assert_eq!(store.load(), None);
    assert!(h.query_by_label(SIGN_IN_LABEL).is_some());
    assert_eq!(with_helper(&h, |p| p.panel.report.text.clone()), "Waveform is blank");
    let status = with_helper(&h, |p| p.panel.report.status.clone()).unwrap();
    assert!(status.1 && status.0.contains("Sign in again"), "{status:?}");
}

#[test]
fn sending_shows_only_while_a_report_is_sent() {
    let scratch = Scratch::new("helper-send-spinner");
    let fake = Fake::answering(&[(200, r#"{"device_code":"dc","user_code":"AAAA-BBBB","verification_uri":"https://github.com/login/device","interval":30}"#)]);
    let mut h = tester(&scratch, Sender::with(cfg(true, false), fake, Arc::new(MemoryStore::default()), false));
    click(&mut h, SIGN_IN_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the code shows", |p| {
        matches!(p.panel.report.sender.account, crate::debug_drawer::test_helper::Account::Code(_))
    });
    h.run_steps(2);
    assert!(h.query_by_label("AAAA-BBBB").is_some(), "the code is on screen");
    assert!(h.query_by_label("Sending…").is_none(), "nothing is sent during a sign-in");
    with_helper(&h, |p| {
        p.panel.report.sender.cancel_sign_in();
        p.panel.report.sender.sending = true;
    });
    h.run_steps(2);
    assert!(h.query_by_label("Sending…").is_some(), "a report is on its way");
}

#[test]
fn a_sent_report_says_when_its_picture_did_not_go_up() {
    let scratch = Scratch::new("helper-send-no-picture");
    let fake = Fake::answering(&[
        (201, r#"{"url":"https://github.com/YogeGod/dawsu-rs/issues/9","number":9,"upload_ticket":"t-9"}"#),
        (429, r#"{"error":"the daily limit is reached, try tomorrow"}"#),
    ]);
    let mut h = tester(&scratch, Sender::with(cfg(false, true), fake.clone(), Arc::new(MemoryStore::default()), false));
    write(&mut h, "The metronome clicks late");
    click(&mut h, SHARE_SHOT_LABEL);
    click(&mut h, NO_ACCOUNT_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the report sent", |p| p.panel.report.sender.sent.is_some());
    assert_eq!(fake.seen().len(), 2, "the report, then its picture");
    let status = with_helper(&h, |p| p.panel.report.status.clone()).unwrap();
    assert_eq!(status, ("Sent! It is issue #9 on GitHub now. Thank you! The picture did not go up. It is in the zip file.".to_owned(), false));
}
