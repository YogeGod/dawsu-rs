//! The parsed notes and timing lines of an [`crate::OsuFile`], kept until the file is next edited.
//!
//! The editor reads a difficulty's objects many times per edit, and parsing every `[HitObjects]`
//! line takes ~3 ms on a 4,000-object map. Every `&mut` method of `OsuFile` clears the memo, so a
//! read after an edit parses the edited lines.

use crate::OsuFile;
use crate::records::{self, HitObject, TimingPoint};
use std::sync::{Arc, OnceLock};

impl OsuFile {
    /// Every hit-object line lazer can read, in file order.
    pub fn hit_objects(&self) -> Vec<HitObject> {
        self.hit_objects_shared().to_vec()
    }

    /// [`Self::hit_objects`] without the copy: parsed once per edit and shared.
    pub fn hit_objects_shared(&self) -> Arc<[HitObject]> {
        let parse = || self.records_in("HitObjects").into_iter().filter_map(|(_, id, t)| records::parse_hit_object(id, &t).ok()).collect();
        self.memo.hit_objects.get_or_init(parse).clone()
    }

    /// Every timing line lazer can read, in file order.
    pub fn timing_points(&self) -> Vec<TimingPoint> {
        let parse = || self.records_in("TimingPoints").into_iter().filter_map(|(_, id, t)| records::parse_timing_point(id, &t).ok()).collect();
        self.memo.timing_points.get_or_init(parse).to_vec()
    }
}

#[derive(Clone, Default)]
pub(crate) struct RecordMemo {
    timing_points: OnceLock<Arc<[TimingPoint]>>,
    hit_objects: OnceLock<Arc<[HitObject]>>,
}

impl RecordMemo {
    /// Keeps values that were read already.
    pub(crate) fn keep(&mut self, timing_points: Vec<TimingPoint>, hit_objects: Vec<HitObject>) {
        *self = RecordMemo { timing_points: OnceLock::from(Arc::from(timing_points)), hit_objects: OnceLock::from(Arc::from(hit_objects)) };
    }

    /// Forgets the values: the file's lines changed.
    pub(crate) fn clear(&mut self) {
        *self = RecordMemo::default();
    }
}

impl std::fmt::Debug for RecordMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecordMemo")
    }
}
