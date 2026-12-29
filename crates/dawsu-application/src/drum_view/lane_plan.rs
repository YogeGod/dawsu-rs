//! Which osu! hitsound each drum row goes to and what happens to its hits, worked out in full
//! before anything changes. The preview shows this plan; Apply and Rebuild carry it out.

use crate::drum_view_snapshot::resolve_row_lane_index;
use dawsu_foundation::{CustomIndex, SampleIdentity};
use dawsu_hitsounding::drums::{DrumFamily, DrumMap, DrumRow, DrumSoundTable, chosen_family_lanes, default_lanes_for_rows, lane_key};
use dawsu_hitsounding::{Hitsounds, Moment};
use std::collections::{BTreeMap, HashMap, HashSet};

/// What the plan does with one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RowStep {
    /// The row was not picked, so it keeps its lane.
    Keep,
    /// The row is on its default already.
    There,
    To(SampleIdentity),
    /// Nothing says which of the hits on its lane are its own, so it goes along with row `with`:
    /// to a new lane, or nowhere when that row stays.
    Along {
        with: usize,
        lane: Option<SampleIdentity>,
    },
    /// A sample put on the row plays under the number of its old sound.
    OwnSample,
    /// Its sample also plays row `with`, which stays.
    SharedSample {
        with: usize,
    },
}

impl RowStep {
    pub(crate) fn lane(&self) -> Option<&SampleIdentity> {
        match self {
            Self::To(lane) | Self::Along { lane: Some(lane), .. } => Some(lane),
            _ => None,
        }
    }
}

/// Where the hits of one lane go.
struct HitMove {
    /// By the row a hit was drawn for.
    rows: Vec<(String, SampleIdentity)>,
    /// All other hits; `None` leaves them.
    rest: Option<SampleIdentity>,
}

pub(crate) struct LanePlan {
    /// One for each row of the drum map.
    pub steps: Vec<RowStep>,
    /// The default each picked row was given, also when it already plays it.
    pub defaults: Vec<Option<SampleIdentity>>,
    /// The rows whose hits stay where they are, apart from those drawn for the row itself.
    pub hits_stay: HashSet<usize>,
    /// Lanes that stand for another osu! hitsound from now on and keep their hits and sample.
    binds: Vec<(SampleIdentity, SampleIdentity)>,
    moves: HashMap<SampleIdentity, HitMove>,
    /// The `vst-drum-*` lanes the rows leave.
    left: Vec<SampleIdentity>,
}

pub(crate) fn is_virtual(lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::File(name) if name.starts_with(crate::app_drum_vst::VST_DRUM_LANE_PREFIX))
}

/// The lane whose hits `row` shows: a sample put on its osu! hitsound, else that lane itself.
fn source_of(hits: &Hitsounds, row: &DrumRow) -> Option<SampleIdentity> {
    let key = row.lane.as_deref()?;
    let found = resolve_row_lane_index(hits.lanes(), hits, key).map(|i| hits.lanes()[i].identity.clone());
    found.or_else(|| Some(SampleIdentity::File(key.strip_prefix("BeatmapFile|")?.to_owned())).filter(is_virtual))
}

/// `drum-hitclap.wav` of the mapset is `drum-hitclap` too: a row on it does not leave its sample
/// for the skin's.
fn plays_default(now: &SampleIdentity, default: &SampleIdentity) -> bool {
    let skin = |lane: &SampleIdentity| match *lane {
        SampleIdentity::Standard { set, sound, index } if index.get() == 1 => SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) },
        _ => lane.clone(),
    };
    now == default || skin(now) == *default
}

fn same_sound(a: &SampleIdentity, b: &SampleIdentity) -> bool {
    matches!((a, b), (SampleIdentity::Standard { set: a, sound: x, .. }, SampleIdentity::Standard { set: b, sound: y, .. }) if (a, x) == (b, y))
}

