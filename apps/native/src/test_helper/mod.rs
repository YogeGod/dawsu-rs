//! GUI Test Helper (plan `2026-12-11-gui-test-helper`): test builds only, behind the
//! `test-helper` feature. The channel, protocol and CLI live in `dawsu-test-helper`; this
//! module holds the in-app parts: the `HelperPlugin` (window title, worker lifetime, input and
//! output hooks), the mascot and chat panel, the worker thread, and the pointer tools ("Point at
//! it", the box tool, Claude's highlights), "Record a bug" (S4), the "What to test" tab (S5) and
//! the "UI ideas" tab (S6).
//!
//! The helper works in the main window only: every entry point returns early unless the pass
//! belongs to `ViewportId::ROOT` (Map Preview opens its own viewport, and plugin hooks run there).
//! `input_hook` runs before egui pushes the pass's viewport and `output_hook` after it pops it,
//! so `Context::viewport_id()` is wrong in both (an immediate Map Preview pass reads as ROOT).
//! The plugin keeps its own stack of pass viewports from `RawInput::viewport_id` instead (S3).
//!
//! **Where the panel is drawn (S2).** Not in `Plugin::on_end_pass`: egui 0.37 calls
//! `Plugin::on_widget_under_pointer` of every plugin from `create_widget` in debug builds, and it
//! locks each plugin to do so. A widget under the pointer drawn while egui holds this plugin's
//! lock (any plugin hook) therefore deadlocks. The panel is drawn by [`end_frame`], called from
//! `Native::finish_frame` (the end of the app's own pass), and its state sits behind its own
//! mutex, never locked from a plugin hook while drawing.

mod box_tool;
mod bubble;
mod checklist_ui;
mod clip;
mod floral;
mod ideas_io;
mod ideas_ui;
mod ideas_zoom;
mod layout;
mod mascot;
mod panel;
mod picker;
pub(crate) mod profile;
mod quips;
mod recorder;
mod recorder_ui;
mod state;
mod tokens;
mod tools;
mod voice;
mod worker;

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// The main window's title in a test build (owner decision).
pub(crate) const TITLE: &str = "dawsu! TEST";

/// The commit this test build was made from: `DAWSU_BUILD_COMMIT` as `tools/make-test-build.ps1`
/// sets it (`<sha>` or `<sha>-dirty`), or `unknown` (see `apps/native/build.rs`).
pub(crate) fn build_id() -> &'static str {
    env!("DAWSU_BUILD_COMMIT")
}

/// Adds the helper to the app. Its folder is `<data_root>\test-helper`.
pub(crate) fn install(ctx: &egui::Context, data_root: &Path) {
    ctx.add_plugin(HelperPlugin::new(data_root.join("test-helper")));
}

/// Draws the mascot and panel at the end of the app's ROOT pass. Does nothing without the plugin.
pub(crate) fn end_frame(ctx: &egui::Context) {
    if !is_root(ctx) {
        return;
    }
    let Some(plugin) = ctx.plugin_opt::<HelperPlugin>() else {
        return;
    };
    let shared = Arc::clone(&plugin.lock().shared);
    lock(&shared).show(ctx);
}

/// Takes the app's state for a bug when a recording just started (`state.json`). Called from
/// `Native::finish_frame` before [`end_frame`]; does nothing otherwise.
pub(crate) fn publish_state(ctx: &egui::Context, native: &crate::Native) {
    if !is_root(ctx) {
        return;
    }
    let Some(plugin) = ctx.plugin_opt::<HelperPlugin>() else {
        return;
    };
    let shared = Arc::clone(&plugin.lock().shared);
    let mut helper = lock(&shared);
    if let Some(line) = helper.panel.voice_due.take() {
        line.play(native);
    }
    if std::mem::take(&mut helper.recorder.wants_state) {
        let last_pick = helper.last_pick.clone();
        helper.recorder.state = Some(state::app_state(ctx, native, last_pick));
    }
}

/// The helper's state: the panel, the pointer tools and the worker. Only the egui thread touches it.
pub(crate) struct Helper {
    pub(crate) panel: panel::Panel,
    pub(crate) tools: tools::Tools,
    pub(crate) recorder: recorder::Recorder,
    /// The owner's last "Point at it" pick (for `state.json`).
    last_pick: Option<dawsu_test_helper::protocol::Element>,
    worker: Option<worker::WorkerHandle>,
}

