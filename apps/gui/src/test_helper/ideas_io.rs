//! The worker's side of the "UI ideas" tab (plan 3.7, S6). Runs on the helper's worker thread
//! only: saving an idea, cropping and encoding the box picture, the status changes behind
//! "Create HTML/PNG mockup" and "Send to queue", Claude's `mockup_ready` and `queued`, and
//! decoding thumbnails. The idea store and its rules are in `dawsu_test_helper::ideas::store`.
//!
//! A request's status is saved *before* its outbox file is written (the listener reads
//! `status.json` when `dawsu-helper wait` wakes it) and put back when the file could not be
//! written, so the button works again. Inbound answers name an idea id only; the folder is
//! found with the containment check (`resolve_idea_dir`), and an answer never moves an idea
//! the owner did not click.

use super::ideas_zoom::ZOOM_FIT;
use dawsu_foundation::display_path;
use dawsu_test_helper::ideas::IdeaError;
use dawsu_test_helper::ideas::store::{self, Event, IdeaSummary, NewIdea, THUMB_SIZE};
use dawsu_test_helper::protocol::{Element, Message, Rect as WireRect};
use dawsu_test_helper::recording::{crop_rgba, encode_png, pixel_box};
use dawsu_test_helper::utc_now_ms;
use eframe::egui::ColorImage;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// From the ideas tab to the worker.
pub(crate) enum IdeaCmd {
    /// Read the list again.
    List,
    /// "Save idea".
    Save { text: String, element: Option<Element>, box_points: Option<WireRect>, context_png: Option<Vec<u8>> },
    /// The window's picture for a dragged box: crop it to the box and encode it.
    Shot { image: Arc<ColorImage>, pixels_per_point: f32, box_points: WireRect },
    /// "Create HTML/PNG mockup".
    AskMockup(String),
    /// "Send to queue", confirmed.
    AskQueue(String),
    /// Decode a thumbnail (`path` comes from this worker's own list).
    Thumb { key: String, path: PathBuf },
    /// Decode an idea's picture for the bigger view (`key` is the idea id).
    Picture { key: String, path: PathBuf },
}

/// The box picture, ready to be saved with the idea.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ContextPicture {
    pub(crate) png: Vec<u8>,
    pub(crate) size: [u32; 2],
    pub(crate) box_points: WireRect,
}

/// From the worker to the ideas tab.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum IdeaNews {
    List(Result<Vec<IdeaSummary>, String>),
    /// The new idea's id, or why it was not saved.
    Saved(Result<String, String>),
    Context(Result<ContextPicture, String>),
    /// A decoded thumbnail; `None`: it could not be read (it is not asked for again).
    Thumb {
        key: String,
        image: Option<Arc<ColorImage>>,
    },
    /// The picture for the bigger view; `None`: it could not be read.
    Picture {
        key: String,
        image: Option<Arc<ColorImage>>,
    },
    /// One line for the chat (not saved).
    Note(String),
}

/// Does `cmd` for the ideas folder `ideas`. `send` writes one message to the outbox and is
/// true when it was written.
pub(crate) fn handle(ideas: &Path, cmd: IdeaCmd, send: &mut dyn FnMut(Message) -> bool) -> Vec<IdeaNews> {
    match cmd {
        IdeaCmd::List => vec![list(ideas)],
        IdeaCmd::Save { text, element, box_points, context_png } => {
            let new = NewIdea { text: &text, element, box_points, context_png };
            match store::save_idea(ideas, utc_now_ms(), &new) {
                Ok(saved) => vec![IdeaNews::Saved(Ok(saved.id)), list(ideas)],
                Err(e) => vec![IdeaNews::Saved(Err(format!("The idea could not be saved: {e}")))],
            }
        }
        IdeaCmd::Shot { image, pixels_per_point, box_points } => vec![IdeaNews::Context(crop(&image, pixels_per_point, box_points))],
        IdeaCmd::AskMockup(id) => ask(ideas, &id, Event::AskMockup, send),
        IdeaCmd::AskQueue(id) => ask(ideas, &id, Event::AskQueue, send),
        IdeaCmd::Thumb { key, path } => vec![IdeaNews::Thumb { key, image: decode(&path, THUMB_SIZE) }],
        IdeaCmd::Picture { key, path } => vec![IdeaNews::Picture { key, image: decode(&path, ZOOM_FIT) }],
    }
}

