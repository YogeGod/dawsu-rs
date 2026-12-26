use super::rules::{ObjectTimeIndex, apply_base_rules_for_apply, is_hitnormal, resolve_sample, snapshot_moments};
use super::{BaseLayerTrack, DEFAULT_LENIENCY_MS, MomentSnapshot, SharedBaseLayer, diff_key};
use crate::Application;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, MomentId, Place};
use std::collections::{BTreeMap, BTreeSet};

fn diff_changed_times(before: &MomentSnapshot, after: &MomentSnapshot) -> Vec<i64> {
    let mut changed = Vec::new();
    for (time_ms, prev_hits) in before {
        if after.get(time_ms) != Some(prev_hits) {
            changed.push(*time_ms);
        }
    }
    for time_ms in after.keys() {
        if !before.contains_key(time_ms) {
            changed.push(*time_ms);
        }
    }
    changed.sort_unstable();
    changed.dedup();
    changed
}

#[derive(Debug, Clone)]
enum ExpectedMomentHits {
    Explicit(BTreeMap<SampleIdentity, i32>),
    Emptied,
}

impl ExpectedMomentHits {
    fn matches_moment(&self, hitsounds: &Hitsounds, moment_id: MomentId) -> bool {
        let moment = hitsounds.moment(moment_id);
        match self {
            Self::Explicit(expected) => {
                let mut actual = BTreeMap::new();
                for lane in moment.hits() {
                    actual.insert(lane.clone(), moment.hit_volume(lane).clamp(0, 100));
                }
                &actual == expected
            }
            Self::Emptied => {
                if matches!(moment.place(), Place::NoObject) {
                    moment.hits().next().is_none()
                } else {
                    let mut count = 0usize;
                    let mut all_normal = true;
                    for lane in moment.hits() {
                        count += 1;
                        if !is_hitnormal(lane) {
                            all_normal = false;
                            break;
                        }
                    }
                    count == 1 && all_normal
                }
            }
        }
    }
}

struct EffectiveBaseMatches {
    /// For each matched `(moment_id, matched_ms, base_time_ms)` indexed by `matched_ms` and `base_time_ms`.
    by_time: BTreeMap<i64, (MomentId, i64, i64, ExpectedMomentHits)>,
}

impl EffectiveBaseMatches {
    fn build(hitsounds: &Hitsounds, layer: &SharedBaseLayer, key: &str) -> Self {
        let diff_rules = layer.rules_by_diff.get(key).or_else(|| layer.rules_by_diff.get(&key.to_ascii_lowercase())).map(Vec::as_slice).unwrap_or(&[]);
        let effective_moments = apply_base_rules_for_apply(&layer.moments, diff_rules);
        let index = ObjectTimeIndex::from_hitsounds(hitsounds);

        // Pick closest Base moment per MomentId, matching `shared_base_apply_to_current`.
        let mut best_by_moment: BTreeMap<usize, (MomentId, f64, i64, i64, ExpectedMomentHits)> = BTreeMap::new();
        for base_moment in &effective_moments {
            let Some((moment_id, matched_ms)) = index.find_nearest(base_moment.time_ms, DEFAULT_LENIENCY_MS) else {
                continue;
            };
            let expected = if base_moment.hits.is_empty() {
                ExpectedMomentHits::Emptied
            } else {
                let mut map = BTreeMap::new();
                for hit in &base_moment.hits {
                    if let Some(identity) = resolve_sample(&hit.sample) {
                        map.insert(identity, i32::from(hit.volume.min(100)));
                    }
                }
                if map.is_empty() {
                    continue;
                }
                ExpectedMomentHits::Explicit(map)
            };
            let dist = (hitsounds.moment(moment_id).time().ms() - base_moment.time_ms as f64).abs();
            let replace = best_by_moment.get(&moment_id.0).is_none_or(|(_, prev_dist, _, _, _)| dist < *prev_dist);
            if replace {
                best_by_moment.insert(moment_id.0, (moment_id, dist, matched_ms, base_moment.time_ms, expected));
            }
        }

        let mut by_time = BTreeMap::new();
        for (moment_id, _, matched_ms, base_ms, expected) in best_by_moment.into_values() {
            by_time.insert(matched_ms, (moment_id, matched_ms, base_ms, expected.clone()));
            by_time.entry(base_ms).or_insert((moment_id, matched_ms, base_ms, expected));
        }
        Self { by_time }
    }

    fn matches_at(&self, hitsounds: &Hitsounds, time_ms: i64) -> Option<(i64, i64)> {
        let (moment_id, matched_ms, base_ms, expected) = self.by_time.get(&time_ms)?;
        expected.matches_moment(hitsounds, *moment_id).then_some((*matched_ms, *base_ms))
    }
}

fn prune_matching_overrides(layer: &mut SharedBaseLayer, key: &str, hitsounds: &Hitsounds) -> bool {
    let Some(existing) = layer.overrides_by_diff.get(key) else {
        return false;
    };
    if existing.is_empty() {
        layer.overrides_by_diff.remove(key);
        return true;
    }
    let matches = EffectiveBaseMatches::build(hitsounds, layer, key);
    let mut to_remove = BTreeSet::new();
    for &time_ms in existing {
        if let Some((matched_ms, base_ms)) = matches.matches_at(hitsounds, time_ms) {
            to_remove.insert(matched_ms);
            to_remove.insert(base_ms);
        }
    }
    if to_remove.is_empty() {
        return false;
    }
    let Some(overrides) = layer.overrides_by_diff.get_mut(key) else {
        return false;
    };
    let before = overrides.len();
    for t in to_remove {
        overrides.remove(&t);
    }
    let changed = overrides.len() != before;
    if overrides.is_empty() {
        layer.overrides_by_diff.remove(key);
    }
    changed
}

