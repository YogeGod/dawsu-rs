use crate::Application;
pub use dawsu_hitsounding::{SetMergeGroup, SetMergeInfo, detect_set_merges};

impl Application {
    /// Returns all sample-set merges detected on the currently open difficulty (cached per
    /// `(document_generation, history.version())` so UI queries run in `O(1)` after the first pass).
    pub fn set_merges(&self) -> Vec<SetMergeInfo> {
        let Some(doc) = self.doc_session.document.as_ref() else {
            return Vec::new();
        };
        let key = (self.doc_session.document_generation, doc.composer.history.version());
        if let Ok(guard) = self.doc_session.base_layer.merges_cache.lock()
            && let Some((doc_gen, ver, cached)) = guard.as_ref()
            && (*doc_gen, *ver) == key
        {
            return cached.clone();
        }
        let merges = detect_set_merges(doc.composer.hitsounds());
        if let Ok(mut guard) = self.doc_session.base_layer.merges_cache.lock() {
            *guard = Some((key.0, key.1, merges.clone()));
        }
        merges
    }

    /// Toggles inline sample-set merge visibility (`Preferences::show_set_merges`), saves
    /// preferences, and bumps `view_revision`.
    pub fn set_show_set_merges(&mut self, show: bool) {
        if self.shell.preferences.show_set_merges == show {
            return;
        }
        self.shell.preferences.show_set_merges = show;
        self.save_preferences();
        self.bump_view_revision();
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/set_merges.rs"]
mod tests;
