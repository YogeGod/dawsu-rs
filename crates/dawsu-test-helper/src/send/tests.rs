use super::*;
use std::collections::VecDeque;
use std::sync::Mutex;

/// Answers `/user` and clicks Cancel while the answer is on its way.
struct CancelOnUser(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Transport for CancelOnUser {
    fn send(&self, _: Request) -> Result<Response, String> {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(Response { status: 200, body: r#"{"login":"tester"}"#.into() })
    }
}

#[test]
fn a_sign_in_cancelled_during_the_last_step_is_not_kept() {
    use token_store::{MemoryStore, TokenStore};
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let store = MemoryStore::default();
    assert!(finish_sign_in(&CancelOnUser(cancel.clone()), &cfg(), &store, "ghu_x".into(), &cancel).is_none());
    assert_eq!(store.load(), None, "Cancel came before the save");
    let kept = finish_sign_in(&Fake::with(&[(200, r#"{"login":"tester"}"#)]), &cfg(), &store, "ghu_y".into(), &Default::default());
    assert_eq!(kept.unwrap().unwrap().login, "tester");
    assert_eq!(store.load().map(|s| s.login).as_deref(), Some("tester"));
}

/// Answers each call with the next canned response and keeps every request.
#[derive(Default)]
struct Fake {
    answers: Mutex<VecDeque<Result<Response, String>>>,
    seen: Mutex<Vec<Request>>,
}

impl Fake {
    fn with(answers: &[(u16, &str)]) -> Fake {
        let fake = Fake::default();
        fake.answers.lock().unwrap().extend(answers.iter().map(|(status, body)| Ok(Response { status: *status, body: (*body).to_owned() })));
        fake
    }

    fn seen(&self) -> Vec<Request> {
        self.seen.lock().unwrap().clone()
    }
}

impl Transport for Fake {
    fn send(&self, request: Request) -> Result<Response, String> {
        self.seen.lock().unwrap().push(request);
        self.answers.lock().unwrap().pop_front().unwrap_or_else(|| Err("no answer left".into()))
    }
}

fn cfg() -> Config {
    Config {
        client_id: "Iv1.public".into(),
        relay_url: "https://relay.example".into(),
        github_web: "https://gh.example".into(),
        github_api: "https://api.example".into(),
    }
}

fn report() -> Report {
    Report {
        kind: Kind::Bug,
        text: "Play does nothing".into(),
        version: Some("2.0.0-beta.3".into()),
        system: Some("Windows 11".into()),
        log: Some("line 1\nline 2".into()),
        screenshot_png: Some(vec![1, 2, 3]),
        share_screenshot: false,
    }
}

fn json_body(r: &Request) -> serde_json::Value {
    match &r.body {
        Some(Body::Json(json)) => serde_json::from_str(json).unwrap(),
        other => panic!("not JSON: {other:?}"),
    }
}

#[test]
fn nothing_is_built_in_by_default_so_both_routes_are_off() {
    // The release of this branch builds without the two values: the form falls back to the zip.
    let empty = Config { client_id: String::new(), relay_url: String::new(), ..cfg() };
    assert!(!empty.can_sign_in() && !empty.can_relay());
    assert!(cfg().can_sign_in() && cfg().can_relay());
}

#[test]
fn sign_in_asks_for_a_code_with_the_public_client_id_only() {
    let fake = Fake::with(&[(
        200,
        r#"{"device_code":"dc","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","interval":5,"expires_in":900}"#,
    )]);
    let code = start_sign_in(&fake, &cfg()).unwrap();
    assert_eq!(code.user_code, "ABCD-1234");
    let seen = fake.seen();
    assert_eq!(seen[0].url, "https://gh.example/login/device/code");
    assert_eq!(seen[0].body, Some(Body::Form("client_id=Iv1.public".into())), "no secret, no scope");
    assert_eq!(seen[0].token, None);
}

#[test]
fn every_poll_answer_maps_to_one_state() {
    let answers = [
        (r#"{"error":"authorization_pending"}"#, Poll::Pending),
        (r#"{"error":"slow_down","interval":10}"#, Poll::SlowDown),
        (r#"{"error":"expired_token"}"#, Poll::Expired),
        (r#"{"error":"access_denied"}"#, Poll::Denied),
        (r#"{"access_token":"ghu_x","token_type":"bearer"}"#, Poll::Token("ghu_x".into())),
    ];
    for (body, want) in answers {
        let fake = Fake::with(&[(200, body)]);
        assert_eq!(poll_sign_in(&fake, &cfg(), "dc"), want, "{body}");
        let Some(Body::Form(form)) = &fake.seen()[0].body else { panic!() };
        assert!(form.contains("device_code=dc") && form.contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"), "{form}");
    }
    assert!(matches!(poll_sign_in(&Fake::with(&[(200, "not json")]), &cfg(), "dc"), Poll::Failed(_)));
    assert!(matches!(poll_sign_in(&Fake::default(), &cfg(), "dc"), Poll::Failed(_)), "no network is a failure, not a hang");
}

#[test]
fn the_signed_in_issue_carries_the_report_labels_and_marker() {
    let fake = Fake::with(&[(201, r#"{"html_url":"https://github.com/YogeGod/dawsu-rs/issues/7","number":7}"#)]);
    // Even with the public upload ticked, the signed-in route uploads no picture.
    let sent = create_issue(&fake, &cfg(), "ghu_x", &Report { share_screenshot: true, ..report() }).unwrap();
    assert_eq!(sent, Sent { url: "https://github.com/YogeGod/dawsu-rs/issues/7".into(), number: 7 });
    let seen = fake.seen();
    assert_eq!(seen[0].url, "https://api.example/repos/YogeGod/dawsu-rs/issues");
    assert_eq!(seen[0].token.as_deref(), Some("ghu_x"));
    let json = json_body(&seen[0]);
    assert_eq!(json["title"], "[bug] Play does nothing");
    assert_eq!(json["labels"], serde_json::json!(["bug", "from-helper"]));
    let body = json["body"].as_str().unwrap();
    assert!(body.starts_with("### What happened\n\nPlay does nothing\n"), "{body}");
    assert!(body.contains("<details><summary>Recent log"), "the log is collapsible");
    assert!(body.contains("- Screenshot: screenshot.png in the zip file (not uploaded)"), "{body}");
    assert!(!body.contains("uploaded with this report"), "{body}");
    assert_eq!(seen.len(), 1, "one call: no picture upload anywhere");
    assert!(body.ends_with("<!-- dawsu-helper:bug -->\n"));
}

#[test]
fn an_expired_token_says_sign_in_again_and_never_shows_the_token() {
    let fake = Fake::with(&[(401, r#"{"message":"Bad credentials"}"#)]);
    let err = create_issue(&fake, &cfg(), "ghu_secret", &report()).unwrap_err();
    assert_eq!(err, SendError::SignedOut);
    assert!(!err.plain().contains("ghu_secret"));
    let fake = Fake::with(&[(500, "ghu_secret")]);
    assert!(!create_issue(&fake, &cfg(), "ghu_secret", &report()).unwrap_err().plain().contains("ghu_secret"));
}

#[test]
fn the_anonymous_route_sends_the_picture_only_when_the_tester_ticked_the_public_upload() {
    let fake = Fake::with(&[
        (201, r#"{"url":"https://github.com/YogeGod/dawsu-rs/issues/8","number":8,"upload_ticket":"t-1"}"#),
        (201, r#"{"url":"https://raw.example/a.png"}"#),
    ]);
    let sent = send_anonymous(&fake, &cfg(), &Report { share_screenshot: true, ..report() }).unwrap();
    assert_eq!(sent.number, 8);
    let seen = fake.seen();
    assert_eq!(seen[0].url, "https://relay.example/report");
    assert_eq!(seen[0].token, None);
    let json = json_body(&seen[0]);
    assert_eq!(json["kind"], "bug");
    assert_eq!(json["screenshot"], true, "asks the relay for an upload ticket");
    assert!(json["body"].as_str().unwrap().contains("without a GitHub account"));
    assert!(json["body"].as_str().unwrap().contains("- Screenshot: uploaded with this report (public)"));
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].url, "https://relay.example/media");
    assert_eq!(seen[1].token, None);
    let media = json_body(&seen[1]);
    assert_eq!(media["ticket"], "t-1", "the picture goes with the ticket of its own report");
    assert_eq!(media["png"], "AQID", "base64 of the PNG bytes");
}

#[test]
fn a_failed_picture_upload_still_counts_the_report_as_sent() {
    let fake = Fake::with(&[(201, r#"{"url":"u","number":3,"upload_ticket":"t-2"}"#), (403, r#"{"error":"no valid upload ticket"}"#)]);
    assert_eq!(send_anonymous(&fake, &cfg(), &Report { share_screenshot: true, ..report() }).unwrap().number, 3);
}

#[test]
fn no_ticket_means_no_picture_upload() {
    let fake = Fake::with(&[(201, r#"{"url":"u","number":4}"#)]);
    send_anonymous(&fake, &cfg(), &Report { share_screenshot: true, ..report() }).unwrap();
    assert_eq!(fake.seen().len(), 1);
}

#[test]
fn a_picture_over_the_cap_is_not_sent_and_the_body_says_so() {
    let fake = Fake::with(&[(201, r#"{"url":"u","number":1}"#)]);
    let big = Report { share_screenshot: true, screenshot_png: Some(vec![0; SCREENSHOT_CAP + 1]), ..report() };
    send_anonymous(&fake, &cfg(), &big).unwrap();
    let json = json_body(&fake.seen()[0]);
    assert_eq!(json["screenshot"], false);
    assert!(json["body"].as_str().unwrap().contains("screenshot.png in the zip file (not uploaded)"));
}

#[test]
fn a_kept_picture_without_the_public_upload_tick_stays_on_the_pc() {
    let fake = Fake::with(&[(201, r#"{"url":"u","number":1}"#)]);
    send_anonymous(&fake, &cfg(), &report()).unwrap();
    let json = json_body(&fake.seen()[0]);
    assert_eq!(json["screenshot"], false, "off by default");
    assert_eq!(fake.seen().len(), 1, "no picture upload");
    assert!(json["body"].as_str().unwrap().contains("screenshot.png in the zip file (not uploaded)"));
}

#[test]
fn an_unticked_picture_is_not_sent() {
    let fake = Fake::with(&[(201, r#"{"url":"u","number":1}"#)]);
    send_anonymous(&fake, &cfg(), &Report { screenshot_png: None, log: None, ..report() }).unwrap();
    let json = json_body(&fake.seen()[0]);
    assert_eq!(json["screenshot"], false);
    assert!(!json["body"].as_str().unwrap().contains("Recent log"));
}

#[test]
fn the_relay_rate_limit_and_size_cap_get_plain_words() {
    assert_eq!(send_anonymous(&Fake::with(&[(429, "")]), &cfg(), &report()).unwrap_err(), SendError::TooMany);
    let big = send_anonymous(&Fake::with(&[(413, "")]), &cfg(), &report()).unwrap_err().plain();
    assert!(big.contains("too big"), "{big}");
}

#[test]
fn a_huge_log_stays_out_of_the_issue_body() {
    let log = "x".repeat(BODY_CAP + 10);
    let body = issue_body(&Report { log: Some(log), ..report() }, false);
    assert!(body.chars().count() < BODY_CAP);
    assert!(body.contains("Play does nothing"));
}

#[test]
fn base64_matches_the_standard_alphabet_and_padding() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
}

#[test]
fn user_login_reads_the_name() {
    let fake = Fake::with(&[(200, r#"{"login":"tester","id":1}"#)]);
    assert_eq!(user_login(&fake, &cfg(), "ghu_x").unwrap(), "tester");
    assert_eq!(user_login(&Fake::with(&[(401, "")]), &cfg(), "ghu_x").unwrap_err(), SendError::SignedOut);
}

#[test]
fn the_dry_run_answers_every_step_and_writes_no_token() {
    let dry = DryRun::new(None);
    let cfg = Config::dry_run();
    let code = start_sign_in(&dry, &cfg).unwrap();
    let Poll::Token(token) = poll_sign_in(&dry, &cfg, &code.device_code) else { panic!("dry run signs in") };
    assert_eq!(user_login(&dry, &cfg, &token).unwrap(), DRY_RUN_LOGIN);
    create_issue(&dry, &cfg, &token, &report()).unwrap();
    send_anonymous(&dry, &cfg, &report()).unwrap();
    let calls = dry.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 5, "{calls:?}");
    assert!(calls.iter().all(|c| c.contains(".invalid/") && !c.contains(&token)), "{calls:?}");
}

#[test]
fn waiting_for_the_code_ends_on_the_token_a_refusal_or_cancel() {
    use std::sync::atomic::AtomicBool;
    let go = AtomicBool::new(false);
    let fake = Fake::with(&[(200, r#"{"error":"authorization_pending"}"#), (200, r#"{"access_token":"ghu_ok"}"#)]);
    assert_eq!(wait_for_token(&fake, &cfg(), "dc", 0, 60, &go), Some(Ok("ghu_ok".into())));
    assert_eq!(fake.seen().len(), 2, "asks again while the tester types");
    let denied = Fake::with(&[(200, r#"{"error":"access_denied"}"#)]);
    assert_eq!(wait_for_token(&denied, &cfg(), "dc", 0, 60, &go), Some(Err("The sign-in was cancelled on GitHub.".into())));
    let stop = AtomicBool::new(true);
    let never = Fake::default();
    assert_eq!(wait_for_token(&never, &cfg(), "dc", 5, 60, &stop), None, "Cancel ends it before any call");
    assert!(never.seen().is_empty());
}

#[test]
fn the_relays_limit_of_the_day_says_try_again_tomorrow() {
    let refused = |answer: &str| send_anonymous(&Fake::with(&[(429, answer)]), &cfg(), &report()).unwrap_err().plain();
    let minute = refused(r#"{"error":"too many reports, wait a minute"}"#);
    assert!(minute.contains("Wait a minute"), "{minute}");
    let day = refused(r#"{"error":"the daily limit is reached, try tomorrow"}"#);
    assert_eq!(day, "The dawsu! report relay has reached its limit for today. Try again tomorrow.");
}