impl Application {
    pub(crate) fn invalidate_shared_base(&mut self) {
        self.doc_session.base_layer.track = None;
        self.doc_session.base_layer.cache.invalidate();
        self.jobs.async_jobs.shared_base_scan.clear();
    }

    pub(crate) fn sync_shared_base_track(&mut self) {
        if self.doc_session.document.is_none() {
            self.invalidate_shared_base();
            return;
        }
        if self.load_base_for_write().is_err() {
            self.doc_session.base_layer.track = None;
            return;
        }
        self.sync_shared_base_track_from_cache();
    }

    pub(super) fn sync_shared_base_track_from_cache(&mut self) {
        let Some(document) = self.doc_session.document.as_ref() else {
            self.doc_session.base_layer.track = None;
            return;
        };
        let enabled = matches!(self.doc_session.base_layer.cache.cached_layer.as_ref(), Some(layer) if layer.enabled);
        if !enabled {
            self.doc_session.base_layer.track = None;
            return;
        }
        self.doc_session.base_layer.track = Some(BaseLayerTrack {
            path: document.path.clone(),
            version: document.composer.history.version(),
            snapshot: snapshot_moments(document.composer.hitsounds()),
        });
    }

    /// Resyncs the tracked Shared Base snapshot after Undo or a jump back in the History without
    /// recording new overrides, and prunes any overrides on the current difficulty whose
    /// restored hits now match the effective Shared Base output.
    pub(crate) fn resync_shared_base_track_snapshot(&mut self) {
        let Some(document) = self.doc_session.document.as_ref() else {
            self.invalidate_shared_base();
            return;
        };
        let enabled = matches!(self.doc_session.base_layer.cache.cached_layer.as_ref(), Some(layer) if layer.enabled);
        if !enabled {
            self.doc_session.base_layer.track = None;
            return;
        }
        let doc_path = document.path.clone();
        let version = document.composer.history.version();
        let key = diff_key(document);
        let current_snapshot = snapshot_moments(document.composer.hitsounds());
        let has_overrides =
            self.doc_session.base_layer.cache.cached_layer.as_ref().and_then(|l| l.overrides_by_diff.get(&key)).is_some_and(|set| !set.is_empty());

        if has_overrides
            && let Ok((mapset_root, path, Some(mut layer))) = self.load_base_for_write()
            && layer.enabled
        {
            let pruned = {
                let Some(doc) = self.doc_session.document.as_ref() else {
                    return;
                };
                prune_matching_overrides(&mut layer, &key, doc.composer.hitsounds())
            };
            if pruned && self.keep_base_and_update_cache(mapset_root, path, layer).is_ok() {
                self.bump_view_revision();
            }
        }

        self.doc_session.base_layer.track = Some(BaseLayerTrack { path: doc_path, version, snapshot: current_snapshot });
    }

    /// Notes the moments that were changed by hand since the last call: Apply leaves them alone.
    pub(crate) fn record_shared_base_overrides_if_needed(&mut self) {
        // What can't be noted now is noted at the next call.
        let _ = self.record_shared_base_overrides();
    }

    /// The same, but fails when a change can't be noted.
    pub(super) fn record_shared_base_overrides(&mut self) -> Result<(), String> {
        let Some(document) = self.doc_session.document.as_ref() else {
            self.invalidate_shared_base();
            return Ok(());
        };
        let version = document.composer.history.version();
        if let Some(track) = self.doc_session.base_layer.track.as_ref()
            && track.path == document.path
            && track.version == version
        {
            return Ok(());
        }
        let doc_path = document.path.clone();
        let key = diff_key(document);

        // Without an enabled Base there is nothing to record: check that before the full-map
        // snapshot, which this runs from every poll while no Base is tracked (perf/hit-placement).
        let (mapset_root, path, layer) = self.load_base_for_write()?;
        let Some(mut layer) = layer.filter(|layer| layer.enabled) else {
            self.doc_session.base_layer.track = None;
            return Ok(());
        };
        let Some(document) = self.doc_session.document.as_ref() else { return Ok(()) };
        let current_snapshot = snapshot_moments(document.composer.hitsounds());
        let changed = match self.doc_session.base_layer.track.as_ref() {
            Some(track) if track.path == doc_path => diff_changed_times(&track.snapshot, &current_snapshot),
            _ => Vec::new(),
        };
        if !changed.is_empty() {
            let dirty = {
                let Some(doc) = self.doc_session.document.as_ref() else {
                    return Ok(());
                };
                let hitsounds = doc.composer.hitsounds();
                let matches = EffectiveBaseMatches::build(hitsounds, &layer, &key);
                let mut inserted_or_removed = false;
                for time_ms in changed {
                    if let Some((matched_ms, base_ms)) = matches.matches_at(hitsounds, time_ms) {
                        if let Some(overrides) = layer.overrides_by_diff.get_mut(&key) {
                            let had_matched = overrides.remove(&matched_ms);
                            let had_base = overrides.remove(&base_ms);
                            let had_time = overrides.remove(&time_ms);
                            if had_matched || had_base || had_time {
                                inserted_or_removed = true;
                            }
                            if overrides.is_empty() {
                                layer.overrides_by_diff.remove(&key);
                            }
                        }
                    } else {
                        let overrides = layer.overrides_by_diff.entry(key.clone()).or_default();
                        if overrides.insert(time_ms) {
                            inserted_or_removed = true;
                        }
                    }
                }
                inserted_or_removed
            };
            if dirty {
                self.keep_base_and_update_cache(mapset_root, path, layer)?;
                self.bump_view_revision();
            }
        }
        self.doc_session.base_layer.track = Some(BaseLayerTrack { path: doc_path, version, snapshot: current_snapshot });
        Ok(())
    }
}
