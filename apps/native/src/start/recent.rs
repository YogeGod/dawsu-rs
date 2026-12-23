//! The start screen's recent maps, checked on a worker (R-UX-UITHREAD-2): whether each one is a
//! hitsound difficulty and whether it is missing. The UI thread never reads a recent .osu.

use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc;

/// A recent map as the start screen shows it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub(super) path: PathBuf,
    /// A hitsound difficulty (the HS badge).
    pub(super) hs: bool,
    /// The file is gone (Locate…).
    pub(super) missing: bool,
    /// The worker has not answered for this map yet: shown dimmed, not clickable.
    pub(super) checking: bool,
}

impl Row {
    fn checking(path: PathBuf) -> Row {
        Row { path, hs: false, missing: false, checking: true }
    }
}

/// The rows shown, and the check running on a worker (one at a time).
#[derive(Default)]
pub(super) struct Recent {
    pub(super) rows: Vec<Row>,
    job: Option<mpsc::Receiver<Vec<Row>>>,
}

impl Recent {
    /// Takes the worker's answer once it is in. A worker that died ends the check.
    pub(super) fn poll(&mut self) {
        match self.job.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(rows)) => {
                self.job = None;
                self.rows = rows;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => self.job = None,
            _ => {}
        }
    }

    /// Whether the rows are for exactly this list of maps.
    pub(super) fn matches(&self, list: &[PathBuf]) -> bool {
        self.rows.len() == list.len() && self.rows.iter().zip(list).all(|(row, path)| row.path == *path)
    }

    /// Shows `list` at once (known maps keep their flags, new ones read as checking) and starts a
    /// check on a worker unless one is running. Call `poll` first in the frame, so an answer is
    /// never taken in the frame that asked for it.
    pub(super) fn check(&mut self, list: Vec<PathBuf>, ctx: &egui::Context) {
        self.rows = list.iter().map(|path| self.rows.iter().find(|r| r.path == *path).cloned().unwrap_or_else(|| Row::checking(path.clone()))).collect();
        if self.job.is_some() {
            return;
        }
        let ((tx, rx), ctx) = (mpsc::channel(), ctx.clone());
        std::thread::spawn(move || {
            let rows: Vec<Row> = list
                .into_iter()
                .map(|path| {
                    let missing = !path.is_file();
                    let osu = !missing && !dawsu_application::project_file::is_project_file(&path);
                    let hs = osu && dawsu_application::desktop_services::is_osu_hs_diff(&path);
                    Row { path, hs, missing, checking: false }
                })
                .collect();
            let _ = tx.send(rows);
            ctx.request_repaint();
        });
        self.job = Some(rx);
    }
}
