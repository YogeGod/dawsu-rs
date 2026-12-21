use crate::model::{Hitsounds, MomentId};
use crate::rules::played_volume;
use dawsu_foundation::{SampleIdentity, SongTime};
use std::collections::BTreeMap;

/// One hit to render: which moment and lane, at which time, with which note and velocity.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderHit {
    pub moment: MomentId,
    pub time: SongTime,
    pub lane: SampleIdentity,
    pub note: u8,
    pub velocity: u8,
}

/// Every hit on a lane with a note, in moment order, for the instrument engine. Recorded strike strength takes precedence. The fallback is
/// the hit's played volume (the rules object, R5) scaled to 0-127, rounded half to even as the old
/// app's `Math.Round`; times are the moments' own. The old app's floor was stable's 8; the played
/// volume's floor here is lazer's 5.
pub fn drum_render_plan(hitsounds: &Hitsounds, notes: &BTreeMap<SampleIdentity, u8>) -> Vec<RenderHit> {
    let mut plan = Vec::new();
    for (i, m) in hitsounds.moments().iter().enumerate() {
        let velocity = (f64::from(played_volume(m.volume())) * 127.0 / 100.0).round_ties_even().clamp(0.0, 127.0) as u8;
        for lane in m.hits() {
            if let Some(&note) = notes.get(lane) {
                plan.push(RenderHit {
                    moment: MomentId(i),
                    time: m.time(),
                    lane: lane.clone(),
                    note,
                    velocity: m.strike(lane).map_or(velocity, |strike| strike.velocity),
                });
            }
        }
    }
    plan
}

/// The distinct (note, velocity) pairs a plan needs rendered, by note then velocity.
pub fn render_keys(plan: &[RenderHit]) -> Vec<(u8, u8)> {
    let keys: std::collections::BTreeSet<(u8, u8)> = plan.iter().map(|p| (p.note, p.velocity)).collect();
    keys.into_iter().collect()
}
