//! Which drums play alone when the mapper picks them, in place of every hit without a hitnormal.
//! The choice belongs to the difficulty, so its session keeps it, by the drum map's id and its rows'
//! ids. `silent_switch` is the switch that turns silent hitnormals off for everything.

use crate::drum_view::DrumView;
use crate::project::{SessionSettings, lane_key};
use crate::{Application, Document, lane_name};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_hitsounding::colors::drum_kind_color;
use dawsu_hitsounding::drums::{DrumFamily, DrumKind, DrumMap, DrumRow, lane_for_key, read_dawsudrum};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/silent_rows/tests.rs"]
mod tests;

/// A picked row. Auto-detect gives its rows ids by their position, so an id alone can come to mean
/// another drum: the name or the lane has to agree, too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Picked {
    row: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lane: Option<String>,
}

impl Picked {
    fn of(row: &DrumRow) -> Self {
        Self { row: row.id.clone(), name: row.name.clone(), lane: lane_of(row) }
    }

    /// The same drum, also after one edit renamed it or put it on another lane.
    fn is(&self, row: &DrumRow) -> bool {
        self.row == row.id && (self.name == row.name || self.lane.is_some() && self.lane == lane_of(row))
    }
}

/// The row's lane in one spelling: a file that arrives does not make it another lane.
fn lane_of(row: &DrumRow) -> Option<String> {
    let key = row.lane.as_deref()?;
    Some(DrumFamily::osu_lane_of_key(key).map_or_else(|| key.to_owned(), |lane| lane_key(&lane)))
}

/// The picked rows of the drum map in use and the lane of each.
type Rows = BTreeMap<String, Option<String>>;

/// The choice as the session keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavedSilentRows {
    /// Only the picked drums. Off, the picks wait here and every hit counts.
    selected: bool,
    /// By drum map, so each has its own picks and changing the map loses none.
    #[serde(default)]
    kits: BTreeMap<String, Vec<Picked>>,
    /// What the last Save wrote the difficulty with; `None` for every hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    written: Option<Rows>,
}

impl SavedSilentRows {
    fn is_picked(&self, map: &DrumMap, row: &DrumRow) -> bool {
        self.kits.get(&map.id).is_some_and(|picks| picks.iter().any(|pick| pick.is(row)))
    }

    fn pick(&mut self, map: &DrumMap, row: &DrumRow, on: bool) {
        let picks = self.kits.entry(map.id.clone()).or_default();
        picks.retain(|pick| !pick.is(row));
        if on {
            picks.push(Picked::of(row));
        }
        self.kits.retain(|_, picks| !picks.is_empty());
    }

    /// What a Save writes the difficulty with now.
    fn rows(&self, map: Option<&DrumMap>) -> Option<Rows> {
        let picked = |map: &DrumMap| map.rows.iter().filter(|row| self.is_picked(map, row)).map(|row| (row.id.clone(), lane_of(row))).collect();
        self.selected.then(|| map.map(picked).unwrap_or_default())
    }

    /// The drum map changed from `old` to `new`. A pick whose drum is gone stays, for when Undo or
    /// the earlier drum map brings it back.
    fn follow(&mut self, old: Option<&DrumMap>, new: &DrumMap) {
        if let Some(picks) = self.kits.get_mut(&new.id) {
            for row in &new.rows {
                if let Some(pick) = picks.iter_mut().find(|pick| pick.is(row)) {
                    *pick = Picked::of(row);
                }
            }
            // Auto-detect found one more drum above it: the same drum has another number now.
            let gone: Vec<usize> = (0..picks.len()).filter(|&at| !new.rows.iter().any(|row| picks[at].is(row))).collect();
            for at in gone {
                let same = |row: &&DrumRow| picks[at].lane.is_some() && picks[at].name == row.name && picks[at].lane == lane_of(row);
                let mut found = new.rows.iter().filter(same);
                if let (Some(row), None) = (found.next(), found.next())
                    && !picks.iter().any(|pick| pick.is(row))
                {
                    picks[at] = Picked::of(row);
                }
            }
            return;
        }
        // A rebuilt drum map has a new id and keeps its rows'. A copy gives each row a new one.
        let Some(old) = old else { return };
        let same_drum = |(a, b): (&DrumRow, &DrumRow)| a.name == b.name && a.kind == b.kind && a.midi_note == b.midi_note;
        let is_copy = old.rows.len() == new.rows.len() && old.rows.iter().zip(&new.rows).all(same_drum);
        let earlier = |at: usize, row: &DrumRow| {
            if is_copy { old.rows.get(at) } else { old.rows.iter().find(|old| Picked::of(old).is(row)) }
        };
        let picks: Vec<Picked> = new
            .rows
            .iter()
            .enumerate()
            .filter(|(at, row)| earlier(*at, row).is_some_and(|old_row| self.is_picked(old, old_row)))
            .map(|(_, row)| Picked::of(row))
            .collect();
        if !picks.is_empty() {
            self.kits.insert(new.id.clone(), picks);
        }
    }
}

