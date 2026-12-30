//! Manual edits on top of the shared editing kernel.

use dawsu_editor::tempo::{Snap, SnapMode, SnapSpacing, TempoMap};
use dawsu_editor::tools::{PointerInput, TimeRange, ToolPreview, ToolTarget};
use dawsu_editor::{Clipboard, EditHistory, Selection};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::{Hitsounds, MomentId, Place};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    convert::Infallible,
};

mod batch;
mod colors;
pub mod default_mode;
mod drag_index;
mod exact_volumes;
mod lane_edit;
mod move_selection;
mod paint;
mod paste;
mod repeat;
mod replace_hits;
mod sound_sets;
mod workflows;
pub use batch::{BatchCounts, BatchHit, BatchOptions, BatchPlan, BatchRefusal, BatchReport, BatchRow, Lands, Policy};
pub use exact_volumes::{ROTATE_STEP, VolumeRefusal, rotated};
pub use paint::MAX_PAINT_STROKE_STEPS;
pub use paste::{CopiedHits, PasteAt, PasteReport};
pub use repeat::{BarPosition, MAX_REPEAT_GAP, RepeatCounts, RepeatPreview, RepeatSuggestion};
pub use replace_hits::{FILL_STEP, ReplaceRefusal, Replacement};
pub use sound_sets::{MOMENT_HITNORMAL, SetHitnormal};
pub use workflows::{RangeOperation, VolumeScope};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HitKey {
    pub moment: usize,
    pub lane: SampleIdentity,
}

pub struct Composer {
    pub history: EditHistory<Hitsounds>,
    pub selected: Selection<HitKey>,
    pub lanes: Vec<SampleIdentity>,
    /// The folded layers, each with the lane whose row shows its hits.
    pub folded: HashMap<SampleIdentity, SampleIdentity>,
    pub tempo: TempoMap,
    pub spacing: SnapSpacing,
    pub snap_enabled: bool,
    pub snap_mode: SnapMode,
    object_times: Vec<SongTime>,
    pub insert_volume: i32,
    pub inherit_moment_volume: bool,
    pub protect_normals: bool,
    pub default_hitsound_mode: bool,
    pub range: Option<TimeRange>,
    /// The lanes that stood in the rows of `range` when it was marked.
    pub range_lanes: HashSet<SampleIdentity>,
    pub view_start: f64,
    pub row_offset: f64,
    pub picker_requested: bool,
    pub audition_requests: Vec<SampleIdentity>,
    pub listen_muted: Vec<HitKey>,
    pub listen_version: u64,
    pub preview: ToolPreview,
    clipboard: Clipboard<paste::ClipboardHit>,
    move_stroke: Option<MoveStroke>,
    move_selection: move_selection::MoveSelection,
    replaced: replace_hits::Replaced,
    /// Lanes an edit added only to give its new hits a row; undo drops them again while they
    /// have no hits, redo brings them back (see `paste.rs`).
    edit_lanes: Vec<SampleIdentity>,
}

type MoveStroke = (drag_index::DragIndex, Hitsounds, Vec<(HitKey, f64, i32, Option<String>)>, f64, i32);

/// Collapses per-hit volume overrides back into the moment's shared volume once every hit on
/// that moment plays at the same level, keeping standalone `.osu` saves override-free.
pub fn collapse_uniform_moment_volume(hits: &mut dawsu_hitsounding::Hitsounds, id: MomentId) {
    let uniform = {
        let moment = hits.moment(id);
        if !moment.has_hit_volume_overrides() {
            return;
        }
        let mut vols = moment.hits().map(|lane| moment.hit_volume(lane));
        let Some(first) = vols.next() else {
            return;
        };
        vols.all(|v| v == first).then_some(first)
    };
    if let Some(first) = uniform {
        hits.set_volume(id, first);
    }
}

impl Composer {
    pub fn new(hitsounds: Hitsounds) -> Self {
        let object_times = Self::collect_object_times(&hitsounds);
        let lanes = hitsounds.lanes().iter().map(|l| l.identity.clone()).collect();
        Self {
            history: EditHistory::new(hitsounds),
            selected: Selection::new(),
            lanes,
            folded: HashMap::new(),
            tempo: TempoMap::default(),
            spacing: SnapSpacing::fraction(4).expect("1/4 beat is a valid snap spacing"),
            snap_enabled: true,
            snap_mode: SnapMode::Grid,
            object_times,
            insert_volume: 100,
            inherit_moment_volume: false,
            protect_normals: false,
            default_hitsound_mode: false,
            range: None,
            range_lanes: HashSet::new(),
            view_start: 0.0,
            row_offset: 0.0,
            picker_requested: false,
            audition_requests: Vec::new(),
            listen_muted: Vec::new(),
            listen_version: 0,
            preview: ToolPreview::None,
            clipboard: Clipboard::new(),
            move_stroke: None,
            move_selection: Default::default(),
            replaced: Default::default(),
            edit_lanes: Vec::new(),
        }
    }
    pub fn hitsounds(&self) -> &Hitsounds {
        self.history.document()
    }
    /// The times Snap mode Objects snaps to (every moment on a hit object: circles, slider heads,
    /// repeats and ends, spinner ends), sorted and without duplicates.
    pub fn object_times(&self) -> &[SongTime] {
        &self.object_times
    }
    pub fn dirty(&self) -> bool {
        self.history.is_dirty()
    }
    pub fn mark_saved(&mut self) {
        self.history.mark_clean();
    }
    fn prune_selection(&mut self) {
        let kept: Vec<_> = {
            let moments = self.hitsounds().moments();
            let there = |mut key: HitKey| {
                let moment = moments.get(key.moment)?;
                // Default mode writes a skin hit with the sample number 1 as number 0. A file with that number stays itself.
                if let SampleIdentity::Standard { set, sound: Sound::Hit(role), .. } = key.lane
                    && self.default_hitsound_mode
                    && !moment.has_hit(&key.lane)
                    && default_mode::is_default_skin_lane(self.hitsounds(), &key.lane)
                {
                    key.lane = default_mode::canonical_default_lane(set, role);
                }
                moment.has_hit(&key.lane).then_some(key)
            };
            self.selected_keys_in_order().into_iter().filter_map(there).collect()
        };
        self.selected.replace(kept);
    }
    pub fn undo(&mut self) {
        self.move_stroke = None;
        let changed = self.history.undo();
        if changed {
            self.move_selection.follow(&self.history, &mut self.selected, false);
        }
        self.sync_edit_lanes();
        if !changed || !self.follow_replaced_step(false) {
            self.prune_selection();
        }
    }
    pub fn redo(&mut self) {
        self.move_stroke = None;
        let changed = self.history.redo();
        if changed {
            self.move_selection.follow(&self.history, &mut self.selected, true);
        }
        self.sync_edit_lanes();
        if !changed || !self.follow_replaced_step(true) {
            self.prune_selection();
        }
    }
    pub fn apply(&mut self, label: &str, edit: impl FnOnce(&mut Hitsounds)) {
        self.move_stroke = None;
        let _ = self.history.apply(label, true, |h| {
            edit(h);
            Ok::<_, Infallible>(())
        });
    }
    pub fn add(&mut self, time: f64, lane: SampleIdentity, volume: i32, tolerance: f64) {
        let mut id = 0;
        self.apply("Draw hit", |h| {
            let moment = destination_at(h, time, volume, tolerance);
            h.add_hit(moment, lane.clone());
            id = moment.0;
        });
        if !self.lanes.contains(&lane) {
            self.lanes.push(lane.clone());
        }
        self.selected.replace([HitKey { moment: id, lane }]);
    }
    pub fn remove_selected(&mut self) {
        let (removed, kept): (Vec<_>, Vec<_>) = self.selected_keys_in_order().into_iter().partition(|key| self.can_remove_hit(key));
        if removed.is_empty() {
            return;
        }
        self.apply("Delete hits", |hits| {
            for key in removed {
                hits.remove_hit(MomentId(key.moment), &key.lane);
            }
        });
        self.selected.replace(kept);
    }