impl Helper {
    fn show(&mut self, ctx: &egui::Context) {
        if let Some(worker) = self.worker.as_ref() {
            for news in worker.drain() {
                self.take_news(news);
            }
        }
        self.recorder.sync(&mut self.tools.boxes);
        self.panel.ideas.sync(&mut self.tools.boxes);
        if !self.panel.open && matches!(self.recorder.stage, recorder::Stage::Off) {
            // A refusal is said once; closing the panel puts it away.
            self.recorder.message = None;
        }
        if self.recorder.take_enter() {
            self.act(ctx, recorder_ui::RecAction::Record);
        }
        self.tools.capture(ctx, |id| ctx.read_response(id).is_some_and(|r| panel::is_helper_area(r.layer_id.id)));
        if let Some(element) = self.tools.take_picked() {
            if let Some(worker) = self.worker.as_ref() {
                worker.send(worker::ToWorker::Picked(element.clone()));
            }
            self.last_pick = Some(element.clone());
            self.panel.say(quips::Event::Picked);
            // On the "UI ideas" tab the pick goes with the next idea, else with the next message.
            if self.panel.tab == checklist_ui::Tab::Ideas {
                self.panel.ideas.element = Some(element);
            } else {
                self.panel.attach(element);
            }
        }
        let palette = crate::theme::palette();
        let action = if self.recorder.is_recording() {
            // Collapsed: no panel, no box tool, no highlight in the pictures. The mascot stays
            // where the owner left it unless the box covers it.
            let home = self.panel.mascot_rect(ctx.content_rect());
            recorder_ui::show_recording(ctx, &self.recorder, &palette, home, &mut self.panel)
        } else if self.panel.ideas.shot_due() {
            // An idea's box picture: this pass draws no part of the helper (S6).
            self.panel.ideas.take_shot(ctx, &mut self.recorder);
            None
        } else {
            self.tools.paint(ctx, palette.focus);
            let action = self.panel.show(ctx, self.worker.as_ref(), &mut self.tools, &mut self.recorder);
            action.or(recorder_ui::show_record_bar(ctx, &self.recorder, &self.tools.boxes, &floral::palette()))
        };
        if let Some(action) = action {
            self.act(ctx, action);
        }
        self.panel.ideas.poll_shot(ctx, self.worker.as_ref());
        let (finished, wake) = self.recorder.step(ctx, ctx.input(|i| i.time));
        if let (Some(finished), Some(worker)) = (finished, self.worker.as_ref()) {
            worker.send(worker::ToWorker::RecordFinish { asked: finished.asked, stopped: finished.stopped });
        }
        match wake {
            recorder::Wake::Now => ctx.request_repaint(),
            recorder::Wake::After(delay) => ctx.request_repaint_after(delay),
            recorder::Wake::None => {}
        }
    }

    /// Takes one piece of news from the worker.
    fn take_news(&mut self, news: worker::FromWorker) {
        match news {
            worker::FromWorker::Highlight { target, seconds } => self.tools.highlight(target, seconds),
            worker::FromWorker::RecordEnded { frames, reason } => {
                self.recorder.ended(frames, reason);
                self.panel.bubble = None;
                self.panel.open = true;
            }
            worker::FromWorker::BugSaved { result: Ok((id, dir)) } => {
                self.recorder.saved();
                self.panel.speak(voice::Line::BugSaved);
                self.panel.react(mascot::Reaction::BugSaved);
                self.panel.say(quips::Event::BugSaved);
                self.panel.note(format!("Bug {id} saved in {dir}."));
            }
            // The recording stays for another try or Discard.
            worker::FromWorker::BugSaved { result: Err(e) } => {
                self.recorder.save_failed();
                self.panel.note(format!("The bug could not be saved: {e}"));
            }
            news => self.panel.apply(news),
        }
    }

