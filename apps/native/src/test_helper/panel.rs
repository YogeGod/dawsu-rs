//! The helper's mascot and chat panel (plan S2). Both are `Order::Tooltip` areas drawn at the
//! end of the app's ROOT pass (`end_frame`), so they sit above the app's windows and modals (S0) and the app's
//! `layer_id_at(..) == Background` guards see them. Popups opened from the panel use
//! `Order::Debug`: egui puts menus and combo boxes at `Order::Foreground`, under the panel.

use super::bubble::{self, Bubble};
#[cfg(feature = "test-helper")]
use super::checklist_ui::{self, ChecklistView, Tab};
use super::floral;
#[cfg(feature = "test-helper")]
use super::ideas_io::IdeaNews;
#[cfg(feature = "test-helper")]
use super::ideas_ui::{self, IdeasView};
#[cfg(feature = "test-helper")]
use super::ideas_zoom;
use super::intro::Intro;
#[cfg(feature = "test-helper")]
use super::layout::Layout;
use super::mascot;
#[cfg(feature = "test-helper")]
use super::picker;
use super::quips::{self, Event};
#[cfg(feature = "test-helper")]
use super::recorder::{Recorder, Stage};
#[cfg(feature = "test-helper")]
use super::recorder_ui::{self, RecAction};
use super::report_ui::ReportView;
#[cfg(feature = "test-helper")]
use super::tools::Tools;
#[cfg(feature = "test-helper")]
use super::worker::{Author, ChatLine, FromWorker, HISTORY_KEEP, ToWorker, WorkerHandle};
use crate::theme;
#[cfg(feature = "test-helper")]
use dawsu_test_helper::checklist::Mark;
#[cfg(feature = "test-helper")]
use dawsu_test_helper::protocol::Element;
use eframe::egui::{self, Align2, Order, Pos2, RichText, vec2};
#[cfg(feature = "test-helper")]
use std::collections::VecDeque;
#[cfg(not(feature = "test-helper"))]
type RecAction = std::convert::Infallible;

mod public;
#[cfg(test)]
pub(crate) use public::TURN_OFF_LABEL;

pub(crate) const MASCOT_LABEL: &str = "Test helper";
#[cfg(feature = "test-helper")]
pub(crate) const MESSAGE_LABEL: &str = "Message to Claude";
#[cfg(feature = "test-helper")]
pub(crate) const MORE_LABEL: &str = "More";
#[cfg(feature = "test-helper")]
pub(crate) const CLEAR_LABEL: &str = "Clear chat";
#[cfg(feature = "test-helper")]
pub(crate) const POINT_LABEL: &str = "Point at it";
#[cfg(feature = "test-helper")]
pub(crate) const FORGET_LABEL: &str = "Forget it";
/// The header button that folds the panel to the mascot (T9).
pub(crate) const MINIMIZE_LABEL: &str = "Minimize";
/// The line under the chat while "Point at it" waits for the click.
#[cfg(feature = "test-helper")]
pub(crate) const POINT_HINT: &str = "Click the element you mean. Esc cancels.";
/// The status line above the message box while a Claude Code session reads the messages.
#[cfg(feature = "test-helper")]
pub(crate) const LISTENING: &str = "Claude: listening";
/// The status line while no session reads them (owner decision: only that Claude Code chat answers).
#[cfg(feature = "test-helper")]
pub(crate) const NOT_LISTENING: &str = "Claude not connected: start the test helper in Claude Code (/test-helper)";
/// The note under a message sent while no session reads.
#[cfg(feature = "test-helper")]
pub(crate) const SENT_OFFLINE: &str = "Sent. Claude will see it when it connects.";
pub(crate) const PANEL_WIDTH: f32 = 320.0;
/// The page (chat, "What to test", "UI ideas") is never lower than this...
pub(crate) const CHAT_HEIGHT: f32 = 220.0;
/// ...and takes up to this when the window has room (build-3 finding 45: the list showed
/// about 2 steps; the owner's mockup has a list about 440 px tall).
pub(crate) const PAGE_MAX: f32 = 440.0;
/// The panel's height without its page, before the first frame measured it (measured: about
/// 234 points with no warning line). A close guess keeps the panel still on its first frames.
#[cfg(feature = "test-helper")]
const CHROME_GUESS: f32 = 234.0;
/// The public panel's height without its page (header and footer).
const PUBLIC_CHROME: f32 = 90.0;
/// The thinking dots stop this long after a message with no reply (Claude may not be reading).
#[cfg(feature = "test-helper")]
pub(crate) const THINK_SECS: f64 = 60.0;
const MARGIN: f32 = 12.0;

