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
mod choke;
mod colors;
pub mod default_mode;
mod drag_index;
mod exact_volumes;
mod history;
mod lane_edit;
mod move_selection;
mod paint;
mod paste;
mod repeat;
mod replace_hits;
mod sound_sets;
mod tools;
mod volume;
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

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-editor-composer/unit/lib.rs"]
mod tests;
