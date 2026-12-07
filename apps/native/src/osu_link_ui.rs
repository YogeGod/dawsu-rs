//! Background osu! client link worker and OS map/folder drop resolver extracted from `lib.rs`.

use crate::{Native, toasts};
use eframe::egui;
use std::path::PathBuf;
use std::time::Duration;

pub(crate) enum OsuLinkDone {
    Open(Result<PathBuf, String>),
    Reload(dawsu_application::osu_link::OsuReloadResult),
}

pub(crate) fn resolve_dropped_path(paths: &[PathBuf]) -> Option<PathBuf> {
    if let Some(file) = paths.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu") || e.eq_ignore_ascii_case("osz"))) {
        return Some(file.clone());
    }
    for dir in paths.iter().filter(|p| p.is_dir()) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut osu_files: Vec<PathBuf> =
            entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))).collect();
        osu_files.sort();
        if let Some(hs) = osu_files.iter().find(|p| p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.to_ascii_lowercase().contains("[hitsounds"))) {
            return Some(hs.clone());
        }
        if let Some(first) = osu_files.into_iter().next() {
            return Some(first);
        }
    }
    None
}

impl Native {
    pub(crate) fn spawn_open_from_osu(&mut self) {
        if self.osu_link_rx.is_some() {
            return;
        }
        let songs = Some(self.app.preferences().songs_folder.clone()).filter(|s| !s.as_os_str().is_empty());
        let (tx, rx) = std::sync::mpsc::channel();
        self.osu_link_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(OsuLinkDone::Open(dawsu_application::osu_link::find_open_osu_map(songs.as_deref())));
        });
    }

    pub(crate) fn spawn_osu_reload(&mut self) {
        if self.osu_link_rx.is_some() {
            return;
        }
        let Some(doc) = self.app.document() else {
            return;
        };
        let path = doc.path.clone();
        let id = dawsu_application::osu_link::SavedMapIdentity::from_document(doc);
        let (tx, rx) = std::sync::mpsc::channel();
        self.osu_link_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(OsuLinkDone::Reload(dawsu_application::osu_link::reload_osu_editor(&path, &id)));
        });
    }

    pub(crate) fn poll_osu_link(&mut self, ctx: &egui::Context) {
        // The start screen's Open from osu! card asks here, so both entry points share one worker.
        // A click while a search runs is dropped, not kept: else it would start a second search
        // as soon as the first one answers.
        if self.start.take_open_from_osu() && self.osu_link_rx.is_none() {
            self.spawn_open_from_osu();
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        let Some(rx) = &self.osu_link_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(OsuLinkDone::Open(Ok(map))) => {
                self.osu_link_rx = None;
                self.app.request_open(map);
                self.start.home = false;
            }
            Ok(OsuLinkDone::Open(Err(error))) => {
                self.osu_link_rx = None;
                // A toast, not the status line: the start screen has no status bar (Q-REV-1).
                toasts::show(toasts::Input { tone: "error", title: "Open from osu!".into(), body: error, ..Default::default() });
            }
            Ok(OsuLinkDone::Reload(res)) => {
                self.osu_link_rx = None;
                let tone = if res.status.starts_with("reloaded") {
                    "success"
                } else if res.status == "lazer_external_edit" {
                    "info"
                } else {
                    "warning"
                };
                toasts::show(toasts::Input { tone, title: "Reload in osu!".into(), body: res.message, ..Default::default() });
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.osu_link_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::smoke_tests::build_harness;
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;

    /// R-UX-START H1: a failed Open from osu! shows a toast, also over the start screen, where
    /// no status bar is drawn.
    #[test]
    fn a_failed_open_from_osu_shows_a_toast_on_the_start_screen() {
        let scratch = Scratch::new("native-osu-link-error-toast");
        let mut harness = build_harness(&scratch);
        harness.run();
        assert!(harness.state().app.document().is_none(), "the start screen shows");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(super::OsuLinkDone::Open(Err("osu! is not running".into()))).unwrap();
        harness.state_mut().osu_link_rx = Some(rx);
        harness.step();
        harness.step();
        assert!(harness.state().osu_link_rx.is_none(), "the answer was read");
        assert!(harness.query_by_label_contains("osu! is not running").is_some(), "the error shows as a toast");
        assert!(!harness.state().app.status().contains("osu! is not running"), "not on the status line");
    }

    /// The start screen's card asks the shared worker (never a search in the frame).
    #[test]
    fn the_start_card_asks_the_shared_worker() {
        let scratch = Scratch::new("native-osu-link-start-card");
        let mut harness = build_harness(&scratch);
        harness.run();
        harness.get_by_label("Open from osu!").click();
        harness.step();
        assert!(harness.state().osu_link_rx.is_none(), "the card's frame only asks");
        harness.step();
        assert!(harness.state().osu_link_rx.is_some(), "the next frame starts the worker");
    }

    /// R-UX-START review: a click on the card while a search runs starts no second search later.
    #[test]
    fn a_click_during_a_search_is_dropped() {
        let scratch = Scratch::new("native-osu-link-double-click");
        let mut harness = build_harness(&scratch);
        harness.run();
        // A search is running: its answer has not come back yet.
        let (tx, rx) = std::sync::mpsc::channel::<super::OsuLinkDone>();
        harness.state_mut().osu_link_rx = Some(rx);
        harness.get_by_label("Open from osu!").click();
        harness.step();
        harness.step();
        assert!(!harness.state_mut().start.take_open_from_osu(), "the second click is not kept for later");
        drop(tx);
    }
}