#[cfg(feature = "test-helper")]
pub(crate) const BETA_LINES_LABEL: &str = "Beta tester lines";

pub(crate) fn mascot_area_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-mascot")
}
pub(crate) fn panel_area_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-panel")
}
#[cfg(feature = "test-helper")]
pub(crate) fn more_area_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-more")
}

/// True for the helper's own areas (the pointer tools leave clicks there alone).
#[cfg(feature = "test-helper")]
pub(crate) fn is_helper_area(id: egui::Id) -> bool {
    [
        mascot_area_id(),
        panel_area_id(),
        more_area_id(),
        bubble::area_id(),
        ideas_zoom::area_id(),
        ideas_zoom::backdrop_id(),
        recorder_ui::record_area_id(),
        recorder_ui::collapsed_area_id(),
    ]
    .contains(&id)
}

/// The panel's state. Lives in the plugin; only the egui thread touches it.
#[derive(Default)]
pub(crate) struct Panel {
    /// The panel is shown; false: minimized to the mascot. Kept in `panel.json`.
    pub(crate) open: bool,
    /// Top-left of the mascot, set when the owner drags it; `None`: bottom-right corner. Kept in
    /// `panel.json`, and clamped into the window when drawn.
    pub(crate) mascot_at: Option<Pos2>,
    /// The layout `panel.json` holds (or will hold once the worker wrote it).
    #[cfg(feature = "test-helper")]
    saved: Layout,
    /// The worker read `panel.json` (or found none). Nothing is saved before, so an early click
    /// or drag never overwrites the saved place with the start values.
    #[cfg(feature = "test-helper")]
    loaded: bool,
    /// The owner is dragging the mascot (its place is saved on the drop, not on every frame).
    dragging: bool,
    #[cfg(feature = "test-helper")]
    pub(crate) draft: String,
    #[cfg(feature = "test-helper")]
    pub(crate) lines: VecDeque<ChatLine>,
    /// One line about a problem, for example "Claude is not reading".
    #[cfg(feature = "test-helper")]
    pub(crate) notice: Option<String>,
    /// Why the channel is off for this run (another window owns it).
    #[cfg(feature = "test-helper")]
    pub(crate) channel_off: Option<String>,
    /// Whether a Claude Code session reads the messages (`listener.json`); `None` until the
    /// worker's first look, shown as not connected.
    #[cfg(feature = "test-helper")]
    pub(crate) listening: Option<bool>,
    #[cfg(feature = "test-helper")]
    pub(crate) more_open: bool,
    /// What the next message points at ("Point at it").
    #[cfg(feature = "test-helper")]
    pub(crate) attached: Option<Element>,
    /// When the last reply arrived (egui time), for the 1 s bounce.
    pub(crate) bounce_from: Option<f64>,
    /// When the pointer last came onto the mascot (for the hover wiggle), and when it was last clicked (the jump).
    pub(crate) touch: mascot::Touch,
    /// Until when (egui time) the mascot asks for its own frames after the owner's last input.
    awake_until: f64,
    /// The mascot's swing while dragged (radians), eased toward the drag speed and back to 0.
    drag_lean: f32,
    /// The mascot's last reaction (bug saved, step passed) and when it started.
    pub(crate) react: Option<mascot::React>,
    react_due: Option<mascot::Reaction>,
    /// The mascot's speech bubble, if one is shown (`bubble.rs`, lines from `quips.rs`).
    pub(crate) bubble: Option<Bubble>,
    /// The event whose line shows on the next frame (the last event wins).
    say_due: Option<Event>,
    #[cfg(feature = "test-helper")]
    pub(super) voice_due: Option<super::voice::Line>,
    #[cfg(feature = "test-helper")]
    muted: bool,
    /// "Beta tester lines" (More menu): the mascot says the public set, to preview it.
    #[cfg(feature = "test-helper")]
    beta_lines: bool,
    quips: quips::Picker,
    /// Chat or "What to test" (S5).
    #[cfg(feature = "test-helper")]
    pub(crate) tab: Tab,
    #[cfg(feature = "test-helper")]
    pub(crate) checklist: ChecklistView,
    /// "UI ideas" (S6).
    #[cfg(feature = "test-helper")]
    pub(crate) ideas: IdeasView,
    #[cfg(feature = "test-helper")]
    reply_arrived: bool,
    #[cfg(feature = "test-helper")]
    focus_draft: bool,
    /// When the owner last sent a message (egui time), for the thinking dots' time limit.
    #[cfg(feature = "test-helper")]
    sent_at: Option<f64>,
    /// The panel's height without its page, as last drawn.
    #[cfg(feature = "test-helper")]
    chrome: Option<f32>,
    /// The developer tools are on (`Preferences.helper.developer`): chat, checklist, ideas, recordings.
    #[cfg(feature = "test-helper")]
    pub(crate) developer: bool,
    /// The intro cards were shown (`Preferences.helper.intro_seen`).
    pub(crate) intro_seen: bool,
    pub(crate) intro: Intro,
    /// The intro just ended: `publish_state` saves `intro_seen`.
    pub(crate) intro_done: bool,
    /// "Turn off the helper" was clicked: `publish_state` turns it off in the preferences.
    pub(crate) turn_off: bool,
    /// "Report a bug" and "Share an idea" (public beta).
    pub(crate) report: ReportView,
}

