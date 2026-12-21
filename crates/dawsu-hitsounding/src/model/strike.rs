//! Editor-only note strength. It never participates in osu! sample encoding.
use super::{Hitsounds, Moment, MomentId, SampleIdentity};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DrumStrike {
    pub velocity: u8,
    pub row_id: Option<String>,
}

impl Moment {
    pub fn strike(&self, lane: &SampleIdentity) -> Option<&DrumStrike> {
        self.strikes.get(lane)
    }

    pub fn has_strikes(&self) -> bool {
        !self.strikes.is_empty()
    }
}

impl Hitsounds {
    pub fn set_strike(&mut self, id: MomentId, lane: &SampleIdentity, strike: DrumStrike) -> bool {
        let Some(moment) = self.moments.get_mut(id.0) else { return false };
        if !moment.has_hit(lane) || !(1..=127).contains(&strike.velocity) || strike.row_id.as_ref().is_some_and(|id| id.trim().is_empty()) {
            return false;
        }
        moment.strikes.insert(lane.clone(), strike);
        true
    }
}