impl LanePlan {
    /// Gives the rows of `kit` that `pick` names their defaults. Hits that belong to no picked row
    /// never move. A row is put on a lane that has some only when the mapper chose that osu! hitsound
    /// for its drum family ([`share`]).
    pub(crate) fn new(hits: &Hitsounds, kit: &DrumMap, table: &DrumSoundTable, pick: impl Fn(&DrumRow) -> bool) -> Self {
        let sources: Vec<Option<SampleIdentity>> = kit.rows.iter().map(|row| source_of(hits, row)).collect();
        let mut groups: BTreeMap<&SampleIdentity, Vec<usize>> = BTreeMap::new();
        for (i, source) in sources.iter().enumerate() {
            if let Some(source) = source {
                groups.entry(source).or_default().push(i);
            }
        }
        // The lanes with hits, and those where some hits can belong to any of several rows.
        let (mut occupied, mut unclear) = (HashSet::new(), HashSet::new());
        for moment in hits.moments() {
            for lane in moment.hits() {
                occupied.insert(lane);
                let Some(rows) = groups.get(lane).filter(|rows| rows.len() > 1) else { continue };
                let drawn_for = moment.strike(lane).and_then(|strike| strike.row_id.as_ref());
                if !drawn_for.is_some_and(|id| rows.iter().any(|&i| kit.rows[i].id == *id)) {
                    unclear.insert(lane);
                }
            }
        }
        // A replaced sample or a file with a name of its own belongs to the row, not to the osu! hitsound.
        let own_sample = |lane: &SampleIdentity| hits.lane_slot(lane).is_some() || (matches!(lane, SampleIdentity::File(_)) && !is_virtual(lane));

        let mut steps = vec![RowStep::Keep; kit.rows.len()];
        let mut defaults = vec![None; kit.rows.len()];
        let mut picked: Vec<bool> = kit.rows.iter().map(pick).collect();
        let mut hits_stay = HashSet::new();
        // Each round either finishes or leaves one more row where it is, whose lane is then taken.
        loop {
            let mut again = false;
            let mut leader: Vec<usize> = (0..kit.rows.len()).collect();
            for (&lane, rows) in &groups {
                let stays = rows.iter().copied().find(|&i| !picked[i]);
                let movers: Vec<usize> = rows.iter().copied().filter(|&i| picked[i]).collect();
                match stays {
                    Some(with) if own_sample(lane) => {
                        for i in movers {
                            (picked[i], steps[i], again) = (false, RowStep::SharedSample { with }, true);
                        }
                    }
                    None if own_sample(lane) || unclear.contains(lane) => movers.iter().for_each(|&i| leader[i] = movers[0]),
                    _ => {}
                }
            }
            if again {
                continue;
            }

            hits_stay.clear();
            let kept = kept_lanes(hits, kit, &sources, &groups, &picked);
            // Lanes with hits of rows that stay, or of no row.
            let leaves = |lane: &SampleIdentity| groups.get(lane).is_some_and(|rows| rows.iter().all(|&i| picked[i]));
            let taken: HashSet<SampleIdentity> = kept.iter().chain(occupied.iter().copied().filter(|lane| !leaves(lane))).cloned().collect();
            let rows: Vec<usize> = (0..kit.rows.len()).filter(|&i| picked[i] && leader[i] == i).collect();
            let chosen = chosen_family_lanes(kit, &rows, table);
            for ((&i, default), chosen) in rows.iter().zip(default_lanes_for_rows(kit, &rows, &taken, table)).zip(chosen) {
                let chosen = chosen.filter(|lane| occupied.contains(lane) && !groups.contains_key(lane) && !kept.contains(lane));
                let shared = chosen.and_then(|lane| {
                    let source = sources[i].as_ref();
                    if source.is_some_and(|source| own_sample(source) || unclear.contains(source)) {
                        return None;
                    }
                    let share = source.map_or(Share::Whole, |source| share(hits, kit, i, source, &groups[source], &lane));
                    if share == Share::HitsStay {
                        hits_stay.insert(i);
                    }
                    (share != Share::No).then_some(lane)
                });
                let default = shared.unwrap_or(default);
                let now = sources[i].as_ref().map(|source| (source, hits.lane_slot(source)));
                steps[i] = match now {
                    Some((source, slot)) if plays_default(slot.unwrap_or(source), &default) => RowStep::There,
                    // osu! plays such a sample under its own number, so it can't become another sound.
                    Some((source @ SampleIdentity::Standard { .. }, Some(_))) if !same_sound(source, &default) => {
                        (picked[i], again) = (false, true);
                        RowStep::OwnSample
                    }
                    _ => RowStep::To(default.clone()),
                };
                defaults[i] = Some(default);
            }
            if again {
                continue;
            }
            for i in (0..kit.rows.len()).filter(|&i| picked[i] && leader[i] != i) {
                steps[i] = RowStep::Along { with: leader[i], lane: steps[leader[i]].lane().cloned() };
                defaults[i] = defaults[leader[i]].clone();
            }
            break;
        }

        let mut plan = Self { steps, defaults, hits_stay, binds: Vec::new(), moves: HashMap::new(), left: Vec::new() };
        for (&lane, rows) in &groups {
            let going: Vec<(usize, &SampleIdentity)> = rows.iter().filter_map(|&i| Some((i, plan.steps[i].lane()?))).collect();
            let Some(&(_, first)) = going.first() else { continue };
            if own_sample(lane) {
                plan.binds.push((lane.clone(), first.clone()));
                continue;
            }
            let stay = rows.iter().any(|i| plan.hits_stay.contains(i));
            let together = !stay && going.len() == rows.len() && going.iter().all(|(_, to)| *to == first);
            let hit_move = if together {
                HitMove { rows: Vec::new(), rest: Some(first.clone()) }
            } else {
                HitMove { rows: going.iter().map(|&(i, to)| (kit.rows[i].id.clone(), to.clone())).collect(), rest: None }
            };
            if is_virtual(lane) {
                plan.left.push(lane.clone());
            }
            let has_own = || hits.moments().iter().any(|m| hit_move.rows.iter().any(|(id, _)| is_drawn_for(m, lane, id)));
            if occupied.contains(lane) && (!stay || has_own()) {
                plan.moves.insert(lane.clone(), hit_move);
            }
        }
        plan
    }