    /// Does what the owner asked "Record a bug" to do.
    fn act(&mut self, ctx: &egui::Context, action: recorder_ui::RecAction) {
        use recorder_ui::RecAction;
        match action {
            RecAction::Begin if matches!(self.recorder.stage, recorder::Stage::Boxing) => self.recorder.cancel(&mut self.tools.boxes),
            RecAction::Begin => {
                self.tools.pick_armed = false;
                self.panel.ideas.cancel_box(&mut self.tools.boxes);
                let _ = self.recorder.begin(ctx, &mut self.tools.boxes);
            }
            RecAction::Cancel => self.recorder.cancel(&mut self.tools.boxes),
            RecAction::Redrag => self.tools.boxes.arm(),
            RecAction::Record => {
                let (screen, ppp) = recorder::window(ctx);
                let Some(worker) = self.worker.as_ref() else { return };
                if let Ok(started) = self.recorder.start(screen, ppp, &mut self.tools.boxes) {
                    self.tools.shown = None;
                    self.panel.more_open = false;
                    self.panel.hush();
                    self.panel.start_line(quips::Event::RecordBegun, ctx.input(|i| i.time));
                    worker.send(worker::ToWorker::RecordStart(clip::Clip::new(started.shots, started.counters, started.box_points)));
                }
            }
            RecAction::Stop => self.recorder.stop(),
            RecAction::Save => {
                let state = self.recorder.state.clone().unwrap_or_else(|| state::basic_state(ctx, self.last_pick.clone()));
                if let (recorder::Stage::Review(review), Some(worker)) = (&mut self.recorder.stage, self.worker.as_ref()) {
                    review.saving = true;
                    worker.send(worker::ToWorker::SaveBug { note: review.note.clone(), state: Box::new(state) });
                }
            }
            RecAction::Discard => {
                if let Some(worker) = self.worker.as_ref() {
                    worker.send(worker::ToWorker::DiscardBug);
                }
                self.recorder.saved();
            }
        }
    }

    fn stop_worker(&mut self) {
        if let Some(worker) = self.worker.as_mut() {
            worker.stop();
        }
    }
}

fn lock(shared: &Mutex<Helper>) -> MutexGuard<'_, Helper> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// The GUI Test Helper as an egui plugin: sets the title, owns the worker's lifetime.
pub(crate) struct HelperPlugin {
    root: PathBuf,
    shared: Arc<Mutex<Helper>>,
    title_sent: bool,
    /// The viewport of each pass between `input_hook` and `output_hook` (immediate viewports nest).
    passes: Vec<egui::ViewportId>,
}

impl HelperPlugin {
    pub(crate) fn new(root: PathBuf) -> HelperPlugin {
        let helper =
            Helper { panel: panel::Panel::default(), tools: tools::Tools::default(), recorder: recorder::Recorder::default(), last_pick: None, worker: None };
        HelperPlugin { root, shared: Arc::new(Mutex::new(helper)), title_sent: false, passes: Vec::new() }
    }
}

fn is_root(ctx: &egui::Context) -> bool {
    ctx.viewport_id() == egui::ViewportId::ROOT
}

impl egui::Plugin for HelperPlugin {
    fn debug_name(&self) -> &'static str {
        "dawsu-test-helper"
    }

    fn setup(&mut self, ctx: &egui::Context) {
        let mut helper = lock(&self.shared);
        if helper.worker.is_none() {
            helper.worker = Some(worker::spawn(self.root.clone(), ctx.clone()));
        }
    }

    /// eframe and the kittest harness call this; it ends the worker, which drops the worker's
    /// `Context` clone (the cycle `egui::Plugin` warns about).
    fn on_exit(&mut self, _ctx: &egui::Context) {
        lock(&self.shared).stop_worker();
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        if !is_root(ui.ctx()) {
            return;
        }
        // Sent on the first pass: commands queued in `setup` before it are not guaranteed.
        if !self.title_sent {
            self.title_sent = true;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(TITLE.into()));
            // Mockup tokens (S7): here, not in `setup`, so `pixels_per_point` is the window's. The
            // worker writes the file (fsync and retries stay off the egui thread).
            if let Ok(json) = tokens::json(ui.ctx())
                && let Some(worker) = lock(&self.shared).worker.as_ref()
            {
                worker.send(worker::ToWorker::Tokens(json));
            }
        }
    }

    /// Takes the owner's clicks for "Point at it" and the box tool, and Enter and Esc for
    /// "Record a bug" (main window only).
    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.passes.push(input.viewport_id);
        if input.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        let over_helper = |pos| ctx.layer_id_at(pos).is_some_and(|l| panel::is_helper_area(l.id));
        let nothing_focused = ctx.memory(|m| m.focused().is_none());
        let mut helper = lock(&self.shared);
        let helper = &mut *helper;
        helper.recorder.input(input, &helper.tools.boxes, nothing_focused);
        helper.tools.input(ctx, input, over_helper);
    }

    /// Resolves a pick or a highlight in the pass's AccessKit tree (main window only).
    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        if self.passes.pop() != Some(egui::ViewportId::ROOT) {
            return;
        }
        let mut helper = lock(&self.shared);
        if let Some(text) = helper.tools.output(ctx, output) {
            helper.panel.note(text);
        }
    }
}

