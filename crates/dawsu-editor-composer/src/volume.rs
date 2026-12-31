use super::{Composer, HitKey, MomentId, SampleIdentity, collapse_uniform_moment_volume, default_mode};
use std::collections::BTreeSet;

impl Composer {
    /// Applies volume at the selected hit moments. A lane scope uses logical slot identities.
    /// The result is kept between 5 and 100.
    pub fn volume_for_lanes(&mut self, value: i32, relative: bool, lanes: Option<&BTreeSet<SampleIdentity>>) -> bool {
        let default_mode = self.default_hitsound_mode;
        let hits = self.hitsounds();
        let moments: BTreeSet<_> =
            self.selected.items().iter().filter_map(|key| hits.moments().get(key.moment)?.has_hit(&key.lane).then_some(key.moment)).collect();
        let edit = |before: i32| {
            let desired = if relative { before.saturating_add(value) } else { value };
            // An edit never leaves a volume under 5%: osu! plays nothing quieter (R5) and Save
            // writes nothing lower (R15), so the screen would show a number nothing uses.
            desired.clamp(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR, 100)
        };
        let mut shared = Vec::new();
        let mut moved = Vec::new();
        let mut individual = Vec::new();
        let mut default_edits = Vec::new();
        for index in moments {
            let id = MomentId(index);
            let moment = hits.moment(id);
            let picked = |lane: &SampleIdentity| match lanes {
                Some(lanes) => lanes.contains(hits.lane_slot(lane).unwrap_or(lane)),
                None => self.selected.contains(&HitKey { moment: index, lane: lane.clone() }),
            };
            if default_mode {
                // The skin hits as one group, a kept hit only when picked; each from its own volume.
                let edits: Vec<_> = default_mode::volume_targets(hits, id, Some(&picked))
                    .into_iter()
                    .map(|lane| {
                        let after = edit(moment.hit_volume(&lane));
                        (lane, after)
                    })
                    .filter(|(lane, after)| *after != moment.hit_volume(lane))
                    .collect();
                if !edits.is_empty() {
                    default_edits.push((id, edits));
                }
            } else if let Some(lanes) = lanes {
                for lane in moment.hits() {
                    let before = moment.hit_volume(lane);
                    let after = edit(before);
                    if lanes.contains(hits.lane_slot(lane).unwrap_or(lane)) && after != before {
                        individual.push((id, lane.clone(), after));
                    }
                }
            } else {
                let volume = edit(moment.volume());
                if !relative || !moment.has_hit_volume_overrides() {
                    if volume != moment.reference_volume() {
                        moved.push((id, volume));
                    }
                    continue;
                }
                let volumes: Vec<_> = moment
                    .hits()
                    .map(|lane| {
                        let before = moment.hit_volume(lane);
                        (lane, before, edit(before))
                    })
                    .collect();
                if volumes.iter().any(|(_, before, after)| before != after) {
                    shared.push((id, volume));
                    individual.extend(volumes.into_iter().filter(|(_, _, after)| *after != volume).map(|(lane, _, after)| (id, lane.clone(), after)));
                }
            }
        }
        if shared.is_empty() && moved.is_empty() && individual.is_empty() && default_edits.is_empty() {
            return false;
        }
        self.apply("Change volume", |hits| {
            for (id, edits) in default_edits {
                default_mode::set_default_volumes(hits, id, &edits);
            }
            for (id, volume) in shared {
                hits.set_volume(id, volume);
            }
            for (id, volume) in moved {
                hits.move_volume(id, volume);
                // Moving keeps each hit's difference, which can push a quieter hit under 5%;
                // the edit stops it at 5% like every other volume it sets.
                let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
                let quiet: Vec<_> = hits.moment(id).hits().filter(|lane| hits.moment(id).hit_volume(lane) < floor).cloned().collect();
                for lane in quiet {
                    hits.set_hit_volume(id, &lane, floor);
                }
            }
            for (id, lane, volume) in individual {
                hits.set_hit_volume(id, &lane, volume);
            }
        });
        true
    }

