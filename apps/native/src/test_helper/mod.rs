//! GUI Test Helper (plan `2026-12-11-gui-test-helper`), behind the `beta-helper` feature (public
//! beta builds) and `test-helper` (the developer's test builds; plan `2026-12-12-public-beta-helper`).
//! `Preferences.helper` switches it on and off: off draws nothing and runs no worker thread. The channel, protocol and CLI live in `dawsu-test-helper`; this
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

#[cfg(feature = "test-helper")]
mod box_tool;
mod bubble;
#[cfg(feature = "test-helper")]
mod checklist_ui;
#[cfg(feature = "test-helper")]
mod clip;
mod floral;
#[cfg(feature = "test-helper")]
mod ideas_io;
#[cfg(feature = "test-helper")]
mod ideas_ui;
#[cfg(feature = "test-helper")]
mod ideas_zoom;
mod intro;
#[cfg(feature = "test-helper")]
mod layout;
mod mascot;
mod panel;
#[cfg(feature = "test-helper")]
mod picker;
pub(crate) mod profile;
mod quips;
mod recorder;
#[cfg(feature = "test-helper")]
mod recorder_ui;
mod report_ui;
mod send_ui;
pub(crate) mod settings;
#[cfg(feature = "test-helper")]
mod state;
#[cfg(feature = "test-helper")]
mod tokens;
#[cfg(feature = "test-helper")]
mod tools;
#[cfg(feature = "test-helper")]
mod voice;
mod welcome;
#[cfg(feature = "test-helper")]
mod worker;

use dawsu_application::HelperPreferences;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// The main window's title in a test build (owner decision).
#[cfg(feature = "test-helper")]
pub(crate) const TITLE: &str = "dawsu! TEST";

/// The commit this test build was made from: `DAWSU_BUILD_COMMIT` as `tools/make-test-build.ps1`
/// sets it (`<sha>` or `<sha>-dirty`), or `unknown` (see `apps/native/build.rs`).
pub(crate) fn build_id() -> &'static str {
    env!("DAWSU_BUILD_COMMIT")
}

/// Adds the helper to the app with the saved settings. Its folder is `<data_root>\test-helper`.
pub(crate) fn install(ctx: &egui::Context, data_root: &Path, prefs: HelperPreferences) {
    ctx.add_plugin(HelperPlugin::with_prefs(data_root.join("test-helper"), prefs));
}

