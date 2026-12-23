//! Each overview hit's lanes (R-OVX-REGIONS): the Overview screen draws a difficulty's lanes in
//! miniature, as the editor's Objects overview strip does (`overview_dots`). A lane's slot is the
//! order it first sounds in, over the moments sorted by time (the scene's moment order).

use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::Hitsounds;
use std::collections::HashMap;

/// Lane slots one hit can name. A difficulty with more lanes puts every later lane on the last
/// slot (the Overview shows at most 10 lane rows anyway).
pub const MASK_LANES: usize = 64;

/// One overview hit: `(time ms, volume 0-100, lane slots as a bit mask)`. Bit `n` is the `n`th
/// lane to sound in the difficulty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverviewHit(pub f64, pub u8, pub u64);

impl OverviewHit {
    /// The hit's lane slots, lowest first.
    pub fn lanes(&self) -> impl Iterator<Item = usize> {
        let mask = self.2;
        (0..MASK_LANES).filter(move |bit| mask & (1u64 << bit) != 0)
    }
}

/// The difficulty's lane count: the highest lane slot any hit uses, plus one (at most
/// `MASK_LANES`).
pub fn lane_count(hits: &[OverviewHit]) -> usize {
    let all = hits.iter().fold(0u64, |acc, h| acc | h.2);
    MASK_LANES - all.leading_zeros() as usize
}

impl super::DiffSummary {
    /// This difficulty's lane count (`lane_count` over its hits).
    pub fn lane_count(&self) -> usize {
        lane_count(&self.hits)
    }
}

/// `(time ms, volume clamped to 0-100, lane slots)` per moment, in `moments()` order, and the
/// lanes' sounds in slot order. Past `MASK_LANES` lanes the last slot names its first lane only.
pub(crate) fn hits_and_lanes_of(h: &Hitsounds) -> (Vec<OverviewHit>, Vec<SampleIdentity>) {
    let moments = h.moments();
    let mut by_time: Vec<usize> = (0..moments.len()).collect();
    // Stable: moments at one time keep their order, as the scene sorts them.
    by_time.sort_by(|&a, &b| moments[a].time().ms().total_cmp(&moments[b].time().ms()));
    let mut slots: HashMap<&SampleIdentity, usize> = HashMap::new();
    let mut lanes = Vec::new();
    for &i in &by_time {
        for lane in moments[i].hits() {
            let next = slots.len();
            slots.entry(lane).or_insert_with(|| {
                if next < MASK_LANES {
                    lanes.push(lane.clone());
                }
                next
            });
        }
    }
    let hits = moments
        .iter()
        .map(|m| {
            let mask = m.hits().filter_map(|lane| slots.get(lane)).fold(0u64, |acc, &slot| acc | 1u64 << slot.min(MASK_LANES - 1));
            OverviewHit(m.time().ms(), m.volume().clamp(0, 100) as u8, mask)
        })
        .collect();
    (hits, lanes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lane_count_is_the_highest_slot_plus_one() {
        assert_eq!(lane_count(&[]), 0);
        assert_eq!(lane_count(&[OverviewHit(0.0, 50, 0)]), 0);
        assert_eq!(lane_count(&[OverviewHit(0.0, 50, 0b1), OverviewHit(1.0, 50, 0b100)]), 3);
        assert_eq!(OverviewHit(0.0, 50, 0b101).lanes().collect::<Vec<_>>(), vec![0, 2]);
        assert_eq!(lane_count(&[OverviewHit(0.0, 50, 1u64 << 63)]), MASK_LANES);
    }
}