    fn can_remove_hit(&self, key: &HitKey) -> bool {
        (!self.protect_normals || !normal(&key.lane)) && self.hitsounds().moments().get(key.moment).is_some_and(|moment| moment.has_hit(&key.lane))
    }
    pub fn move_selected(&mut self, delta: f64, destination: Option<SampleIdentity>, tolerance: f64) {
        self.move_to(destination, tolerance, |_, time| (time + delta).max(0.0));
    }

    /// Moves selected hits by `delta_ms` without grid-snapping and with exact (`tolerance = 0.0`) placement.
    pub fn nudge_ms(&mut self, delta_ms: f64) {
        self.move_selected(delta_ms, None, 0.0);
    }

    pub fn nudge(&mut self, direction: i32) {
        let spacing = self.spacing;
        self.move_to(None, 5.0, |tempo, time| tempo.nudge(SongTime::from_ms(time), direction, spacing).ms());
    }

    fn move_to(&mut self, destination: Option<SampleIdentity>, tolerance: f64, target: impl Fn(&TempoMap, f64) -> f64) {
        let keys: Vec<_> = self
            .selected_keys_in_order()
            .into_iter()
            .filter_map(|key| {
                let moment = self.hitsounds().moments().get(key.moment)?;
                if !moment.has_hit(&key.lane) {
                    return None;
                }
                let old_ms = moment.time().ms();
                let new_ms = target(&self.tempo, old_ms);
                Some((key, old_ms, new_ms))
            })
            .collect();
        if keys.is_empty() {
            return;
        }
        let any_changed = keys.iter().any(|(key, old_ms, new_ms)| (new_ms - old_ms).abs() > 1e-6 || destination.as_ref().is_some_and(|dest| dest != &key.lane));
        if !any_changed {
            return;
        }
        let default_mode = self.default_hitsound_mode;
        let mut moved = Vec::new();
        self.apply("Move hits", |h| {
            let strikes = keys
                .iter()
                .map(|(key, ..)| {
                    let mut strike = h.moments()[key.moment].strike(&key.lane)?.clone();
                    if destination.as_ref().is_some_and(|lane| lane != &key.lane) {
                        strike.row_id = None;
                    }
                    Some(strike)
                })
                .collect::<Vec<_>>();
            let values: Vec<_> = keys
                .iter()
                .map(|(k, _, time)| {
                    let m = &h.moments()[k.moment];
                    (k.clone(), *time, m.hit_volume(&k.lane), m.hit_color(&k.lane).map(str::to_owned))
                })
                .collect();
            for (key, _, _, _) in &values {
                h.remove_hit(MomentId(key.moment), &key.lane);
            }
            let items: Vec<_> = values
                .into_iter()
                .map(|(key, time, volume, color)| (destination_at(h, time, volume, tolerance), destination.clone().unwrap_or(key.lane), volume, color))
                .collect();
            let placed = default_mode::put_back_recorded(h, &items, default_mode, strikes);
            moved.extend(items.iter().zip(placed).filter_map(|((moment, ..), lane)| Some(HitKey { moment: moment.0, lane: lane? })));
        });
        if let Some(lane) = destination
            && !self.lanes.contains(&lane)
        {
            self.lanes.push(lane);
        }
        self.selected.replace(moved);
        if default_mode {
            self.prune_selection();
        }
    }
    pub fn move_rows(&mut self, delta: i32) {
        let items: Vec<_> = self.selected.items().iter().cloned().collect();
        if items.is_empty() {
            return;
        }
        ToolTarget::begin(self, "Move hits between lanes");
        ToolTarget::move_by(self, &items, 0.0, delta);
        ToolTarget::commit(self);
    }

    /// Moves selected hits by `delta` rows along `visible_rows` without skipping visible empty lanes.
    pub fn move_rows_in_view(&mut self, visible_rows: &[usize], delta: i32) {
        let items: Vec<_> = self.selected.items().iter().cloned().collect();
        if items.is_empty() {
            return;
        }
        ToolTarget::begin(self, "Move hits between lanes");
        self.move_by_in_view(&items, 0.0, delta, Some(visible_rows));
        ToolTarget::commit(self);
    }

