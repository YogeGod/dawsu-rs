//! The Songs folder as the list shows it: one search at a time on a worker. The last result stays
//! on screen until the next one is there.

use super::filters::Filters;
use dawsu_application::desktop_services::SongsIndexCache;
use dawsu_application::songs_index::check_songs_folder;
use dawsu_application::songs_list::SongsList;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

/// What a search was asked for.
#[derive(Clone, Debug, PartialEq)]
struct Question {
    folder: PathBuf,
    filters: Filters,
}

#[derive(Default)]
pub(super) struct Library {
    cache: Option<SongsIndexCache>,
    pending: Option<(mpsc::Receiver<Result<SongsList, String>>, Question)>,
    /// What the result or the error on show answers.
    answered: Option<Question>,
    pub(super) result: Option<Arc<SongsList>>,
    /// Why the Songs folder could not be read, from the last search.
    pub(super) error: Option<String>,
    /// Rises with every new result.
    pub(super) revision: u64,
    refresh: bool,
    refreshing: bool,
    /// A mapset folder changed: the same question is asked again.
    expired: bool,
}

impl Library {
    /// The index cache, or `None` before the first search.
    pub(super) fn cache(&self) -> Option<SongsIndexCache> {
        self.cache.clone()
    }

    pub(super) fn is_searching(&self) -> bool {
        self.pending.is_some()
    }

    /// The folder is being read again because the user asked.
    pub(super) fn is_refreshing(&self) -> bool {
        self.refreshing && self.pending.is_some()
    }

    /// Reads the folder again, also when nothing seems changed.
    pub(super) fn refresh(&mut self) {
        self.refresh = true;
    }

    /// Reads the folders that changed, if there was a search before. The result stays on show.
    pub(super) fn expire(&mut self) {
        if let Some(cache) = &self.cache {
            cache.expire();
            self.expired = true;
        }
    }

    /// Takes a finished search, and starts the next one when the folder or a filter is another.
    pub(super) fn update(&mut self, ctx: &egui::Context, data_root: &Path, folder: &Path, filters: &Filters) {
        if let Some((rx, _)) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.answered = self.pending.take().map(|(_, question)| question);
                    (self.result, self.error) = match result {
                        Ok(list) => (Some(Arc::new(list)), None),
                        Err(error) => (None, Some(error)),
                    };
                    self.revision += 1;
                }
                // The worker is gone without an answer: the next frame asks again.
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let question = Question { folder: folder.to_path_buf(), filters: filters.clone() };
        let asked = self.pending.as_ref().map(|(_, asked)| asked).or(self.answered.as_ref());
        if asked != Some(&question) || self.refresh || self.expired {
            // Another folder: its songs, or its error, are not the ones on show.
            if self.answered.as_ref().is_some_and(|a| a.folder != question.folder) {
                (self.result, self.error, self.answered) = (None, None, None);
            }
            let refresh = std::mem::take(&mut self.refresh);
            self.refreshing = refresh;
            self.expired = false;
            let cache = self.cache.get_or_insert_with(|| SongsIndexCache::new(data_root.to_path_buf())).clone();
            let (tx, rx) = mpsc::channel();
            let (asked, again) = (question.clone(), ctx.clone());
            std::thread::spawn(move || {
                let (query, options) = (asked.filters.query.trim(), asked.filters.request());
                let found = check_songs_folder(&asked.folder).map(|()| cache.list(&asked.folder, query, refresh, &options));
                let _ = tx.send(found.map_err(|error| error.to_string()));
                again.request_repaint();
            });
            self.pending = Some((rx, question));
        }
    }
}
