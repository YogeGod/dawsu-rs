//! The songs at the top of the list: mapsets with an unsaved copy, then the last opened ones. A
//! worker looks which files are still there; the UI thread never asks the disk (R-UX-UITHREAD-2).

use super::library::Library;
use super::song::Facts;
use dawsu_application::RecoveryOffer;
use dawsu_application::project_file::is_project_file;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// The most recent mapsets of the Songs folder shown; the list below has all of them. Maps and
/// projects from elsewhere have no other place, so all of those show.
const MAX: usize = 6;

/// A map of the Recent list.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub(super) path: PathBuf,
    /// The file is gone (Locate…).
    pub(super) missing: bool,
    /// The worker has not answered for this map yet: not clickable.
    pub(super) checking: bool,
}

/// One mapset of the Recent section.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Song {
    pub(super) facts: Facts,
    /// The map last opened in it.
    pub(super) map: PathBuf,
    pub(super) missing: bool,
    pub(super) checking: bool,
    /// When its newest unsaved copy was written.
    pub(super) unsaved: Option<u64>,
}

impl Song {
    /// It can be unfolded. One with an unsaved copy always can: Restore and Discard are in it. A
    /// project never does: it opens.
    pub(super) fn is_open(&self) -> bool {
        !self.facts.is_project() && (self.unsaved.is_some() || !(self.missing || self.checking))
    }
}

/// The maps shown, and the check running on a worker (one at a time).
#[derive(Default)]
pub(super) struct Recent {
    pub(super) rows: Vec<Row>,
    job: Option<mpsc::Receiver<Vec<Row>>>,
    pub(super) songs: Vec<Song>,
    /// The search result the songs' facts come from.
    known: Option<u64>,
    changed: bool,
}

