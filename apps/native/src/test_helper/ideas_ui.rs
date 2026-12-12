//! The "UI ideas" tab (plan 3.7, S6): the owner writes a UI idea, optionally points at an
//! element ("Point at it", 3.4) or drags a box (one picture of the window, cropped to the box),
//! and saves it. The list shows every idea newest first with a 160 px thumbnail, its status and
//! its first line. The selected idea has "Create HTML/PNG mockup" and "Send to queue"; the
//! second one asks for a confirm click first ("This adds a proposal to the work queue."). The app
//! never runs `ravenseat`: it writes a `queue_request` and Claude's skill adds the proposal.
//!
//! Drawing only, on the egui thread. Files, pictures and thumbnails are the worker's
//! (`ideas_io.rs`); at most [`THUMB_CACHE_CAP`] thumbnail textures are kept.
//!
//! The box shares the box tool with "Record a bug": taking it puts the other away. The box's
//! picture is asked for in a pass that draws no part of the helper (as Record does), so the
//! panel is never in it.

use super::box_tool::BoxTool;
use super::ideas_io::{ContextPicture, IdeaCmd, IdeaNews};
use super::ideas_zoom::{ZOOM_PREFIX, Zoom};
use super::picker;
use super::recorder::{Deliver, Recorder, Shot};
use super::tools::Tools;
use super::worker::{ToWorker, WorkerHandle};
use crate::theme::Palette;
use dawsu_test_helper::ideas::store::{IdeaSummary, Stage, THUMB_SIZE};
use dawsu_test_helper::protocol::{Element, Rect as WireRect};
use eframe::egui::{self, ColorImage, RichText, TextureHandle, vec2};
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

pub(crate) const IDEAS_TAB: &str = "UI ideas";
pub(crate) const IDEA_TEXT_LABEL: &str = "Idea text";
pub(crate) const IDEA_BOX_LABEL: &str = "Drag a box";
pub(crate) const CLEAR_CONTEXT_LABEL: &str = "Clear context";
pub(crate) const SAVE_IDEA_LABEL: &str = "Save idea";
pub(crate) const MOCKUP_LABEL: &str = "Create HTML/PNG mockup";
pub(crate) const QUEUE_LABEL: &str = "Send to queue";
pub(crate) const QUEUE_CONFIRM: &str = "This adds a proposal to the work queue.";
pub(crate) const QUEUE_YES_LABEL: &str = "Yes, add it";
pub(crate) const QUEUE_NO_LABEL: &str = "Not now";
pub(crate) const NO_IDEAS: &str = "No ideas yet. Write one above and press Save idea.";
pub(crate) const BOX_HINT: &str = "Drag a box over the part you mean. Esc cancels.";
/// Most thumbnail textures kept (plan 3.7).
pub(crate) const THUMB_CACHE_CAP: usize = 24;

/// The box for an idea, from "Drag a box" to its picture.
#[derive(Default)]
pub(crate) enum BoxShot {
    #[default]
    Off,
    /// The box tool is out for an idea.
    Boxing,
    /// The box is done: the next pass draws no helper and asks for the picture.
    Due(egui::Rect),
    /// The picture is on its way.
    Waiting { box_points: egui::Rect, shots: Receiver<Shot> },
}

/// The tab's state. Lives in the panel; only the egui thread touches it.
#[derive(Default)]
pub(crate) struct IdeasView {
    pub(crate) draft: String,
    /// The element pointed at for the next idea.
    pub(crate) element: Option<Element>,
    pub(crate) shot: BoxShot,
    /// The box picture for the next idea.
    pub(crate) picture: Option<ContextPicture>,
    pub(crate) list: Vec<IdeaSummary>,
    pub(crate) error: Option<String>,
    pub(crate) selected: Option<String>,
    /// The idea whose "Send to queue" waits for the confirm click.
    pub(crate) confirm_queue: Option<String>,
    /// Scroll the selected idea's buttons into view once (a new selection).
    reveal: bool,
    /// Ideas with a request on its way: their buttons wait for the next list.
    busy: HashSet<String>,
    pub(crate) saving: bool,
    pub(crate) thumbs: ThumbCache,
    /// Decoded thumbnails that wait for a pass to become textures.
    arrived: Vec<(String, Arc<ColorImage>)>,
    /// The picture shown bigger (a thumbnail click).
    pub(crate) zoom: Zoom,
}

