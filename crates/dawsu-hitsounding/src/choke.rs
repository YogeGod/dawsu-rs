//! Directed sample stops in authored song time, before monitoring or export filtering.
use crate::Hitsounds;
use dawsu_foundation::SampleIdentity;
use std::collections::{BTreeMap, BTreeSet};

/// Exact resolved mapset filename to the lanes that stop that sample.
pub type Rules = BTreeMap<String, Rule>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// SHA-256 of the source bytes. The caller verifies it when loading the sample.
    pub digest: String,
    pub triggers: BTreeSet<SampleIdentity>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub after_ms: f64,
    pub trigger: SampleIdentity,
}

/// Original moment index and authored lane, even when several lanes play the same file.
pub type Index = BTreeMap<(usize, SampleIdentity), Cut>;

impl Hitsounds {
    pub fn choke_rules(&self) -> &Rules {
        &self.choke_rules
    }

    pub fn set_choke_rules(&mut self, rules: Rules) {
        self.choke_rules = rules.into();
    }
}

pub fn index(hits: &Hitsounds) -> Index {
    index_for(hits, hits.choke_rules())
}

/// Preview a rule set without changing the document. The renderer caps cuts at natural EOF.
pub fn index_for(hits: &Hitsounds, rules: &Rules) -> Index {
    if rules.is_empty() {
        return Index::new();
    }
    // Resolve each row once. As in cue playback, a hit without a row plays its own identity.
    let sources: BTreeMap<_, _> = hits.lanes().iter().map(|lane| (&lane.identity, lane.plays_as())).collect();
    // Keep one sorted timeline per trigger, shared even when many samples use the same pedal.
    let mut times: BTreeMap<_, Vec<f64>> = rules.values().flat_map(|rule| &rule.triggers).map(|lane| (lane, Vec::new())).collect();
    for moment in hits.moments() {
        for lane in moment.hits() {
            if let Some(events) = times.get_mut(lane) {
                events.push(moment.time().ms());
            }
        }
    }
    for events in times.values_mut() {
        events.sort_unstable_by(f64::total_cmp);
    }

    let mut cuts = Index::new();
    for (i, moment) in hits.moments().iter().enumerate() {
        let at = moment.time().ms();
        for lane in moment.hits() {
            let SampleIdentity::File(name) = sources.get(lane).unwrap_or(lane) else { continue };
            let Some(rule) = rules.get(name) else { continue };
            // The ordered trigger set breaks equal-time ties by exact lane identity.
            let next = rule
                .triggers
                .iter()
                .filter_map(|trigger| {
                    let events = &times[trigger];
                    let pos = events.partition_point(|&time| time <= at);
                    events.get(pos).map(|&time| (time, trigger))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((time, trigger)) = next {
                cuts.insert((i, lane.clone()), Cut { after_ms: time - at, trigger: trigger.clone() });
            }
        }
    }
    cuts
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/choke.rs"]
mod tests;
