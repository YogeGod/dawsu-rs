//! The parsed `[HitObjects]` of an [`crate::OsuFile`], kept until the file is next edited.
//!
//! The editor reads a difficulty's objects many times per edit (selection timestamp, slider
//! drawer, song row); parsing every `[HitObjects]` line again for each read cost ~3 ms per call
//! on a 4,000-object map (perf/hit-placement). Every `&mut` method of `OsuFile` clears the memo,
//! so a read after an edit parses the edited lines.

use crate::records::HitObject;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Default)]
pub(crate) struct HitObjectMemo(OnceLock<Arc<[HitObject]>>);

impl HitObjectMemo {
    /// The memoised objects, parsing them with `parse` on the first read after a clear.
    pub(crate) fn get_or_parse(&self, parse: impl FnOnce() -> Vec<HitObject>) -> &Arc<[HitObject]> {
        self.0.get_or_init(|| parse().into())
    }

    /// Forgets the objects: the file's lines changed.
    pub(crate) fn clear(&mut self) {
        self.0 = OnceLock::new();
    }
}

impl std::fmt::Debug for HitObjectMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HitObjectMemo")
    }
}