    /// The number of rows that get another lane.
    pub(crate) fn changes(&self) -> usize {
        self.steps.iter().filter(|step| step.lane().is_some()).count()
    }

    /// Whether the hits or their samples change, not just the drum map.
    pub(crate) fn changes_hits(&self) -> bool {
        !self.binds.is_empty() || !self.moves.is_empty()
    }

    /// The lanes the rows go to, each once.
    pub(crate) fn new_lanes(&self) -> Vec<SampleIdentity> {
        let mut seen = HashSet::new();
        self.steps.iter().filter_map(RowStep::lane).filter(|lane| seen.insert(*lane)).cloned().collect()
    }

    /// Moves the hits. On an error `hits` may be half done: call it on a copy or in a history edit.
    pub(crate) fn apply(&self, hits: &mut Hitsounds) -> Result<(), String> {
        for lane in self.new_lanes() {
            hits.ensure_virtual_lane(&lane);
        }
        for (source, slot) in &self.binds {
            hits.bind_lane_slot(source.clone(), slot.clone());
        }
        let target = |moment: &Moment, lane: &SampleIdentity| {
            let hit_move = self.moves.get(lane)?;
            let drawn_for = moment.strike(lane).and_then(|strike| strike.row_id.as_ref());
            hit_move.rows.iter().find(|(id, _)| Some(id) == drawn_for).map(|(_, to)| to).or(hit_move.rest.as_ref()).cloned()
        };
        hits.move_hits_to(target).map_err(|time| format!("Two sounds would meet on one osu! hitsound at {} ms. Nothing was changed.", time.ms().round()))?;
        for lane in &self.left {
            if !hits.moments().iter().any(|moment| moment.has_hit(lane)) {
                hits.set_lane_hidden(lane, true);
            }
        }
        Ok(())
    }

    /// Puts the new lanes in `kit`, named as `hits` has them after [`Self::apply`].
    pub(crate) fn assign(&self, kit: &mut DrumMap, hits: &Hitsounds) {
        for (row, step) in kit.rows.iter_mut().zip(&self.steps) {
            if let Some(lane) = step.lane().and_then(|lane| hits.lane(lane)) {
                row.lane = Some(lane_key(lane));
            }
        }
    }
}

/// What a row takes along to an osu! hitsound that has hits of no row already.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Share {
    Whole,
    /// Some hits would land on others, and nothing says they are the row's. All such hits stay, so
    /// none is lost.
    HitsStay,
    /// Hits of the row itself would land on others.
    No,
}

fn is_drawn_for(moment: &Moment, lane: &SampleIdentity, id: &str) -> bool {
    moment.has_hit(lane) && moment.strike(lane).and_then(|strike| strike.row_id.as_deref()) == Some(id)
}

/// Whether row `at` can take its hits from `source` to `lane`, which has hits of no row. `group` has
/// all rows on `source`. No hit may be lost.
fn share(hits: &Hitsounds, kit: &DrumMap, at: usize, source: &SampleIdentity, group: &[usize], lane: &SampleIdentity) -> Share {
    if plays_default(source, lane) {
        return Share::Whole;
    }
    let mut share = Share::Whole;
    for moment in hits.moments().iter().filter(|m| m.has_hit(source) && m.has_hit(lane)) {
        // The hits of a `vst-drum-*` lane are always its row's.
        if is_virtual(source) || is_drawn_for(moment, source, &kit.rows[at].id) {
            return Share::No;
        }
        if !group.iter().any(|&other| is_drawn_for(moment, source, &kit.rows[other].id)) {
            share = Share::HitsStay;
        }
    }
    share
}

/// The lanes of the rows that stay, and both sides of each replaced sample. No picked row can have
/// one of them.
fn kept_lanes(
    hits: &Hitsounds,
    kit: &DrumMap,
    sources: &[Option<SampleIdentity>],
    groups: &BTreeMap<&SampleIdentity, Vec<usize>>,
    picked: &[bool],
) -> HashSet<SampleIdentity> {
    let leaves = |lane: &SampleIdentity| groups.get(lane).is_some_and(|rows| rows.iter().all(|&i| picked[i]));
    let mut kept = HashSet::new();
    for (source, slot) in hits.lane_slots() {
        kept.insert(source.clone());
        if !leaves(source) {
            kept.insert(slot.clone());
        }
    }
    for (i, row) in kit.rows.iter().enumerate().filter(|(i, _)| !picked[*i]) {
        kept.extend(sources[i].clone());
        kept.extend(row.lane.as_deref().and_then(DrumFamily::osu_lane_of_key));
    }
    kept
}