/// The document's place, its history and view, and the choice and the drum map: all that the
/// resolved lanes depend on.
type At = (u64, u64, u64, u64);

/// The list also follows the drum view revision, including row names, order and colors.
type ShownDrums = ((At, u64), Arc<SilentDrums>);

/// The choice of the open difficulty.
#[derive(Default)]
pub(crate) struct SilentRows {
    saved: SavedSilentRows,
    /// `saved` for the drum map in use. Compared on every frame, so it is kept.
    now: Option<Rows>,
    revision: u64,
    lanes: Mutex<Option<(At, BTreeSet<SampleIdentity>)>>,
    shown: Mutex<Option<ShownDrums>>,
}

fn read_map(json: Option<&str>) -> Option<DrumMap> {
    read_dawsudrum(json?).ok()
}

impl SilentRows {
    pub(crate) fn opened(saved: Option<SavedSilentRows>, map: Option<&str>) -> Self {
        let mut rows = Self { saved: saved.unwrap_or_default(), ..Self::default() };
        rows.kit_changed(None, map);
        rows
    }

    /// `None` when the mapper never used it, so that the session stays one older builds read.
    pub(crate) fn to_save(&self) -> Option<SavedSilentRows> {
        (self.saved != SavedSilentRows::default()).then(|| self.saved.clone())
    }

    /// The difficulty has another drum map than before, or an edited one.
    pub(crate) fn kit_changed(&mut self, old: Option<&str>, new: Option<&str>) {
        if self.saved == SavedSilentRows::default() {
            return;
        }
        let new = read_map(new);
        if let Some(new) = &new {
            self.saved.follow(read_map(old).as_ref(), new);
        }
        self.put(self.saved.clone(), new.as_ref());
    }

    pub(crate) fn for_kit(&self, kit: &dawsu_hitsounding::drum_kit::DrumKit) -> SavedSilentRows {
        let mut saved = self.saved.clone();
        saved.selected = kit.silent_by_drum;
        let picks: Vec<_> = kit.map.rows.iter().filter(|row| kit.silent_rows.contains(&row.id)).map(Picked::of).collect();
        if !picks.is_empty() {
            saved.kits.insert(kit.map.id.clone(), picks);
        }
        saved
    }

    pub(crate) fn restore_kit(&mut self, mut saved: SavedSilentRows, map: Option<&DrumMap>) {
        // Undo crosses Saves too. Keep the comparison against what was actually written.
        saved.written.clone_from(&self.saved.written);
        self.put(saved, map);
    }

    fn put(&mut self, saved: SavedSilentRows, map: Option<&DrumMap>) {
        self.now = saved.rows(map);
        self.saved = saved;
        self.revision = self.revision.wrapping_add(1);
    }

    fn unsaved(&self) -> bool {
        self.now != self.saved.written
    }

    /// A Save wrote the difficulty with the choice in `sent`. One made since is still unsaved.
    pub(crate) fn mark_written(&mut self, sent: Option<&SessionSettings>) {
        self.saved.written = match sent {
            Some(sent) => sent.silent_rows.as_ref().and_then(|saved| saved.rows(read_map(sent.drum_map_json.as_deref()).as_ref())),
            None => self.now.clone(),
        };
    }
}

