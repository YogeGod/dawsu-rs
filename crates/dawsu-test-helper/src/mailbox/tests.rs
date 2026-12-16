use super::*;
use crate::protocol::{Envelope, Message, new_session_id};
use dawsu_test_support::Scratch;
use std::sync::{Arc, Barrier};

fn chat(session: &str, text: &str) -> Envelope {
    Envelope::new(session, Message::Chat { text: text.into(), element: None, bug_id: None })
}

fn hello(session: &str) -> Envelope {
    Envelope::new(session, Message::Hello { version: "2".into(), build: "b".into(), data_dir: "d".into() })
}

fn reply(session: &str, text: &str) -> Envelope {
    Envelope::new(session, Message::Reply { text: text.into() })
}

fn dirs(scratch: &Scratch) -> HelperDirs {
    let dirs = HelperDirs::new(scratch.path("test-helper"));
    dirs.ensure().unwrap();
    dirs
}

fn fixed_clock() -> u64 {
    1_765_430_000_123
}

fn far_future_clock() -> u64 {
    fixed_clock() + 60_000
}

#[test]
fn names_match_only_the_message_pattern() {
    let name = MessageName::parse("1765430000123-4242-7-element_picked.json").unwrap();
    assert_eq!(name, MessageName { ms: 1_765_430_000_123, pid: 4242, counter: 7, kind: "element_picked".into() });
    assert_eq!(name.file_name(), "1765430000123-4242-7-element_picked.json");
    for bad in [
        ".1765430000123-4242-7-chat.json.tmp",
        ".1765430000123-4242-7-chat.json",
        "1765430000123-4242-7-chat.json.tmp",
        "176543000012-4242-7-chat.json",
        "1765430000123-4242-7-Chat.json",
        "1765430000123-4242-chat.json",
        "1765430000123-42a2-7-chat.json",
        "1765430000123-4242-7-chat-x.json",
        "1765430000123-4242-7-.json",
        "notes.md",
    ] {
        assert!(MessageName::parse(bad).is_none(), "{bad}");
    }
    // Order by number, not by text: counter 10 comes after counter 9.
    let mut names = [MessageName::parse("1765430000123-1-10-chat.json").unwrap(), MessageName::parse("1765430000123-1-9-chat.json").unwrap()];
    names.sort();
    assert_eq!(names[0].counter, 9);
}

#[test]
fn a_sent_message_is_received_once_and_moves_to_done() {
    let scratch = Scratch::new("helper-roundtrip");
    let dirs = dirs(&scratch);
    let session = new_session_id();
    let sender = Sender::new(dirs.outbox(), Some(crate::OUTBOX_CAP));
    let sent = chat(&session, "hi");
    let SendOutcome::Sent(path) = sender.send(&sent).unwrap() else { panic!("not sent") };
    assert!(MessageName::parse(path.file_name().unwrap().to_str().unwrap()).is_some());

    let mut receiver = Receiver::new(dirs.outbox(), Direction::ToClaude);
    let report = receiver.take(10).unwrap();
    assert_eq!(report.messages.len(), 1, "{:?}", report.skipped);
    assert_eq!(report.messages[0].envelope, sent);
    receiver.finish(&report.messages[0]).unwrap();
    assert!(pending_names(&dirs.outbox()).unwrap().is_empty());
    assert_eq!(pending_names(&dirs.outbox().join("done")).unwrap().len(), 1);
    assert!(receiver.take(10).unwrap().messages.is_empty());
}

#[test]
fn a_name_collision_retries_with_the_next_counter() {
    let scratch = Scratch::new("helper-collision");
    let dirs = dirs(&scratch);
    // Two senders in one process with the same clock make the same first name.
    let a = Sender::with_clock(dirs.inbox(), None, fixed_clock);
    let b = Sender::with_clock(dirs.inbox(), None, fixed_clock);
    let first = reply("s1", "first");
    let second = reply("s1", "second");
    let SendOutcome::Sent(pa) = a.send(&first).unwrap() else { panic!() };
    let SendOutcome::Sent(pb) = b.send(&second).unwrap() else { panic!() };
    assert_ne!(pa, pb);
    assert!(pb.file_name().unwrap().to_str().unwrap().contains("-1-reply.json"), "{}", pb.display());
    let on_disk: Envelope = serde_json::from_slice(&fs::read(&pa).unwrap()).unwrap();
    assert_eq!(on_disk, first, "the first file was not replaced");
}

