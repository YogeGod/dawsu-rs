//! Capture in the disk order used by recovery, leaving live editing IDs unchanged.
use super::{
    DiskOrder, Document, Hitsounds, Sample, SavedRules, Working, WorkingApplied, WorkingHits, WorkingMoment, WorkingPlacement, WorkingSnapshot, tick_changes,
};

use super::{SampleSet, SetValue};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
struct Bank(#[serde(with = "SetValue")] SampleSet);

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SavedBody {
    index: usize,
    start_bits: u64,
    set: Option<Bank>,
    volume: i32,
    whistle: bool,
    whistle_set: Option<Bank>,
    whistle_lane: Sample,
}

impl SavedBody {
    pub(super) fn restore(&self, hits: &mut Hitsounds) -> Result<(), String> {
        if hits.bodies().get(self.index).is_none_or(|b| b.start().ms().to_bits() != self.start_bits) {
            return Err("The recovered slider does not match the difficulty.".into());
        }
        hits.set_body_state(
            self.index,
            dawsu_hitsounding::BodyState {
                set: self.set.as_ref().map(|b| b.0),
                volume: self.volume,
                whistle: self.whistle,
                whistle_set: self.whistle_set.as_ref().map(|b| b.0),
                whistle_lane: self.whistle_lane.0.clone(),
            },
        );
        Ok(())
    }
}

impl WorkingSnapshot {
    pub(super) fn capture(document: &Document) -> Self {
        Self {
            saved_rate: document.written.samples_match_playback_rate(),
            saved_rules: !document.written.choke_rules().is_empty(),
            hits: document.composer.hitsounds().clone(),
            disk_order: document.recovery_order.clone(),
            row_order: document.composer.lanes.clone(),
            dirty: document.composer.dirty(),
            hs_mode: document.hs_mode,
            ticks: tick_changes(document),
        }
    }

    pub(super) fn to_working(&self) -> Working {
        let mut hits = WorkingHits::capture(&self.hits, &self.disk_order);
        // A pending edit can undo the last Save and match the original difficulty again.
        if self.saved_rate != self.hits.samples_match_playback_rate() {
            hits.samples_match_playback_rate = Some(self.hits.samples_match_playback_rate());
        }
        if self.saved_rules && hits.choke_rules.is_none() {
            hits.choke_rules = Some(SavedRules(Default::default()));
        }
        Working { hits, row_order: self.row_order.iter().cloned().map(Sample).collect(), dirty: self.dirty, hs_mode: self.hs_mode, ticks: self.ticks.clone() }
    }
}

impl WorkingHits {
    pub(super) fn capture(hits: &Hitsounds, disk_order: &DiskOrder) -> Self {
        // Reanchoring appends new objects and leaves orphans in their old slots.
        // Serialize in decompile order, including ties, then keep loose hits in edit order.
        let mut order: Vec<_> = (0..hits.moments().len()).collect();
        if !disk_order.is_empty() {
            order.sort_by_key(|&i| disk_order.get(&hits.moments()[i].place()).copied().unwrap_or(usize::MAX));
        }
        let mut saved_index = vec![0; order.len()];
        for (new, &old) in order.iter().enumerate() {
            saved_index[old] = new;
        }
        Self {
            samples_match_playback_rate: hits.sample_rate_override(),
            choke_rules: (!hits.choke_rules().is_empty()).then(|| super::SavedRules(hits.choke_rules().clone())),
            bodies: hits
                .bodies()
                .iter()
                .enumerate()
                .filter(|(_, body)| body.is_changed())
                .map(|(index, body)| {
                    let state = body.state();
                    SavedBody {
                        index,
                        start_bits: body.start().ms().to_bits(),
                        set: state.set.map(Bank),
                        volume: state.volume,
                        whistle: state.whistle,
                        whistle_set: state.whistle_set.map(Bank),
                        whistle_lane: Sample(state.whistle_lane),
                    }
                })
                .collect(),
            lanes: hits.lanes().iter().map(|lane| Sample(lane.identity.clone())).collect(),
            lane_slots: Some(hits.lane_slots().map(|(source, slot)| (Sample(source.clone()), Sample(slot.clone()))).collect()),
            moments: order
                .into_iter()
                .map(|i| {
                    let moment = &hits.moments()[i];
                    let volume = moment.volume();
                    let volumes: Vec<i32> = moment.hits().map(|lane| moment.hit_volume(lane)).collect();
                    let hit_volumes = if volumes.iter().any(|&v| v != volume) { volumes } else { Vec::new() };
                    let strikes = if moment.has_strikes() { moment.hits().map(|lane| moment.strike(lane).cloned()).collect() } else { Vec::new() };
                    WorkingMoment { strikes, time_bits: moment.time().ms().to_bits(), volume, hits: moment.hits().cloned().map(Sample).collect(), hit_volumes }
                })
                .collect(),
            placements: hits
                .placements()
                .iter()
                .map(|p| WorkingPlacement {
                    id: p.id,
                    set_id: p.set_id.clone(),
                    set_digest: p.set_digest.clone(),
                    accepted_digest: p.accepted_digest.clone(),
                    moment: saved_index[p.moment.0],
                    gain: p.gain,
                    applied: p
                        .applied
                        .iter()
                        .map(|a| WorkingApplied { member_id: a.member_id.clone(), lane: Sample(a.lane.clone()), volume: a.volume, added: a.added })
                        .collect(),
                })
                .collect(),
        }
    }
}
