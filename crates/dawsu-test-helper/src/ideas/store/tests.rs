use super::*;
use crate::protocol::Element;
use dawsu_test_support::Scratch;

fn ideas_root(scratch: &Scratch) -> PathBuf {
    let root = scratch.path("ideas");
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn element() -> Element {
    Element {
        node_id: Some(42),
        role: Some("Button".into()),
        label: Some("Play".into()),
        rect_points: Rect { min: [10.0, 20.0], max: [60.0, 44.0] },
        rect_pixels: Rect { min: [10.0, 20.0], max: [60.0, 44.0] },
        pixels_per_point: 1.0,
        inside: None,
        pointer: None,
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let rgba: Vec<u8> = (0..width * height).flat_map(|i| [(i % 251) as u8, 80, 160, 255]).collect();
    crate::recording::encode_png(&rgba, width, height).unwrap()
}

fn status(stage: Stage) -> IdeaStatus {
    IdeaStatus { v: STATUS_VERSION, status: stage, html_only: false, task_id: None, updated_ms: 1 }
}

#[test]
fn idea_ids_are_utc_times_with_milliseconds_and_pass_the_allowlist() {
    // 2026-12-11 04:57:00.123 UTC
    assert_eq!(idea_id_from_ms(1_796_965_020_123), "20261211T045700123Z");
    assert_eq!(idea_id_from_ms(0), "19700101T000000000Z");
    // 2024-02-29 23:59:59.999 UTC (a leap day)
    assert_eq!(idea_id_from_ms(1_709_251_199_999), "20240229T235959999Z");
    assert!(crate::is_valid_idea_id(&idea_id_from_ms(1_796_965_020_123)));
}

#[test]
fn a_saved_idea_round_trips_with_its_text_element_box_picture_and_new_status() {
    let scratch = Scratch::new("helper-idea-save");
    let root = ideas_root(&scratch);
    let picture = png(40, 30);
    let new = NewIdea {
        text: "  Make the play button bigger\nIt is hard to hit on a laptop.  ",
        element: Some(element()),
        box_points: Some(Rect { min: [5.0, 6.0], max: [45.0, 36.0] }),
        context_png: Some(picture.clone()),
    };
    let saved = save_idea(&root, 1_796_965_020_123, &new).unwrap();
    assert_eq!(saved.id, "20261211T045700123Z");
    assert_eq!(std::fs::read_to_string(saved.dir.join(IDEA_FILE)).unwrap(), "Make the play button bigger\nIt is hard to hit on a laptop.\n");
    assert_eq!(std::fs::read(saved.dir.join(CONTEXT_FILE)).unwrap(), picture);
    let context: IdeaContext = serde_json::from_slice(&std::fs::read(saved.dir.join(ELEMENT_FILE)).unwrap()).unwrap();
    assert_eq!(context, IdeaContext { element: Some(element()), box_points: Some(Rect { min: [5.0, 6.0], max: [45.0, 36.0] }) });
    let on_disk: serde_json::Value = serde_json::from_slice(&std::fs::read(saved.dir.join(STATUS_FILE)).unwrap()).unwrap();
    assert_eq!(on_disk["status"], "new", "{on_disk}");
    assert_eq!(on_disk["v"], 1);
    assert!(on_disk.get("task_id").is_none(), "no task id before the queue: {on_disk}");

    let list = list_ideas(&root).unwrap();
    assert_eq!(list.len(), 1);
    let idea = &list[0];
    assert_eq!((idea.id.as_str(), idea.first_line.as_str(), idea.status.status), ("20261211T045700123Z", "Make the play button bigger", Stage::New));
    assert_eq!(idea.thumb.as_ref().map(|t| t.path.file_name().unwrap().to_owned()), Some(CONTEXT_FILE.into()));
}

#[test]
fn an_idea_without_context_writes_only_its_text_and_status_and_a_taken_id_moves_one_ms() {
    let scratch = Scratch::new("helper-idea-plain");
    let root = ideas_root(&scratch);
    let new = NewIdea { text: "Darker lane colours", element: None, box_points: None, context_png: None };
    let first = save_idea(&root, 1_796_965_020_123, &new).unwrap();
    let second = save_idea(&root, 1_796_965_020_123, &new).unwrap();
    assert_eq!(second.id, "20261211T045700124Z", "an existing folder is never reused");
    let mut files: Vec<String> = std::fs::read_dir(&first.dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    files.sort();
    assert_eq!(files, vec![IDEA_FILE.to_owned(), STATUS_FILE.to_owned()]);
    assert!(list_ideas(&root).unwrap().iter().all(|i| i.thumb.is_none()));
    assert!(matches!(save_idea(&root, 1, &NewIdea { text: "  \n ", element: None, box_points: None, context_png: None }), Err(IdeaError::Empty)));
}

#[test]
fn the_list_is_newest_first_and_skips_strangers_and_broken_folders() {
    let scratch = Scratch::new("helper-idea-list");
    let root = ideas_root(&scratch);
    for (ms, text) in [(1_796_965_020_000, "old"), (1_796_965_030_000, "new"), (1_796_965_025_000, "middle")] {
        save_idea(&root, ms, &NewIdea { text, element: None, box_points: None, context_png: None }).unwrap();
    }
    std::fs::create_dir(root.join("not-an-idea")).unwrap();
    std::fs::write(root.join("20261211T000000000Z"), "a file, not a folder").unwrap();
    std::fs::create_dir(root.join("20261211T000000001Z")).unwrap(); // no status.json
    let firsts: Vec<String> = list_ideas(&root).unwrap().into_iter().map(|i| i.first_line).collect();
    assert_eq!(firsts, vec!["new", "middle", "old"]);
    assert!(list_ideas(&scratch.path("missing")).unwrap().is_empty(), "no ideas folder yet is an empty list");
}

#[test]
fn a_mockup_png_is_the_thumbnail_once_it_exists() {
    let scratch = Scratch::new("helper-idea-thumb");
    let root = ideas_root(&scratch);
    let saved = save_idea(&root, 1_796_965_020_123, &NewIdea { text: "x", element: None, box_points: None, context_png: Some(png(8, 8)) }).unwrap();
    std::fs::write(saved.dir.join(MOCKUP_PNG), png(640, 360)).unwrap();
    let idea = list_ideas(&root).unwrap().remove(0);
    let thumb = idea.thumb.expect("a thumbnail source");
    assert!(thumb.path.ends_with(MOCKUP_PNG));
    assert!(thumb.key(&idea.id).contains(MOCKUP_PNG), "the cache key changes when the source does");
    let (size, rgba) = thumbnail(&thumb.path, THUMB_SIZE).unwrap();
    assert_eq!(size, [160, 90], "scaled into 160x90, aspect kept");
    assert_eq!(rgba.len(), 160 * 90 * 4);
    let (small, _) = thumbnail(&saved.dir.join(CONTEXT_FILE), THUMB_SIZE).unwrap();
    assert_eq!(small, [8, 8], "a small picture is never scaled up");
    std::fs::write(saved.dir.join("broken.png"), b"not a png").unwrap();
    assert!(thumbnail(&saved.dir.join("broken.png"), THUMB_SIZE).is_err());
}

#[test]
fn status_transitions_follow_the_owner_clicks_and_never_go_back() {
    use Stage::*;
    // The owner's clicks.
    assert_eq!(status(New).apply(&Event::AskMockup, 5).unwrap().status, MockupAsked);
    assert_eq!(status(MockupReady).apply(&Event::AskMockup, 5).unwrap().status, MockupAsked, "a new mockup may be asked");
    for from in [New, MockupAsked, MockupReady] {
        assert_eq!(status(from).apply(&Event::AskQueue, 5).unwrap().status, QueueAsked, "{from:?}");
    }
    for from in [MockupAsked, QueueAsked, SentToQueue] {
        assert!(status(from).apply(&Event::AskMockup, 5).is_err(), "no second mockup request from {from:?}");
    }
    for from in [QueueAsked, SentToQueue] {
        assert!(status(from).apply(&Event::AskQueue, 5).is_err(), "no second queue request from {from:?}");
    }
    // Claude's answers.
    let ready = status(MockupAsked).apply(&Event::MockupReady { html_only: true }, 6).unwrap();
    assert_eq!((ready.status, ready.html_only, ready.updated_ms), (MockupReady, true, 6));
    assert_eq!(ready.label(), "mockup ready (HTML only)");
    for from in [New, QueueAsked, SentToQueue] {
        assert!(status(from).apply(&Event::MockupReady { html_only: false }, 6).is_err(), "mockup_ready never moves {from:?}");
    }
    let queued = status(QueueAsked).apply(&Event::Queued { task_id: "T-123".into() }, 7).unwrap();
    assert_eq!((queued.status, queued.task_id.as_deref()), (SentToQueue, Some("T-123")));
    assert_eq!(queued.label(), "sent to queue (T-123)");
    for from in [New, MockupAsked, MockupReady, SentToQueue] {
        assert!(status(from).apply(&Event::Queued { task_id: "T-9".into() }, 7).is_err(), "queued needs the owner's click first ({from:?})");
    }
    assert_eq!(status(New).label(), "new");
    assert_eq!(status(MockupAsked).label(), "mockup asked");
    assert_eq!(status(QueueAsked).label(), "queue asked");
}

#[test]
fn status_json_uses_the_plan_words_the_skill_reads() {
    let words: Vec<String> = [Stage::New, Stage::MockupAsked, Stage::MockupReady, Stage::QueueAsked, Stage::SentToQueue]
        .into_iter()
        .map(|s| serde_json::to_value(status(s)).unwrap()["status"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(words, ["new", "mockup asked", "mockup ready", "queue asked", "sent to queue"]);
    let back: IdeaStatus = serde_json::from_str(r#"{"v":1,"status":"sent to queue","task_id":"T-7","updated_ms":3}"#).unwrap();
    assert_eq!((back.status, back.task_id.as_deref(), back.html_only), (Stage::SentToQueue, Some("T-7"), false));
}

#[test]
fn update_status_saves_the_new_status_and_returns_the_old_one_for_a_rollback() {
    let scratch = Scratch::new("helper-idea-update");
    let root = ideas_root(&scratch);
    let saved = save_idea(&root, 1_796_965_020_123, &NewIdea { text: "x", element: None, box_points: None, context_png: None }).unwrap();
    let change = update_status(&root, &saved.id, &Event::AskQueue, 9).unwrap();
    assert_eq!((change.old.status, change.new.status), (Stage::New, Stage::QueueAsked));
    assert_eq!(load_status(&saved.dir).unwrap().status, Stage::QueueAsked);
    assert!(matches!(update_status(&root, &saved.id, &Event::AskQueue, 10), Err(IdeaError::Refused { .. })));
    write_status(&change.dir, &change.old).unwrap();
    assert_eq!(load_status(&saved.dir).unwrap().status, Stage::New, "rolled back");
    assert!(matches!(update_status(&root, r"..\..\x", &Event::AskQueue, 1), Err(IdeaError::BadId(_))));
    assert!(matches!(update_status(&root, "20261211T045700999Z", &Event::AskQueue, 1), Err(IdeaError::Missing(_))));
    assert!(!root.join("20261211T045700999Z").exists(), "a missing idea folder is never created");
}
