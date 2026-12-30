//! Play a fill: gives chosen hits another sound and leaves everything else about them alone. The
//! selection and the per-hit mutes follow the hits through Undo and Redo.

use super::{Composer, EditHistory, HitKey, Selection, default_mode, normal};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, MomentId, model::DrumStrike};
use std::collections::BTreeMap;

/// The Undo step. Nothing else uses this name, so a step with it is always one of [`Replaced`].
pub const FILL_STEP: &str = "Play a fill";

/// A hit, and the lane it goes to.
pub type Replacement = (HitKey, SampleIdentity);

/// Why a hit keeps its sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceRefusal {
    /// The hit or the lane is not there any more.
    Gone,
    /// The lane already has a hit on this moment.
    Occupied,
    /// A sound set placed the hit, or has a hit of its own on that lane: an update of the set could undo the edit.
    Linked,
    /// Protect hitnormals is on.
    Protected,
    /// Default hitsounding would change other hits of the moment too.
    DefaultMode,
}

/// The hits each fill gave another lane, by the place of its step in the history.
#[derive(Default)]
pub(super) struct Replaced {
    steps: BTreeMap<u64, Vec<(HitKey, HitKey)>>,
}

impl Replaced {
    /// The pairs of the step at `index`, as (from, to) in the direction of `redo`.
    fn pairs(&self, history: &EditHistory<Hitsounds>, index: usize, redo: bool) -> Option<Vec<(HitKey, HitKey)>> {
        if !matches!(history.steps().get(index).copied(), Some(FILL_STEP | Composer::TAIL_STEP)) {
            return None;
        }
        let pairs = self.steps.get(&(history.evicted() + index as u64))?;
        Some(pairs.iter().map(|(old, new)| if redo { (old.clone(), new.clone()) } else { (new.clone(), old.clone()) }).collect())
    }
}

/// `keys` after the hits moved. A key left on a place that only now gets a hit named nothing, and goes.
fn follow(keys: impl IntoIterator<Item = HitKey>, pairs: &[(HitKey, HitKey)]) -> Vec<HitKey> {
    keys.into_iter()
        .filter_map(|key| match pairs.iter().find(|(from, _)| *from == key) {
            Some((_, to)) => Some(to.clone()),
            None if pairs.iter().any(|(_, to)| *to == key) => None,
            None => Some(key),
        })
        .collect()
}

fn follow_selection(selected: &mut Selection<HitKey>, pairs: &[(HitKey, HitKey)]) {
    let (keys, primary) = selected.snapshot();
    selected.restore((follow(keys, pairs), primary.and_then(|key| follow([key], pairs).pop())));
}

impl Composer {
    /// The selected hits in the order they play. Hits at one time go by moment, then by lane.
    pub fn selection_in_time_order(&self) -> Vec<HitKey> {
        let moments = self.hitsounds().moments();
        let mut keys: Vec<_> = self.selected.items().iter().filter(|key| moments.get(key.moment).is_some_and(|m| m.has_hit(&key.lane))).cloned().collect();
        let time = |key: &HitKey| moments[key.moment].time().ms();
        keys.sort_by(|a, b| time(a).total_cmp(&time(b)).then_with(|| (a.moment, &a.lane).cmp(&(b.moment, &b.lane))));
        keys
    }

    /// Whether `key` can go to `lane` once the hits in `earlier` have moved.
    pub fn check_replacement(&self, earlier: &[Replacement], key: &HitKey, lane: &SampleIdentity) -> Result<(), ReplaceRefusal> {
        let hits = self.hitsounds();
        let moment = hits.moments().get(key.moment).filter(|m| m.has_hit(&key.lane) && hits.lane(lane).is_some()).ok_or(ReplaceRefusal::Gone)?;
        if key.lane == *lane {
            return Ok(());
        }
        let here = || earlier.iter().filter(|(other, _)| other.moment == key.moment);
        let stays = moment.has_hit(lane) && !here().any(|(other, to)| other.lane == *lane && to != lane);
        if stays || here().any(|(_, to)| to == lane) {
            return Err(ReplaceRefusal::Occupied);
        }
        // Every record counts, live or not: a hit on its lane could make an old one count again.
        let placed = |on: &SampleIdentity| hits.placements().iter().any(|p| p.moment.0 == key.moment && p.applied.iter().any(|a| a.lane == *on));
        if placed(&key.lane) || placed(lane) {
            return Err(ReplaceRefusal::Linked);
        }
        if self.protect_normals && normal(&key.lane) {
            return Err(ReplaceRefusal::Protected);
        }
        if self.default_hitsound_mode && (default_mode::is_default_skin_lane(hits, &key.lane) || default_mode::is_default_skin_lane(hits, lane)) {
            let moves: Vec<Replacement> = here().cloned().chain([(key.clone(), lane.clone())]).collect();
            let mut after = hits.clone();
            if carry_out(&mut after, &moves).is_err() || !default_mode::keeps_default_rules(&after, MomentId(key.moment)) {
                return Err(ReplaceRefusal::DefaultMode);
            }
        }
        Ok(())
    }

