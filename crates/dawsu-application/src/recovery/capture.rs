//! Capture in the disk order used by recovery, leaving live editing IDs unchanged.
use super::{DiskOrder, Hitsounds, Sample, WorkingApplied, WorkingHits, WorkingMoment, WorkingPlacement};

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
            lanes: hits.lanes().iter().map(|lane| Sample(lane.identity.clone())).collect(),
            moments: order
                .into_iter()
                .map(|i| {
                    let moment = &hits.moments()[i];
                    let volume = moment.volume();
                    let volumes: Vec<i32> = moment.hits().map(|lane| moment.hit_volume(lane)).collect();
                    let hit_volumes = if volumes.iter().any(|&v| v != volume) { volumes } else { Vec::new() };
                    WorkingMoment { time_bits: moment.time().ms().to_bits(), volume, hits: moment.hits().cloned().map(Sample).collect(), hit_volumes }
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