impl Panel {
    /// Takes news from the worker. Runs once per pass; a repeated pass finds nothing new.
    #[cfg(feature = "test-helper")]
    pub(crate) fn apply(&mut self, news: FromWorker) {
        match news {
            FromWorker::History(saved) => {
                // Lines added before the history arrived stay after it.
                let newer = std::mem::take(&mut self.lines);
                self.lines = saved.into_iter().chain(newer).collect();
                self.trim();
            }
            FromWorker::Line(line) => {
                self.reply_arrived |= line.author == Author::Claude;
                self.lines.push_back(line);
                self.trim();
            }
            FromWorker::Notice(text) => self.notice = Some(text),
            FromWorker::ChannelOff(text) => self.channel_off = Some(text),
            FromWorker::Listening(on) => self.listening = Some(on),
            FromWorker::Layout(saved) if !self.loaded => {
                // Field by field: what the owner changed before the file was read wins (saved on
                // the next frame), the rest comes from the file. `self.saved` still holds the
                // start values here, as nothing is saved before the file was read.
                // A restored open panel does not take the keyboard: keys keep reaching the editor.
                if self.mascot_at.is_none() {
                    self.mascot_at = saved.mascot_at();
                }
                if self.open == self.saved.open {
                    self.open = saved.open;
                }
                self.saved = saved;
                self.loaded = true;
            }
            FromWorker::Layout(_) => {}
            FromWorker::Checklist { list, ticks } => self.checklist.set(list, ticks),
            FromWorker::Idea(IdeaNews::Note(text)) => self.note(text),
            FromWorker::Idea(news) => {
                if matches!(news, IdeaNews::Saved(Ok(_))) {
                    self.say(Event::IdeaSaved);
                }
                self.ideas.apply(news);
            }
            // `Helper::show` hands these to the pointer tools and the recorder before they get here.
            FromWorker::Highlight { .. } | FromWorker::RecordEnded { .. } | FromWorker::BugSaved { .. } => {}
        }
    }