/// The worker (Claude chat, checklist, ideas, bug recordings) runs only with the developer tools on.
#[cfg(feature = "test-helper")]
fn wants_worker(prefs: HelperPreferences) -> bool {
    prefs.enabled && prefs.developer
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

/// Applies the settings (and a first-start answer) and takes the app's state for a bug when a
/// recording just started (`state.json`). Called from `Native::finish_frame` before [`end_frame`].
pub(crate) fn publish_state(ctx: &egui::Context, native: &mut crate::Native) {
    if !is_root(ctx) {
        return;
    }
    let Some(plugin) = ctx.plugin_opt::<HelperPlugin>() else {
        return;
    };
    let shared = Arc::clone(&plugin.lock().shared);
    let mut helper = lock(&shared);
    if let Some(yes) = helper.answer.take() {
        native.app.update_preferences(|p| {
            p.helper.asked = true;
            p.helper.enabled = yes;
            // The developer's test builds come with the developer tools.
            p.helper.developer |= yes && cfg!(feature = "test-helper");
        });
        native.app.save_preferences();
        helper.panel.open |= yes;
    }
    if std::mem::take(&mut helper.panel.intro_done) {
        native.app.update_preferences(|p| p.helper.intro_seen = true);
        native.app.save_preferences();
    }
    if std::mem::take(&mut helper.panel.turn_off) {
        native.app.update_preferences(|p| {
            p.helper.asked = true;
            p.helper.enabled = false;
        });
        native.app.save_preferences();
    }
    if helper.panel.report.data_root.is_none() {
        helper.panel.report.data_root = Some(native.app.data_root().to_path_buf());
    }
    helper.sync(ctx, native.app.preferences().helper);
    #[cfg(feature = "test-helper")]
    if let Some(line) = helper.panel.voice_due.take() {
        line.play(native);
    }
    #[cfg(feature = "test-helper")]
    if std::mem::take(&mut helper.recorder.wants_state) {
        let last_pick = helper.last_pick.clone();
        helper.recorder.state = Some(state::app_state(ctx, native, last_pick));
    }
}

/// The helper's state: the panel, the pointer tools and the worker. Only the egui thread touches it.
pub(crate) struct Helper {
    pub(crate) panel: panel::Panel,
    #[cfg(feature = "test-helper")]
    pub(crate) tools: tools::Tools,
    pub(crate) recorder: recorder::Recorder,
    /// The owner's last "Point at it" pick (for `state.json`).
    #[cfg(feature = "test-helper")]
    last_pick: Option<dawsu_test_helper::protocol::Element>,
    #[cfg(feature = "test-helper")]
    worker: Option<worker::WorkerHandle>,
    /// The helper folder (`<data_root>\test-helper`), for the worker.
    #[cfg(feature = "test-helper")]
    root: PathBuf,
    /// `Preferences.helper` as last applied.
    pub(crate) prefs: HelperPreferences,
    /// The first-start answer, written to the preferences by the next `publish_state`.
    answer: Option<bool>,
}

impl Helper {
    /// Applies `prefs`: starts the worker when the developer tools are on, stops it otherwise,
    /// and puts everything away when the helper is turned off.
    fn sync(&mut self, #[cfg_attr(not(feature = "test-helper"), allow(unused_variables))] ctx: &egui::Context, prefs: HelperPreferences) {
        if prefs.enabled != self.prefs.enabled && !prefs.enabled {
            #[cfg(feature = "test-helper")]
            {
                self.tools.pick_armed = false;
                self.recorder.cancel(&mut self.tools.boxes);
            }
            self.panel.open = false;
            self.panel.hush();
            self.panel.report.sender.cancel_sign_in();
        }
        self.prefs = prefs;
        #[cfg(feature = "test-helper")]
        {
            self.panel.developer = prefs.developer;
        }
        self.panel.intro_seen = prefs.intro_seen;
        #[cfg(feature = "test-helper")]
        if wants_worker(prefs) {
            if self.worker.is_none() {
                let worker = worker::spawn(self.root.clone(), ctx.clone());
                // The first pass sends the tokens to a worker started in `setup`; this one starts later.
                if let Ok(json) = tokens::json(ctx) {
                    worker.send(worker::ToWorker::Tokens(json));
                }
                self.worker = Some(worker);
            }
        } else if let Some(mut worker) = self.worker.take() {
            // Joined off the egui thread: the worker may be inside a file write.
            std::thread::spawn(move || worker.stop());
        }
    }

    fn show(&mut self, ctx: &egui::Context) {
        if !self.prefs.asked {
            if self.answer.is_none()
                && let Some(yes) = welcome::show(ctx)
            {
                self.answer = Some(yes);
                ctx.request_repaint();
            }
            return;
        }
        if !self.prefs.enabled {
            return;
        }
        #[cfg(feature = "test-helper")]
        {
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
            } else if self.panel.report.shot_due() {
                // The report's window picture: this pass draws no part of the helper.
                self.panel.report.take_shot(ctx, &mut self.recorder);
                None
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
        }
        #[cfg(not(feature = "test-helper"))]
        if self.panel.report.shot_due() {
            self.panel.report.take_shot(ctx, &mut self.recorder);
        } else {
            self.panel.show(ctx);
        }
        if self.panel.report.poll(ctx).is_some() {
            self.panel.react(mascot::Reaction::BugSaved);
            self.panel.say(if self.panel.report.kind == dawsu_test_helper::report::Kind::Bug { quips::Event::BugSaved } else { quips::Event::IdeaSaved });
        }
        #[cfg(feature = "test-helper")]
        {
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
    }

    /// Takes one piece of news from the worker.
    #[cfg(feature = "test-helper")]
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
    #[cfg(feature = "test-helper")]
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

    #[cfg(feature = "test-helper")]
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
    shared: Arc<Mutex<Helper>>,
    #[cfg(feature = "test-helper")]
    title_sent: bool,
    /// The viewport of each pass between `input_hook` and `output_hook` (immediate viewports nest).
    #[cfg(feature = "test-helper")]
    passes: Vec<egui::ViewportId>,
}

impl HelperPlugin {
    pub(crate) fn with_prefs(#[cfg_attr(not(feature = "test-helper"), allow(unused_variables))] root: PathBuf, prefs: HelperPreferences) -> HelperPlugin {
        let helper = Helper {
            panel: panel::Panel::default(),
            #[cfg(feature = "test-helper")]
            tools: tools::Tools::default(),
            recorder: recorder::Recorder::default(),
            #[cfg(feature = "test-helper")]
            last_pick: None,
            #[cfg(feature = "test-helper")]
            worker: None,
            #[cfg(feature = "test-helper")]
            root,
            prefs,
            answer: None,
        };
        let mut helper = helper;
        #[cfg(feature = "test-helper")]
        {
            helper.panel.developer = prefs.developer;
        }
        helper.panel.intro_seen = prefs.intro_seen;
        HelperPlugin {
            shared: Arc::new(Mutex::new(helper)),
            #[cfg(feature = "test-helper")]
            title_sent: false,
            #[cfg(feature = "test-helper")]
            passes: Vec::new(),
        }
    }
}

fn is_root(ctx: &egui::Context) -> bool {
    ctx.viewport_id() == egui::ViewportId::ROOT
}

impl egui::Plugin for HelperPlugin {
    fn debug_name(&self) -> &'static str {
        "dawsu-test-helper"
    }

    #[cfg(feature = "test-helper")]
    fn setup(&mut self, ctx: &egui::Context) {
        let mut helper = lock(&self.shared);
        if wants_worker(helper.prefs) && helper.worker.is_none() {
            helper.worker = Some(worker::spawn(helper.root.clone(), ctx.clone()));
        }
    }

    /// eframe and the kittest harness call this; it ends the worker, which drops the worker's
    /// `Context` clone (the cycle `egui::Plugin` warns about).
    #[cfg(feature = "test-helper")]
    fn on_exit(&mut self, _ctx: &egui::Context) {
        lock(&self.shared).stop_worker();
    }

    #[cfg(feature = "test-helper")]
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
    #[cfg(feature = "test-helper")]
    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.passes.push(input.viewport_id);
        if input.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        let over_helper = |pos| ctx.layer_id_at(pos).is_some_and(|l| panel::is_helper_area(l.id));
        let nothing_focused = ctx.memory(|m| m.focused().is_none());
        let mut helper = lock(&self.shared);
        let helper = &mut *helper;
        if !helper.prefs.enabled {
            return;
        }
        helper.recorder.input(input, &helper.tools.boxes, nothing_focused);
        helper.tools.input(ctx, input, over_helper);
    }

    /// Resolves a pick or a highlight in the pass's AccessKit tree (main window only).
    #[cfg(feature = "test-helper")]
    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        if self.passes.pop() != Some(egui::ViewportId::ROOT) {
            return;
        }
        let mut helper = lock(&self.shared);
        if !helper.prefs.enabled {
            return;
        }
        if let Some(text) = helper.tools.output(ctx, output) {
            helper.panel.note(text);
        }
    }
}