    /// Moves `items` in `visible_rows` order without altering selection and returns the new keys.
    pub fn move_items_in_view(&mut self, items: &[HitKey], delta: f64, rows: i32, visible_rows: Option<&[usize]>) -> Vec<HitKey> {
        let saved = self.selected.snapshot();
        self.move_by_in_view(items, delta, rows, visible_rows);
        let moved = self.selected.snapshot().0;
        self.selected.restore(saved);
        moved
    }
    pub fn reset_move_anchor(&mut self) {
        self.move_stroke = None;
    }
    pub fn select_neighbour(&mut self, direction: i32, add: bool) {
        let time = self.selected.primary().map(|k| self.hitsounds().moments()[k.moment].time().ms());
        let mut keys: Vec<_> =
            self.hitsounds().moments().iter().enumerate().flat_map(|(i, m)| m.hits().map(move |lane| HitKey { moment: i, lane: lane.clone() })).collect();
        keys.sort_by(|a, b| {
            self.hitsounds().moments()[a.moment].time().ms().total_cmp(&self.hitsounds().moments()[b.moment].time().ms()).then_with(|| a.lane.cmp(&b.lane))
        });
        if direction < 0 {
            keys.reverse();
        }
        if let Some(key) = keys.into_iter().find(|k| {
            time.is_none_or(|t| {
                if direction < 0 { self.hitsounds().moments()[k.moment].time().ms() < t } else { self.hitsounds().moments()[k.moment].time().ms() > t }
            })
        }) {
            if add {
                self.selected.add(key);
            } else {
                self.selected.replace([key]);
            }
        }
    }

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
    fn change_selected_volumes(&mut self, label: &str, new_volume: impl Fn(i32) -> i32) -> bool {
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

    /// Moves all selected standard hits to `target_set`, leaving custom file lanes untouched.
    pub fn set_selection_sample_set(&mut self, target_set: SampleSet) -> bool {
        let hits = self.hitsounds();
        let mut moves = Vec::new();
        for key in self.selected.items() {
            let Some(moment) = hits.moments().get(key.moment) else {
                continue;
            };
            if !moment.has_hit(&key.lane) {
                continue;
            }
            if let SampleIdentity::Standard { set, sound, index } = key.lane
                && set != target_set
            {
                let next_lane = SampleIdentity::Standard { set: target_set, sound, index };
                let vol = moment.hit_volume(&key.lane);
                let color = moment.hit_color(&key.lane).map(str::to_owned);
                moves.push((key.moment, key.lane.clone(), next_lane, vol, color, moment.strike(&key.lane).cloned()));
            }
        }
        if moves.is_empty() {
            return false;
        }
        let default_mode = self.default_hitsound_mode;
        let mut next_selected: Vec<HitKey> = self.selected.items().iter().cloned().collect();
        self.apply("Change sample set", |hits| {
            let mut touched: std::collections::BTreeMap<usize, (bool, i32)> = std::collections::BTreeMap::new();
            for (moment_idx, old_lane, new_lane, vol, color, strike) in &moves {
                let id = MomentId(*moment_idx);
                let was_skin = default_mode::is_default_skin_lane(hits, old_lane);
                hits.remove_hit(id, old_lane);
                // The other skin hits there keep their volume, and a new one takes it over.
                let moment = hits.moment(id);
                let skin_volume = moment.hits().find(|lane| default_mode::is_default_skin_lane(hits, lane)).map_or(*vol, |lane| moment.hit_volume(lane));
                if !moment.has_hit(new_lane) {
                    hits.add_hit_with_volume_and_color(id, new_lane.clone(), *vol, color.as_deref());
                    if let Some(strike) = strike {
                        hits.set_strike(id, new_lane, strike.clone());
                    }
                }
                let is_skin = default_mode::is_default_skin_lane(hits, new_lane);
                if !was_skin && !is_skin {
                    continue; // The skin hits there stay as they are.
                }
                let is_addition = matches!(new_lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap), .. });
                let entry = touched.entry(id.0).or_insert((false, skin_volume));
                entry.0 |= is_skin && is_addition;
            }
            if default_mode {
                for (m_idx, (moved_addition, vol)) in touched {
                    default_mode::enforce_default_moment(hits, MomentId(m_idx), moved_addition.then_some(target_set), vol);
                }
            }
        });
        for key in &mut next_selected {
            if let Some((_, _, new_lane, _, _, _)) = moves.iter().find(|(m, old, _, _, _, _)| *m == key.moment && old == &key.lane) {
                key.lane = new_lane.clone();
            }
        }
        let mut deduped = Vec::with_capacity(next_selected.len());
        for key in next_selected {
            if !deduped.contains(&key) {
                deduped.push(key);
            }
        }
        self.selected.replace(deduped);
        if default_mode {
            self.prune_selection();
        }
        true
    }

    /// Toggles an addition (`Whistle`, `Finish`, or `Clap`) across all selected moments.
    pub fn toggle_selection_addition(&mut self, addition: Hitsound) -> bool {
        if !matches!(addition, Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap) {
            return false;
        }
        let hits = self.hitsounds();
        let moments: BTreeSet<usize> =
            self.selected.items().iter().filter_map(|key| hits.moments().get(key.moment)?.has_hit(&key.lane).then_some(key.moment)).collect();
        if moments.is_empty() {
            return false;
        }
        let target_sound = Sound::Hit(addition);
        let all_have =
            moments.iter().all(|&idx| hits.moments()[idx].hits().any(|lane| matches!(lane, SampleIdentity::Standard { sound, .. } if *sound == target_sound)));
        let mut removals = Vec::new();
        let mut additions_to_add = Vec::new();
        for &idx in &moments {
            let moment = &hits.moments()[idx];
            if all_have {
                for lane in moment.hits() {
                    if matches!(lane, SampleIdentity::Standard { sound, .. } if *sound == target_sound) {
                        removals.push((MomentId(idx), lane.clone()));
                    }
                }
            } else {
                let already = moment.hits().any(|lane| matches!(lane, SampleIdentity::Standard { sound, .. } if *sound == target_sound));
                if !already {
                    let (chosen_set, chosen_index) = moment
                        .hits()
                        .find_map(|lane| match lane {
                            SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap), index } => {
                                Some((*set, *index))
                            }
                            _ => None,
                        })
                        .or_else(|| {
                            moment.hits().find_map(|lane| match lane {
                                SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index } => Some((*set, *index)),
                                _ => None,
                            })
                        })
                        .or_else(|| {
                            moment.hits().find_map(|lane| match lane {
                                SampleIdentity::Standard { set, index, .. } => Some((*set, *index)),
                                _ => None,
                            })
                        })
                        .unwrap_or((SampleSet::Normal, CustomIndex::default()));
                    let new_lane = SampleIdentity::Standard { set: chosen_set, sound: target_sound, index: chosen_index };
                    additions_to_add.push((MomentId(idx), new_lane, moment.reference_volume()));
                }
            }
        }
        if removals.is_empty() && additions_to_add.is_empty() {
            return false;
        }
        let default_mode = self.default_hitsound_mode;
        let mut placed_lanes = Vec::new();
        self.apply("Toggle addition", |hits| {
            for (id, lane) in &removals {
                hits.remove_hit(*id, lane);
            }
            for (id, lane, vol) in &additions_to_add {
                let target_lane = if default_mode {
                    match *lane {
                        SampleIdentity::Standard { set, sound, .. } => SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) },
                        _ => lane.clone(),
                    }
                } else {
                    lane.clone()
                };
                placed_lanes.extend(default_mode::place_hit(hits, *id, target_lane, *vol, None, default_mode));
            }
        });
        // The addition shares the hit's custom index (osu! rule), so its lane may be new: give it a row.
        self.add_edit_lanes(placed_lanes);
        if !removals.is_empty() {
            let kept: Vec<HitKey> =
                self.selected.items().iter().filter(|key| !removals.iter().any(|(id, lane)| id.0 == key.moment && lane == &key.lane)).cloned().collect();
            self.selected.replace(kept);
        }
        true
    }

    /// Plain-English single-click auto-fix for a coverage or orphan issue at `time_ms`.
    pub fn auto_fix_at(&mut self, time_ms: f64) -> Option<String> {
        if !time_ms.is_finite() {
            return None;
        }
        let hits = self.hitsounds();
        let is_fixable = |m: &dawsu_hitsounding::Moment| {
            (m.place() == Place::NoObject && m.hits().next().is_some()) || (m.place() != Place::NoObject && m.hits().next().is_none())
        };
        let (target_idx, moment) = hits
            .moments()
            .iter()
            .enumerate()
            .filter(|(_, m)| (m.time().ms() - time_ms).abs() <= 2.0 && is_fixable(m))
            .min_by(|(_, a), (_, b)| (a.time().ms() - time_ms).abs().total_cmp(&(b.time().ms() - time_ms).abs()))?;
        if moment.place() == Place::NoObject && moment.hits().next().is_some() {
            let orphaned: Vec<SampleIdentity> = moment.hits().cloned().collect();
            let nearest_obj = hits
                .moments()
                .iter()
                .enumerate()
                .filter(|(_, m)| m.place() != Place::NoObject)
                .map(|(i, m)| (i, (m.time().ms() - moment.time().ms()).abs()))
                .filter(|(_, dist)| *dist <= 50.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            if let Some(dest_idx) = nearest_obj {
                let (items, strikes): (Vec<_>, Vec<_>) = orphaned
                    .iter()
                    .map(|lane| {
                        let color = moment.hit_color(lane).map(str::to_owned);
                        ((MomentId(dest_idx), lane.clone(), moment.hit_volume(lane), color), moment.strike(lane).cloned())
                    })
                    .unzip();
                self.apply("Snap orphaned hits to object", |h| {
                    for lane in &orphaned {
                        h.remove_hit(MomentId(target_idx), lane);
                    }
                    default_mode::put_back_recorded(h, &items, false, strikes);
                });
                return Some("Snapped orphaned hits to nearest object".into());
            }
            self.apply("Remove orphaned hits", |h| {
                let src = MomentId(target_idx);
                for lane in &orphaned {
                    h.remove_hit(src, lane);
                }
            });
            return Some("Removed orphaned hits".into());
        }
        if moment.place() != Place::NoObject && moment.hits().next().is_none() {
            let default_lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::default() };
            let vol = self.effective_insert_volume(Some(MomentId(target_idx)));
            self.apply("Add default hitnormal", |h| {
                h.add_hit_with_volume(MomentId(target_idx), default_lane.clone(), vol);
            });
            return Some("Added default hitnormal".into());
        }
        None
    }
    pub fn select_all(&mut self) {
        self.selected.replace(
            self.hitsounds()
                .moments()
                .iter()
                .enumerate()
                .flat_map(|(i, m)| m.hits().map(move |lane| HitKey { moment: i, lane: lane.clone() }))
                .collect::<Vec<_>>(),
        );
    }
}

