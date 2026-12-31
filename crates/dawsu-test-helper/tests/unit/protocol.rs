use super::*;

fn element() -> Element {
    Element {
        node_id: Some(u64::MAX - 7),
        role: Some("Button".into()),
        label: Some("Save".into()),
        rect_points: Rect { min: [812.5, 430.25], max: [876.0, 452.0] },
        rect_pixels: Rect { min: [1015.625, 537.8125], max: [1095.0, 565.0] },
        pixels_per_point: 1.25,
        inside: None,
        pointer: Some([820.0, 440.0]),
    }
}

fn every_kind() -> Vec<Message> {
    vec![
        Message::Hello { version: "2.0.0-beta.3".into(), build: "c41aacc-dirty".into(), data_dir: r"C:\Users\x\AppData\Local\dawsu-rs\test-helper".into() },
        Message::Chat { text: "the \"Save\" button\nflickers".into(), element: Some(element()), bug_id: Some("1765430000123".into()) },
        Message::Chat { text: "plain".into(), element: None, bug_id: None },
        Message::BugSaved { bug_id: "1765430000123".into(), dir: r"C:\data\test-helper\bugs\1765430000123".into() },
        Message::ElementPicked { element: Element { node_id: None, inside: Some("Timeline".into()), ..element() } },
        Message::MockupRequest { idea_id: "20261211T045700123Z".into(), dir: r"C:\data\ideas\20261211T045700123Z".into() },
        Message::QueueRequest { idea_id: "20261211T045700123Z".into(), dir: r"C:\data\ideas\20261211T045700123Z".into() },
        Message::Reply { text: "Looks like a layout shift. ✓ 日本語".into() },
        Message::Highlight { target: HighlightTarget::NodeId { node_id: u64::MAX - 1 }, seconds: 3.0 },
        Message::Highlight { target: HighlightTarget::Label { label: "Save".into(), role: Some("Button".into()) }, seconds: 2.5 },
        Message::Highlight { target: HighlightTarget::Label { label: "Save".into(), role: None }, seconds: 1.0 },
        Message::Highlight { target: HighlightTarget::Rect { rect: Rect { min: [1.0, 2.0], max: [3.5, 4.5] } }, seconds: 10.0 },
        Message::MockupReady { idea_id: "20261211T045700123Z".into(), html_only: true },
        Message::Queued { idea_id: "20261211T045700123Z".into(), task_id: "T-123".into() },
        Message::ChecklistReload,
    ]
}

#[test]
fn every_message_kind_round_trips_through_json_and_validates() {
    let session = new_session_id();
    let mut kinds = std::collections::BTreeSet::new();
    for message in every_kind() {
        let envelope = Envelope::new(&session, message);
        let bytes = envelope.to_bytes().unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["kind"], envelope.message.kind(), "{json}");
        assert_eq!(json["v"], 1);
        assert_eq!(json["session"], session.as_str());
        let back: Envelope = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back, envelope);
        back.validate(envelope.message.direction()).unwrap();
        kinds.insert(envelope.message.kind());
    }
    assert_eq!(kinds.len(), KNOWN_KINDS.len());
    assert!(KNOWN_KINDS.iter().all(|k| kinds.contains(k)));
}

#[test]
fn path_shaped_ids_and_wrong_directions_are_rejected() {
    for idea_id in [r"..\..\Windows", "../x", r"C:\Users", "20261211T045700123Z/..", "", "20261211T045700123Z\\x", "/etc/passwd"] {
        let envelope = Envelope::new("s1", Message::MockupReady { idea_id: idea_id.into(), html_only: false });
        assert!(matches!(envelope.validate(Direction::ToApp), Err(ProtocolError::BadField { field: "idea_id", .. })), "{idea_id:?}");
        let envelope = Envelope::new("s1", Message::Queued { idea_id: "20261211T045700123Z".into(), task_id: idea_id.into() });
        assert!(envelope.validate(Direction::ToApp).is_err(), "task_id {idea_id:?}");
    }
    let hello = Envelope::new("s1", Message::Hello { version: "1".into(), build: "b".into(), data_dir: "d".into() });
    assert_eq!(hello.validate(Direction::ToApp), Err(ProtocolError::WrongDirection("hello")));
    let mut reply = Envelope::new("s1", Message::Reply { text: "hi".into() });
    reply.session = r"..\x".into();
    assert!(reply.validate(Direction::ToApp).is_err());
    let nan = Envelope::new("s1", Message::Highlight { target: HighlightTarget::NodeId { node_id: 1 }, seconds: f32::NAN });
    assert!(nan.validate(Direction::ToApp).is_err());
}

#[test]
fn session_and_message_ids_are_unique_tokens() {
    let a = new_session_id();
    let b = new_session_id();
    assert_ne!(a, b);
    assert!(is_token(&a) && is_token(&b));
    let ids: std::collections::BTreeSet<String> = (0..100).map(|_| new_message_id()).collect();
    assert_eq!(ids.len(), 100);
    assert!(ids.iter().all(|id| is_token(id)));
}

#[test]
fn long_replies_split_on_encoded_size_and_char_boundaries() {
    let text: String = "ab\"日\n".repeat(40_000);
    let pieces = split_reply(&text, crate::REPLY_SPLIT_BYTES);
    assert!(pieces.len() >= 3, "{}", pieces.len());
    assert_eq!(pieces.concat(), text);
    for piece in &pieces {
        let encoded = serde_json::to_string(piece).unwrap();
        assert!(encoded.len() <= crate::REPLY_SPLIT_BYTES, "{}", encoded.len());
        let envelope = Envelope::new("s1", Message::Reply { text: piece.clone() });
        assert!(envelope.to_bytes().is_ok());
    }
    assert_eq!(split_reply("", 100), vec![String::new()]);
    assert_eq!(split_reply("short", 100), vec!["short".to_owned()]);
    let control = "\u{1}".repeat(30);
    let pieces = split_reply(&control, 62);
    assert!(pieces.iter().all(|p| serde_json::to_string(p).unwrap().len() <= 62));
    assert_eq!(pieces.concat(), control);
}