    /// Gives each hit its new lane in one Undo step and returns how many changed. When one of them
    /// can't change, none does.
    pub fn replace_hits(&mut self, changes: &[Replacement]) -> Result<usize, (HitKey, ReplaceRefusal)> {
        let mut checked = BTreeMap::<usize, Vec<Replacement>>::new();
        for (key, lane) in changes {
            let earlier = checked.entry(key.moment).or_default();
            if earlier.iter().any(|(other, _)| other == key) {
                return Err((key.clone(), ReplaceRefusal::Gone));
            }
            self.check_replacement(earlier, key, lane).map_err(|why| (key.clone(), why))?;
            earlier.push((key.clone(), lane.clone()));
        }
        let moves: Vec<_> = changes.iter().filter(|(key, lane)| key.lane != *lane).cloned().collect();
        let Some((first, _)) = moves.first() else { return Ok(0) };
        self.move_stroke = None;
        let step = self.history.evicted() + self.history.position() as u64;
        if self.history.apply(FILL_STEP, true, |hits| carry_out(hits, &moves)).is_err() {
            return Err((first.clone(), ReplaceRefusal::Occupied));
        }
        let count = moves.len();
        let pairs: Vec<_> = moves.into_iter().map(|(key, lane)| (key.clone(), HitKey { moment: key.moment, lane })).collect();
        self.follow_replaced(&pairs, true);
        self.replaced.steps.retain(|&at, _| at >= self.history.evicted() && at < step);
        self.replaced.steps.insert(step, pairs);
        Ok(count)
    }

    fn follow_replaced(&mut self, pairs: &[(HitKey, HitKey)], selection: bool) {
        if selection {
            follow_selection(&mut self.selected, pairs);
        }
        let muted = follow(self.listen_muted.iter().cloned(), pairs);
        if muted != self.listen_muted {
            self.listen_muted = muted;
            self.listen_version += 1;
        }
    }

    /// After one Undo or Redo.
    pub(super) fn follow_replaced_step(&mut self, redo: bool) -> bool {
        let index = self.history.position() - usize::from(redo);
        if let Some(pairs) = self.replaced.pairs(&self.history, index, redo) {
            self.follow_replaced(&pairs, true);
            return true;
        }
        false
    }

    /// Follow every fill crossed in a history jump. Other jumps keep their usual selection reset.
    pub fn follow_fills_after_jump(&mut self, from: usize, to: usize) {
        let mut crossed = false;
        let steps: Vec<usize> = if from > to { (to..from).rev().collect() } else { (from..to).collect() };
        for index in steps {
            if let Some(pairs) = self.replaced.pairs(&self.history, index, to > from) {
                crossed = true;
                self.follow_replaced(&pairs, true);
            }
        }
        if crossed {
            let moments = self.history.document().moments();
            self.selected.retain(|key| moments.get(key.moment).is_some_and(|m| m.has_hit(&key.lane)));
        } else {
            self.selected.clear();
        }
    }
}

/// The velocity stays with the hit. The drum row it was played on does not.
fn carry_out(hits: &mut Hitsounds, moves: &[Replacement]) -> Result<(), dawsu_foundation::SongTime> {
    let strikes: Vec<_> = moves.iter().filter_map(|(key, lane)| Some((key.moment, lane, hits.moments()[key.moment].strike(&key.lane)?.velocity))).collect();
    let destinations: BTreeMap<_, _> = moves.iter().map(|(key, to)| ((key.moment, &key.lane), to)).collect();
    hits.move_hits_at(|moment, _, lane| destinations.get(&(moment.0, lane)).map(|to| (*to).clone()))?;
    for (moment, lane, velocity) in strikes {
        hits.set_strike(MomentId(moment), lane, DrumStrike { velocity, row_id: None });
    }
    Ok(())
}

impl Composer {
    pub const TAIL_STEP: &str = "Shorten one hit";

    /// The new file belongs to this state only. Registering it externally would also change Undo.
    pub fn shorten_hit(&mut self, key: &HitKey, name: &str) -> Result<SampleIdentity, String> {
        let lane = dawsu_hitsounding::rules::read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.into()));
        let hits = self.hitsounds();
        if self.selected.items().len() != 1
            || !self.selected.items().contains(key)
            || !hits.moments().get(key.moment).is_some_and(|m| m.has_hit(&key.lane))
            || hits.lane(&lane).is_some()
            || hits.placements().iter().any(|p| p.moment.0 == key.moment && p.applied.iter().any(|a| a.lane == key.lane || a.lane == lane))
        {
            return Err("Choose one unlinked hit and an unused sound.".into());
        }
        if self.protect_normals && normal(&key.lane) {
            return Err("Protect hitnormals is on.".into());
        }
        let step = self.history.evicted() + self.history.position() as u64;
        let default_mode = self.default_hitsound_mode;
        self.history
            .apply(Self::TAIL_STEP, true, |hits| {
                hits.add_folder_samples(&[name.to_owned()]);
                carry_out(hits, &[(key.clone(), lane.clone())]).map_err(|_| ())?;
                if default_mode && !default_mode::keeps_default_rules(hits, MomentId(key.moment)) {
                    return Err(());
                }
                Ok(())
            })
            .map_err(|_| "The shorter sound would change another hit.")?;
        self.lanes.push(lane.clone());
        let pairs = vec![(key.clone(), HitKey { moment: key.moment, lane: lane.clone() })];
        self.follow_replaced(&pairs, true);
        self.replaced.steps.retain(|&at, _| at >= self.history.evicted() && at < step);
        self.replaced.steps.insert(step, pairs);
        Ok(lane)
    }
}
