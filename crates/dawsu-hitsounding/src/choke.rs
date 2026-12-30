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
mod tests {
    use super::*;
    use crate::{Lane, LaneSource, Moment, MomentId, Place, test_hits};
    use dawsu_foundation::{Hitsound, SampleSet, SongTime};
    use dawsu_osu_format::OsuFile;

    fn file(name: &str) -> SampleIdentity {
        SampleIdentity::File(name.into())
    }

    fn empty() -> Hitsounds {
        test_hits::dec(&OsuFile::read(b"osu file format v14\n[HitObjects]\n".to_vec()).file)
    }

    fn at(ms: f64, lanes: &[SampleIdentity]) -> Moment {
        Moment::new(SongTime::from_ms(ms), Place::NoObject, 80, lanes.iter().cloned().collect())
    }

    fn rules(lanes: &[SampleIdentity]) -> Rules {
        Rules::from([("Open.wav".into(), Rule { digest: "ab".repeat(32), triggers: lanes.iter().cloned().collect() })])
    }

    #[test]
    fn unsorted_overlaps_choose_first_strictly_later_trigger_and_stable_tie() {
        let mut hits = empty();
        let open = file("Open.wav");
        let closed = file("closed.wav");
        let pedal = file("pedal.wav");
        hits.moments = vec![
            at(30., std::slice::from_ref(&closed)),
            at(12., &[open.clone(), file("snare.wav")]),
            at(15.5, std::slice::from_ref(&pedal)),
            at(10., &[open.clone(), closed.clone()]),
            at(15.5, &[closed.clone(), open.clone()]),
            at(31., std::slice::from_ref(&open)),
        ];
        hits.set_choke_rules(rules(&[pedal.clone(), closed.clone()]));
        let cuts = index(&hits);
        assert_eq!(cuts.len(), 3);
        assert_eq!(cuts[&(1, open.clone())], Cut { after_ms: 3.5, trigger: closed.clone() });
        assert_eq!(cuts[&(3, open.clone())].after_ms, 5.5);
        assert_eq!(cuts[&(4, open.clone())].after_ms, 14.5);
        hits.remove_hit(MomentId(4), &closed);
        assert_eq!(index(&hits)[&(1, open.clone())].trigger, pedal);
        hits.remove_hit(MomentId(2), &pedal);
        assert_eq!(index(&hits)[&(1, open.clone())].after_ms, 18.);
        hits.remove_hit(MomentId(0), &closed);
        assert!(index(&hits).is_empty());
        assert!(!hits.choke_rules().is_empty());
    }

    #[test]
    fn one_pedal_stops_multiple_samples_and_multiple_rows_of_the_same_sample() {
        let mut hits = empty();
        let alias = file("alias");
        let pedal = file("pedal.wav");
        hits.lanes.push(Lane { identity: alias.clone(), source: LaneSource::File("Open.wav".into()) });
        hits.moments = vec![at(5., &[file("Open.wav"), alias, file("crash.wav")]), at(10., std::slice::from_ref(&pedal))];
        let mut draft = rules(std::slice::from_ref(&pedal));
        draft.insert("crash.wav".into(), Rule { digest: "dc".repeat(32), triggers: [pedal.clone()].into() });
        let cuts = index_for(&hits, &draft);
        assert_eq!(cuts.len(), 3);
        assert!(cuts.values().all(|cut| cut.after_ms == 5. && cut.trigger == pedal));
    }

    #[test]
    fn draft_resolves_target_aliases_but_matches_trigger_slots_exactly() {
        let mut hits = empty();
        let slot = |n| test_hits::std(SampleSet::Normal, Hitsound::Clap, n);
        let open = file("Open.wav");
        hits.lanes = vec![
            Lane { identity: slot(2), source: LaneSource::File("Open.wav".into()) },
            Lane { identity: open.clone(), source: LaneSource::Skin },
            Lane { identity: slot(3), source: LaneSource::File("pedal.wav".into()) },
            Lane { identity: slot(4), source: LaneSource::File("pedal.wav".into()) },
        ];
        hits.moments = vec![at(1., &[slot(2), open, file("open.wav")]), at(2., &[slot(3)]), at(3., &[slot(4)])];
        let draft = rules(&[slot(4)]);
        assert_eq!(index_for(&hits, &draft), Index::from([((0, slot(2)), Cut { after_ms: 2., trigger: slot(4) })]));
        assert!(index(&hits).is_empty());
    }
}