impl IdeasView {
    /// Takes the worker's news (a `Note` goes to the chat instead, in `Panel::apply`).
    pub(crate) fn apply(&mut self, news: IdeaNews) {
        match news {
            IdeaNews::List(Ok(list)) => {
                if self.selected.as_ref().is_some_and(|id| !list.iter().any(|i| &i.id == id)) {
                    self.selected = None;
                }
                self.list = list;
                self.busy.clear();
            }
            IdeaNews::List(Err(e)) | IdeaNews::Context(Err(e)) => self.error = Some(e),
            IdeaNews::Saved(Ok(id)) => {
                self.saving = false;
                self.draft.clear();
                self.element = None;
                self.picture = None;
                self.error = None;
                self.selected = Some(id);
                self.reveal = true;
            }
            IdeaNews::Saved(Err(e)) => {
                self.saving = false;
                self.error = Some(e);
            }
            IdeaNews::Context(Ok(picture)) => self.picture = Some(picture),
            IdeaNews::Thumb { key, image: Some(image) } => self.arrived.push((key, image)),
            IdeaNews::Picture { key, image } => self.zoom.arrived(&key, image),
            // Not asked again: the key stays in the cache's asked set.
            IdeaNews::Thumb { image: None, .. } | IdeaNews::Note(_) => {}
        }
    }

    /// "Drag a box": puts "Record a bug"'s box and "Point at it" away and takes the box tool.
    fn begin_box(&mut self, tools: &mut Tools, rec: &mut Recorder) {
        rec.cancel(&mut tools.boxes);
        tools.pick_armed = false;
        tools.boxes.arm();
        self.shot = BoxShot::Boxing;
    }

    /// Puts the idea's box tool away ("Record a bug" takes it, or a second click).
    pub(crate) fn cancel_box(&mut self, boxes: &mut BoxTool) {
        if matches!(self.shot, BoxShot::Boxing) {
            self.shot = BoxShot::Off;
            *boxes = BoxTool::Off;
        }
    }

    /// Keeps in step with the box tool: a finished box is taken for its picture; Esc or "Point
    /// at it" put the box away.
    pub(crate) fn sync(&mut self, boxes: &mut BoxTool) {
        if !matches!(self.shot, BoxShot::Boxing) {
            return;
        }
        match *boxes {
            BoxTool::Done(rect) => {
                *boxes = BoxTool::Off;
                self.shot = BoxShot::Due(rect);
            }
            BoxTool::Off => self.shot = BoxShot::Off,
            BoxTool::Armed | BoxTool::Dragging { .. } => {}
        }
    }

    /// True in the pass that must draw no helper and ask for the box's picture.
    pub(crate) fn shot_due(&self) -> bool {
        matches!(self.shot, BoxShot::Due(_))
    }

    /// Asks for one picture of the window (call in a pass that draws no helper).
    pub(crate) fn take_shot(&mut self, ctx: &egui::Context, rec: &mut Recorder) {
        let BoxShot::Due(box_points) = self.shot else { return };
        let (tx, shots) = sync_channel(1);
        rec.source.request(ctx, Deliver::single(tx, ctx.pixels_per_point()));
        self.shot = BoxShot::Waiting { box_points, shots };
        ctx.request_repaint();
    }

    /// Hands an arrived picture to the worker to crop; asks for frames until it comes.
    pub(crate) fn poll_shot(&mut self, ctx: &egui::Context, worker: Option<&WorkerHandle>) {
        let BoxShot::Waiting { box_points, shots } = &self.shot else { return };
        match shots.try_recv() {
            Ok(shot) => {
                let box_points = wire(*box_points);
                send(worker, IdeaCmd::Shot { image: shot.image, pixels_per_point: shot.pixels_per_point, box_points });
                self.shot = BoxShot::Off;
            }
            // The callback runs a few frames after the request; an idle app would not draw them.
            Err(TryRecvError::Empty) => ctx.request_repaint(),
            Err(TryRecvError::Disconnected) => {
                self.shot = BoxShot::Off;
                self.error = Some("The picture of the box did not come. Drag the box again.".into());
            }
        }
    }

