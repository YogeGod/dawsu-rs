use super::*;
use dawsu_test_helper::ideas::store::{Stage, load_status};
use dawsu_test_support::Scratch;
use eframe::egui::Color32;

fn saved(ideas: &Path) -> String {
    let news = handle(ideas, IdeaCmd::Save { text: "Bigger play button".into(), element: None, box_points: None, context_png: None }, &mut |_| true);
    match &news[0] {
        IdeaNews::Saved(Ok(id)) => id.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_idea_keeps_its_true_status_when_a_request_fails_or_an_answer_is_late() {
    let scratch = Scratch::new("helper-ideas-io-rollback");
    let ideas = scratch.path("ideas");
    let id = saved(&ideas);
    let mut sent = Vec::new();
    let news = handle(&ideas, IdeaCmd::AskQueue(id.clone()), &mut |m| {
        sent.push(m);
        false
    });
    assert_eq!(sent.len(), 1);
    assert!(news.iter().any(|n| matches!(n, IdeaNews::Note(t) if t.contains("was not sent"))), "{news:?}");
    assert_eq!(load_status(&ideas.join(&id)).unwrap().status, Stage::New, "the status is put back");
    // A request that is written stays asked, and a second click sends nothing.
    handle(&ideas, IdeaCmd::AskMockup(id.clone()), &mut |_| true);
    let mut again = 0;
    handle(&ideas, IdeaCmd::AskMockup(id.clone()), &mut |_| {
        again += 1;
        true
    });
    assert_eq!(again, 0, "a second mockup request is never written");
    assert_eq!(load_status(&ideas.join(&id)).unwrap().status, Stage::MockupAsked);

    // A late mockup and an answer for an idea that does not exist.
    let scratch = Scratch::new("helper-ideas-io-inbound");
    let ideas = scratch.path("ideas");
    let id = saved(&ideas);
    handle(&ideas, IdeaCmd::AskQueue(id.clone()), &mut |_| true);
    let news = inbound(&ideas, &Message::MockupReady { idea_id: id.clone(), html_only: false });
    assert!(news.iter().any(|n| matches!(n, IdeaNews::List(_))), "the list is read again for the new picture");
    assert_eq!(load_status(&ideas.join(&id)).unwrap().status, Stage::QueueAsked, "the listener's gate stays");
    let news = inbound(&ideas, &Message::Queued { idea_id: "20261211T045700999Z".into(), task_id: "T-1".into() });
    assert!(matches!(&news[..], [IdeaNews::Note(t)] if t.contains("not used")), "{news:?}");
    assert!(!ideas.join("20261211T045700999Z").exists());
    let news = inbound(&ideas, &Message::Queued { idea_id: id.clone(), task_id: "T-42".into() });
    assert!(news.iter().any(|n| matches!(n, IdeaNews::Note(t) if t.contains("sent to queue (T-42)"))), "{news:?}");
}

#[test]
fn the_box_picture_is_cropped_to_the_box_in_pixels() {
    let image = Arc::new(ColorImage::filled([400, 300], Color32::from_rgb(1, 2, 3)));
    let news =
        handle(Path::new("unused"), IdeaCmd::Shot { image, pixels_per_point: 1.25, box_points: WireRect { min: [8.0, 8.0], max: [48.0, 32.0] } }, &mut |_| {
            true
        });
    let IdeaNews::Context(Ok(picture)) = &news[0] else { panic!("{news:?}") };
    assert_eq!(picture.size, [50, 30]);
    let decoded = image::load_from_memory(&picture.png).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (50, 30));
}
