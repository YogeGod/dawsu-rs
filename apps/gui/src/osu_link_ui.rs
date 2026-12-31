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
    let opens = |p: &&PathBuf| {
        dawsu_application::project_file::is_project_file(p) || p.extension().is_some_and(|e| ["osu", "osz"].iter().any(|x| e.eq_ignore_ascii_case(x)))
    };
    if let Some(file) = paths.iter().find(opens) {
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
                let tone = if matches!(res.status, "reloaded_stable" | "lazer_external_edit") { "info" } else { "warning" };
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
#[path = "../../../tests/apps/gui/unit/osu_link_ui.rs"]
mod tests;
