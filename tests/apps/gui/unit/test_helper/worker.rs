use super::*;
use dawsu_test_helper::checklist::{Item, Mark};
use dawsu_test_support::Scratch;

fn line(author: Author, text: &str) -> ChatLine {
    ChatLine { author, text: text.into(), earlier: false }
}

#[test]
fn chat_history_keeps_the_last_200_lines_and_skips_broken_ones() {
    let scratch = Scratch::new("helper-history");
    let root = scratch.path("test-helper");
    std::fs::create_dir_all(&root).unwrap();
    let mut history = History::load(root.join("chat.jsonl"));
    for i in 0..205 {
        history.push(line(if i % 2 == 0 { Author::You } else { Author::Claude }, &format!("line {i}")));
    }
    let saved = saved_history(&root);
    assert_eq!(saved.len(), HISTORY_KEEP);
    assert_eq!(saved[0].text, "line 5");
    assert_eq!(saved[HISTORY_KEEP - 1].text, "line 204");
    let mut text = std::fs::read_to_string(root.join("chat.jsonl")).unwrap();
    text.push_str("not json\n");
    std::fs::write(root.join("chat.jsonl"), text).unwrap();
    assert_eq!(saved_history(&root).len(), HISTORY_KEEP);
    history.clear();
    assert!(saved_history(&root).is_empty());

    // A line on disk keeps whether it was an earlier reply.
    let json = serde_json::to_string(&line(Author::You, "hi")).unwrap();
    assert_eq!(json, r#"{"author":"you","text":"hi"}"#);
    let earlier = ChatLine { author: Author::Claude, text: "old".into(), earlier: true };
    let back: ChatLine = serde_json::from_str(&serde_json::to_string(&earlier).unwrap()).unwrap();
    assert_eq!(back, earlier);
}

/// Runs a worker to its end on this thread, with `queue` and then `Stop` waiting for it.
/// `stopping`: the stop flag is set before it starts. Returns what it told the panel.
fn run_worker(root: PathBuf, stopping: bool, queue: Vec<ToWorker>) -> Vec<FromWorker> {
    let (to_worker, rx) = mpsc::channel();
    let (tx, news) = mpsc::channel();
    for message in queue.into_iter().chain([ToWorker::Stop]) {
        to_worker.send(message).unwrap();
    }
    Worker { root, ctx: egui::Context::default(), rx, tx, stop: Arc::new(AtomicBool::new(stopping)) }.run();
    news.try_iter().collect()
}

fn passed(item: &Item) -> ToWorker {
    ToWorker::Tick(Change { item: item.clone(), mark: Some(Mark::Passed), note: String::new(), now: "b1".into(), new_mark: true })
}

#[test]
fn ticks_and_places_are_saved_at_closing_and_a_broken_file_does_no_harm() {
    let scratch = Scratch::new("helper-last-tick");
    let root = scratch.path("test-helper");
    let step = Item::step("Editor", "Play the map", "b1");
    let place = Layout::new(Some(egui::pos2(120.5, 40.0)), true);
    assert_eq!(layout::load(&root), None, "no file yet");
    run_worker(root.clone(), true, vec![passed(&step), ToWorker::SaveLayout(place)]);
    assert_eq!(layout::load(&root), Some(place));
    assert_eq!(layout::load(&root).unwrap().mascot_at(), Some(egui::pos2(120.5, 40.0)));
    assert_eq!(Ticks::load(&HelperDirs::new(&root).ticks()).mark(&step, "b1"), Some(Mark::Passed), "the tick is saved too");
    std::fs::write(root.join(layout::FILE), b"{\"mascot\":[1.0,").unwrap();
    assert_eq!(layout::load(&root), None, "a broken file is ignored");
    std::fs::write(root.join(layout::FILE), b"{\"open\":true}").unwrap();
    assert_eq!(layout::load(&root), Some(Layout { mascot: None, open: true }), "a missing mascot is the corner");

    let scratch = Scratch::new("helper-broken-ticks");
    let root = scratch.path("test-helper");
    let dirs = HelperDirs::new(&root);
    dirs.ensure().unwrap();
    let typo = r#"{"v":1,"ticks":[{"build":"b1","hash":"0123456789abcdef","state":"pased"}]}"#;
    std::fs::write(dirs.ticks(), typo).unwrap();
    let news = run_worker(root, false, vec![passed(&Item::step("Editor", "Play the map", "b1"))]);
    assert_eq!(std::fs::read_to_string(dirs.ticks()).unwrap(), typo, "the file stays as it was");
    assert!(news.iter().any(|n| matches!(n, FromWorker::Notice(text) if text.starts_with("The tick could not be saved: "))), "{news:?}");
}