/// A folder in one spelling, to compare two.
pub(super) fn folder_key(folder: &Path) -> String {
    dawsu_foundation::display_path(folder).replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

impl Recent {
    /// Takes the worker's answer once it is in. A worker that died ends the check.
    pub(super) fn poll(&mut self) {
        match self.job.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(rows)) => {
                self.job = None;
                self.changed |= self.rows != rows;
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
        let known = |path: &PathBuf| self.rows.iter().find(|r| r.path == *path).cloned();
        let rows: Vec<Row> = list.iter().map(|path| known(path).unwrap_or_else(|| Row { path: path.clone(), missing: false, checking: true })).collect();
        self.changed |= self.rows != rows;
        self.rows = rows;
        if self.job.is_some() {
            return;
        }
        let ((tx, rx), ctx) = (mpsc::channel(), ctx.clone());
        std::thread::spawn(move || {
            let look = |path: PathBuf| Row { missing: !path.is_file(), path, checking: false };
            let _ = tx.send(list.into_iter().map(look).collect());
            ctx.request_repaint();
        });
        self.job = Some(rx);
    }

    /// The unsaved copies are other ones.
    pub(super) fn offers_changed(&mut self) {
        self.changed = true;
    }

    /// Makes the songs again when the maps, the copies or what the library knows of them changed.
    pub(super) fn update(&mut self, offers: &[RecoveryOffer], library: &Library, plain: bool, songs_folder: Option<&Path>) {
        // A search or a filter leaves mapsets out, and Recent is hidden then: keep what is known.
        let known = library.result.as_ref().filter(|_| plain && !library.is_searching()).map(|_| library.revision);
        if !self.changed && (known.is_none() || known == self.known) {
            return;
        }
        let mut songs = songs(&self.rows, offers, songs_folder);
        for song in &mut songs {
            let key = folder_key(&song.facts.folder);
            let found = library.result.as_ref().filter(|_| known.is_some()).and_then(|list| list.row(find(list, &key)?));
            let before = self.songs.iter().find(|s| folder_key(&s.facts.folder) == key && !s.facts.difficulties.is_empty());
            if let Some(row) = found {
                // The folder as the recent map spells it, so everything asks for one spelling.
                song.facts = Facts { folder: song.facts.folder.clone(), ..Facts::of(&row, None) };
            } else if let Some(before) = before.filter(|_| known.is_none()) {
                song.facts = before.facts.clone();
            }
        }
        self.songs = songs;
        self.changed = false;
        self.known = known.or(self.known);
    }
}

/// The place of a folder in the found songs. `key` is its `folder_key`.
pub(super) fn find(list: &dawsu_application::songs_list::SongsList, key: &str) -> Option<usize> {
    let name = key.rsplit('\\').next()?;
    let last =
        |folder: &str| folder.rsplit(['\\', '/']).find(|part| !part.is_empty()).is_some_and(|part| part.chars().flat_map(char::to_lowercase).eq(name.chars()));
    list.rows().position(|row| last(&row.entry().folder) && folder_key(&row.folder_path()) == key)
}

/// One song for each mapset and each project: the ones with an unsaved copy first, then the last
/// opened. A mapset is missing when none of its recent maps is there.
fn songs(rows: &[Row], offers: &[RecoveryOffer], songs_folder: Option<&Path>) -> Vec<Song> {
    let library = songs_folder.map(folder_key);
    let in_library = |facts: &Facts| !facts.is_project() && library.is_some() && facts.folder.parent().map(folder_key) == library;
    let mut songs: Vec<Song> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    let sources: Vec<&Path> = offers.iter().map(|offer| offer.source.as_path()).collect();
    let (first, rest): (Vec<&Row>, Vec<&Row>) = rows.iter().partition(|row| sources.contains(&row.path.as_path()));
    for row in first.into_iter().chain(rest) {
        let place = if is_project_file(&row.path) { Some(row.path.as_path()) } else { row.path.parent() };
        let Some(key) = place.map(folder_key) else { continue };
        if let Some(at) = keys.iter().position(|k| *k == key) {
            if songs[at].missing && !row.missing {
                (songs[at].map, songs[at].missing, songs[at].checking) = (row.path.clone(), false, row.checking);
            }
            continue;
        }
        let unsaved = offers.iter().filter(|o| o.source.parent().is_some_and(|f| folder_key(f) == key)).map(|o| o.created_ms).max();
        let facts = Facts::from_path(&row.path);
        if unsaved.is_none() && in_library(&facts) && songs.iter().filter(|s| s.unsaved.is_none() && in_library(&s.facts)).count() >= MAX {
            continue;
        }
        songs.push(Song { facts, map: row.path.clone(), missing: row.missing, checking: row.checking, unsaved });
        keys.push(key);
    }
    songs
}

/// "5 minutes ago" for a time in the past.
pub(super) fn ago(then_ms: u64, now_ms: u64) -> String {
    let minutes = now_ms.saturating_sub(then_ms) / 60_000;
    let (n, unit) = match minutes {
        0 => return "just now".into(),
        1..=59 => (minutes, "minute"),
        60..=1439 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(path: &str, missing: bool) -> Row {
        Row { path: path.into(), missing, checking: false }
    }

    fn offer(source: &str, created_ms: u64) -> RecoveryOffer {
        RecoveryOffer { id: format!("copy-{created_ms}"), mapset: "Song".into(), difficulty: "Hard".into(), created_ms, source: source.into() }
    }

    #[test]
    fn one_song_for_each_mapset_and_unsaved_copies_first() {
        // The same folder with other capitals, and on Windows with other slashes.
        let easy = if cfg!(windows) { "c:\\songs\\a\\A - One (Me) [Easy].osu" } else { "c:/songs/a/A - One (Me) [Easy].osu" };
        let rows = [
            row("C:/Songs/A/A - One (Me) [Hard].osu", true),
            row(easy, false),
            row("C:/Songs/B/B - Two (Me) [Hard].osu", false),
            row("C:/Songs/C/C - Three (Me) [Hard].osu", true),
        ];
        let offers = [offer("C:/Songs/C/C - Three (Me) [Hard].osu", 5), offer("C:/Songs/C/C - Three (Me) [Easy].osu", 9)];
        let songs = songs(&rows, &offers, None);
        let shown: Vec<_> = songs.iter().map(|s| (s.facts.title.as_str(), s.missing, s.unsaved, s.is_open())).collect();
        assert_eq!(shown, [("Three", true, Some(9), true), ("One", false, None, true), ("Two", false, None, true)]);
        assert_eq!(songs[1].map, PathBuf::from(easy), "the recent map that is still there");
    }

    #[test]
    fn only_the_last_mapsets_show_but_every_unsaved_copy_does() {
        let folder = Some(Path::new("c:\\songs\\"));
        let mut rows: Vec<Row> = (0..12).map(|i| row(&format!("C:/Songs/{i}/map.osu"), false)).collect();
        assert_eq!(songs(&rows, &[], folder).len(), MAX);
        let offers: Vec<_> = (4..12).map(|i| offer(&format!("C:/Songs/{i}/map.osu"), i)).collect();
        assert_eq!(songs(&rows, &offers, folder).iter().filter(|s| s.unsaved.is_some()).count(), 8);
        // What the Songs folder does not have shows nowhere else: imported mapsets and projects.
        rows.extend((0..7).map(|i| row(&format!("D:/Imports/{i}/map.osu"), false)));
        rows.extend((0..7).map(|i| row(&format!("C:/Songs/{i}.dawsuhs"), false)));
        assert_eq!(songs(&rows, &[], folder).len(), MAX + 14);
    }

    #[test]
    fn every_project_is_a_row_that_opens_and_does_not_unfold() {
        let rows = [row("D:/Work/One.dawsuhs", false), row("D:/Work/A - Song (Me) [Hard].osu", false), row("D:/Work/Two.DAWSUHS", true)];
        let songs = songs(&rows, &[], None);
        let shown: Vec<_> = songs.iter().map(|s| (s.facts.title.as_str(), s.facts.is_project(), s.is_open())).collect();
        assert_eq!(shown, [("One", true, false), ("Song", false, true), ("Two", true, false)]);
        assert_eq!(songs[0].facts.folder, songs[0].map, "two projects in one folder stay apart");
        assert_eq!(songs[0].facts.byline(None), "dawsu! project");
    }

    #[test]
    fn times_read_as_words() {
        let ago = |minutes: u64| ago(1_000_000, 1_000_000 + minutes * 60_000);
        assert_eq!(
            [ago(0), ago(1), ago(59), ago(60), ago(150), ago(1440), ago(9000)].join(", "),
            "just now, 1 minute ago, 59 minutes ago, 1 hour ago, 2 hours ago, 1 day ago, 6 days ago"
        );
        assert_eq!(super::ago(500, 100), "just now", "a clock set back");
    }
}