#[cfg(feature = "test-helper")]
impl Drop for HelperPlugin {
    fn drop(&mut self) {
        lock(&self.shared).stop_worker();
    }
}

#[cfg(all(test, feature = "test-helper"))]
pub(crate) use box_tool::BoxTool;
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use checklist_ui::{BROKEN_HINT, CHAT_TAB, CHECKLIST_TAB, EARLIER, FAILED_EARLIER, FAILED_PREFIX, NO_LIST, PASSED_PREFIX, SAVE_NOTE_LABEL, Tab};
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use ideas_ui::{
    BoxShot, IDEA_BOX_LABEL, IDEA_TEXT_LABEL, IDEAS_TAB, MOCKUP_LABEL, NO_IDEAS, QUEUE_CONFIRM, QUEUE_LABEL, QUEUE_NO_LABEL, QUEUE_YES_LABEL, SAVE_IDEA_LABEL,
    THUMB_CACHE_CAP,
};
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use ideas_zoom::{ZOOM_CLOSE_LABEL, ZOOM_PREFIX, area_id as zoom_area_id};
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use mascot::Reaction as MascotReaction;
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use panel::{
    CLEAR_LABEL, FORGET_LABEL, LISTENING, MESSAGE_LABEL, MORE_LABEL, NOT_LISTENING, POINT_HINT, POINT_LABEL, SENT_OFFLINE, more_area_id, panel_area_id,
};
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use quips::{Event as QuipEvent, LineSet as QuipLineSet};
#[cfg(test)]
pub(crate) use recorder::fake::FakeFrames;
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use recorder::fake::Log as FrameLog;
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use recorder::{DISCARD_LABEL, EguiFrames, NOTE_LABEL, RECORD_LABEL, RECORD_NOW_LABEL, SAVE_LABEL, STOP_LABEL, Stage};
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use recorder_ui::RecAction;
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use worker::{Author, NOT_READING, OTHER_WINDOW, saved_history};