    fn save(&mut self, worker: Option<&WorkerHandle>) {
        let text = self.draft.trim().to_owned();
        if text.is_empty() || worker.is_none() {
            return;
        }
        self.saving = true;
        self.error = None;
        let picture = self.picture.clone();
        let box_points = picture.as_ref().map(|p| p.box_points);
        send(worker, IdeaCmd::Save { text, element: self.element.clone(), box_points, context_png: picture.map(|p| p.png) });
    }

    fn context_text(&self) -> (String, bool) {
        match (&self.shot, &self.element, &self.picture) {
            (BoxShot::Boxing, ..) => (BOX_HINT.into(), true),
            (BoxShot::Due(_) | BoxShot::Waiting { .. }, ..) => ("Taking the picture of the box...".into(), true),
            (_, Some(e), Some(p)) => (format!("Pointing at: {} + box {}x{} px", picker::describe(e), p.size[0], p.size[1]), false),
            (_, Some(e), None) => (format!("Pointing at: {}", picker::describe(e)), false),
            (_, None, Some(p)) => (format!("Box picture: {}x{} pixels", p.size[0], p.size[1]), false),
            (_, None, None) => ("Optional: Point at it, or drag a box, to show where.".into(), false),
        }
    }
}

fn wire(rect: egui::Rect) -> WireRect {
    WireRect { min: [rect.min.x, rect.min.y], max: [rect.max.x, rect.max.y] }
}

fn send(worker: Option<&WorkerHandle>, cmd: IdeaCmd) {
    if let Some(worker) = worker {
        worker.send(ToWorker::Idea(cmd));
    }
}

/// Thumbnail textures, least recently drawn first; at most [`THUMB_CACHE_CAP`].
#[derive(Default)]
pub(crate) struct ThumbCache {
    entries: VecDeque<(String, TextureHandle)>,
    /// Keys asked from the worker and not here yet (or not readable: never asked again).
    asked: HashSet<String>,
}

impl ThumbCache {
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// The texture of `key`, now the most recently drawn.
    pub(crate) fn get(&mut self, key: &str) -> Option<TextureHandle> {
        let i = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(i)?;
        let texture = entry.1.clone();
        self.entries.push_back(entry);
        Some(texture)
    }

    /// True once for a key that is neither here nor asked for: the caller asks the worker.
    pub(crate) fn want(&mut self, key: &str) -> bool {
        !self.entries.iter().any(|(k, _)| k == key) && self.asked.insert(key.to_owned())
    }

    /// Makes `image` the texture of `key`; drops the least recently drawn above the cap.
    pub(crate) fn insert(&mut self, ctx: &egui::Context, key: String, image: Arc<ColorImage>) {
        self.asked.remove(&key);
        self.entries.retain(|(k, _)| *k != key);
        let image = Arc::try_unwrap(image).unwrap_or_else(|shared| (*shared).clone());
        let texture = ctx.load_texture(format!("dawsu-test-helper-idea-{key}"), image, egui::TextureOptions::LINEAR);
        self.entries.push_back((key, texture));
        while self.entries.len() > THUMB_CACHE_CAP {
            self.entries.pop_front();
        }
    }
}

