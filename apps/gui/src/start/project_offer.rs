//! Offer Save project as once per mapset in the interactive editor.
use super::{Start, recent::folder_key};
use crate::{Native, chrome};
use dawsu_application::{Application, project_file::is_project_file};
use dawsu_foundation::{digest::sha256_hex, safe_write};
use eframe::egui;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::mpsc,
};

#[derive(Default)]
pub(super) struct ProjectOffer {
    visited: Option<HashSet<String>>,
    pub(super) restoring: bool,
    pending: bool,
    checking: Option<mpsc::Receiver<bool>>,
    writers: Vec<std::thread::JoinHandle<()>>,
}

impl Drop for ProjectOffer {
    fn drop(&mut self) {
        // A fast exit must not let the next session race an unfinished Recent import.
        // The start screen lives for the whole editor session, never wait inside update.
        for writer in self.writers.drain(..) {
            let _ = writer.join();
        }
    }
}

// An empty marker remembers the folder without storing the path in another list.
// Exclusive creation also keeps two editor windows from prompting for the same mapset.
fn mark_visit(dir: &Path, folder: &str) -> bool {
    let marker = dir.join(sha256_hex(folder.as_bytes()));
    // A read-only profile can still offer to create a project once this session.
    !marker.exists() && (std::fs::create_dir_all(dir).is_err() || safe_write::create(&marker, &[]).is_ok() || !marker.exists())
}

fn first_visit(root: PathBuf, folder: String, writers: &mut Vec<std::thread::JoinHandle<()>>) -> Option<mpsc::Receiver<bool>> {
    let (tx, rx) = mpsc::channel();
    let writer = std::thread::Builder::new()
        .name("project-offer".into())
        .spawn(move || {
            let _ = tx.send(mark_visit(&root.join("project-offers"), &folder));
        })
        .ok()?;
    writers.retain(|job| !job.is_finished());
    writers.push(writer);
    Some(rx)
}

impl Start {
    #[cfg(test)]
    pub(crate) fn checking_project_offer(&self) -> bool {
        self.offer.checking.is_some()
    }

    /// Snapshot Recent before the first poll can add a command-line open. Other hosts
    /// (workbench, captures, headless harnesses) do not run the interactive startup.
    pub(crate) fn enable_project_offers(&mut self, app: &Application) {
        let maps = app.preferences().recent.iter().filter(|path| !is_project_file(path));
        let visited: HashSet<_> = maps.filter_map(|map| map.parent().map(folder_key)).collect();
        // On upgrade a known mapset may disappear from Recent before it is opened again.
        if !visited.is_empty() {
            let known = visited.clone();
            let dir = app.data_root().join("project-offers");
            if let Ok(writer) = std::thread::Builder::new().name("project-offer-recent".into()).spawn(move || {
                for folder in known {
                    mark_visit(&dir, &folder);
                }
            }) {
                self.offer.writers.push(writer);
            }
        }
        self.offer.visited = Some(visited);
    }

    pub(crate) fn poll_project_offer(&mut self, app: &Application, opened: bool) {
        let offer = &mut self.offer;
        let Some(visited) = &mut offer.visited else { return };
        if !opened {
            if !app.is_busy() {
                offer.restoring = false;
            }
            if app.document().is_none() {
                offer.pending = false;
                offer.checking = None;
            }
            return;
        }
        let restoring = std::mem::take(&mut offer.restoring);
        offer.pending = false;
        offer.checking = None;
        let Some(map) = app.document().map(|doc| &doc.path) else { return };
        // Successful ordinary opens put this exact difficulty first. Practice leaves
        // Recent untouched and project opens record the .dawsuhs instead.
        if app.project_file().is_some() || app.preferences().recent.first() != Some(map) {
            return;
        }
        if let Some(folder) = map.parent() {
            let key = folder_key(folder);
            if visited.insert(key.clone()) {
                let check = first_visit(app.data_root().to_owned(), key, &mut offer.writers);
                if !restoring {
                    offer.checking = check;
                    offer.pending = offer.checking.is_none();
                }
            }
        }
    }
}

impl Native {
    pub(crate) fn show_project_offer(&mut self, ctx: &egui::Context) -> bool {
        if let Some(rx) = &self.start.offer.checking {
            self.start.offer.pending = match rx.try_recv() {
                Ok(first) => first,
                Err(mpsc::TryRecvError::Disconnected) => true,
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                    return false;
                }
            };
            self.start.offer.checking = None;
        }
        if !self.start.offer.pending || self.app.is_busy() || self.app.has_pending_open() || self.zoom.is_some() {
            return false;
        }
        let mut create = false;
        let spec = chrome::ModalSpec::new("project-offer", "Create a project for this mapset?", 480.0);
        chrome::modal_frame(ctx, spec, &mut self.start.offer.pending, |m| {
            m.body(|ui| {
                ui.label("A .dawsuhs project keeps your work separate from the original mapset. You can also choose File > Save project as… later.");
            });
            let mut skip = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    create = chrome::primary_button(ui, "Create project…", true).clicked();
                    skip = chrome::secondary_button(ui, "Continue without project", true).clicked();
                });
            });
            if create || skip {
                m.close();
            }
        });
        if create {
            self.pick_and_save_project();
        }
        true
    }
}