    /// The owner pointed at `element`: it goes with the next message, and the message box
    /// takes the keyboard again (the "Point at it" click took it).
    #[cfg(feature = "test-helper")]
    pub(crate) fn attach(&mut self, element: Element) {
        self.attached = Some(element);
        self.focus_draft = self.open;
    }

    /// A line from the helper itself, for example "Claude pointed at ..., but it is not on screen".
    /// Shown in this run only; not saved in `chat.jsonl`.
    #[cfg(feature = "test-helper")]
    pub(crate) fn note(&mut self, text: String) {
        self.lines.push_back(ChatLine { author: Author::Helper, text, earlier: false });
        self.trim();
    }

    /// A bug was saved or a step passed: the mascot reacts on the next frame.
    pub(crate) fn react(&mut self, kind: mascot::Reaction) {
        self.react_due = Some(kind);
    }

    /// `event` happened: the mascot says one of its lines on the next frame, replacing any bubble.
    pub(crate) fn say(&mut self, event: Event) {
        self.say_due = Some(event);
    }

    #[cfg(feature = "test-helper")]
    pub(super) fn speak(&mut self, line: super::voice::Line) {
        if !self.muted {
            self.voice_due = Some(line);
        }
    }

    /// Puts the bubble away (a recording starts: nothing of the helper may be in its pictures).
    pub(crate) fn hush(&mut self) {
        self.bubble = None;
        #[cfg(feature = "test-helper")]
        self.ideas.zoom.close();
        self.say_due = None;
    }

    pub(crate) fn start_line(&mut self, event: Event, now: f64) {
        self.quips.stir(now.to_bits());
        // Testers without the developer tools hear the public lines.
        #[cfg(feature = "test-helper")]
        let set = if self.beta_lines || !self.developer { quips::LineSet::Public } else { quips::LineSet::Test };
        #[cfg(not(feature = "test-helper"))]
        let set = quips::LineSet::Public;
        self.bubble = Some(Bubble::new(event, self.quips.pick(set, event), now));
    }

    pub(crate) fn show_bubble(&mut self, ctx: &egui::Context, mascot_rect: egui::Rect, now: f64, crop: Option<egui::Rect>) {
        if self.bubble.as_ref().is_some_and(|b| !b.shown(now) || bubble::show(ctx, b, mascot_rect, now, crop)) {
            self.bubble = None;
        }
        if let Some(wake) = self.bubble.as_ref().and_then(|b| b.wake(now)) {
            ctx.request_repaint_after(wake);
        }
    }

    /// True while the owner's last message, sent in this run, waits for Claude's reply (helper
    /// notes do not count), for at most [`THINK_SECS`].
    #[cfg(feature = "test-helper")]
    pub(crate) fn thinking(&self, now: f64) -> bool {
        let waiting = self.lines.iter().rev().find(|l| l.author != Author::Helper).is_some_and(|l| l.author == Author::You && !l.earlier);
        waiting && self.sent_at.is_some_and(|at| now - at < THINK_SECS)
    }

    /// How the mascot should move this frame: picking beats thinking beats idle.
    #[cfg(feature = "test-helper")]
    fn mood(&self, ctx: &egui::Context, tools: &Tools, mascot_rect: egui::Rect) -> mascot::Mood {
        if tools.pick_armed {
            let toward = ctx.input(|i| i.pointer.hover_pos()).map_or(0.0, |p| ((p.x - mascot_rect.center().x) / 300.0).clamp(-1.0, 1.0));
            mascot::Mood::Picking { toward }
        } else if self.thinking(ctx.input(|i| i.time)) {
            mascot::Mood::Thinking
        } else {
            mascot::Mood::Idle
        }
    }

    #[cfg(feature = "test-helper")]
    fn trim(&mut self) {
        while self.lines.len() > HISTORY_KEEP {
            self.lines.pop_front();
        }
    }