/// Draws the tab inside the panel's fixed-height scroll area.
pub(crate) fn show(
    ui: &mut egui::Ui,
    view: &mut IdeasView,
    worker: Option<&WorkerHandle>,
    tools: &mut Tools,
    rec: &mut Recorder,
    channel_on: bool,
    palette: &Palette,
) {
    for (key, image) in std::mem::take(&mut view.arrived) {
        view.thumbs.insert(ui.ctx(), key, image);
    }
    editor(ui, view, worker, tools, rec, channel_on, palette);
    ui.separator();
    if view.list.is_empty() {
        ui.label(RichText::new(NO_IDEAS).color(palette.muted));
        return;
    }
    let IdeasView { list, thumbs, selected, confirm_queue, busy, reveal, zoom, .. } = view;
    for idea in list.iter() {
        let (picked, zoom_in) = row(ui, idea, thumbs, selected, confirm_queue, worker, palette);
        *reveal |= picked;
        if let (true, Some(source)) = (zoom_in, &idea.thumb) {
            zoom.open(idea.id.clone(), title(idea).to_owned());
            send(worker, IdeaCmd::Picture { key: idea.id.clone(), path: source.path.clone() });
        }
        if selected.as_deref() == Some(idea.id.as_str()) {
            let asking = confirm_queue.is_some();
            let rect = ui.scope(|ui| actions(ui, idea, confirm_queue, busy, worker, channel_on, palette)).response.rect;
            if std::mem::take(reveal) {
                ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
            }
            // The confirm is taller than the buttons: show all of it on the next pass.
            *reveal |= confirm_queue.is_some() != asking;
        }
        ui.add_space(4.0);
    }
}

fn editor(ui: &mut egui::Ui, view: &mut IdeasView, worker: Option<&WorkerHandle>, tools: &mut Tools, rec: &mut Recorder, channel_on: bool, palette: &Palette) {
    let edit =
        ui.add(egui::TextEdit::multiline(&mut view.draft).desired_rows(2).desired_width(f32::INFINITY).hint_text("What should look or work differently?"));
    ui.ctx().accesskit_node_builder(edit.id, |b| b.set_label(IDEA_TEXT_LABEL));
    ui.horizontal(|ui| {
        let boxing = matches!(view.shot, BoxShot::Boxing);
        if ui.add_enabled(channel_on, egui::Button::new(IDEA_BOX_LABEL).selected(boxing)).clicked() {
            if boxing {
                view.cancel_box(&mut tools.boxes);
            } else {
                view.begin_box(tools, rec);
            }
        }
        if ui.add_enabled(view.element.is_some() || view.picture.is_some(), egui::Button::new(CLEAR_CONTEXT_LABEL)).clicked() {
            view.element = None;
            view.picture = None;
        }
        let shooting = matches!(view.shot, BoxShot::Due(_) | BoxShot::Waiting { .. });
        let can_save = channel_on && !view.saving && !shooting && !view.draft.trim().is_empty();
        if ui.add_enabled(can_save, egui::Button::new(SAVE_IDEA_LABEL)).clicked() {
            view.save(worker);
        }
    });
    let (text, active) = view.context_text();
    ui.add(egui::Label::new(RichText::new(text).small().color(if active { palette.focus } else { palette.muted })).truncate());
    if let Some(e) = &view.error {
        ui.add(egui::Label::new(RichText::new(e).color(palette.warning)).wrap());
    }
}

fn title(idea: &IdeaSummary) -> &str {
    if idea.first_line.is_empty() { "(no text)" } else { idea.first_line.as_str() }
}