/// One drum of the difficulty's drum map, as Drum sound defaults lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SilentDrum {
    pub id: String,
    pub name: String,
    /// `#rrggbb`, as in Drum Map Setup.
    pub color: String,
    pub on: bool,
    /// The osu! hitsound it plays; `None` while it has none.
    pub sound: Option<String>,
    /// That is a hitnormal itself, which is always heard.
    pub is_hitnormal: bool,
    /// The other drums on the same sound: they can only be on or off together.
    pub shares_with: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SilentDrums {
    /// Only the drums that are on. Else every hit without a hitnormal plays alone.
    pub selected: bool,
    pub drums: Vec<SilentDrum>,
    /// Picks that belong to another drum map of this difficulty, while this one has none.
    pub picked_elsewhere: bool,
}

/// The lanes whose hits a drum row shows. The first is the one it plays.
struct RowLanes {
    plays: SampleIdentity,
    all: BTreeSet<SampleIdentity>,
}

/// Kick, snare and toms, with a rim or ghost note that is part of one of them.
fn is_kick_snare_or_tom(row: &DrumRow) -> bool {
    use DrumKind::{FloorTom, HighTom, Kick, MidTom, Rim, Snare};
    let drum = |kind: DrumKind| matches!(kind, Kick | Snare | Rim | HighTom | MidTom | FloorTom);
    drum(row.kind) || row.piece.as_deref().is_some_and(|piece| drum(DrumKind::from_name(piece)))
}