impl Drop for HelperPlugin {
    fn drop(&mut self) {
        lock(&self.shared).stop_worker();
    }
}

#[cfg(test)]
pub(crate) use box_tool::BoxTool;
#[cfg(test)]
pub(crate) use checklist_ui::{BROKEN_HINT, CHAT_TAB, CHECKLIST_TAB, EARLIER, FAILED_EARLIER, FAILED_PREFIX, NO_LIST, PASSED_PREFIX, SAVE_NOTE_LABEL, Tab};
#[cfg(test)]
pub(crate) use ideas_ui::{
    BoxShot, IDEA_BOX_LABEL, IDEA_TEXT_LABEL, IDEAS_TAB, MOCKUP_LABEL, NO_IDEAS, QUEUE_CONFIRM, QUEUE_LABEL, QUEUE_NO_LABEL, QUEUE_YES_LABEL, SAVE_IDEA_LABEL,
    THUMB_CACHE_CAP,
};
#[cfg(test)]
pub(crate) use ideas_zoom::{ZOOM_CLOSE_LABEL, ZOOM_PREFIX, area_id as zoom_area_id};
#[cfg(test)]
pub(crate) use mascot::Reaction as MascotReaction;
#[cfg(test)]
pub(crate) use panel::{
    CLEAR_LABEL, FORGET_LABEL, LISTENING, MASCOT_LABEL, MESSAGE_LABEL, MORE_LABEL, NOT_LISTENING, POINT_HINT, POINT_LABEL, SENT_OFFLINE, more_area_id,
    panel_area_id,
};
#[cfg(test)]
pub(crate) use quips::{Event as QuipEvent, LineSet as QuipLineSet};
#[cfg(test)]
pub(crate) use recorder::fake::{FakeFrames, Log as FrameLog};
#[cfg(test)]
pub(crate) use recorder::{DISCARD_LABEL, EguiFrames, NOTE_LABEL, RECORD_LABEL, RECORD_NOW_LABEL, SAVE_LABEL, STOP_LABEL, Stage};
#[cfg(test)]
pub(crate) use recorder_ui::RecAction;
#[cfg(test)]
pub(crate) use worker::{Author, NOT_READING, OTHER_WINDOW, saved_history};

#[cfg(test)]
impl HelperPlugin {
    /// The helper's state, for tests (never hold it across a pass).
    pub(crate) fn helper(&self) -> MutexGuard<'_, Helper> {
        lock(&self.shared)
    }
}

#[cfg(test)]
impl Helper {
    /// The worker's "still running" flag (false once it ended).
    pub(crate) fn worker_alive(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.worker.as_ref().expect("worker started in setup").alive_flag()
    }

    /// Does a "Record a bug" action as its button would.
    pub(crate) fn act_for_test(&mut self, ctx: &egui::Context, action: recorder_ui::RecAction) {
        self.act(ctx, action);
    }

    /// Hands a chat message to the worker, as the Send button does.
    pub(crate) fn send_chat_for_test(&self, text: &str) {
        self.worker.as_ref().expect("worker started in setup").send(worker::ToWorker::Chat { text: text.into(), element: None });
    }
}

#[cfg(test)]
mod tests;
