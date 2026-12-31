//! Moving many hits to other lanes at once, with everything that belongs to them.
use super::{Hitsounds, Moment, MomentId, SampleIdentity};
use dawsu_foundation::SongTime;

impl Hitsounds {
    /// Moves every hit that `target` names a lane for, with its volume, color, strength and sound
    /// set link. All hits of a moment are lifted before any is put down, so lanes can swap. When a
    /// hit would land on another one nothing changes, and the time is the error. Gives the number
    /// of hits moved.
    pub fn move_hits_to(&mut self, target: impl Fn(&Moment, &SampleIdentity) -> Option<SampleIdentity>) -> Result<usize, SongTime> {
        self.move_hits_at(|_, moment, lane| target(moment, lane))
    }

    /// [`Self::move_hits_to`] for edits of single hits: two moments can have the same time, so
    /// `target` also gets the moment's id.
    pub fn move_hits_at(&mut self, target: impl Fn(MomentId, &Moment, &SampleIdentity) -> Option<SampleIdentity>) -> Result<usize, SongTime> {
        let mut all = Vec::new();
        for (at, moment) in self.moments.iter().enumerate() {
            let moves: Vec<_> =
                moment.hits.iter().filter_map(|lane| Some((lane.clone(), target(MomentId(at), moment, lane).filter(|new| new != lane)?))).collect();
            for (i, (_, new)) in moves.iter().enumerate() {
                let stays = moment.has_hit(new) && !moves.iter().any(|(old, _)| old == new);
                if stays || moves[..i].iter().any(|(_, other)| other == new) {
                    return Err(moment.time);
                }
            }
            if !moves.is_empty() {
                all.push((at, moves));
            }
        }
        let mut count = 0;
        for (at, moves) in all {
            count += moves.len();
            for (_, new) in &moves {
                self.ensure_lane(new);
            }
            let moment = &mut self.moments[at];
            let lifted: Vec<_> = moves
                .iter()
                .map(|(old, new)| {
                    let volume = moment.hit_volume(old);
                    moment.hits.remove(old);
                    moment.hit_volumes.remove(old);
                    (new.clone(), volume, moment.hit_colors.remove(old), moment.strikes.remove(old))
                })
                .collect();
            for (new, volume, color, strike) in lifted {
                moment.hits.insert(new.clone());
                moment.set_hit_volume(&new, volume);
                if let Some(color) = color {
                    moment.hit_colors.insert(new.clone(), color);
                }
                if let Some(strike) = strike {
                    moment.strikes.insert(new, strike);
                }
            }
            for applied in self.placements.iter_mut().filter(|p| p.moment.0 == at).flat_map(|p| &mut p.applied) {
                if let Some((_, new)) = moves.iter().find(|(old, _)| *old == applied.lane) {
                    applied.lane = new.clone();
                }
            }
        }
        Ok(count)
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-hitsounding/unit/model/hit_moves.rs"]
mod tests;
