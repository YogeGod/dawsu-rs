//! What the editor does when a map was renamed or moved: the search that each open makes on its
//! worker, the question when dawsu! is not sure, and an open difficulty whose file went away.

use crate::app_state::ReloadPreserve;
use crate::open_project::ProjectSave;
use crate::osu_link::is_lazer_external_edit_path;
use crate::project_file::moved::{Answer, Moved, MovedQuestion, Notice, Search, difficulty_name, is_same_path};
use crate::{Application, OpenSource};
use std::path::{Path, PathBuf};

/// The mapper's click in the question whether a map was renamed or moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovedAnswer {
    Cancel,
    New,
    /// One of [`MovedQuestion::answers`].
    Yes(usize),
}

impl Application {
    pub(super) fn search_for_earlier_work(&mut self, source: &OpenSource, reload: Option<&ReloadPreserve>) -> Search {
        let located = self.doc_session.located.take();
        // A reload keeps the keysounds in memory. Unsaved ones would end up with another difficulty.
        let roots = if reload.is_some() && self.has_dirty_keysounds() { None } else { self.project_roots() };
        let was_made_here = matches!(source, OpenSource::Map(path) if self.doc_session.restore.created_path.as_ref() == Some(path));
        Search {
            roots,
            backups: self.backups_folder(),
            recent: self.shell.preferences.recent.clone(),
            located,
            may_ask: reload.is_none() && !was_made_here && !self.doc_session.restore.reopening,
            cancel: self.jobs.cancel.clone(),
        }
    }

    /// Records got the names of a new place on disk: what is in memory follows. True when the
    /// session of the open difficulty was among them.
    pub(super) fn records_moved(&mut self, opened: &Path, moved: &Moved) -> bool {
        if crate::preferences::follow_recent(&mut self.shell.preferences.recent, &moved.recent) {
            self.save_preferences();
        }
        if moved.maps.is_empty() {
            return false;
        }
        self.doc_session.base_layer.cache.invalidate();
        if let Some(folder) = opened.parent() {
            self.jobs.async_jobs.mapset_overview.volume_curves.follow_names(folder, &moved.maps);
        }
        let Some(open) = self.doc_session.document.as_ref().map(|document| document.path.clone()) else { return false };
        if is_same_path(&open, opened) && moved.maps.iter().any(|(_, new)| is_same_path(new, &open)) {
            // A reload that gives this name another difficulty opens like a new map.
            self.stop();
        }
        moved.maps.iter().any(|(old, _)| is_same_path(old, &open))
    }

    /// Whether the map that opens is the open difficulty again, also under a new name or in the project
    /// that it was just saved as.
    pub(super) fn is_open_difficulty(&self, opened: &Path, moved: &Moved) -> bool {
        if matches!(self.doc_session.project_save, Some(ProjectSave::Opening)) {
            return true;
        }
        let Some(open) = self.document().map(|document| document.path.as_path()) else { return false };
        let before = moved.maps.iter().find(|(_, new)| is_same_path(new, opened)).map_or(opened, |(old, _)| old);
        is_same_path(before, open)
    }

    /// Once for each map that opens or goes away: where its work is.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.shell.notices)
    }

    /// The question whether a map is a renamed or moved one, while it waits for an answer.
    pub fn moved_question(&self) -> Option<&MovedQuestion> {
        self.doc_session.moved_question.as_ref()
    }

    pub fn answer_moved_question(&mut self, answer: MovedAnswer) {
        if self.is_mapset_busy() {
            return;
        }
        let Some(question) = self.doc_session.moved_question.take() else { return };
        self.bump_view_revision();
        let said = match answer {
            MovedAnswer::Cancel => None,
            MovedAnswer::New => Some(Answer::New),
            MovedAnswer::Yes(at) => question.yes(at),
        };
        match said {
            Some(said) => self.open_now(OpenSource::Moved(question.map, said)),
            None => self.keep_project_work(),
        }
    }

    /// The file of the open difficulty has been gone for a while.
    pub(super) fn open_file_is_gone(&mut self, map: PathBuf) {
        // osu! never renames files in the folder of a project.
        if self.project_file().is_some() {
            return;
        }
        if !map.parent().is_some_and(Path::is_dir) {
            let closed = is_lazer_external_edit_path(&map);
            let text = if closed { "osu!lazer closed this map. Use Edit externally again to go on." } else { "This map's folder was moved or removed." };
            self.shell.status = text.into();
        } else if self.has_unsaved_map() {
            let help = if self.has_dirty_beatmap() {
                "Your unsaved hits are still open here, but Save cannot write them. Use Export to copy them into the renamed difficulty."
            } else {
                "Your unsaved keysounds are still open here. Save them, then open the renamed difficulty."
            };
            self.shell.notices.push(Notice {
                title: format!("[{}] is gone", difficulty_name(&map)),
                body: format!("osu! renamed or deleted it. {help}"),
                stays: true,
            });
        } else {
            self.start_open(OpenSource::Renamed(map), true);
        }
        self.bump_view_revision();
    }
}