    /// The mascot's square this frame, always inside `screen` (a smaller window or a drag past
    /// the edge never puts it off-screen).
    pub(crate) fn mascot_rect(&self, screen: egui::Rect) -> egui::Rect {
        let size = mascot::SIZE;
        // Sit at bottom-right raised above the Sample Browser footer (`Edit…` / `Add or show lane`)
        // so it never blocks bottom-right action buttons while staying out of the timeline canvas.
        let default = screen.right_bottom() - size - vec2(MARGIN, MARGIN + 76.0);
        let at = self.mascot_at.unwrap_or(default);
        let max = (screen.right_bottom() - size).max(screen.min);
        egui::Rect::from_min_size(at.clamp(screen.min, max), size)
    }

    /// What `panel.json` should hold now.
    #[cfg(feature = "test-helper")]
    fn layout(&self) -> Layout {
        Layout::new(self.mascot_at, self.open)
    }

    /// Asks the worker to save the layout when it changed; never mid-drag, and never before the
    /// saved one was read.
    #[cfg(feature = "test-helper")]
    fn save_layout(&mut self, worker: Option<&WorkerHandle>) {
        let now = self.layout();
        if !self.loaded || self.dragging || now == self.saved {
            return;
        }
        if let Some(worker) = worker {
            worker.send(ToWorker::SaveLayout(now));
        }
        self.saved = now;
    }