#[cfg(test)]
pub(crate) use intro::{BACK_LABEL as INTRO_BACK, CARDS as INTRO_CARDS, DONE_LABEL as INTRO_DONE, NEXT_LABEL as INTRO_NEXT, SKIP_LABEL as INTRO_SKIP};
#[cfg(test)]
pub(crate) use panel::{MASCOT_LABEL, TURN_OFF_LABEL};
#[cfg(test)]
pub(crate) use report_ui::{
    COPIED, COPY_LABEL, IDEA_LABEL, ISSUE_LABEL, ISSUE_NOTE, Open, PREVIEW_LABEL, REPORTS_FOLDER, SAVE_LABEL as REPORT_SAVE, SHARE_SHOT_LABEL, SHOT_LABEL,
    SHOW_FILE_LABEL, TEXT_LABEL, VERSION_LABEL,
};
#[cfg(test)]
pub(crate) use send_ui::{
    Account, CANCEL_LABEL, NO_ACCOUNT_LABEL, NOT_SET_UP, OPEN_SENT_LABEL, PUBLIC_NOTE, Route, SEND_LABEL, SIGN_IN_LABEL, SIGN_OUT_LABEL, Sender,
};
#[cfg(all(test, feature = "test-helper"))]
pub(crate) use settings::DEVELOPER_LABEL;
#[cfg(test)]
pub(crate) use settings::{MENU_OPEN, MENU_TOGGLE, SHOW_LABEL};
#[cfg(test)]
pub(crate) use welcome::{WELCOME_LATER, WELCOME_NO, WELCOME_TITLE, WELCOME_YES};

/// Everything on: the helper as the developer's tests use it.
#[cfg(test)]
#[cfg(feature = "test-helper")]
pub(crate) const ALL_ON: HelperPreferences = HelperPreferences { asked: true, enabled: true, developer: true, intro_seen: true };

#[cfg(test)]
impl HelperPlugin {
    #[cfg(feature = "test-helper")]
    pub(crate) fn new(root: PathBuf) -> HelperPlugin {
        HelperPlugin::with_prefs(root, ALL_ON)
    }

    /// The helper's state, for tests (never hold it across a pass).
    pub(crate) fn helper(&self) -> MutexGuard<'_, Helper> {
        lock(&self.shared)
    }
}

#[cfg(test)]
#[cfg(feature = "test-helper")]
impl Helper {
    /// The worker's "still running" flag (false once it ended).
    pub(crate) fn worker_alive(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.worker.as_ref().expect("worker started in setup").alive_flag()
    }

    /// Whether a worker thread is started.
    pub(crate) fn has_worker(&self) -> bool {
        self.worker.is_some()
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
#[cfg(feature = "test-helper")]
mod tests;
