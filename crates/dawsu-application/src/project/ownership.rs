//! Which circles of a difficulty dawsu! made in Hitsounding mode. Only those leave the map when
//! their last hit is erased.

use crate::gain_recovery::follow::{Key, Point, matched, numbers};
use dawsu_foundation::digest::sha256_hex;
use dawsu_osu_format::{HitObject, LineId, ObjectKind, OsuFile};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HsCircleOwnership {
    pub(super) map_digest: String,
    pub(super) object_ordinals: Vec<usize>,
    /// When each circle plays, in whole ms of the song, to find it again after osu! saved the map.
    /// Empty for one that shares its ms with another. Only the session has them. Older builds
    /// ignore the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) times: Option<Vec<Option<i64>>>,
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

    /// Of a difficulty that dawsu! makes from another one: all of its circles. `bytes` is the file as
    /// it is written.
    pub(crate) fn of_generated(file: &OsuFile, bytes: &[u8]) -> Option<Self> {
        let circles = circles_by_time(file).into_values().flatten().collect();
        Self::capture(file, bytes, &circles).map(|made| made.with_times(file))
    }

    /// Notes when the circles play in `file`, the one they were captured in. Of two circles at one
    /// time nothing could tell later which one dawsu! made, so such a time is left out.
    pub(crate) fn with_times(mut self, file: &OsuFile) -> Self {
        let objects = file.hit_objects();
        let alone: HashMap<_, _> = circles_by_time(file).into_iter().filter(|(_, lines)| lines.len() == 1).map(|(time, lines)| (lines[0], time)).collect();
        self.times = Some(self.object_ordinals.iter().map(|ordinal| alone.get(&objects.get(*ordinal)?.line()).copied()).collect());
        self
    }

    /// Each circle that was alone at its time.
    pub(crate) fn points(&self) -> impl Iterator<Item = Point> + '_ {
        let circles = self.object_ordinals.iter().zip(self.times.iter().flatten());
        circles.filter_map(|(ordinal, time)| Some(Point { time: (*time)? as f64, object: *ordinal, key: Key::Circle }))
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

    /// As [`Self::verified_lines`], also for a `file` that osu! saved since, and of which it moved
    /// all or a later part by `step` ms: the one circle that dawsu! could have made at each time.
    pub(crate) fn followed_lines(&self, file: &OsuFile, step: i64) -> BTreeSet<LineId> {
        if self.is_for(file) {
            return self.verified_lines(file);
        }
        let (objects, now) = (file.hit_objects(), circle_points(file));
        let recorded: Vec<_> = self.points().collect();
        matched(&recorded, &now, step).into_iter().flatten().map(|found| objects[now[found].object].line()).collect()
    }

    pub(crate) fn is_for(&self, file: &OsuFile) -> bool {
        self.map_digest.eq_ignore_ascii_case(&sha256_hex(file.original_bytes()))
    }
}

/// Whether HS mode could have made `object`: a circle in the middle of the screen.
fn owned_circle(object: &HitObject) -> bool {
    matches!(object.kind(), ObjectKind::Circle) && object.x() == 256.0 && object.y() == 192.0
}

/// The circles HS mode could have made, to find those among them that it did make.
pub(crate) fn circle_points(file: &OsuFile) -> Vec<Point> {
    let numbers = numbers(file);
    let circles = circles_by_time(file).into_iter().flat_map(|(time, lines)| lines.into_iter().map(move |line| (time, line)));
    circles.map(|(time, line)| Point { time: time as f64, object: numbers[&line], key: Key::Circle }).collect()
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