    /// Draws the mascot and (when open) the panel. Returns what the owner asked "Record a bug" to do.
    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        #[cfg(feature = "test-helper")] worker: Option<&WorkerHandle>,
        #[cfg(feature = "test-helper")] tools: &mut Tools,
        #[cfg(feature = "test-helper")] rec: &mut Recorder,
    ) -> Option<RecAction> {
        let now = ctx.input(|i| i.time);
        #[cfg(feature = "test-helper")]
        if std::mem::take(&mut self.reply_arrived) {
            self.bounce_from = Some(now);
            self.say(Event::Reply);
        }
        if let Some(kind) = self.react_due.take() {
            self.react = Some(mascot::React { kind, from: now });
        }
        let palette = floral::palette();
        let screen = ctx.content_rect();
        let mascot_rect = self.mascot_rect(screen);
        #[cfg(feature = "test-helper")]
        let mood = self.mood(ctx, tools, mascot_rect);
        #[cfg(not(feature = "test-helper"))]
        let mood = mascot::Mood::Idle;
        egui::Area::new(mascot_area_id()).order(Order::Tooltip).fixed_pos(mascot_rect.min).show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(mascot_rect.size(), egui::Sense::click_and_drag());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, MASCOT_LABEL));
            let mut swing = 0.0;
            self.dragging = response.dragged();
            if response.dragged() {
                // Kept inside the window, so the saved place is always on screen.
                let max = (screen.right_bottom() - mascot_rect.size()).max(screen.min);
                self.mascot_at = Some((mascot_rect.min + response.drag_delta()).clamp(screen.min, max));
                swing = (response.drag_delta().x * 0.03).clamp(-mascot::MAX_SWING, mascot::MAX_SWING);
            } else if response.clicked() {
                self.open = !self.open;
                #[cfg(feature = "test-helper")]
                {
                    if self.open {
                        self.speak(super::voice::Line::Greeting);
                    }
                    self.focus_draft = self.open;
                }
                self.touch.click_from = Some(now);
                self.say(Event::MascotClicked);
            }
            // Ease toward the drag speed; after the drop it swings back to rest.
            self.drag_lean += (swing - self.drag_lean) * 0.25;
            if self.drag_lean.abs() < 0.002 {
                self.drag_lean = 0.0;
            }
            self.touch.hover(now, response.hovered());
            let pose = mascot::pose_in(now, self.bounce_from, mood).reacted(now, self.react).touched(now, &self.touch).dangled(self.drag_lean);
            mascot::paint(ui.painter(), rect, &palette, pose);
            if mood == mascot::Mood::Thinking {
                mascot::paint_thinking(ui.painter(), rect, now);
            }
        });
        #[cfg(feature = "test-helper")]
        let mut action = None;
        #[cfg(feature = "test-helper")]
        if self.open && !self.developer {
            self.show_public(ctx, mascot_rect, &palette);
        } else if self.open {
            action = self.show_panel(ctx, worker, tools, rec, mascot_rect, &palette);
        } else {
            self.more_open = false;
        }
        #[cfg(feature = "test-helper")]
        if self.open && self.tab == Tab::Ideas {
            self.ideas.zoom.show(ctx, &palette);
        } else {
            self.ideas.zoom.close();
        }
        #[cfg(not(feature = "test-helper"))]
        if self.open {
            self.show_public(ctx, mascot_rect, &palette);
        }
        if let Some(event) = self.say_due.take() {
            self.start_line(event, now);
        }
        self.show_bubble(ctx, mascot_rect, now, None);
        #[cfg(feature = "test-helper")]
        self.save_layout(worker);
        // The life motion uses every frame the app draws anyway (input, playback). The mascot asks
        // for frames of its own only while the owner is active or the helper is in use, so an idle
        // app with a closed helper stays idle.
        if ctx.input(|i| !i.events.is_empty() || i.pointer.is_moving()) {
            self.awake_until = now + mascot::AWAKE_SECS;
        }
        if self.touch.moving(now) || self.react.is_some_and(|r| r.running(now)) || self.react_due.is_some() || self.drag_lean != 0.0 {
            ctx.request_repaint();
        } else if self.open || now < self.awake_until || mood == mascot::Mood::Thinking || mascot::running(self.bounce_from, now, mascot::BOUNCE_SECS) {
            ctx.request_repaint_after(mascot::next_repaint(now, self.bounce_from));
        }
        #[cfg(feature = "test-helper")]
        return action;
        #[cfg(not(feature = "test-helper"))]
        None
    }

    #[cfg(feature = "test-helper")]
    fn show_panel(
        &mut self,
        ctx: &egui::Context,
        worker: Option<&WorkerHandle>,
        tools: &mut Tools,
        rec: &mut Recorder,
        mascot_rect: egui::Rect,
        palette: &theme::Palette,
    ) -> Option<RecAction> {
        let mut action = None;
        // Above the mascot, right edges lined up; below it when the mascot is near the top.
        let above = mascot_rect.top() > ctx.content_rect().center().y;
        let (pivot, anchor) = if above {
            (Align2::RIGHT_BOTTOM, mascot_rect.right_top() - vec2(0.0, 6.0))
        } else {
            (Align2::RIGHT_TOP, mascot_rect.right_bottom() + vec2(0.0, 6.0))
        };
        let screen = ctx.content_rect();
        let room = if above { anchor.y - screen.top() } else { screen.bottom() - anchor.y } - MARGIN;
        // One height for every tab, so switching never moves a button.
        // Whole points: a sub-point change of the measured chrome never moves the panel.
        let page_height = (room - self.chrome.unwrap_or(CHROME_GUESS)).floor().clamp(CHAT_HEIGHT, PAGE_MAX);
        let mut more_button = None;
        let shown = egui::Area::new(panel_area_id()).order(Order::Tooltip).pivot(pivot).fixed_pos(anchor).show(ctx, |ui| {
            floral::paper(ui).show(ui, |ui| {
                ui.set_width(PANEL_WIDTH);
                ui.horizontal(|ui| {
                    floral::header(ui);
                    let build = ui.label(RichText::new(super::build_id()).small().color(palette.muted));
                    if let Some(text) = super::profile::hover_text() {
                        build.on_hover_text(text);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let more = ui.button(MORE_LABEL);
                        if more.clicked() {
                            self.more_open = !self.more_open;
                        }
                        more_button = Some(more.rect);
                        // A narrow "—" keeps the header on one line next to a long build id.
                        let minimize = ui.button("—").on_hover_text("Minimize: show only the mascot. Click the mascot to open the panel again.");
                        ui.ctx().accesskit_node_builder(minimize.id, |b| b.set_label(MINIMIZE_LABEL));
                        if minimize.clicked() {
                            self.open = false;
                        }
                    });
                });
                if let Some(text) = self.channel_off.as_ref().or(self.notice.as_ref()) {
                    ui.label(RichText::new(text).color(palette.warning));
                }
                // Wraps, so the owner reads all of "make the window smaller to record" (S4).
                if let Some(text) = &rec.message {
                    ui.add(egui::Label::new(RichText::new(text).color(palette.warning)).wrap());
                }
                ui.separator();
                checklist_ui::tabs(ui, &mut self.tab);
                let page = egui::Rect::from_min_size(ui.next_widget_position(), vec2(PANEL_WIDTH, page_height));
                floral::page(ui, page);
                // A fixed height: new lines never move the header or the box (the panel grows
                // up from the mascot, so a growing chat would shift every button under the pointer).
                // A bug recording waiting for review and the "What to test" list take the same place.
                let review = match &mut rec.stage {
                    Stage::Review(review) => Some(review),
                    _ => None,
                };
                let scroll = egui::ScrollArea::vertical().min_scrolled_height(page_height).max_height(page_height).auto_shrink([false, false]);
                if let Some(review) = review {
                    scroll.id_salt("dawsu-test-helper-review").show(ui, |ui| action = recorder_ui::show_review(ui, review, palette));
                } else if self.tab == Tab::Checklist {
                    let changed = scroll.id_salt("dawsu-test-helper-checklist").show(ui, |ui| checklist_ui::show(ui, &mut self.checklist, palette)).inner;
                    match changed.as_ref().filter(|c| c.new_mark).and_then(|c| c.mark) {
                        Some(Mark::Passed) => {
                            self.say(Event::Ticked);
                            self.react(mascot::Reaction::StepPassed);
                        }
                        Some(Mark::Failed) => self.say(Event::StepFailed),
                        None => {}
                    }
                    if let (Some(change), Some(worker)) = (changed, worker) {
                        worker.send(ToWorker::Tick(change));
                    }
                } else if self.tab == Tab::Ideas {
                    let channel_on = self.channel_off.is_none();
                    let ideas = &mut self.ideas;
                    scroll.id_salt("dawsu-test-helper-ideas").show(ui, |ui| ideas_ui::show(ui, ideas, worker, tools, rec, channel_on, palette));
                } else {
                    scroll.stick_to_bottom(true).show(ui, |ui| {
                        if self.lines.is_empty() {
                            floral::orchard(ui, page);
                            ui.add_space(12.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space(8.0);
                                ui.label(RichText::new("Write what you see. Claude answers here.").color(palette.muted));
                            });
                        }
                        for line in &self.lines {
                            let who = match (line.author, line.earlier) {
                                (Author::You, _) => "You",
                                (Author::Claude, false) => "Claude",
                                (Author::Claude, true) => "Claude (earlier reply)",
                                (Author::Helper, _) => "Helper",
                            };
                            floral::message(ui, who, &line.text, line.author == Author::You);
                        }
                    });
                }
                ui.separator();
                action = action.or(self.show_tools(ui, tools, rec, palette));
                let can_send = self.channel_off.is_none();
                // With the channel off the line above says why; nothing here would be true.
                if can_send {
                    self.show_status(ui, palette);
                }
                ui.horizontal(|ui| {
                    let edit =
                        ui.add_enabled(can_send, egui::TextEdit::singleline(&mut self.draft).hint_text("Write to Claude").desired_width(PANEL_WIDTH - 64.0));
                    ui.ctx().accesskit_node_builder(edit.id, |b| b.set_label(MESSAGE_LABEL));
                    if std::mem::take(&mut self.focus_draft) {
                        edit.request_focus();
                    }
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let send = ui.add_enabled(can_send && !self.draft.trim().is_empty(), floral::primary("Send"));
                    if send.clicked() || enter {
                        self.send_draft(worker, ui.input(|i| i.time));
                        edit.request_focus();
                    }
                });
            });
        });
        self.chrome = Some((shown.response.rect.height() - page_height).max(0.0));
        if self.more_open
            && let Some(button) = more_button
        {
            self.show_more(ctx, worker, button);
        }
        action
    }

    /// "Point at it", "Forget it" and one line saying what the next message points at. Always
    /// the same height, so nothing below or above it moves (see the fixed chat height).
    #[cfg(feature = "test-helper")]
    fn show_tools(&mut self, ui: &mut egui::Ui, tools: &mut Tools, rec: &Recorder, palette: &theme::Palette) -> Option<RecAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            let point = ui.add(egui::Button::new(POINT_LABEL).selected(tools.pick_armed));
            if point.clicked() {
                if tools.pick_armed {
                    tools.pick_armed = false;
                } else {
                    tools.arm_pick();
                }
            }
            if ui.add_enabled(self.attached.is_some(), egui::Button::new(FORGET_LABEL)).clicked() {
                self.attached = None;
            }
            action = recorder_ui::record_button(ui, rec, self.channel_off.is_none());
        });
        let (text, color) = match (&self.attached, tools.pick_armed, recorder_ui::hint(rec, &tools.boxes, palette)) {
            (_, true, _) => (POINT_HINT.to_owned(), palette.focus),
            (_, false, Some(hint)) => hint,
            (Some(element), false, None) => (format!("Pointing at: {}", picker::describe(element)), palette.text),
            (None, false, None) => ("Point at an element to send it with your message.".to_owned(), palette.muted),
        };
        ui.add(egui::Label::new(RichText::new(text).color(color)).truncate());
        ui.separator();
        action
    }

    /// "Claude: listening" or "Claude not connected: ...". Both take two lines of small text, so
    /// a change never moves the box or the buttons (the panel grows up from the mascot).
    #[cfg(feature = "test-helper")]
    fn show_status(&self, ui: &mut egui::Ui, palette: &theme::Palette) {
        let (text, color) = if self.listening == Some(true) { (LISTENING, palette.accent) } else { (NOT_LISTENING, palette.warning) };
        let height = 2.0 * ui.text_style_height(&egui::TextStyle::Small);
        let size = vec2(ui.available_width(), height);
        ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_size(size);
            ui.set_max_height(height);
            ui.add(egui::Label::new(RichText::new(text).small().color(color)).wrap());
        });
    }

    #[cfg(feature = "test-helper")]
    fn send_draft(&mut self, worker: Option<&WorkerHandle>, now: f64) {
        let text = self.draft.trim().to_owned();
        if text.is_empty() || self.channel_off.is_some() {
            return;
        }
        self.draft.clear();
        self.sent_at = Some(now);
        self.lines.push_back(ChatLine { author: Author::You, text: text.clone(), earlier: false });
        self.trim();
        if self.listening != Some(true) {
            self.note(SENT_OFFLINE.into());
        }
        let element = self.attached.take();
        if let Some(worker) = worker {
            worker.send(ToWorker::Chat { text, element });
        }
    }

    /// The "More" menu, hand-built on `Order::Debug` so it is drawn over the panel.
    #[cfg(feature = "test-helper")]
    fn show_more(&mut self, ctx: &egui::Context, worker: Option<&WorkerHandle>, button: egui::Rect) {
        let menu =
            egui::Area::new(more_area_id()).order(Order::Debug).pivot(Align2::RIGHT_TOP).fixed_pos(button.right_bottom() + vec2(0.0, 4.0)).show(ctx, |ui| {
                floral::paper(ui).show(ui, |ui| {
                    ui.checkbox(&mut self.muted, "Mute mascot");
                    ui.checkbox(&mut self.beta_lines, BETA_LINES_LABEL);
                    if ui.button(CLEAR_LABEL).clicked() {
                        self.lines.clear();
                        if let Some(worker) = worker {
                            worker.send(ToWorker::ClearHistory);
                        }
                        self.more_open = false;
                    }
                });
            });
        let clicked_outside =
            ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| !menu.response.rect.contains(p) && !button.contains(p)));
        if clicked_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.more_open = false;
        }
    }
}

#[cfg(test)]
#[cfg(feature = "test-helper")]
mod tests {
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
}