impl Application {
    /// The lanes that play alone when no hitnormal is drawn beside them: those of the picked drums,
    /// whether or not the Drums view and the Silent hitnormals switch are on. `None` is every lane.
    pub(crate) fn silent_drum_lanes(&self) -> Option<BTreeSet<SampleIdentity>> {
        let document = self.doc_session.document.as_ref()?;
        let rows = &document.silent_rows;
        rows.now.as_ref()?;
        let at = self.silent_rows_at(document);
        let mut known = rows.lanes.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, lanes)) = known.as_ref().filter(|(known, _)| *known == at) {
            return Some(lanes.clone());
        }
        let mut lanes = BTreeSet::new();
        if let Some(map) = read_map(document.drum_map_json.as_deref()) {
            for (row, found) in map.rows.iter().zip(self.lanes_of_rows(document, &map)) {
                if let Some(found) = found.filter(|_| rows.saved.is_picked(&map, row)) {
                    lanes.extend(found.all);
                }
            }
        }
        *known = Some((at, lanes.clone()));
        Some(lanes)
    }

    /// The picks changed since the last Save of the difficulty, also with no hit on any of them.
    pub(crate) fn silent_rows_unsaved(&self) -> bool {
        self.doc_session.document.as_ref().is_some_and(|document| document.silent_rows.unsaved())
    }

    pub(crate) fn kit_silence(
        hits: &dawsu_hitsounding::Hitsounds,
        map: &DrumMap,
        saved: &SavedSilentRows,
        clip: &impl Fn(&SampleIdentity) -> Option<Arc<dawsu_audio::AudioClip>>,
    ) -> crate::SilentHitnormals {
        if !saved.selected {
            return crate::SilentHitnormals::All;
        }
        let mut lanes = BTreeSet::new();
        for (row, found) in map.rows.iter().zip(Self::resolve_row_lanes(hits, map, clip)) {
            if let Some(found) = found.filter(|_| saved.is_picked(map, row)) {
                lanes.extend(found.all);
            }
        }
        crate::SilentHitnormals::Selected(lanes)
    }

    fn silent_rows_at(&self, document: &Document) -> At {
        (self.doc_session.document_generation, document.composer.history.version(), self.editor_view.view_revision, document.silent_rows.revision)
    }

    /// The lanes of each row: the one its key names, or the sample that took its place, and the
    /// lanes with the same sound that no other row has, as the Drums view shows them.
    fn lanes_of_rows(&self, document: &Document, map: &DrumMap) -> Vec<Option<RowLanes>> {
        Self::resolve_row_lanes(document.composer.hitsounds(), map, &|lane| self.lane_clip(lane))
    }

    fn resolve_row_lanes(
        hits: &dawsu_hitsounding::Hitsounds,
        map: &DrumMap,
        clip: &impl Fn(&SampleIdentity) -> Option<Arc<dawsu_audio::AudioClip>>,
    ) -> Vec<Option<RowLanes>> {
        let lanes = hits.lanes();
        let bound = |(at, lane): (usize, &dawsu_hitsounding::Lane)| Some((at, hits.lane(hits.lane_slot(&lane.identity)?)?.clone()));
        let (backing, slots): (Vec<usize>, Vec<dawsu_hitsounding::Lane>) = lanes.iter().enumerate().filter_map(bound).unzip();
        let full = crate::drum_view::is_full_kit(map);
        let find = |key: &str| {
            let at = lane_for_key(key, &slots).map(|slot| backing[slot]).or_else(|| lane_for_key(key, lanes))?;
            if full
                && hits.is_lane_hidden(&lanes[at].identity)
                && let Some(file) = key.strip_prefix("BeatmapFile|")
                && let Some(named) = lanes.iter().position(|l| matches!(&l.identity, SampleIdentity::File(name) if name == file))
            {
                return Some(named);
            }
            Some(at)
        };
        let plays: Vec<Option<usize>> = map.rows.iter().map(|row| row.lane.as_deref().and_then(find)).collect();
        let mut rows: Vec<Option<RowLanes>> = plays
            .iter()
            .map(|at| {
                let plays = lanes[(*at)?].identity.clone();
                let mut all = BTreeSet::from([plays.clone()]);
                // Two imported samples can fill one logical slot but still have separate picks.
                if let Some(slot) = hits.lane_slot(&plays)
                    && !(full && hits.lane_slots().any(|(other, target)| other != &plays && target == slot))
                {
                    all.insert(slot.clone());
                    all.extend(hits.lane_slots().filter(|(_, other)| *other == slot).map(|(sample, _)| sample.clone()));
                }
                Some(RowLanes { plays, all })
            })
            .collect();
        let mut taken: BTreeSet<SampleIdentity> = rows.iter().flatten().flat_map(|row| row.all.iter().cloned()).collect();
        let listed: Vec<&dawsu_hitsounding::Lane> = lanes.iter().collect();
        let (groups, group_of) = crate::sound_groups::group_lanes_by_sound(&listed, clip, &HashMap::new(), false);
        for (row, at) in rows.iter_mut().zip(&plays) {
            let (Some(row), Some(group)) = (row, at.and_then(|at| group_of[at])) else { continue };
            for &same in &groups[group].member_indices {
                let lane = &lanes[same].identity;
                if taken.insert(lane.clone()) {
                    row.all.insert(lane.clone());
                }
            }
        }
        rows
    }

    /// The drums of this difficulty's drum map and which are picked. Asked on every frame, so it is
    /// put together again only after a change.
    pub fn silent_drums(&self, drums: &DrumView) -> Arc<SilentDrums> {
        let Some(document) = self.doc_session.document.as_ref() else { return Arc::default() };
        let rows = &document.silent_rows;
        let at = (self.silent_rows_at(document), drums.revision());
        let mut shown = rows.shown.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, found)) = shown.as_ref().filter(|(known, _)| *known == at) {
            return Arc::clone(found);
        }
        // Drum Map Setup opened in the Hitsounds view shows a drum map that nothing has saved yet.
        let map = read_map(document.drum_map_json.as_deref()).or_else(|| drums.kit_for(document).map(|kit| kit.preset.clone()));
        let found = Arc::new(map.map_or_else(SilentDrums::default, |map| self.list_silent_drums(document, &map)));
        *shown = Some((at, Arc::clone(&found)));
        found
    }

    fn list_silent_drums(&self, document: &Document, map: &DrumMap) -> SilentDrums {
        let saved = &document.silent_rows.saved;
        let lanes = self.lanes_of_rows(document, map);
        let list = map.rows.iter().enumerate().map(|(at, row)| {
            let shares: Vec<&DrumRow> = with_same_lane(&lanes, at).filter(|&other| other != at).map(|other| &map.rows[other]).collect();
            let plays = lanes[at].as_ref().map(|lanes| &lanes.plays);
            SilentDrum {
                id: row.id.clone(),
                name: row.name.clone(),
                color: row.color.clone().unwrap_or_else(|| drum_kind_color(row.kind).to_owned()),
                on: saved.is_picked(map, row) || shares.iter().any(|other| saved.is_picked(map, other)),
                sound: plays.map(lane_name),
                is_hitnormal: matches!(plays, Some(SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })),
                shares_with: shares.iter().map(|other| other.name.clone()).collect(),
            }
        });
        let drums: Vec<SilentDrum> = list.collect();
        let picked_elsewhere = !saved.kits.is_empty() && !drums.iter().any(|drum| drum.on);
        SilentDrums { selected: saved.selected, drums, picked_elsewhere }
    }

    /// Whether the open difficulty counts only its picked drums.
    pub fn is_silent_by_drum(&self) -> bool {
        self.doc_session.document.as_ref().is_some_and(|document| document.silent_rows.saved.selected)
    }

    /// Only the picked drums play alone (`true`), or every hit without a hitnormal. The picks stay.
    pub fn set_silent_by_drum(&mut self, drums: &DrumView, selected: bool) -> Result<(), String> {
        self.change_silent_rows(drums, |saved, _, _| saved.selected = selected)
    }

    /// Picks or unpicks these drums, by their ids, with every drum on the same sound.
    pub fn pick_silent_drums(&mut self, drums: &DrumView, ids: &[String], on: bool) -> Result<(), String> {
        self.change_silent_rows(drums, |saved, map, lanes| {
            saved.selected = true;
            pick(saved, map, lanes, on, |row| ids.contains(&row.id));
        })
    }

    /// Picks just the kick, snare and toms, including articulations, in this kit.
    pub fn pick_silent_kick_snare_toms(&mut self, drums: &DrumView) -> Result<(), String> {
        self.change_silent_rows(drums, |saved, map, lanes| {
            saved.selected = true;
            saved.kits.remove(&map.id);
            pick(saved, map, lanes, true, is_kick_snare_or_tom);
        })
    }

    /// The session has the change before this returns, so neither a crash nor a close loses it.
    fn change_silent_rows(&mut self, drums: &DrumView, change: impl FnOnce(&mut SavedSilentRows, &DrumMap, &[Option<RowLanes>])) -> Result<(), String> {
        // A Save, an Export or its question has the earlier choice.
        if self.is_busy() || self.save_review_pending() {
            return Err("Wait for the current job before changing which drums play alone.".into());
        }
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        if let Some(problem) = &document.project_save_block {
            return Err(problem.clone());
        }
        // The picks go by the saved drum map. Default Hitsounding only lends the view another one.
        let lent = self.default_hitsound_mode() && document.drum_map_json.is_some();
        if !lent && drums.kit_for(document).is_some() {
            drums.persist_per_diff(self);
        }
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let map = read_map(document.drum_map_json.as_deref()).ok_or("Open a drum map first.")?;
        let lanes = self.lanes_of_rows(document, &map);
        let before = document.silent_rows.saved.clone();
        let mut after = before.clone();
        change(&mut after, &map, &lanes);
        if after == before {
            return Ok(());
        }
        self.project_save_starts()?;
        self.put_silent_rows(after, &map);
        if let Err(error) = self.save_session() {
            self.put_silent_rows(before, &map);
            self.bump_view_revision();
            return Err(error);
        }
        self.save_export.output_review = None;
        self.bump_view_revision();
        Ok(())
    }

    fn put_silent_rows(&mut self, saved: SavedSilentRows, map: &DrumMap) {
        if let Some(document) = self.doc_session.document.as_mut() {
            document.silent_rows.put(saved, Some(map));
        }
    }
}

/// The rows that play one of the lanes of row `at`, itself first of all.
fn with_same_lane(lanes: &[Option<RowLanes>], at: usize) -> impl Iterator<Item = usize> {
    let shares = move |other: &usize| match (&lanes[at], &lanes[*other]) {
        (Some(a), Some(b)) => !a.all.is_disjoint(&b.all),
        _ => at == *other,
    };
    (0..lanes.len()).filter(shares)
}

fn pick(saved: &mut SavedSilentRows, map: &DrumMap, lanes: &[Option<RowLanes>], on: bool, which: impl Fn(&DrumRow) -> bool) {
    let rows: BTreeSet<usize> = (0..map.rows.len()).filter(|&at| which(&map.rows[at])).flat_map(|at| with_same_lane(lanes, at)).collect();
    for at in rows {
        saved.pick(map, &map.rows[at], on);
    }
}
