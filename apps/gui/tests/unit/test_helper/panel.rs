use super::*;

fn sent_at(now: f64) -> Panel {
    let mut panel = Panel { draft: "is this right?".into(), ..Panel::default() };
    panel.send_draft(None, now);
    panel
}

#[test]
fn the_thinking_dots_last_until_the_reply_or_60_seconds() {
    let panel = sent_at(100.0);
    assert!(panel.thinking(100.0) && panel.thinking(100.0 + THINK_SECS - 1.0), "dots while the message waits");
    assert!(!panel.thinking(100.0 + THINK_SECS + 1.0), "no reply in 60 s: the dots stop (Claude may not be reading)");

    let mut panel = sent_at(100.0);
    panel.apply(FromWorker::Line(ChatLine { author: Author::Claude, text: "yes".into(), earlier: false }));
    assert!(!panel.thinking(101.0), "a reply stops the dots");
    panel.draft = "and this?".into();
    panel.send_draft(None, 200.0);
    assert!(panel.thinking(200.0 + THINK_SECS - 1.0), "a new message starts a new 60 s");
}

#[test]
fn beta_tester_lines_come_from_the_public_set() {
    let mut panel = Panel::default();
    let said = |panel: &Panel| panel.bubble.as_ref().map(|b| b.text).unwrap();
    panel.start_line(Event::StepFailed, 1.0);
    assert!(Event::StepFailed.lines(quips::LineSet::Test).contains(&said(&panel)), "test builds say the TEST set");
    panel.beta_lines = true;
    for i in 0..40 {
        panel.start_line(Event::StepFailed, 2.0 + f64::from(i));
        assert!(Event::StepFailed.lines(quips::LineSet::Public).contains(&said(&panel)), "{}", said(&panel));
    }
}

#[test]
fn a_message_from_an_earlier_run_does_not_make_the_mascot_think() {
    let mut panel = Panel::default();
    panel.apply(FromWorker::History(vec![ChatLine { author: Author::You, text: "before the restart".into(), earlier: false }]));
    assert!(!panel.thinking(1.0), "only a message sent in this run waits for a reply");
}