    /// Sets or shifts volume for the currently selected hits only, leaving sibling hits untouched.
    pub fn volume_for_selected_hits(&mut self, value: i32, relative: bool) -> bool {
        self.change_selected_volumes("Change volume", |before| {
            let desired = if relative { before.saturating_add(value) } else { value };
            desired.clamp(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR, 100)
        })
    }

    /// Gives each selected hit the volume `new_volume` makes of its old one, as one undo step
    /// named `label`. Returns `false` when no volume changes.
    pub(super) fn change_selected_volumes(&mut self, label: &str, new_volume: impl Fn(i32) -> i32) -> bool {
        let hits = self.hitsounds();
        let updates: Vec<(MomentId, SampleIdentity, i32)> = self
            .selected
            .items()
            .iter()
            .filter_map(|key| {
                let moment = hits.moments().get(key.moment)?;
                if !moment.has_hit(&key.lane) {
                    return None;
                }
                let before = moment.hit_volume(&key.lane);
                let after = new_volume(before);
                (after != before).then(|| (MomentId(key.moment), key.lane.clone(), after))
            })
            .collect();
        if updates.is_empty() {
            return false;
        }
        let default_mode = self.default_hitsound_mode;
        self.apply(label, |hits| {
            let mut touched = BTreeSet::new();
            for (moment, lane, target) in &updates {
                if default_mode {
                    default_mode::set_default_volume(hits, *moment, Some(lane), *target);
                } else {
                    hits.set_hit_volume(*moment, lane, *target);
                    touched.insert(moment.0);
                }
            }
            for idx in touched {
                collapse_uniform_moment_volume(hits, MomentId(idx));
            }
        });
        true
    }

    /// Sets the volume of the single moment nearest `ms` (within 5 ms) directly,
    /// without requiring it to be selected first. Respects `lanes` when scoped.
    pub fn set_moment_volume_at(&mut self, ms: f64, value: i32, lanes: Option<&BTreeSet<SampleIdentity>>) -> bool {
        if !ms.is_finite() {
            return false;
        }
        let target = value.clamp(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR, 100);
        let hits = self.hitsounds();
        let best = hits
            .moments()
            .iter()
            .enumerate()
            .filter_map(|(idx, moment)| {
                let d = (moment.time().ms() - ms).abs();
                (d <= 5.0 && moment.hits().next().is_some()).then_some((d, MomentId(idx)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id);
        let Some(id) = best else {
            return false;
        };
        let default_mode = self.default_hitsound_mode;
        let moment = hits.moment(id);
        let in_scope = |lane: &SampleIdentity| lanes.is_some_and(|lanes| lanes.contains(hits.lane_slot(lane).unwrap_or(lane)));
        if default_mode {
            // The skin hits as one group, a kept hit only when its row is in the scope.
            let edits: Vec<_> = default_mode::volume_targets(hits, id, lanes.map(|_| &in_scope as &dyn Fn(&SampleIdentity) -> bool))
                .into_iter()
                .filter(|lane| moment.hit_volume(lane) != target)
                .map(|lane| (lane, target))
                .collect();
            if edits.is_empty() {
                return false;
            }
            self.apply("Change volume", |hits| default_mode::set_default_volumes(hits, id, &edits));
            return true;
        }
        if lanes.is_some() {
            let changes: Vec<_> = moment.hits().filter(|lane| in_scope(lane) && moment.hit_volume(lane) != target).cloned().collect();
            if changes.is_empty() {
                return false;
            }
            self.apply("Change volume", |hits| {
                for lane in changes {
                    hits.set_hit_volume(id, &lane, target);
                }
                collapse_uniform_moment_volume(hits, id);
            });
            return true;
        }
        if moment.reference_volume() == target && !moment.has_hit_volume_overrides() {
            return false;
        }
        self.apply("Change volume", |hits| {
            hits.move_volume(id, target);
            let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
            let quiet: Vec<_> = hits.moment(id).hits().filter(|lane| hits.moment(id).hit_volume(lane) < floor).cloned().collect();
            for lane in quiet {
                hits.set_hit_volume(id, &lane, floor);
            }
            collapse_uniform_moment_volume(hits, id);
        });
        true
    }
}