/// One idea: thumbnail (click shows it bigger), first line (click selects) and status.
/// Returns (the line was clicked, the thumbnail was clicked).
fn row(
    ui: &mut egui::Ui,
    idea: &IdeaSummary,
    thumbs: &mut ThumbCache,
    selected: &mut Option<String>,
    confirm: &mut Option<String>,
    worker: Option<&WorkerHandle>,
    palette: &Palette,
) -> (bool, bool) {
    let mut clicked = false;
    let mut zoom = false;
    ui.horizontal(|ui| {
        let sense = if idea.thumb.is_some() { egui::Sense::click() } else { egui::Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(vec2(THUMB_SIZE[0] as f32, THUMB_SIZE[1] as f32), sense);
        if idea.thumb.is_some() {
            let label = format!("{ZOOM_PREFIX}{}", title(idea));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            zoom = response.on_hover_cursor(egui::CursorIcon::ZoomIn).on_hover_text("Show the picture bigger").clicked();
        }
        ui.painter().rect_filled(rect, 4.0, palette.control);
        // Rows out of view touch no texture: the cache keeps the rows drawn last.
        match &idea.thumb {
            _ if !ui.is_rect_visible(rect) => {}
            Some(source) => {
                let key = source.key(&idea.id);
                if let Some(texture) = thumbs.get(&key) {
                    let size = texture.size_vec2();
                    let scale = (rect.width() / size.x).min(rect.height() / size.y).min(1.0);
                    let at = egui::Rect::from_center_size(rect.center(), size * scale);
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(texture.id(), at, uv, egui::Color32::WHITE);
                } else if worker.is_some() && thumbs.want(&key) {
                    send(worker, IdeaCmd::Thumb { key, path: source.path.clone() });
                }
            }
            None => {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "no picture", egui::FontId::proportional(11.0), palette.muted);
            }
        }
        ui.vertical(|ui| {
            let is_selected = selected.as_deref() == Some(idea.id.as_str());
            if ui.add(egui::Button::selectable(is_selected, title(idea)).truncate()).clicked() {
                *selected = Some(idea.id.clone());
                *confirm = None;
                clicked = true;
            }
            ui.label(RichText::new(idea.status.label()).small().color(palette.muted));
        });
    });
    (clicked, zoom)
}

/// The selected idea's buttons. "Send to queue" asks for a confirm click first.
fn actions(
    ui: &mut egui::Ui,
    idea: &IdeaSummary,
    confirm: &mut Option<String>,
    busy: &mut HashSet<String>,
    worker: Option<&WorkerHandle>,
    channel_on: bool,
    palette: &Palette,
) {
    let free = channel_on && !busy.contains(&idea.id);
    let can_mockup = free && matches!(idea.status.status, Stage::New | Stage::MockupReady);
    let can_queue = free && matches!(idea.status.status, Stage::New | Stage::MockupAsked | Stage::MockupReady);
    if confirm.as_deref() == Some(idea.id.as_str()) {
        ui.label(RichText::new(QUEUE_CONFIRM).color(palette.warning));
        ui.horizontal(|ui| {
            if ui.add_enabled(can_queue, egui::Button::new(QUEUE_YES_LABEL)).clicked() {
                busy.insert(idea.id.clone());
                send(worker, IdeaCmd::AskQueue(idea.id.clone()));
                *confirm = None;
            }
            if ui.button(QUEUE_NO_LABEL).clicked() {
                *confirm = None;
            }
        });
        return;
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(can_mockup, egui::Button::new(MOCKUP_LABEL)).clicked() {
            busy.insert(idea.id.clone());
            send(worker, IdeaCmd::AskMockup(idea.id.clone()));
        }
        if ui.add_enabled(can_queue, egui::Button::new(QUEUE_LABEL)).clicked() {
            *confirm = Some(idea.id.clone());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Arc<ColorImage> {
        Arc::new(ColorImage::filled([16, 9], egui::Color32::from_rgb(9, 9, 9)))
    }

    #[test]
    fn the_thumbnail_cache_keeps_the_24_most_recently_drawn() {
        let ctx = egui::Context::default();
        let mut cache = ThumbCache::default();
        for i in 0..30 {
            assert!(cache.want(&format!("k{i}")), "k{i} is asked once");
            assert!(!cache.want(&format!("k{i}")), "and not twice while it is on its way");
            cache.insert(&ctx, format!("k{i}"), picture());
            assert!(cache.len() <= THUMB_CACHE_CAP);
        }
        assert_eq!(cache.len(), THUMB_CACHE_CAP);
        assert!(cache.get("k5").is_none(), "the oldest six were dropped");
        assert!(cache.get("k6").is_some());
        cache.insert(&ctx, "k30".into(), picture());
        assert!(cache.get("k6").is_some(), "k6 was drawn last, so k7 went instead");
        assert!(cache.get("k7").is_none());
        assert!(cache.want("k7"), "a dropped thumbnail is asked again when it shows");
        assert!(!cache.want("k29"), "a cached one is not");
    }
}
