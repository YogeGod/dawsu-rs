use crate::Application;
pub use crate::base_layer::{GuideObject, GuideObjectKind};
use std::path::{Path, PathBuf};

/// Session-only Reference Guide selection for the timeline strip beneath `Song · objects`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum GuideChoice {
    /// On `[Hitsounds]` diffs, automatically pick the sibling difficulty with the most gameplay
    /// objects; on regular diffs, stay hidden unless explicitly chosen.
    #[default]
    Auto,
    /// Explicitly hidden (even on `[Hitsounds]` diffs).
    Off,
    /// Explicitly selected sibling difficulty `.osu` path.
    File(PathBuf),
}

#[derive(Debug, Default, Clone)]
pub(crate) struct GuideState {
    pub choice: GuideChoice,
    pub mapset_root: Option<PathBuf>,
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let da = dawsu_foundation::display_path(a);
    let db = dawsu_foundation::display_path(b);
    if cfg!(windows) { da.eq_ignore_ascii_case(&db) } else { da == db }
}

impl GuideState {
    pub(crate) fn reset(&mut self) {
        self.choice = GuideChoice::Auto;
        self.mapset_root = None;
    }

    pub(crate) fn on_mapset_open(&mut self, next_root: Option<PathBuf>) {
        let changed = match (&self.mapset_root, &next_root) {
            (Some(prev), Some(next)) => !same_path(prev, next),
            (None, None) => false,
            _ => true,
        };
        if changed {
            self.choice = GuideChoice::Auto;
        }
        self.mapset_root = next_root;
    }
}

impl Application {
    pub fn guide_choice(&self) -> &GuideChoice {
        &self.doc_session.base_layer.guide.choice
    }

    pub fn set_guide_choice(&mut self, choice: GuideChoice) {
        if self.doc_session.base_layer.guide.choice != choice {
            self.doc_session.base_layer.guide.choice = choice;
            if self.doc_session.document.is_some()
                && !matches!(self.doc_session.base_layer.guide.choice, GuideChoice::Off)
                && self.jobs.async_jobs.shared_base_scan.sibling_cache.mapset_root.is_none()
                && !self.jobs.async_jobs.shared_base_scan.is_active()
            {
                self.request_shared_base_scan(crate::base_layer::DEFAULT_LENIENCY_MS);
            }
            self.bump_view_revision();
        }
    }

    /// Non-`[Hitsounds]` sibling difficulties available from [`SiblingObjectCache`], sorted by
    /// descending gameplay object count, then version name and path.
    pub fn guide_diffs(&self) -> Vec<(String, PathBuf, usize)> {
        let Some(doc) = self.doc_session.document.as_ref() else {
            return Vec::new();
        };
        let mut diffs: Vec<(String, PathBuf, usize)> = self
            .jobs
            .async_jobs
            .shared_base_scan
            .sibling_cache
            .entries
            .values()
            .filter(|entry| !entry.is_hs && !same_path(&entry.path, &doc.path) && !entry.guide_objects.is_empty())
            .map(|entry| (entry.version.clone(), entry.path.clone(), entry.guide_objects.len()))
            .collect();
        diffs.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)).then_with(|| a.1.cmp(&b.1)));
        diffs
    }

    /// Active Reference Guide difficulty version label and path from [`SiblingObjectCache`].
    pub fn guide_active_path(&self) -> Option<(&str, &Path)> {
        let doc = self.doc_session.document.as_ref()?;
        let cache = &self.jobs.async_jobs.shared_base_scan.sibling_cache;
        match &self.doc_session.base_layer.guide.choice {
            GuideChoice::Off => None,
            GuideChoice::File(path) => {
                cache.get(path).filter(|entry| !same_path(&entry.path, &doc.path)).map(|entry| (entry.version.as_str(), entry.path.as_path()))
            }
            GuideChoice::Auto => {
                if !doc.hs_mode {
                    return None;
                }
                let best =
                    cache.entries.values().filter(|entry| !entry.is_hs && !same_path(&entry.path, &doc.path) && !entry.guide_objects.is_empty()).max_by(
                        |a, b| a.guide_objects.len().cmp(&b.guide_objects.len()).then_with(|| b.version.cmp(&a.version)).then_with(|| b.path.cmp(&a.path)),
                    )?;
                Some((best.version.as_str(), best.path.as_path()))
            }
        }
    }

    /// Active Reference Guide difficulty version label and sorted [`GuideObject`] slice from
    /// [`SiblingObjectCache`] (zero UI-thread `.osu` parsing or disk I/O).
    pub fn guide_objects(&self) -> Option<(&str, &[GuideObject])> {
        let doc = self.doc_session.document.as_ref()?;
        let cache = &self.jobs.async_jobs.shared_base_scan.sibling_cache;
        match &self.doc_session.base_layer.guide.choice {
            GuideChoice::Off => None,
            GuideChoice::File(path) => {
                cache.get(path).filter(|entry| !same_path(&entry.path, &doc.path)).map(|entry| (entry.version.as_str(), entry.guide_objects.as_ref()))
            }
            GuideChoice::Auto => {
                if !doc.hs_mode {
                    return None;
                }
                let best =
                    cache.entries.values().filter(|entry| !entry.is_hs && !same_path(&entry.path, &doc.path) && !entry.guide_objects.is_empty()).max_by(
                        |a, b| a.guide_objects.len().cmp(&b.guide_objects.len()).then_with(|| b.version.cmp(&a.version)).then_with(|| b.path.cmp(&a.path)),
                    )?;
                Some((best.version.as_str(), best.guide_objects.as_ref()))
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/guide.rs"]
mod tests;
