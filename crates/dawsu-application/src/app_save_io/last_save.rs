//! The last successful Save's warnings, retained in this session only. The Open and Save workers
//! check the map and its mix files before returning a cached report. Nothing is read while drawing.

use crate::mapset_overview::path_key;
use crate::{Application, OutputProblem, SaveReport};
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::Hitsounds;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

const KEPT: usize = 16;

struct LastSave {
    key: String,
    digest: String,
    hs_mode: bool,
    hits: u64,
    mixes: Vec<(String, String)>,
    problems: Vec<OutputProblem>,
}

/// The map and files still match. If the editable layers differ, describe the earlier Save only.
pub(crate) struct CheckedSave {
    saved: Arc<LastSave>,
    historical: bool,
}

/// Cloning for a job shares the records, including the lists of mixes and diagnostics.
#[derive(Clone, Default)]
pub(crate) struct LastSaves(VecDeque<Arc<LastSave>>);

impl LastSaves {
    /// The difficulty is deleted: a new one of its name starts without these.
    pub(crate) fn forget(&mut self, path: &Path) {
        let key = path_key(path);
        self.0.retain(|save| save.key != key);
    }

    pub(super) fn check(&self, path: &Path, digest: &str, hs: bool, hits: &Hitsounds, cancel: &dyn Fn() -> bool) -> Option<CheckedSave> {
        let key = path_key(path);
        let saved = self.0.iter().find(|save| save.key == key)?;
        if saved.digest != digest || saved.hs_mode != hs {
            return None;
        }
        let folder = path.parent()?;
        if !saved.mixes.iter().all(|(name, hash)| !cancel() && super::export_lanes::is_unchanged(folder, name, hash)) {
            return None;
        }
        Some(CheckedSave { saved: Arc::clone(saved), historical: saved.hits != fingerprint(hits) })
    }

    pub(crate) fn after_write(
        &self,
        path: &Path,
        hs: bool,
        report: &SaveReport,
        mixes: Vec<(String, String)>,
        problems: &[OutputProblem],
        cancel: &dyn Fn() -> bool,
    ) -> Option<CheckedSave> {
        // An unchanged Save reuses the mixes, so it emits no new notes.
        if problems.is_empty() && self.0.is_empty() {
            return None;
        }
        let digest = sha256_hex(report.file.original_bytes());
        if problems.is_empty() {
            return self.check(path, &digest, hs, &report.drawn, cancel);
        }
        let saved = LastSave { key: path_key(path), digest, hs_mode: hs, hits: fingerprint(&report.drawn), mixes, problems: problems.to_vec() };
        Some(CheckedSave { saved: Arc::new(saved), historical: false })
    }
}

/// Every hit with its time, sound and volume.
fn fingerprint(hits: &Hitsounds) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for moment in hits.moments() {
        for lane in moment.hits() {
            (moment.time().ms().to_bits(), lane, moment.hit_volume(lane)).hash(&mut hash);
        }
    }
    hash.finish()
}

impl Application {
    pub fn problems_are_from_last_save(&self) -> bool {
        self.save_export.old_output_problems
    }

    pub(super) fn keep_save_warnings(&mut self, path: &Path, checked: Option<CheckedSave>) {
        let saves = &mut self.save_export.last_saves.0;
        let key = path_key(path);
        saves.retain(|save| save.key != key);
        if let Some(checked) = checked {
            saves.push_back(Arc::clone(&checked.saved));
            if saves.len() > KEPT {
                saves.pop_front();
            }
            if self.save_export.output_problems.is_empty() {
                self.show_save_warnings(checked);
            }
        }
    }

    pub(super) fn restore_save_warnings(&mut self, checked: Option<CheckedSave>) {
        let (Some(document), Some(checked)) = (&self.doc_session.document, checked) else { return };
        if !self.has_dirty_beatmap() && document.hs_mode == checked.saved.hs_mode {
            self.save_export.output_problem_revision = Some((document.composer.history.version(), document.hs_mode));
            self.show_save_warnings(checked);
        }
    }

    fn show_save_warnings(&mut self, checked: CheckedSave) {
        let mut problems = checked.saved.problems.clone();
        if checked.historical {
            for problem in &mut problems {
                problem.message = format!("From the last Save: {}", problem.message);
            }
        }
        self.save_export.output_problems = problems;
        self.save_export.old_output_problems = checked.historical;
    }
}
