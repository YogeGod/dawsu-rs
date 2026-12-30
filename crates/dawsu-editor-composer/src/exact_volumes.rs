//! Rotate accents: gives chosen hits the volumes of their neighbours and touches no other hit.

use super::{Composer, HitKey, collapse_uniform_moment_volume, default_mode};
use dawsu_hitsounding::MomentId;
use std::collections::BTreeSet;

pub const ROTATE_STEP: &str = "Rotate accents";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeRefusal {
    Gone,
    /// Default hitsounding gives all skin sounds of a moment one volume, so another hit would change too.
    Shared,
}

/// `volumes` moved `later` places through the hits that are not pinned, from the last one back to
/// the first. A negative number moves them earlier.
pub fn rotated(volumes: &[i32], pinned: &[bool], later: i32) -> Vec<i32> {
    let free: Vec<usize> = (0..volumes.len()).filter(|&i| !pinned.get(i).copied().unwrap_or_default()).collect();
    let mut out = volumes.to_vec();
    for (place, &from) in free.iter().enumerate() {
        out[free[(place as i64 + i64::from(later)).rem_euclid(free.len() as i64) as usize]] = volumes[from];
    }
    out
}

impl Composer {
    /// Whether the volume of `key` can change without changing another hit.
    pub fn check_own_volume(&self, key: &HitKey) -> Result<(), VolumeRefusal> {
        let hits = self.hitsounds();
        let moment = hits.moments().get(key.moment).filter(|m| m.has_hit(&key.lane)).ok_or(VolumeRefusal::Gone)?;
        let skin = |lane| default_mode::is_default_skin_lane(hits, lane);
        let shared = self.default_hitsound_mode && skin(&key.lane) && moment.hits().any(|lane| *lane != key.lane && skin(lane));
        if shared { Err(VolumeRefusal::Shared) } else { Ok(()) }
    }

    /// Sets exactly these volumes in one Undo step and returns how many changed. When one of them
    /// can't change, none does.
    pub fn set_own_volumes(&mut self, label: &str, volumes: &[(HitKey, i32)]) -> Result<usize, (HitKey, VolumeRefusal)> {
        let mut changes = Vec::new();
        for (key, volume) in volumes {
            let moment = self.hitsounds().moments().get(key.moment).filter(|m| m.has_hit(&key.lane));
            let before = moment.ok_or_else(|| (key.clone(), VolumeRefusal::Gone))?.hit_volume(&key.lane);
            if before != *volume {
                self.check_own_volume(key).map_err(|why| (key.clone(), why))?;
                changes.push((key, *volume));
            }
        }
        if changes.is_empty() {
            return Ok(0);
        }
        let default_mode = self.default_hitsound_mode;
        self.apply(label, |hits| {
            for (key, volume) in &changes {
                if default_mode {
                    default_mode::set_default_volume(hits, MomentId(key.moment), Some(&key.lane), *volume);
                } else {
                    hits.set_hit_volume(MomentId(key.moment), &key.lane, *volume);
                }
            }
            for moment in changes.iter().map(|(key, _)| key.moment).collect::<BTreeSet<_>>() {
                collapse_uniform_moment_volume(hits, MomentId(moment));
            }
        });
        Ok(changes.len())
    }
}