fn normal(lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })
}
fn destination_at(h: &mut Hitsounds, time: f64, volume: i32, tolerance: f64) -> MomentId {
    nearest_moment(h, time, tolerance).unwrap_or_else(|| h.add_moment(SongTime::from_ms(time), volume))
}

fn nearest_moment(h: &Hitsounds, time: f64, tolerance: f64) -> Option<MomentId> {
    h.moments()
        .iter()
        .enumerate()
        .filter(|(_, m)| (m.time().ms() - time).abs() <= tolerance)
        .min_by(|(_, a), (_, b)| (a.time().ms() - time).abs().total_cmp(&(b.time().ms() - time).abs()))
        .map(|(i, _)| MomentId(i))
}

impl ToolTarget for Composer {
    type Item = HitKey;
    fn hit_test(&self, at: &PointerInput) -> Option<HitKey> {
        let lane = self.lanes.get(at.row.max(0) as usize)?;
        self.hitsounds()
            .moments()
            .iter()
            .enumerate()
            .filter(|(_, m)| m.has_hit(lane) && (m.time().ms() - at.time.ms()).abs() <= 10.0)
            .min_by(|(_, a), (_, b)| (a.time().ms() - at.time.ms()).abs().total_cmp(&(b.time().ms() - at.time.ms()).abs()))
            .map(|(moment, _)| HitKey { moment, lane: lane.clone() })
    }
    fn in_range(&self, from: SongTime, to: SongTime, first: i32, last: i32) -> Vec<HitKey> {
        let mut keys = Vec::new();
        for (i, m) in self.hitsounds().moments().iter().enumerate() {
            if m.time().ms() < from.ms().min(to.ms()) || m.time().ms() > from.ms().max(to.ms()) {
                continue;
            }
            for lane in m.hits() {
                if let Some(row) = self.lanes.iter().position(|l| l == lane)
                    && (first..=last).contains(&(row as i32))
                {
                    keys.push(HitKey { moment: i, lane: lane.clone() });
                }
            }
        }
        keys
    }
    fn item_time(&self, item: &HitKey) -> SongTime {
        self.hitsounds().moments()[item.moment].time()
    }
    fn selection(&mut self) -> &mut Selection<HitKey> {
        &mut self.selected
    }
    fn snap(&self, time: SongTime) -> SongTime {
        Snap { on: self.snap_enabled, mode: self.snap_mode, spacing: self.spacing }.time(&self.tempo, &self.object_times, time)
    }
    fn snap_steps(&self, from: SongTime, to: SongTime) -> Vec<SongTime> {
        let start = self.snap(from);
        let end = self.snap(to);
        if !self.snap_enabled || (end.ms() - start.ms()).abs() < 1e-6 {
            return vec![end];
        }
        let forward = end.ms() > start.ms();
        if self.snap_mode == SnapMode::Objects {
            let (lo, hi) = if forward { (start.ms(), end.ms()) } else { (end.ms(), start.ms()) };
            let mut steps: Vec<SongTime> = self.object_times.iter().copied().filter(|t| t.ms() >= lo - 1e-6 && t.ms() <= hi + 1e-6).collect();
            if !forward {
                steps.reverse();
            }
            steps.truncate(MAX_PAINT_STROKE_STEPS);
            if steps.is_empty() {
                steps.push(end);
            }
            return steps;
        }
        let dir = if forward { 1 } else { -1 };
        let mut steps = Vec::new();
        let mut cur = start;
        for _ in 0..MAX_PAINT_STROKE_STEPS {
            let next = self.tempo.grid_step(cur, dir, self.spacing);
            if (next.ms() - cur.ms()).abs() < 1e-6 {
                break;
            }
            if (forward && next.ms() > end.ms() + 1e-6) || (!forward && next.ms() < end.ms() - 1e-6) {
                break;
            }
            steps.push(next);
            cur = next;
            if (cur.ms() - end.ms()).abs() < 1e-6 {
                break;
            }
        }
        if steps.len() < MAX_PAINT_STROKE_STEPS && steps.last().is_none_or(|last| (last.ms() - end.ms()).abs() >= 1e-6) {
            steps.push(end);
        }
        steps
    }
    fn snap_offset(&self, from: SongTime, raw: f64) -> f64 {
        Snap { on: self.snap_enabled, mode: self.snap_mode, spacing: self.spacing }.offset(&self.tempo, &self.object_times, from, raw)
    }
    fn snap_offset_relative(&self, from: SongTime, raw: f64) -> f64 {
        Snap { on: self.snap_enabled, mode: self.snap_mode, spacing: self.spacing }.offset_with_relative_flip(&self.tempo, &self.object_times, from, raw, true)
    }
    fn begin(&mut self, label: &str) {
        self.move_stroke = None;
        if !self.history.is_transaction_open() {
            self.move_selection.begin(label, &self.selected);
        }
        self.history.begin(label);
    }
    fn commit(&mut self) {
        self.move_stroke = None;
        let previous = self.history.position() as u64 + self.history.evicted();
        self.history.commit();
        self.move_selection.commit(&self.history, previous, &self.selected);
    }
    fn cancel(&mut self) {
        self.move_stroke = None;
        self.move_selection.cancel();
        self.history.cancel();
        self.prune_selection();
    }
    fn insert(&mut self, at: SongTime, row: i32) -> Option<HitKey> {
        self.move_stroke = None;
        let lane = self.lanes.get(row.max(0) as usize)?.clone();
        let existing = nearest_moment(self.hitsounds(), at.ms(), 5.0);
        if let Some(id) = existing
            && self.hitsounds().moments()[id.0].has_hit(&lane)
        {
            return Some(HitKey { moment: id.0, lane });
        }
        let default_mode = self.default_hitsound_mode;
        if default_mode && !default_mode::is_default_skin_lane(self.hitsounds(), &lane) {
            return None;
        }
        let volume =
            if default_mode { default_mode::insert_volume_for(self.hitsounds(), existing, self.insert_volume) } else { self.effective_insert_volume(existing) };
        let mut placed_key = None;
        let _ = self.history.edit(true, |h| {
            let id = existing.unwrap_or_else(|| h.add_moment(at, volume));
            if let Some(placed) = default_mode::place_hit(h, id, lane.clone(), volume, None, default_mode) {
                placed_key = Some(HitKey { moment: id.0, lane: placed });
            }
            Ok::<_, Infallible>(())
        });
        if let Some(ref key) = placed_key {
            self.audition_requests.push(key.lane.clone());
        }
        placed_key
    }
    fn delete(&mut self, items: &[HitKey]) {
        let removable: Vec<_> = items.iter().filter(|key| self.can_remove_hit(key)).collect();
        if removable.is_empty() {
            return;
        }
        let _ = self.history.edit(true, |hits| {
            for key in removable {
                hits.remove_hit(MomentId(key.moment), &key.lane);
            }
            Ok::<_, Infallible>(())
        });
    }
    fn move_by(&mut self, items: &[HitKey], delta: f64, rows: i32) {
        self.move_by_in_view(items, delta, rows, None);
    }
    fn move_items(&mut self, items: &[HitKey], delta: f64, rows: i32) -> Vec<HitKey> {
        self.move_items_in_view(items, delta, rows, None)
    }
    fn reset_move_anchor(&mut self) {
        self.move_stroke = None;
    }
    fn set_values(&mut self, values: &[(HitKey, i32)]) {
        let default_mode = self.default_hitsound_mode;
        let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
        let _ = self.history.edit(true, |h| {
            for (key, v) in values {
                if default_mode {
                    // A Ramp is a moment edit: the skin hits only, a kept hit keeps its volume.
                    default_mode::set_default_volume(h, MomentId(key.moment), None, (*v).clamp(floor, 100));
                } else {
                    // Each hit at a moment brings the same value, so moving to it again changes nothing.
                    h.move_volume(MomentId(key.moment), (*v).clamp(0, 100));
                }
            }
            Ok::<_, Infallible>(())
        });
    }