/// The PNG at `path` scaled down to fit `fit`, or `None` when it cannot be read.
fn decode(path: &Path, fit: [u32; 2]) -> Option<Arc<ColorImage>> {
    store::thumbnail(path, fit).ok().map(|([w, h], rgba)| Arc::new(ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba)))
}

/// Claude's `mockup_ready` or `queued` (from any app session: the status is on disk). Other
/// kinds give nothing.
pub(crate) fn inbound(ideas: &Path, message: &Message) -> Vec<IdeaNews> {
    let (id, event) = match message {
        Message::MockupReady { idea_id, html_only } => (idea_id, Event::MockupReady { html_only: *html_only }),
        Message::Queued { idea_id, task_id } => (idea_id, Event::Queued { task_id: task_id.clone() }),
        _ => return Vec::new(),
    };
    match store::update_status(ideas, id, &event, utc_now_ms()) {
        Ok(change) => vec![IdeaNews::Note(format!("Idea {id}: {}.", change.new.label())), list(ideas)],
        // A mockup that comes after "Send to queue": the status stays (the listener acts on
        // "queue asked"), and the new picture shows in the list.
        Err(IdeaError::Refused { .. }) if matches!(event, Event::MockupReady { .. }) => {
            vec![IdeaNews::Note(format!("Idea {id}: the mockup is ready.")), list(ideas)]
        }
        Err(e) => vec![IdeaNews::Note(format!("Claude named idea {id}, but it was not used: {e}"))],
    }
}

fn list(ideas: &Path) -> IdeaNews {
    IdeaNews::List(store::list_ideas(ideas).map_err(|e| format!("The ideas could not be read: {e}")))
}

/// Saves the status `event` gives, then writes the request; puts the status back when the
/// request was not written.
fn ask(ideas: &Path, id: &str, event: Event, send: &mut dyn FnMut(Message) -> bool) -> Vec<IdeaNews> {
    let change = match store::update_status(ideas, id, &event, utc_now_ms()) {
        Ok(change) => change,
        Err(e) => return vec![IdeaNews::Note(format!("Idea {id}: {e}")), list(ideas)],
    };
    let (idea_id, dir) = (id.to_owned(), display_path(&change.dir));
    let message = match event {
        Event::AskQueue => Message::QueueRequest { idea_id, dir },
        _ => Message::MockupRequest { idea_id, dir },
    };
    if send(message) {
        return vec![list(ideas)];
    }
    let undo = match store::write_status(&change.dir, &change.old) {
        Ok(()) => String::new(),
        Err(e) => format!(" Its status could not be put back: {e}"),
    };
    vec![IdeaNews::Note(format!("The request for idea {id} was not sent.{undo}")), list(ideas)]
}

/// The box of a window picture as PNG.
fn crop(image: &ColorImage, pixels_per_point: f32, box_points: WireRect) -> Result<ContextPicture, String> {
    let size = image.size.map(|v| u32::try_from(v).unwrap_or(0));
    let area = pixel_box(box_points, pixels_per_point, size).ok_or("The box is outside the window picture.")?;
    let rgba = crop_rgba(image.as_raw(), size, area).ok_or("The window picture has the wrong size.")?;
    let png = encode_png(&rgba, area.width, area.height).map_err(|e| format!("The box picture could not be made: {e}"))?;
    Ok(ContextPicture { png, size: [area.width, area.height], box_points })
}

#[cfg(test)]
mod tests {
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
    fn a_request_that_is_not_written_puts_the_status_back() {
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
    }

    #[test]
    fn a_late_mockup_keeps_queue_asked_and_unknown_ids_change_nothing() {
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
        let news = handle(
            Path::new("unused"),
            IdeaCmd::Shot { image, pixels_per_point: 1.25, box_points: WireRect { min: [8.0, 8.0], max: [48.0, 32.0] } },
            &mut |_| true,
        );
        let IdeaNews::Context(Ok(picture)) = &news[0] else { panic!("{news:?}") };
        assert_eq!(picture.size, [50, 30]);
        let decoded = image::load_from_memory(&picture.png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (50, 30));
    }
}
