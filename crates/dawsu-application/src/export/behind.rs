//! Where the hits in the other difficulties came from: an Export writes the name of the open
//! difficulty and a digest of its hits into the record of each target (`last_export`). From that
//! dawsu! knows which targets do not have the newest hits yet.

use super::last_export;
use crate::Application;
use crate::project::lane_key;
use crate::project_file::to_osu::timed;
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::{Hitsounds, Place};
use dawsu_osu_format::OsuFile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// The difficulty an Export took the hits from, and which hits it had.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MadeFrom {
    difficulty: String,
    /// [`digest`] of its hits.
    hits: String,
}

impl MadeFrom {
    pub(crate) fn of(file: &OsuFile, hits: &Hitsounds) -> Self {
        Self { difficulty: file.value("Metadata", "Version").unwrap_or_default(), hits: digest(file, hits) }
    }
}

/// What Export copies, and nothing about how it is drawn. The same before and after a Save and another
/// open, so a hit without an object counts like the circle that the Save makes for it.
fn digest(file: &OsuFile, hits: &Hitsounds) -> String {
    let mut lines: Vec<String> = timed(file).into_iter().map(|sound| format!("timed {sound}")).collect();
    for moment in hits.moments() {
        let part = if let Place::SliderNode { node, .. } = moment.place() { node } else { 0 };
        lines.extend(moment.hits().map(|lane| format!("hit {:.3} {part} {} {}", moment.time().ms(), moment.hit_volume(lane), lane_key(lane))));
    }
    lines.extend(hits.bodies().iter().map(|body| {
        let whistle = if body.whistle() { lane_key(&body.whistle_lane()) } else { String::new() };
        format!("slide {:.3} {:.3} {} {} {whistle}", body.start().ms(), body.end().ms(), body.volume(), lane_key(body.slide()))
    }));
    // Hits at one time have no order of their own.
    lines.sort();
    sha256_hex(lines.join("\n").as_bytes())
}

/// The records of the other difficulties, read on a worker.
#[derive(Default)]
pub(crate) struct Records {
    /// `None` for a record of an older dawsu!, which does not say where its hits came from.
    read: Option<BTreeMap<PathBuf, Option<MadeFrom>>>,
    reading: Option<mpsc::Receiver<BTreeMap<PathBuf, Option<MadeFrom>>>>,
    /// The open difficulty now, with its load or Save and its edit. Made again only after an edit.
    open: Option<((u64, u64), MadeFrom)>,
}

impl Application {
    /// Reads the records of the other difficulties again. [`Self::has_export_records`] says when it is done.
    pub fn read_export_records(&mut self) {
        let (data, targets) = (self.shell.data_root.clone(), self.export_targets());
        let (send, receive) = mpsc::channel();
        let records = &mut self.save_export.records;
        (records.read, records.reading) = (None, Some(receive));
        std::thread::spawn(move || {
            let read = |target: PathBuf| Some((last_export::path(&data, &target).ok().and_then(|path| last_export::made_from(&path))?, target));
            let _ = send.send(targets.into_iter().filter_map(read).map(|(from, target)| (target, from)).collect());
        });
    }

    pub fn has_export_records(&self) -> bool {
        self.save_export.records.read.is_some()
    }

    pub(crate) fn poll_export_records(&mut self) {
        let records = &mut self.save_export.records;
        let Some(reading) = &records.reading else { return };
        match reading.try_recv() {
            Ok(read) => records.read = Some(read),
            Err(mpsc::TryRecvError::Disconnected) => records.read = Some(BTreeMap::new()),
            Err(mpsc::TryRecvError::Empty) => return,
        }
        records.reading = None;
        self.bump_view_revision();
    }

    fn made_from(&self, target: &Path) -> Option<&Option<MadeFrom>> {
        self.save_export.records.read.as_ref()?.get(target)
    }

    /// Whether the last Export into `target` came from the open difficulty.
    pub fn was_exported_from_here(&self, target: &Path) -> bool {
        matches!(self.made_from(target), Some(Some(from)) if !from.difficulty.is_empty() && from.difficulty == self.version_name())
    }

    /// Whether `target` does not have the newest hits of the open difficulty: its last Export came
    /// from here, with other hits. A [Hitsounds] difficulty is for all, so there it is enough that the
    /// last Export came from somewhere else, or that there was none.
    pub fn is_behind(&mut self, target: &Path) -> bool {
        let Some(document) = self.doc_session.document.as_ref().filter(|_| self.has_export_records()) else { return false };
        let (now, for_all) = ((self.doc_session.document_generation, document.composer.history.version()), document.hs_mode);
        if self.save_export.records.open.as_ref().is_none_or(|(made, _)| *made != now) {
            self.save_export.records.open = Some((now, MadeFrom::of(&document.file, document.composer.hitsounds())));
        }
        let open = self.save_export.records.open.as_ref().map(|(_, open)| open);
        // Without a name it cannot be told from another one without a name.
        if open.is_some_and(|open| open.difficulty.is_empty()) {
            return false;
        }
        match self.made_from(target) {
            // An older dawsu! exported there, so nothing is known.
            Some(None) => false,
            Some(Some(from)) => Some(from) != open && (for_all || open.is_some_and(|open| open.difficulty == from.difficulty)),
            None => for_all,
        }
    }
}
