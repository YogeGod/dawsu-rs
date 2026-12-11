//! GUI Test Helper (plan `2026-12-11-gui-test-helper`): test builds only, behind the
//! `test-helper` feature. The channel, protocol and CLI live in `dawsu-test-helper`; this
//! module holds the in-app parts: the `HelperPlugin` (window title, worker lifetime), the mascot
//! and chat panel, and the worker thread. Later slices add the picker, the recorder, the
//! checklist and the ideas tab.
//!
//! The helper works in the main window only: every entry point returns early unless the pass
//! belongs to `ViewportId::ROOT` (Map Preview opens its own viewport, and plugin hooks run there).
//!
//! **Where the panel is drawn (S2).** Not in `Plugin::on_end_pass`: egui 0.37 calls
//! `Plugin::on_widget_under_pointer` of every plugin from `create_widget` in debug builds, and it
//! locks each plugin to do so. A widget under the pointer drawn while egui holds this plugin's
//! lock (any plugin hook) therefore deadlocks. The panel is drawn by [`end_frame`], called from
//! `Native::finish_frame` (the end of the app's own pass), and its state sits behind its own
//! mutex, never locked from a plugin hook while drawing.

mod mascot;
mod panel;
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

/// The helper's state: the panel and the worker. Only the egui thread touches it.
pub(crate) struct Helper {
    pub(crate) panel: panel::Panel,
    worker: Option<worker::WorkerHandle>,
}

impl Helper {
    fn show(&mut self, ctx: &egui::Context) {
        if let Some(worker) = self.worker.as_ref() {
            for news in worker.drain() {
                self.panel.apply(news);
            }
        }
        self.panel.show(ctx, self.worker.as_ref());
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
}

impl HelperPlugin {
    pub(crate) fn new(root: PathBuf) -> HelperPlugin {
        HelperPlugin { root, shared: Arc::new(Mutex::new(Helper { panel: panel::Panel::default(), worker: None })), title_sent: false }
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
        }
    }
}

impl Drop for HelperPlugin {
    fn drop(&mut self) {
        lock(&self.shared).stop_worker();
    }
}

#[cfg(test)]
pub(crate) use panel::{CLEAR_LABEL, MASCOT_LABEL, MESSAGE_LABEL, MORE_LABEL, more_area_id, panel_area_id};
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

    /// Hands a chat message to the worker, as the Send button does.
    pub(crate) fn send_chat_for_test(&self, text: &str) {
        self.worker.as_ref().expect("worker started in setup").send(worker::ToWorker::Chat(text.into()));
    }
}

#[cfg(test)]
mod tests;
