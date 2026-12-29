//! Drum Map Setup's own Undo and Redo, and its "Fix double sounds". Undo covers the drum map's
//! rows while the editor runs; the song's notes and samples keep the editor's Undo.

use super::{Application, DrumMapAction, DrumView, current_mapset, visible_lanes};
use crate::drum_library::row_member_lane_indices;
use dawsu_foundation::{CustomIndex, SampleIdentity, Sound};
use dawsu_hitsounding::{
    Lane, LaneSource,
    drums::{DrumMap, DrumRow, lane_for_key},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

const MAX_STEPS: usize = 100;

/// The drum map as the window last saw it, and the ones its Undo and Redo go back to.
pub(super) struct WindowEdits {
    path: PathBuf,
    /// The document and its place in the editor's own history. A step there can change notes
    /// along with the rows, so the rows alone do not go back past it.
    song: (u64, u64),
    revision: u64,
    last: DrumMap,
    done: Vec<DrumMap>,
    undone: Vec<DrumMap>,
}

/// Lanes the osu! lane picker showed for a pick, so they can be hidden again when the next pick
/// leaves them. Only for picks in a row: after any other change of the song (a note, a sample, an
/// Undo) they may hold something, and stay.
#[derive(Default)]
pub(super) struct PickedLanes {
    /// The document and its history's version after the last pick.
    at: Option<(u64, u64)>,
    lanes: Vec<SampleIdentity>,
}

fn song_version(app: &Application) -> Option<(u64, u64)> {
    Some((app.document_generation(), app.document()?.composer.history.version()))
}

fn song_place(app: &Application) -> Option<(u64, u64)> {
    let history = &app.document()?.composer.history;
    Some((app.document_generation(), history.evicted() + history.position() as u64))
}

/// The osu! hitsound lane `row` plays (`soft-hitclap3`), or `None` for a file with its own name.
fn osu_sound(row: &DrumRow, lanes: &[Lane]) -> Option<SampleIdentity> {
    let id = &lanes[lane_for_key(row.lane.as_deref()?, lanes)?].identity;
    matches!(id, SampleIdentity::Standard { sound: Sound::Hit(_), .. }).then(|| id.clone())
}

impl DrumView {
    /// The same path may be used for a brand new hitsound difficulty in this window.
    pub fn forget_deleted_difficulty(&mut self, removed: &crate::DeletedDifficulty) {
        let path = &removed.path;
        self.per_diff.remove(path);
        self.default_mode_saved_kit.remove(path);
        self.generated_lanes.remove(path);
        self.detected_ids.remove(path);
        self.color_memory.remove(path);
        if self.window_edits.as_ref().is_some_and(|edits| edits.path == *path) {
            self.window_edits = None;
            self.picked_lanes = PickedLanes::default();
        }
        self.bump_revision();
    }

    /// Called on each frame of the open window: what changed in the rows since the last call is
    /// one Undo step. Another drum map, difficulty or song step starts over.
    pub fn track_window_edits(&mut self, app: &Application) {
        let (Some(doc), Some(song)) = (app.document(), song_place(app)) else { return };
        let same_song = self.window_edits.as_ref().is_some_and(|w| w.path == doc.path && w.song == song);
        if same_song && self.window_edits.as_ref().is_some_and(|w| w.revision == self.revision) {
            return;
        }
        let Some(map) = self.kit_for(doc).map(|kit| kit.preset.clone()) else {
            self.window_edits = None;
            return;
        };
        match self.window_edits.as_mut().filter(|w| same_song && w.last.id == map.id) {
            Some(edits) => {
                edits.revision = self.revision;
                if edits.last != map {
                    edits.done.push(std::mem::replace(&mut edits.last, map));
                    edits.undone.clear();
                    if edits.done.len() > MAX_STEPS {
                        edits.done.remove(0);
                    }
                }
            }
            None => {
                self.window_edits =
                    Some(WindowEdits { path: doc.path.clone(), song, revision: self.revision, last: map, done: Vec::new(), undone: Vec::new() });
            }
        }
    }

    /// Whether the window's Undo and Redo have a step.
    pub fn window_steps(&self) -> (bool, bool) {
        self.window_edits.as_ref().map_or((false, false), |w| (!w.done.is_empty(), !w.undone.is_empty()))
    }

    /// Takes the window's last change of the rows back, or with `redo` makes it again. `None`
    /// when there is no step, else whether rows came, went or moved.
    pub fn step_window_edits(&mut self, app: &mut Application, expected_map: &Path, redo: bool) -> Result<Option<bool>, String> {
        current_mapset(app, expected_map)?;
        self.track_window_edits(app);
        let Some(edits) = self.window_edits.as_mut() else { return Ok(None) };
        let Some(kit) = self.per_diff.get_mut(expected_map) else { return Ok(None) };
        let (from, to) = if redo { (&mut edits.undone, &mut edits.done) } else { (&mut edits.done, &mut edits.undone) };
        let Some(map) = from.pop() else { return Ok(None) };
        let before = std::mem::replace(&mut edits.last, map.clone());
        to.push(before.clone());
        kit.preset = map.clone();
        kit.auto_detected = false;
        self.bump_revision();
        if let Some(edits) = self.window_edits.as_mut() {
            edits.revision = self.revision;
        }
        self.forget_changed_picks(app);
        self.show_changed_rows(app, &before, &map);
        self.hide_unused_picked_lanes(app);
        self.persist_edit(app, expected_map);
        self.sync_app(app);
        Ok(Some(!before.rows.iter().map(|row| &row.id).eq(map.rows.iter().map(|row| &row.id))))
    }

    /// The lanes of the rows that differ are shown again, and muted as the row says.
    fn show_changed_rows(&mut self, app: &mut Application, before: &DrumMap, map: &DrumMap) {
        let old: HashMap<&str, &DrumRow> = before.rows.iter().map(|row| (row.id.as_str(), row)).collect();
        for row in &map.rows {
            if old.get(row.id.as_str()).is_some_and(|old| old.lane == row.lane) {
                continue;
            }
            let lane = app.document().and_then(|doc| {
                let lanes = doc.composer.hitsounds().lanes();
                Some(lanes[lane_for_key(row.lane.as_deref()?, lanes)?].identity.clone())
            });
            if let Some(lane) = lane {
                self.show_picked_lane(app, &lane);
            }
        }
        let lanes = visible_lanes(app);
        for (row, members) in map.rows.iter().zip(row_member_lane_indices(app, map, &lanes)) {
            if old.get(row.id.as_str()).is_some_and(|old| old.muted != row.muted) {
                members.into_iter().for_each(|i| app.set_lane_muted(&lanes[i].identity, row.muted));
            }
        }
    }

    /// "Fix double sounds": each row on an osu! hitsound that a row above it plays goes to the
    /// next index of the same sound that is free: no row, note or sample file uses it. Notes stay
    /// on the lane they are on. The rows moved, and the rows left because no index was free.
    pub fn fix_double_sounds(&mut self, app: &mut Application, expected_map: &Path) -> Result<(usize, usize), String> {
        current_mapset(app, expected_map)?;
        let Some(doc) = app.document() else { return Ok((0, 0)) };
        let rows = &self.kit_for(doc).ok_or("Open a drum map first.")?.preset.rows;
        let model = doc.composer.hitsounds();
        let sounds: Vec<Option<SampleIdentity>> = rows.iter().map(|row| osu_sound(row, model.lanes())).collect();
        let mut taken: HashSet<SampleIdentity> = sounds.iter().flatten().cloned().collect();
        taken.extend(model.moments().iter().flat_map(|m| m.hits()).cloned());
        taken.extend(model.lanes().iter().filter(|lane| matches!(lane.source, LaneSource::File(_))).map(|lane| lane.identity.clone()));
        // A slot whose sound another file plays: a row there would play that file's lane.
        taken.extend(model.lanes().iter().filter_map(|lane| model.lane_slot(&lane.identity)).cloned());
        let mut seen = HashSet::new();
        let (mut moves, mut left) = (Vec::new(), 0);
        for (row, id) in sounds.into_iter().enumerate() {
            let Some(id) = id else { continue };
            if seen.insert(id.clone()) {
                continue;
            }
            let SampleIdentity::Standard { set, sound, index } = id else { continue };
            let next = (index.get() + 1..=super::mapping::MAX_OSU_INDEX)
                .map(|i| SampleIdentity::Standard { set, sound, index: CustomIndex::new(i) })
                .find(|next| !taken.contains(next));
            match next {
                Some(next) => {
                    taken.insert(next.clone());
                    moves.push((row, next));
                }
                None => left += 1,
            }
        }
        let moved = moves.len();
        self.assign_lanes(app, expected_map, moves)?;
        Ok((moved, left))
    }

    /// Puts each row on its lane, which is shown, in one edit.
    pub(super) fn assign_lanes(&mut self, app: &mut Application, expected_map: &Path, rows: Vec<(usize, SampleIdentity)>) -> Result<(), String> {
        self.forget_changed_picks(app);
        let mut lanes = Vec::new();
        for (row_index, lane) in rows {
            lanes.push((row_index, Some(self.show_picked_lane(app, &lane).ok_or("Open a difficulty first.")?)));
        }
        if !lanes.is_empty() {
            self.apply_action_and_sync(app, expected_map, DrumMapAction::AssignRows { lanes })?;
        }
        self.hide_unused_picked_lanes(app);
        self.sync_app(app);
        Ok(())
    }

    fn forget_changed_picks(&mut self, app: &Application) {
        if self.picked_lanes.at != song_version(app) {
            self.picked_lanes.lanes.clear();
        }
    }

    fn hide_unused_picked_lanes(&mut self, app: &mut Application) {
        let Some(document) = app.document() else { return };
        let Some(kit) = self.per_diff.get(&document.path) else { return };
        let lanes = document.composer.hitsounds().lanes();
        let played: HashSet<&SampleIdentity> =
            kit.preset.rows.iter().filter_map(|row| lane_for_key(row.lane.as_deref()?, lanes)).map(|i| &lanes[i].identity).collect();
        let (keep, hide): (Vec<_>, Vec<_>) = std::mem::take(&mut self.picked_lanes.lanes).into_iter().partition(|lane| played.contains(lane));
        if !hide.is_empty() {
            let active = app.active_lane_slot();
            let Some(document) = app.doc_session.document.as_mut() else { return };
            document.composer.history.update_external(|hits| hide.iter().for_each(|lane| hits.set_lane_hidden(lane, true)));
            app.restore_active_lane(active);
        }
        self.picked_lanes = PickedLanes { at: song_version(app), lanes: keep };
    }

    /// Shows `lane` for a row and gives its key. A lane that was never shown before is remembered,
    /// so it is hidden again once nothing plays it.
    fn show_picked_lane(&mut self, app: &mut Application, lane: &SampleIdentity) -> Option<String> {
        // Hiding a lane hides it in every Undo and Redo state, so one that a state shows (before
        // "Delete lane", say) stays: Undo may bring its notes back.
        let shown = visible_lanes(app).iter().any(|l| l.identity == *lane)
            || app.document()?.composer.history.states().any(|hits| hits.lane(lane).is_some() && !hits.is_lane_hidden(lane));
        let key = app.ensure_drum_target_lane(lane)?;
        if !shown {
            self.picked_lanes.lanes.push(lane.clone());
        }
        Some(key)
    }
}
