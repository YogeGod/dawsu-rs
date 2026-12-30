//! One wire format for saved sessions and crash recovery. Keep the filename
//! and digest even if the original file is currently unavailable.
use super::{lane_identity, lane_key};
use dawsu_hitsounding::choke::{Rule, Rules};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedRule {
    sample: String,
    digest: String,
    triggers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Staged(#[serde(with = "super::choke")] pub(crate) Rules);

impl super::SessionSettings {
    pub(crate) fn has_stop_rules(&self) -> bool {
        !self.choke_rules.is_empty() || self.gain_recovery.as_ref().is_some_and(|r| r.staged_rules.is_some())
    }
}

fn validate(sample: &str, digest: &str, has_triggers: bool) -> Result<(), String> {
    crate::pending::bare_name(sample)?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) || !has_triggers {
        return Err("Invalid sample stop rule".into());
    }
    Ok(())
}

pub(crate) fn serialize<S: Serializer>(rules: &Rules, serializer: S) -> Result<S::Ok, S::Error> {
    for (sample, rule) in rules {
        validate(sample, &rule.digest, !rule.triggers.is_empty()).map_err(serde::ser::Error::custom)?;
        if rule.triggers.iter().any(|lane| lane_identity(&lane_key(lane)).as_ref() != Some(lane)) {
            return Err(serde::ser::Error::custom("Invalid trigger lane"));
        }
    }
    serializer.collect_seq(rules.iter().map(|(sample, rule)| SavedRule {
        sample: sample.clone(),
        digest: rule.digest.clone(),
        triggers: rule.triggers.iter().map(lane_key).collect(),
    }))
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Rules, D::Error> {
    let mut rules = Rules::new();
    for SavedRule { sample, digest, triggers } in Vec::<SavedRule>::deserialize(deserializer)? {
        validate(&sample, &digest, !triggers.is_empty()).map_err(D::Error::custom)?;
        let mut rule = Rule { digest, triggers: Default::default() };
        for key in triggers {
            let lane = lane_identity(&key).filter(|lane| lane_key(lane) == key).ok_or_else(|| D::Error::custom("Invalid trigger lane"))?;
            if !rule.triggers.insert(lane) {
                return Err(D::Error::custom("Repeated trigger lane"));
            }
        }
        if rules.insert(sample, rule).is_some() {
            return Err(D::Error::custom("Repeated sample stop rule"));
        }
    }
    Ok(rules)
}