    fn set_hit_values(&mut self, values: &[(HitKey, i32)]) {
        self.move_stroke = None;
        let default_mode = self.default_hitsound_mode;
        let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
        let _ = self.history.edit(true, |h| {
            let mut touched = BTreeSet::new();
            for (key, v) in values {
                if key.moment < h.moments().len() {
                    if default_mode {
                        default_mode::set_default_volume(h, MomentId(key.moment), Some(&key.lane), (*v).clamp(floor, 100));
                    } else {
                        h.set_hit_volume(MomentId(key.moment), &key.lane, (*v).clamp(floor, 100));
                        touched.insert(key.moment);
                    }
                }
            }
            for idx in touched {
                collapse_uniform_moment_volume(h, MomentId(idx));
            }
            Ok::<_, Infallible>(())
        });
    }
    fn insert_value(&self) -> i32 {
        self.insert_volume
    }
    fn toggle_listen_mute(&mut self, item: &HitKey) {
        if let Some(i) = self.listen_muted.iter().position(|k| k == item) {
            self.listen_muted.remove(i);
        } else {
            self.listen_muted.push(item.clone());
        }
        self.listen_version += 1;
    }
    fn audition(&mut self, item: &HitKey) {
        self.audition_requests.push(item.lane.clone());
    }
    fn pan(&mut self, ms: f64, rows: f64) {
        self.view_start = (self.view_start + ms).max(0.0);
        self.row_offset = (self.row_offset + rows).max(0.0);
    }
    fn set_range(&mut self, range: Option<TimeRange>) {
        let marked = |row: i32| range.is_some_and(|r| (r.from_row..=r.to_row).contains(&row));
        self.range_lanes = self.lanes.iter().zip(0..).filter(|&(_, row)| marked(row)).map(|(lane, _)| lane.clone()).collect();
        self.range = range;
    }
    fn open_tool_picker(&mut self, _at: &PointerInput) {
        self.picker_requested = true;
    }
    fn show_preview(&mut self, preview: ToolPreview) {
        self.preview = preview;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_editor::tempo::TimingSection;
    use dawsu_editor::tools::{ToolBox, ToolKind};
    use dawsu_foundation::{CustomIndex, SampleSet};
    use dawsu_hitsounding::{Decompiled, Place, decompile};
    use dawsu_osu_format::OsuFile;

    pub(crate) fn empty_composer() -> Composer {
        let f = OsuFile::read(b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n".to_vec()).file;
        let Decompiled::Done(h) = decompile(&f, &[], &|| false, &mut |_, _| {}) else { panic!("empty fixture") };
        Composer::new(h)
    }

    #[test]
    fn large_drag_matches_linear_destinations() {
        let mut h = empty_composer().hitsounds().clone();
        for i in (0..5000).rev() {
            h.add_moment(SongTime::from_ms(f64::from(i * 20)), 80);
        }
        h.add_moment(SongTime::from_ms(10.), 90);
        h.add_moment(SongTime::from_ms(20.), 90);
        let mut reference = h.clone();
        let times = [15., 5., 20., 100010., 100012.].into_iter().chain((0..5000).map(|i| f64::from(i * 20 + 7)));
        let start = std::time::Instant::now();
        let expected: Vec<_> = times.clone().map(|t| destination_at(&mut reference, t, 80, 5.)).collect();
        let linear = start.elapsed();
        let start = std::time::Instant::now();

        let mut index = drag_index::DragIndex::new(&h);
        let actual: Vec<_> = times.map(|t| index.destination(&mut h, t, 80)).collect();
        let indexed = start.elapsed();
        eprintln!("5000 drag destinations linear {linear:?} indexed {indexed:?}");
        assert!(indexed < linear / 2);
        assert_eq!(actual, expected);
        assert_eq!(h.moments().len(), reference.moments().len());
    }

    #[test]
    fn recorded_drum_edit_keeps_strength_on_copy_move_drag_and_quantize() {
        let lane = lane_normal();
        let mut c = empty_composer();
        c.add(1000., lane.clone(), 42, 0.);
        let strike = dawsu_hitsounding::model::DrumStrike { velocity: 68, row_id: Some("kick".into()) };
        c.apply("Record", |h| {
            assert!(h.set_strike(MomentId(0), &lane, strike.clone()));
        });
        let check = |c: &Composer| {
            let key = c.selected.primary().unwrap();
            let moment = c.hitsounds().moment(MomentId(key.moment));
            assert_eq!(moment.strike(&lane), Some(&strike));
            assert_eq!(moment.hit_volume(&lane), 42);
        };
        c.copy();
        assert_eq!(c.paste(1520.).added, 1);
        check(&c);
        c.move_selected(100., None, 0.);
        check(&c);
        let keys = c.selected_keys_in_order();
        c.begin("Drag");
        c.move_by_in_view(&keys, 50., 0, None);
        c.commit();
        check(&c);
        c.quantize_with_strength(100.0);
        check(&c);
    }

    #[test]
    fn large_drag_keeps_one_step_undo() {
        let lane = lane_normal();
        let mut h = empty_composer().hitsounds().clone();
        for i in 0..5000 {
            let id = h.add_moment(SongTime::from_ms(f64::from(i * 20)), 80);
            h.add_hit(id, lane.clone());
        }
        let mut composer = Composer::new(h);
        let keys: Vec<_> = (0..5000).map(|moment| HitKey { moment, lane: lane.clone() }).collect();
        composer.selected.replace(keys.clone());
        composer.begin("Move");
        let start = std::time::Instant::now();
        composer.move_by_in_view(&keys, 7., 0, None);
        let first = start.elapsed();
        let start = std::time::Instant::now();
        composer.move_by_in_view(&keys, 2., 0, None);
        eprintln!("5000 selected hits first {first:?}, next {:?}", start.elapsed());
        composer.commit();
        assert_eq!(composer.selected.items().len(), 5000);
        for key in composer.selected.items() {
            assert_eq!(composer.hitsounds().moments()[key.moment].time().ms() % 20., 9.);
        }
        composer.undo();
        assert_eq!(composer.hitsounds().moments().len(), 5000);
        assert_eq!(composer.selected_keys_in_order(), keys);
        composer.redo();
        assert_eq!(composer.hitsounds().moments().len(), 10000);
    }

    fn lane_normal() -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) }
    }

    fn lane_clap() -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) }
    }

    /// T3 (build 3 findings 14, 64): paste onto a lane-time that already has a hit keeps that hit,
    /// says so, and selects only the hits that exist.
    #[test]
    fn paste_onto_an_existing_hit_keeps_it_and_reports_the_skip() {
        let mut composer = empty_composer();
        let clap = lane_clap();
        composer.add(1000.0, clap.clone(), 80, 5.0);
        composer.add(1500.0, clap.clone(), 40, 5.0);
        composer.select_all();
        composer.copy();

        let report = composer.paste(1500.0);

        assert_eq!(report, PasteReport { added: 1, skipped: 1 });
        let at = |ms: f64| composer.hitsounds().moments().iter().position(|m| (m.time().ms() - ms).abs() < 1.0);
        let kept = at(1500.0).unwrap();
        assert_eq!(composer.hitsounds().moments()[kept].hit_volume(&clap), 40, "the existing hit keeps its volume");
        let new = at(2000.0).expect("the second hit lands at 2000 ms");
        assert_eq!(composer.selected_keys_in_order(), vec![HitKey { moment: new, lane: clap.clone() }], "only the pasted hit is selected");
    }

    /// T3 in default mode: the existing hit keeps its color and volume (no smart-swap over it).
    #[test]
    fn default_mode_paste_onto_an_existing_hit_keeps_its_color_and_volume() {
        let mut composer = empty_composer();
        composer.default_hitsound_mode = true;
        let clap = lane_clap();
        composer.add(1000.0, clap.clone(), 80, 5.0);
        composer.add(1500.0, clap.clone(), 40, 5.0);
        let at = |c: &Composer, ms: f64| c.hitsounds().moments().iter().position(|m| (m.time().ms() - ms).abs() < 1.0).unwrap();
        let (first, kept) = (at(&composer, 1000.0), at(&composer, 1500.0));
        composer.apply("colors", |h| {
            h.set_hit_color(dawsu_hitsounding::MomentId(first), &clap, Some("#FF0000"));
            h.set_hit_color(dawsu_hitsounding::MomentId(kept), &clap, Some("#00FF00"));
        });
        let kept_color = composer.hitsounds().moments()[kept].hit_color(&clap).map(str::to_owned);
        assert!(kept_color.is_some(), "the fixture hit has a color");
        let kept_volume = composer.hitsounds().moments()[kept].hit_volume(&clap);
        composer.selected.replace([HitKey { moment: first, lane: clap.clone() }]);
        composer.copy();

        let report = composer.paste(1500.0);

        assert_eq!(report, PasteReport { added: 0, skipped: 1 });
        let kept = at(&composer, 1500.0);
        assert_eq!(composer.hitsounds().moments()[kept].hit_color(&clap).map(str::to_owned), kept_color, "the existing hit keeps its color");
        assert_eq!(composer.hitsounds().moments()[kept].hit_volume(&clap), kept_volume, "the existing hit keeps its volume");
        assert!(composer.selected_keys_in_order().is_empty(), "nothing new was placed, so nothing is selected");
    }

    #[test]
    fn paste_of_an_empty_clipboard_reports_nothing() {
        let mut composer = empty_composer();
        assert_eq!(composer.paste(1000.0), PasteReport::default());
    }

    /// T4 (build 3 finding 40): the whistle shares the hit's custom index, and its lane gets a row.
    #[test]
    fn a_whistle_on_an_index_2_hit_adds_its_lane_row() {
        let mut composer = empty_composer();
        let normal2 = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) };
        let whistle2 = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(2) };
        composer.add(1000.0, normal2, 80, 5.0);
        assert!(composer.toggle_selection_addition(Hitsound::Whistle));
        assert!(composer.hitsounds().moments()[0].has_hit(&whistle2));
        assert!(composer.lanes.contains(&whistle2), "the new lane has a composer row");
        let rows = composer.lanes.len();
        composer.undo();
        assert_eq!(composer.lanes.len(), rows - 1, "undo leaves no empty lane row behind");
        assert!(!composer.lanes.contains(&whistle2));
        composer.redo();
        assert!(composer.lanes.contains(&whistle2), "redo shows the lane row again");
    }

    #[test]
    fn drag_undo_restores_the_selected_hits() {
        let mut c = empty_composer();
        let lane = lane_normal();
        c.add(100., lane.clone(), 95, 5.);
        c.add(200., lane.clone(), 95, 5.);
        let original: Vec<_> = (0..2).map(|moment| HitKey { moment, lane: lane.clone() }).collect();
        c.selected.replace(original.clone());
        c.begin("Move");
        c.move_by_in_view(&original, 30., 0, None);
        c.move_by_in_view(&original, 35., 0, None);
        c.commit();
        let moved = c.selected.snapshot();
        assert_eq!(moved.0.len(), 2);
        assert_ne!(moved.0, original);
        c.undo();
        assert_eq!(c.selected_keys_in_order(), original);
        c.redo();
        assert_eq!(c.selected.snapshot(), moved);
        c.selected.clear();
        c.undo();
        assert!(c.selected.is_empty());
        c.redo();
        assert!(c.selected.is_empty());
    }

    #[test]
    fn drag_undo_respects_later_picks_and_a_replacement_drag() {
        let mut c = empty_composer();
        let lane = lane_normal();
        let first = HitKey { moment: 0, lane: lane.clone() };
        let other = HitKey { moment: 1, lane: lane.clone() };
        c.add(100., lane.clone(), 95, 5.);
        c.add(200., lane, 90, 5.);
        let drag = |c: &mut Composer, key: &HitKey| {
            c.selected.replace([key.clone()]);
            c.begin("Move");
            c.move_by_in_view(std::slice::from_ref(key), 30., 0, None);
            c.commit();
        };
        drag(&mut c, &first);
        c.selected.replace([other.clone()]);
        c.undo();
        assert_eq!(c.selected.primary(), Some(&other));
        // New drag reuses both the abandoned history position and destination ID.
        drag(&mut c, &other);
        c.undo();
        assert_eq!(c.selected.primary(), Some(&other));
        c.redo();
        assert_eq!(c.selected.primary().unwrap().moment, 2);
    }

    #[test]
    fn undo_and_redo_preserve_surviving_selection() {
        let mut composer = empty_composer();
        let normal = lane_normal();
        let clap = lane_clap();
        composer.add(100.0, normal.clone(), 80, 5.0);
        composer.add(200.0, clap.clone(), 80, 5.0);

        let k1 = HitKey { moment: 0, lane: normal.clone() };
        let k2 = HitKey { moment: 1, lane: clap.clone() };
        composer.selected.replace([k1.clone(), k2.clone()]);

        composer.undo();
        let after_undo = composer.selected_keys_in_order();
        assert_eq!(after_undo, vec![k1.clone()]);

        composer.redo();
        let after_redo = composer.selected_keys_in_order();
        assert_eq!(after_redo, vec![k1]);
    }

    #[test]
    fn volume_for_lanes_updates_no_object_moments() {
        let mut composer = empty_composer();
        let normal = lane_normal();
        let clap = lane_clap();
        composer.add(100.0, normal.clone(), 80, 5.0);
        composer.add(100.0, clap.clone(), 80, 5.0);
        composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }, HitKey { moment: 0, lane: clap.clone() }]);

        let scope = BTreeSet::from([clap.clone()]);
        assert!(composer.volume_for_lanes(55, false, Some(&scope)));
        let m = composer.hitsounds().moment(MomentId(0));
        assert_eq!(m.place(), Place::NoObject);
        assert_eq!(m.hit_volume(&clap), 55);
        assert_eq!(m.hit_volume(&normal), 80);
    }

    #[test]
    fn draw_paint_inserts_dense_hits_under_10ms_apart() {
        let mut composer = empty_composer();
        let lane = lane_normal();
        composer.lanes = vec![lane];
        // Fast tempo (500 BPM => 120 ms/beat) with 1/16 snap => 7.5 ms step (< 10 ms).
        composer.tempo = TempoMap::new(vec![TimingSection { start: SongTime::from_ms(0.0), beat_length_ms: 120.0, beats_per_bar: 4 }]);
        composer.spacing = SnapSpacing::fraction(16).unwrap();

        let mut tools = ToolBox::new();
        tools.select_tool(ToolKind::Draw, &mut composer);

        tools.down(&mut composer, PointerInput::at(0.0, 0));
        tools.moved(&mut composer, PointerInput::at(15.0, 0));
        tools.up(&mut composer, PointerInput::at(15.0, 0));

        assert_eq!(composer.hitsounds().moments().len(), 3);
    }

    #[test]
    fn set_moment_volume_at_updates_nearest_moment_and_supports_undo() {
        let mut composer = empty_composer();
        let normal = lane_normal();
        composer.add(1000.0, normal.clone(), 80, 5.0);
        composer.add(2000.0, normal, 80, 5.0);

        // Updates the nearest moment within 5 ms without requiring selection, clamping to 5..100.
        assert!(composer.set_moment_volume_at(1002.0, 42, None));
        assert_eq!(composer.hitsounds().moments()[0].reference_volume(), 42);
        assert_eq!(composer.hitsounds().moments()[1].reference_volume(), 80);

        assert!(composer.set_moment_volume_at(2000.0, 1, None));
        assert_eq!(composer.hitsounds().moments()[1].reference_volume(), 5);

        // Undo reverts the last inline volume edit cleanly.
        composer.undo();
        assert_eq!(composer.hitsounds().moments()[1].reference_volume(), 80);

        // Missing moment returns false cleanly.
        assert!(!composer.set_moment_volume_at(9999.0, 50, None));
    }

    #[test]
    fn set_moment_volume_at_collapses_uniform_overrides_after_floor_clamp() {
        let mut composer = empty_composer();
        let normal = lane_normal();
        let clap = lane_clap();
        composer.add(1000.0, normal.clone(), 80, 5.0);
        composer.add(1000.0, clap.clone(), 80, 5.0);
        assert!(composer.set_moment_volume_at(1000.0, 40, Some(&BTreeSet::from([clap.clone()]))));
        assert!(composer.hitsounds().moments()[0].has_hit_volume_overrides());

        // Moving moment volume to the floor clamps both hits to SAVED_VOLUME_FLOOR (5), so
        // per-hit overrides are now uniform and must collapse cleanly.
        assert!(composer.set_moment_volume_at(1000.0, 5, None));
        let moment = &composer.hitsounds().moments()[0];
        assert_eq!(moment.volume(), dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR);
        assert!(!moment.has_hit_volume_overrides(), "uniform floor-clamped hits must collapse overrides");
    }

    #[test]
    fn nudge_ms_moves_by_exact_one_millisecond_without_merging_nearby_hits() {
        let mut composer = empty_composer();
        let normal = lane_normal();
        composer.add(1000.0, normal.clone(), 80, 0.0);
        composer.add(1002.0, normal.clone(), 80, 0.0);
        assert_eq!(composer.hitsounds().moments().len(), 2);
        composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }]);

        composer.nudge_ms(1.0);
        assert!(composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 1001.0).abs() < 1e-6 && m.has_hit(&normal)));
        assert!(composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 1002.0).abs() < 1e-6 && m.has_hit(&normal)));

        composer.nudge_ms(-2.0);
        assert!(composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 999.0).abs() < 1e-6 && m.has_hit(&normal)));
        composer.undo();
        assert!(composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 1001.0).abs() < 1e-6 && m.has_hit(&normal)));
    }

    #[test]
    fn cancel_move_stroke_restores_selection_without_out_of_bounds_panic() {
        use dawsu_editor::tools::{PointerInput, ToolBox, ToolKind};

        let mut composer = empty_composer();
        let normal = lane_normal();
        let clap = lane_clap();
        composer.add(1000.0, normal.clone(), 80, 0.0);
        composer.add(1000.0, clap.clone(), 80, 0.0);
        assert_eq!(composer.hitsounds().moments().len(), 1);
        composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }]);

        let mut tools = ToolBox::new();
        tools.select_tool(ToolKind::Select, &mut composer);
        let mut down = PointerInput::at(1000.0, 0);
        down.x = 100.0;
        down.y = 10.0;
        tools.down(&mut composer, down);
        // Dragging `normal` to 2000 ms creates a second moment (index 1) and updates `selected` to moment 1.
        let mut drag = PointerInput::at(2000.0, 0);
        drag.x = 300.0;
        drag.y = 10.0;
        tools.moved(&mut composer, drag);
        assert_eq!(composer.hitsounds().moments().len(), 2);

        // Esc mid-Move cancels the transaction (back to 1 moment) and must restore valid selection.
        tools.cancel(&mut composer);
        assert_eq!(composer.hitsounds().moments().len(), 1);
        assert!(
            composer.selected.items().iter().all(|k| k.moment < composer.hitsounds().moments().len()),
            "cancelled Move stroke must not leave out-of-bounds moment index in selection"
        );
        // Next edit on selection must not panic.
        composer.nudge_ms(10.0);
    }
}
