//! Which circles of a difficulty dawsu! made in Hitsounding mode. Only those leave the map when
//! their last hit is erased.

use dawsu_foundation::digest::sha256_hex;
use dawsu_osu_format::{HitObject, LineId, ObjectKind, OsuFile};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HsCircleOwnership {
    pub(super) map_digest: String,
    pub(super) object_ordinals: Vec<usize>,
    /// The song times, in whole ms, of the circles that stand alone at theirs, to find them again
    /// after osu! saved the map. Only the session has them. Older builds ignore the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) times: Option<Vec<i64>>,
}

impl HsCircleOwnership {
    pub(crate) fn capture(file: &OsuFile, bytes: &[u8], owned: &BTreeSet<LineId>) -> Option<Self> {
        let object_ordinals = file
            .hit_objects()
            .iter()
            .enumerate()
            .filter_map(|(ordinal, object)| (owned.contains(&object.line()) && owned_circle(object)).then_some(ordinal))
            .collect::<Vec<_>>();
        (!object_ordinals.is_empty()).then(|| Self { map_digest: sha256_hex(bytes), object_ordinals, times: None })
    }

    /// Notes when the circles play in `file`, the one they were captured in. Of two circles at one
    /// time nothing could tell later which one dawsu! made, so such a time is left out.
    pub(crate) fn with_times(mut self, file: &OsuFile) -> Self {
        let objects = file.hit_objects();
        let own: BTreeSet<_> = self.object_ordinals.iter().filter_map(|ordinal| objects.get(*ordinal)).map(HitObject::line).collect();
        let alone = circles_by_time(file).into_iter().filter(|(_, lines)| matches!(lines.as_slice(), [line] if own.contains(line)));
        self.times = Some(alone.map(|(time, _)| time).collect());
        self
    }

    pub(crate) fn times(&self) -> &[i64] {
        self.times.as_deref().unwrap_or_default()
    }

    pub(crate) fn verified_lines(&self, file: &OsuFile) -> BTreeSet<LineId> {
        if !self.is_for(file) {
            return BTreeSet::new();
        }
        let objects = file.hit_objects();
        self.object_ordinals
            .iter()
            .map(|ordinal| objects.get(*ordinal).filter(|object| owned_circle(object)).map(|object| object.line()))
            .collect::<Option<_>>()
            .unwrap_or_default()
    }

    /// As [`Self::verified_lines`], also for a `file` that osu! saved since and moved by `step` ms:
    /// the one circle that dawsu! could have made at each time.
    pub(crate) fn followed_lines(&self, file: &OsuFile, step: i64) -> BTreeSet<LineId> {
        if self.is_for(file) {
            return self.verified_lines(file);
        }
        let circles = circles_by_time(file);
        self.times()
            .iter()
            .filter_map(|time| match circles.get(&time.saturating_add(step)).map(Vec::as_slice) {
                Some([line]) => Some(*line),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn is_for(&self, file: &OsuFile) -> bool {
        self.map_digest.eq_ignore_ascii_case(&sha256_hex(file.original_bytes()))
    }
}

/// Whether HS mode could have made `object`: a circle in the middle of the screen.
fn owned_circle(object: &HitObject) -> bool {
    matches!(object.kind(), ObjectKind::Circle) && object.x() == 256.0 && object.y() == 192.0
}

/// The circles HS mode could have made, by the whole ms of the song they play at.
pub(crate) fn circles_by_time(file: &OsuFile) -> BTreeMap<i64, Vec<LineId>> {
    let offset = dawsu_hitsounding::lazer::control_points::offset_for(file.format_version());
    let mut circles = BTreeMap::<i64, Vec<LineId>>::new();
    for object in file.hit_objects().iter().filter(|object| owned_circle(object)) {
        circles.entry((object.time() + offset).round() as i64).or_default().push(object.line());
    }
    circles
}