#[test]
fn oversize_messages_are_refused_on_send_and_set_aside_on_receive() {
    let scratch = Scratch::new("helper-oversize");
    let dirs = dirs(&scratch);
    let sender = Sender::new(dirs.inbox(), None);
    let big = reply("s1", &"x".repeat(crate::MAX_MESSAGE_BYTES + 1));
    assert!(matches!(sender.send(&big), Err(MailError::Protocol(ProtocolError::TooLarge(_)))));
    assert!(pending_names(&dirs.inbox()).unwrap().is_empty());

    let mut bytes = serde_json::to_vec(&reply("s1", "x")).unwrap();
    bytes.resize(crate::MAX_MESSAGE_BYTES + 10, b' ');
    std::fs::write(dirs.inbox().join("1765430000123-1-0-reply.json"), &bytes).unwrap();
    let report = Receiver::new(dirs.inbox(), Direction::ToApp).take(10).unwrap();
    assert!(report.messages.is_empty());
    assert!(matches!(report.skipped.as_slice(), [(_, SkipReason::Oversize(_))]), "{:?}", report.skipped);
    assert!(pending_names(&dirs.inbox()).unwrap().is_empty());
}

#[test]
fn unknown_kinds_and_versions_are_skipped_and_wrong_direction_is_invalid() {
    let scratch = Scratch::new("helper-unknown");
    let dirs = dirs(&scratch);
    std::fs::write(dirs.inbox().join("1765430000123-1-0-dance.json"), br#"{"v":1,"session":"s","id":"i","kind":"dance"}"#).unwrap();
    std::fs::write(dirs.inbox().join("1765430000123-1-1-reply.json"), br#"{"v":2,"session":"s","id":"j","kind":"reply","text":"x"}"#).unwrap();
    std::fs::write(dirs.inbox().join("1765430000123-1-2-hello.json"), serde_json::to_vec(&hello("s")).unwrap()).unwrap();
    std::fs::write(dirs.inbox().join("1765430000123-1-3-reply.json"), serde_json::to_vec(&reply("s", "real")).unwrap()).unwrap();
    let report = Receiver::new(dirs.inbox(), Direction::ToApp).take(10).unwrap();
    assert_eq!(report.messages.len(), 1);
    assert_eq!(report.messages[0].envelope.message, Message::Reply { text: "real".into() });
    let reasons: Vec<&SkipReason> = report.skipped.iter().map(|(_, r)| r).collect();
    assert_eq!(reasons.len(), 3, "{reasons:?}");
    assert_eq!(reasons[0], &SkipReason::Unknown);
    assert_eq!(reasons[1], &SkipReason::Unknown);
    assert!(matches!(reasons[2], SkipReason::Invalid(_)));
}

#[test]
fn a_path_shaped_idea_id_in_the_inbox_is_never_delivered() {
    let scratch = Scratch::new("helper-path-id");
    let dirs = dirs(&scratch);
    let json = br#"{"v":1,"session":"s","id":"i","kind":"mockup_ready","idea_id":"..\\..\\Windows","html_only":false}"#;
    std::fs::write(dirs.inbox().join("1765430000123-1-0-mockup_ready.json"), json).unwrap();
    let report = Receiver::new(dirs.inbox(), Direction::ToApp).take(10).unwrap();
    assert!(report.messages.is_empty());
    assert!(matches!(report.skipped.as_slice(), [(_, SkipReason::Invalid(why))] if why.contains("idea_id")), "{:?}", report.skipped);
}

#[test]
fn a_half_written_file_waits_for_the_next_tick_then_is_set_aside() {
    let scratch = Scratch::new("helper-partial");
    let dirs = dirs(&scratch);
    let file = dirs.inbox().join("1765430000123-1-0-reply.json");
    std::fs::write(&file, br#"{"v":1,"session":"s","#).unwrap();
    let mut receiver = Receiver::with_clock(dirs.inbox(), Direction::ToApp, fixed_clock);
    let report = receiver.take(10).unwrap();
    assert!(report.messages.is_empty() && report.skipped.is_empty());
    assert!(file.exists(), "kept for the next tick");

    // The writer finishes: the next tick delivers it.
    std::fs::write(&file, serde_json::to_vec(&reply("s", "done")).unwrap()).unwrap();
    assert_eq!(receiver.take(10).unwrap().messages.len(), 1);

    // A file that stays broken is set aside after the grace time, so it never blocks the box.
    let broken = dirs.inbox().join("1765430000123-1-1-reply.json");
    std::fs::write(&broken, b"{").unwrap();
    let report = Receiver::with_clock(dirs.inbox(), Direction::ToApp, far_future_clock).take(10).unwrap();
    assert!(matches!(report.skipped.as_slice(), [(_, SkipReason::Unreadable)]), "{:?}", report.skipped);
    assert!(!broken.exists());
}

#[test]
fn two_threads_claiming_the_same_file_only_one_wins() {
    for round in 0..20 {
        let scratch = Scratch::new(&format!("helper-race-{round}"));
        let dirs = dirs(&scratch);
        Sender::new(dirs.outbox(), None).send(&chat("s", "race")).unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let barrier = Arc::clone(&barrier);
                let outbox = dirs.outbox();
                std::thread::spawn(move || {
                    let mut receiver = Receiver::new(outbox, Direction::ToClaude);
                    barrier.wait();
                    receiver.take(10).unwrap().messages.len()
                })
            })
            .collect();
        let total: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();
        assert_eq!(total, 1, "round {round}");
    }
}

#[test]
fn a_delivery_repeated_after_a_failed_move_is_not_acted_on_twice() {
    let scratch = Scratch::new("helper-repeat");
    let dirs = dirs(&scratch);
    let SendOutcome::Sent(path) = Sender::new(dirs.inbox(), None).send(&reply("s", "once")).unwrap() else { panic!() };
    let bytes = fs::read(&path).unwrap();
    let file = path.file_name().unwrap().to_owned();

    // Make the move to done\ fail: done is a file, not a folder.
    fs::remove_dir_all(dirs.inbox().join("done")).unwrap();
    std::fs::write(dirs.inbox().join("done"), b"not a folder").unwrap();
    let mut receiver = Receiver::new(dirs.inbox(), Direction::ToApp);
    let report = receiver.take(10).unwrap();
    assert_eq!(report.messages.len(), 1);
    assert!(receiver.finish(&report.messages[0]).is_err());
    assert!(dirs.inbox().join("claimed").join(&file).exists(), "left in claimed");

    // The same file shows up again (a repeated delivery): dropped, also by a fresh reader.
    std::fs::write(dirs.inbox().join(&file), &bytes).unwrap();
    let report = Receiver::new(dirs.inbox(), Direction::ToApp).take(10).unwrap();
    assert!(report.messages.is_empty());
    assert!(matches!(report.skipped.as_slice(), [(_, SkipReason::Repeat)]));
    assert!(!dirs.inbox().join(&file).exists());

    // The same message id under another name: dropped by the reader that saw it.
    let again = dirs.inbox().join("1765430000999-1-0-reply.json");
    std::fs::write(&again, &bytes).unwrap();
    let report = receiver.take(10).unwrap();
    assert!(report.messages.is_empty());
    assert!(matches!(report.skipped.as_slice(), [(_, SkipReason::Repeat)]));
}

#[test]
fn done_keeps_only_the_newest_messages() {
    let scratch = Scratch::new("helper-rotation");
    let dirs = dirs(&scratch);
    let sender = Sender::new(dirs.inbox(), None);
    for i in 0..7 {
        sender.send(&reply("s", &format!("m{i}"))).unwrap();
    }
    let mut receiver = Receiver::new(dirs.inbox(), Direction::ToApp);
    receiver.keep_done = 3;
    let report = receiver.take(100).unwrap();
    assert_eq!(report.messages.len(), 7);
    for received in &report.messages {
        receiver.finish(received).unwrap();
    }
    let done = pending_names(&dirs.inbox().join("done")).unwrap();
    assert_eq!(done.len(), 3);
    assert_eq!(done.last().unwrap(), &report.messages[6].name);
}

#[test]
fn take_honours_the_per_tick_limit_oldest_first() {
    let scratch = Scratch::new("helper-limit");
    let dirs = dirs(&scratch);
    let sender = Sender::new(dirs.inbox(), None);
    for i in 0..25 {
        sender.send(&reply("s", &format!("m{i}"))).unwrap();
    }
    let mut receiver = Receiver::new(dirs.inbox(), Direction::ToApp);
    let first = receiver.take(crate::INBOUND_PER_TICK).unwrap();
    assert_eq!(first.messages.len(), 20);
    assert_eq!(first.messages[0].envelope.message, Message::Reply { text: "m0".into() });
    assert_eq!(first.messages[19].envelope.message, Message::Reply { text: "m19".into() });
    assert_eq!(receiver.take(crate::INBOUND_PER_TICK).unwrap().messages.len(), 5);
}

#[test]
fn a_full_outbox_drops_hello_first_then_element_picked_then_refuses() {
    assert_eq!(crate::OUTBOX_CAP, 500);
    let scratch = Scratch::new("helper-cap");
    let dirs = dirs(&scratch);
    let sender = Sender::new(dirs.outbox(), Some(4));
    let picked = Envelope::new(
        "s",
        Message::ElementPicked {
            element: crate::Element {
                node_id: Some(1),
                role: None,
                label: None,
                rect_points: crate::Rect { min: [0.0, 0.0], max: [1.0, 1.0] },
                rect_pixels: crate::Rect { min: [0.0, 0.0], max: [1.0, 1.0] },
                pixels_per_point: 1.0,
                inside: None,
                pointer: None,
            },
        },
    );
    sender.send(&picked).unwrap();
    sender.send(&hello("s")).unwrap();
    sender.send(&chat("s", "a")).unwrap();
    sender.send(&chat("s", "b")).unwrap();
    let kinds = |dir: &Path| pending_names(dir).unwrap().into_iter().map(|n| n.kind).collect::<Vec<_>>();
    assert_eq!(kinds(&dirs.outbox()).len(), 4);

    // Full: a droppable message is dropped itself.
    assert_eq!(sender.send(&hello("s")).unwrap(), SendOutcome::DroppedFull);
    // Full: a chat makes room by dropping the waiting hello first...
    assert!(matches!(sender.send(&chat("s", "c")).unwrap(), SendOutcome::Sent(_)));
    let now = kinds(&dirs.outbox());
    assert_eq!(now.len(), 4);
    assert!(!now.contains(&"hello".to_owned()), "{now:?}");
    assert!(now.contains(&"element_picked".to_owned()), "{now:?}");
    // ...then the element_picked...
    assert!(matches!(sender.send(&chat("s", "d")).unwrap(), SendOutcome::Sent(_)));
    assert_eq!(kinds(&dirs.outbox()), vec!["chat"; 4]);
    // ...then nothing droppable is left: refused.
    assert_eq!(sender.send(&chat("s", "e")).unwrap(), SendOutcome::DroppedFull);
    assert_eq!(kinds(&dirs.outbox()).len(), 4);
}

#[test]
fn wait_returns_when_a_message_lands_and_times_out_otherwise() {
    let scratch = Scratch::new("helper-wait");
    let dirs = dirs(&scratch);
    let poll = Duration::from_millis(20);
    assert!(!wait_for_pending(&dirs.outbox(), Some(Duration::from_millis(100)), poll).unwrap());

    let outbox = dirs.outbox();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        Sender::new(outbox, None).send(&chat("s", "wake")).unwrap();
    });
    let started = Instant::now();
    assert!(wait_for_pending(&dirs.outbox(), Some(Duration::from_secs(10)), poll).unwrap());
    assert!(started.elapsed() < Duration::from_secs(5));
    writer.join().unwrap();
    // Returns at once while an unclaimed message waits (no lost wake-up).
    let started = Instant::now();
    assert!(wait_for_pending(&dirs.outbox(), Some(Duration::from_secs(10)), poll).unwrap());
    assert!(started.elapsed() < Duration::from_secs(1));
    // Temporary files from safe_write never wake it.
    let scratch2 = Scratch::new("helper-wait-temp");
    let dirs2 = HelperDirs::new(scratch2.path("th"));
    dirs2.ensure().unwrap();
    std::fs::write(dirs2.outbox().join(".1765430000123-1-0-chat.json.tmp"), b"{}").unwrap();
    assert!(!wait_for_pending(&dirs2.outbox(), Some(Duration::from_millis(60)), poll).unwrap());
}

