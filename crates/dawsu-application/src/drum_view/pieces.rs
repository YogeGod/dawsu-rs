//! Kit pieces in the Drums view: which shown rows share one unfolding lane, and grouping them.
//!
//! The drum rows of a scene stay one per sound whether or not a piece is folded, so presets, export
//! and the sample browser never see folding. Only the timeline and [`DrumRowGroups`] fold them.

use super::{DrumMapAction, DrumRowGroups, DrumRowSnapshot, DrumView, Kit, current_mapset};
use crate::Application;
use dawsu_hitsounding::drums::{DrumMap, same_piece};
use std::path::Path;

/// The name a folded piece has among the lane layout's folded families.
pub fn piece_fold_key(piece: &str) -> String {
    format!("{}{}", crate::project::PIECE_FOLD_PREFIX, piece.to_lowercase())
}

/// One unfolding lane: its name and its rows, as indexes into the shown drum rows. The first is the
/// main sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownPiece {
    pub name: String,
    pub rows: Vec<usize>,
}

/// The pieces of `rows` with at least two sounds on a lane; a piece's other rows stay as they are.
pub fn shown_pieces(rows: &[DrumRowSnapshot]) -> Vec<ShownPiece> {
    let mut pieces: Vec<ShownPiece> = Vec::new();
    for (i, row) in rows.iter().enumerate().filter(|(_, row)| row.row.is_some()) {
        let Some(name) = &row.piece else { continue };
        match pieces.iter_mut().find(|p| same_piece(&p.name, name)) {
            Some(piece) => piece.rows.push(i),
            None => pieces.push(ShownPiece { name: name.clone(), rows: vec![i] }),
        }
    }
    pieces.retain(|p| p.rows.len() > 1);
    pieces
}

/// Puts each piece's rows together, where its first row stands.
pub(crate) fn gather_pieces(rows: Vec<DrumRowSnapshot>) -> Vec<DrumRowSnapshot> {
    let pieces = shown_pieces(&rows);
    if pieces.is_empty() {
        return rows;
    }
    let mut order: Vec<usize> = Vec::with_capacity(rows.len());
    for i in 0..rows.len() {
        match pieces.iter().find(|p| p.rows.contains(&i)) {
            Some(piece) if piece.rows[0] == i => order.extend(&piece.rows),
            Some(_) => {}
            None => order.push(i),
        }
    }
    let mut rows: Vec<Option<DrumRowSnapshot>> = rows.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| rows[i].take()).collect()
}

impl DrumRowGroups {
    /// The groups edits act on: like [`Self::from_rows`], with each `folded` piece as one group.
    pub fn from_folded_rows(rows: &[DrumRowSnapshot], folded: impl Fn(&str) -> bool) -> Self {
        let flat = Self::from_rows(rows);
        let pieces: Vec<ShownPiece> = shown_pieces(rows).into_iter().filter(|p| folded(&piece_fold_key(&p.name))).collect();
        if pieces.is_empty() {
            return flat;
        }
        let mut out = Self::default();
        for (i, row) in rows.iter().enumerate() {
            let own = |i: usize| rows[i].row.and_then(|r| flat.members_for_row(r)).unwrap_or(&[]);
            let piece = pieces.iter().find(|p| p.rows.contains(&i));
            let members: Vec<usize> = match piece {
                Some(piece) if piece.rows[0] == i => piece.rows.iter().flat_map(|&i| own(i)).copied().collect(),
                Some(_) => continue,
                None if row.row.is_some() || !row.rows.is_empty() => own(i).to_vec(),
                None => continue,
            };
            if let Some(piece) = piece {
                for &i in &piece.rows {
                    out.sounds.extend(own(i).iter().map(|&lane| (lane, own(i).to_vec())));
                }
            }
            for &lane in &members {
                out.group_of_lane.entry(lane).or_insert(out.groups.len());
            }
            out.groups.push(members);
        }
        out
    }

    /// The lanes with the same sound as `row`'s: all of its drum row, but in a folded piece only
    /// those of its own sound. Replacing a sample goes by these.
    pub fn sound_members_for_row(&self, row: usize) -> Option<&[usize]> {
        self.sounds.get(&row).map(Vec::as_slice).or_else(|| self.members_for_row(row))
    }

    /// Whether `row` is a lane of a folded piece.
    pub fn is_folded_piece(&self, row: usize) -> bool {
        self.sounds.contains_key(&row)
    }
}

/// The folded pieces of the open difficulty's lane layout.
pub(super) fn folded_keys(app: &Application) -> Vec<String> {
    let layout = app.document().and_then(|d| d.lane_layout());
    layout.map_or_else(Vec::new, |l| l.collapsed_families.iter().filter(|f| f.starts_with(crate::project::PIECE_FOLD_PREFIX)).cloned().collect())
}

/// A drop is one edit. Check the entire move before changing the first row.
fn reorder(map: &mut DrumMap, moves: &[(usize, usize)]) -> Result<(), String> {
    let len = map.rows.len();
    if moves.iter().any(|&(from, to)| from >= len || to >= len) {
        return Err("That drum row does not exist.".into());
    }
    for &(from, to) in moves {
        let row = map.rows.remove(from);
        map.rows.insert(to, row);
    }
    Ok(())
}

impl DrumView {
    /// Drum Map Setup keeps its own Undo history. Publish and save the kit only once per drop.
    pub fn move_setup_rows(&mut self, app: &mut Application, expected_map: &Path, moves: &[(usize, usize)]) -> Result<(), String> {
        current_mapset(app, expected_map)?;
        if moves.is_empty() {
            return Ok(());
        }
        self.library.ensure_loaded(app.data_root());
        let kit = self.kit_for_mut(expected_map).ok_or("Open a drum map first.")?;
        reorder(&mut kit.preset, moves)?;
        self.bump_revision();
        self.persist_edit(app, expected_map);
        self.sync_app(app);
        Ok(())
    }

    /// Groups, ungroups or reorders drum rows as one Undo step. A new group starts folded.
    pub(super) fn arrange_rows(&mut self, app: &mut Application, expected_map: &Path, action: DrumMapAction) -> Result<(), String> {
        current_mapset(app, expected_map)?;
        if app.is_stroke_open() {
            return Err("Finish the edit before changing the drum lanes.".into());
        }
        let kit = self.kit_for_mut(expected_map).ok_or("Open a drum map first.")?;
        let before = kit.clone();
        let mut map = kit.preset.clone();
        let mut fold = None;
        let label = match action {
            DrumMapAction::GroupRows { rows } => {
                fold = Some(map.group_rows(&rows).map_err(|e| e.to_string())?);
                "Put drums in one lane"
            }
            DrumMapAction::UngroupRow { row_index } => {
                map.ungroup_row(row_index).map_err(|e| e.to_string())?;
                "Take drum out of lane"
            }
            DrumMapAction::MakeMainRow { row_index } => {
                map.make_main_row(row_index).map_err(|e| e.to_string())?;
                "Make main sound"
            }
            DrumMapAction::MoveRows { moves } => {
                reorder(&mut map, &moves)?;
                "Move drum lanes"
            }
            _ => unreachable!("only row arrangements come here"),
        };
        if map == before.preset {
            return Ok(());
        }
        let after = Kit { preset: map, auto_detected: false, ..before.clone() };
        *self.kit_for_mut(expected_map).expect("found above") = after.clone();
        app.record_layout_step(label, before, after);
        self.bump_revision();
        if let Some(piece) = fold {
            let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
            if layout.collapsed_families.insert(piece_fold_key(&piece)) {
                app.set_lane_layout(layout)?;
            }
        }
        Ok(())
    }
}
