use super::rules::{ObjectTimeIndex, apply_base_rules_for_apply, is_hitnormal, resolve_sample, snapshot_moments};
use super::{BaseLayerTrack, DEFAULT_LENIENCY_MS, MomentSnapshot, Owed, SharedBaseLayer, diff_key};
use crate::Application;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, MomentId, Place};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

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

/// Whether another program keeps the file from being replaced. A write would wait for it.
fn is_held(path: &Path) -> bool {
    let mut options = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Replacing a file also needs the right to delete it.
        const GENERIC_WRITE_AND_DELETE: u32 = 0x4001_0000;
        options.access_mode(GENERIC_WRITE_AND_DELETE);
    }
    #[cfg(not(windows))]
    options.write(true);
    options.open(path).is_err_and(|error| error.kind() != std::io::ErrorKind::NotFound)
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
        if self.refresh_base_layer_cache_from_disk().is_err() {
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
            owed: false,
        });
    }

    /// Resyncs the tracked Shared Base snapshot after Undo, Redo, or History jump without
    /// recording new overrides, and prunes any overrides on the current difficulty whose
    /// restored hits now match the effective Shared Base output. While a change is owed, this is
    /// an edit like any other: a new snapshot would forget that change.
    pub(crate) fn resync_shared_base_track_snapshot(&mut self) {
        let Some(document) = self.doc_session.document.as_ref() else {
            self.invalidate_shared_base();
            return;
        };
        if self.doc_session.base_layer.track.as_ref().is_some_and(|track| track.owed) {
            return self.record_shared_base_overrides_if_needed();
        }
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
            if pruned && self.save_base_and_update_cache(mapset_root, path, layer).is_ok() {
                self.bump_view_revision();
            }
        }

        self.doc_session.base_layer.track = Some(BaseLayerTrack { path: doc_path, version, snapshot: current_snapshot, owed: false });
    }

    pub(crate) fn record_shared_base_overrides_if_needed(&mut self) {
        let _ = self.note_shared_base_overrides(Owed::NextEdit);
    }

    /// Keeps the old snapshot, so the change is still seen as new.
    fn owe_shared_base_change(&mut self, path: &Path, version: u64) {
        if let Some(track) = self.doc_session.base_layer.track.as_mut().filter(|track| track.path == path) {
            (track.version, track.owed) = (version, true);
        }
    }

    /// Notes in the Shared Base file which hits were changed by hand since the last time.
    pub(crate) fn note_shared_base_overrides(&mut self, when: Owed) -> Result<(), String> {
        let Some(document) = self.doc_session.document.as_ref() else {
            self.invalidate_shared_base();
            return Ok(());
        };
        let version = document.composer.history.version();
        let track = self.doc_session.base_layer.track.as_ref().filter(|track| track.path == document.path);
        let owed = track.is_some_and(|track| track.owed);
        if track.is_some_and(|track| track.version == version) && (!owed || when == Owed::NextEdit) {
            return Ok(());
        }
        let doc_path = document.path.clone();
        let key = diff_key(document);

        if owed && when != Owed::Wait && self.shared_base_location().is_ok_and(|(_, path)| is_held(&path)) {
            self.owe_shared_base_change(&doc_path, version);
            return Ok(());
        }
        // Without an enabled Base there is nothing to record: check that before the full-map
        // snapshot, which this runs from every poll while no Base is tracked (perf/hit-placement).
        let (mapset_root, path, mut layer) = match self.load_base_for_write() {
            Ok((mapset_root, path, Some(layer))) if layer.enabled => (mapset_root, path, layer),
            Ok(_) => {
                self.doc_session.base_layer.track = None;
                return Ok(());
            }
            Err(error) => {
                self.owe_shared_base_change(&doc_path, version);
                return Err(error);
            }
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
                if let Err(error) = self.save_base_and_update_cache(mapset_root, path, layer) {
                    self.owe_shared_base_change(&doc_path, version);
                    return Err(error);
                }
                self.bump_view_revision();
            }
        }
        self.doc_session.base_layer.track = Some(BaseLayerTrack { path: doc_path, version, snapshot: current_snapshot, owed: false });
        Ok(())
    }
}