#[test]
fn a_beating_wait_beats_at_start_and_again_while_it_waits() {
    let scratch = Scratch::new("helper-wait-beat");
    let dirs = dirs(&scratch);
    let mut beats = Vec::new();
    let started = Instant::now();
    let found = wait_for_pending_beating(&dirs.outbox(), Some(Duration::from_millis(300)), Duration::from_millis(5), Duration::from_millis(30), &mut || {
        beats.push(started.elapsed())
    })
    .unwrap();
    assert!(!found);
    assert!(beats.first().is_some_and(|b| *b < Duration::from_millis(30)), "a beat at start: {beats:?}");
    assert!(beats.len() >= 4, "a beat at least every 30 ms over 300 ms: {beats:?}");
    // End the wait at the third beat. Allow scheduler delays, but stay below the five-second poll.
    let mut count = 0;
    let found = wait_for_pending_beating(&dirs.outbox(), Some(Duration::from_secs(2)), Duration::from_secs(5), Duration::from_millis(40), &mut || {
        count += 1;
        if count == 3 {
            Sender::new(dirs.outbox(), None).send(&chat("s", "here")).unwrap();
        }
    })
    .unwrap();
    assert!(found && count == 3, "the beat does not wait for a slow poll: {count}");
    // A message already waiting: one beat at start, then it returns.
    let mut count = 0;
    assert!(wait_for_pending_beating(&dirs.outbox(), None, Duration::from_millis(5), Duration::from_millis(30), &mut || count += 1).unwrap());
    assert_eq!(count, 1);
}
