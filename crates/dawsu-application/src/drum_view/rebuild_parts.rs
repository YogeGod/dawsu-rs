//! How the checklist of Rebuild from Instrument meets the current drum map: which velocities and
//! lanes the map has now, and one unfolding lane for the sounds of each kit piece.

use super::velocity_zones::ZoneRow;
use super::{DrumView, RebuildKitGroup, RebuildKitItem, RebuildKitPreview, RebuildKitSource, VelocityZones, piece_fold_key};
use crate::Application;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::MomentId;
use dawsu_hitsounding::drums::{DrumKind, DrumMap, DrumRow, is_hihat_row};
use std::collections::HashSet;

/// Where a rebuilt row belongs.
pub(super) struct Placed {
    pub group: usize,
    /// The sound it is a part of, counted over the ticked ones.
    pub item: usize,
    pub piece: Option<String>,
    pub id: String,
    /// It can be the main sound of a new lane: a normal hit, not a choke or a part split off.
    pub main: bool,
}

impl RebuildKitGroup {
    /// A kit piece as an instrument reports it: its sounds go in one lane.
    pub fn new(name: impl Into<String>, items: Vec<RebuildKitItem>) -> Self {
        Self { name: name.into(), items, one_lane: true, one_lane_now: None }
    }

    /// The drum rows its ticked sounds make.
    pub fn sound_count(&self) -> usize {
        self.items.iter().filter(|item| item.included).map(|item| item.zones.zones().len()).sum()
    }
}

impl RebuildKitItem {
    /// A ticked sound with all velocities in one part.
    pub fn new(name: impl Into<String>, midi_note: u8) -> Self {
        let display_name = name.into();
        Self {
            id: 0,
            zones: VelocityZones::new(&display_name),
            display_name,
            midi_note,
            is_choke: false,
            is_misc_snare: false,
            is_flex: false,
            included: true,
            default_included: true,
            piece: None,
        }
    }

    fn is_snare(&self, group: &str) -> bool {
        let snare = |name: &str| matches!(DrumKind::from_name(name), DrumKind::Snare | DrumKind::Rim);
        snare(&self.display_name) || snare(group)
    }

    /// Splits the velocities of this sound; a softest snare is a ghost note. The new part's index.
    pub fn split(&mut self, group: &str) -> Option<usize> {
        let soft = if self.is_snare(group) { "Ghost" } else { "Soft" };
        self.zones.split(soft)
    }
}

/// A row for a sound that the map does not have yet. A name that says nothing about the drum, such
/// as "Ghost note", takes the instrument from the kit piece.
pub(super) fn new_row(id: String, name: &str, item: &RebuildKitItem, group: &RebuildKitGroup) -> DrumRow {
    let kinds = [name, &item.display_name, &group.name].map(DrumKind::from_name);
    DrumRow {
        id,
        kind: kinds.into_iter().find(|kind| *kind != DrumKind::Other).unwrap_or(DrumKind::Other),
        color: None,
        choke_group: (is_hihat_row(name) || is_hihat_row(&item.display_name)).then_some(1),
        name: name.to_owned(),
        lane: None,
        slot: None,
        midi_note: Some(item.midi_note.min(127)),
        input_note: None,
        midi_channel: None,
        strength: None,
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        piece: None,
    }
}

impl DrumView {
    /// Puts what the current map has into a detected kit: its sounds, names and velocities, and
    /// whether they share a lane. Rebuilding right away then changes nothing.
    pub(super) fn show_current_map(&self, app: &Application, preview: &mut RebuildKitPreview) {
        let Some(doc) = app.document() else { return };
        let Some(map) = self.kit_for(doc).filter(|kit| !kit.auto_detected).map(|kit| &kit.preset) else { return };
        let hits = doc.composer.hitsounds();
        let used: HashSet<&SampleIdentity> = hits.moments().iter().flat_map(|m| m.hits()).collect();
        let has_hits = |row: &DrumRow| {
            let lane = row.lane.as_deref().and_then(|key| crate::drum_view_snapshot::resolve_row_lane_index(hits.lanes(), hits, key));
            lane.is_some_and(|i| used.contains(&hits.lanes()[i].identity))
        };
        let zone_row =
            |row: &DrumRow| ZoneRow { id: row.id.clone(), name: row.name.clone(), strength: row.strength, range: row.input_velocity, has_hits: has_hits(row) };
        let named = |row: &DrumRow, item: &RebuildKitItem| row.name.eq_ignore_ascii_case(&item.display_name);
        let on_note = |note: u8| map.rows.iter().filter(move |r| r.midi_note == Some(note));
        let items = || preview.groups.iter().flat_map(|g| &g.items);
        // A note alone tells a renamed row only within the same kit.
        let same_name = map.name.eq_ignore_ascii_case(&preview.suggested_preset_name);
        let same_kit = same_name || items().any(|item| on_note(item.midi_note).any(|r| named(r, item)));
        let mut notes = [0usize; 128];
        items().for_each(|item| notes[usize::from(item.midi_note.min(127))] += 1);
        // Another preset of the instrument has other notes: what this map lacks is new there.
        let same_sounds = same_name && map.rows.iter().filter_map(|row| row.midi_note).all(|note| notes[usize::from(note.min(127))] > 0);
        let confirmed = preview.source == RebuildKitSource::Confirmed;
        for group in &mut preview.groups {
            for item in &mut group.items {
                // In a kit with another name, an extra sound needs its own name too: the same note can be another drum.
                let known = same_name || (same_kit && (item.included || on_note(item.midi_note).any(|row| named(row, item))));
                let alone = known && notes[usize::from(item.midi_note.min(127))] == 1;
                // A remembered split is only news to a map that has the note as one other sound. One
                // with a velocity was set by the mapper, who may have merged its parts.
                if confirmed
                    && alone
                    && let [row] = on_note(item.midi_note).collect::<Vec<_>>()[..]
                    && row.input_velocity.is_none()
                    && row.strength.is_none()
                    && item.zones.follow(zone_row(row))
                {
                    item.included = true;
                    continue;
                }
                let rows: Vec<&DrumRow> = on_note(item.midi_note).filter(|row| alone || named(row, item)).collect();
                let all = VelocityZones::from_rows(&item.display_name, rows.iter().map(|row| zone_row(row)).collect());
                let one = || match rows.iter().filter(|row| named(row, item)).collect::<Vec<_>>()[..] {
                    [row] => VelocityZones::from_rows(&item.display_name, vec![zone_row(row)]),
                    _ => None,
                };
                if let Some(zones) = all.or_else(one) {
                    item.zones = zones;
                }
                // A sound the map has is ticked. The same kit without it had it unticked.
                let has = item.zones.zones().iter().any(|zone| map.rows.iter().any(|row| Some(&row.id) == zone.row.as_ref()));
                item.included = has || (item.included && !same_sounds);
            }
            let ids: HashSet<&String> = group.items.iter().flat_map(|item| item.zones.zones()).filter_map(|zone| zone.row.as_ref()).collect();
            let rows: Vec<&DrumRow> = map.rows.iter().filter(|row| ids.contains(&row.id)).collect();
            if rows.len() > 1 {
                let now = rows.iter().any(|row| row.piece.is_some());
                (group.one_lane, group.one_lane_now) = (now, Some(now));
            }
        }
    }
}

/// Puts the sounds of each kit piece in one lane, or takes them apart, as the checklist says. What
/// the mapper did not change stays as the map has it. New lanes go to `folds`, to start folded.
pub(super) fn arrange(preset: &mut DrumMap, before: Option<&DrumMap>, preview: &RebuildKitPreview, placed: &[Placed], folds: &mut Vec<String>) {
    let is_new = |id: &String| before.is_none_or(|map| !map.rows.iter().any(|r| r.id == *id));
    let mut done: Vec<(usize, Option<&String>)> = Vec::new();
    for first in placed {
        let key = (first.group, first.piece.as_ref());
        if done.contains(&key) {
            continue;
        }
        done.push(key);
        let group = &preview.groups[first.group];
        let sounds: Vec<&Placed> = placed.iter().filter(|p| (p.group, p.piece.as_ref()) == key).collect();
        let changed = group.one_lane_now != Some(group.one_lane);
        if !group.one_lane {
            // Rows of a remembered kit bring their lane along. Lanes made by hand stay.
            let apart = |row: &DrumRow| (group.one_lane_now == Some(true) || is_new(&row.id)) && sounds.iter().any(|p| p.id == row.id);
            preset.rows.iter_mut().filter(|row| apart(row)).for_each(|row| row.piece = None);
            continue;
        }
        let name = key.1.map_or(group.name.as_str(), String::as_str);
        let (new, old): (Vec<&Placed>, Vec<&Placed>) = sounds.iter().copied().partition(|p| is_new(&p.id));
        if !changed && !old.is_empty() {
            new.into_iter().for_each(|sound| join(preset, sound, &old, name, folds));
            continue;
        }
        if sounds.len() < 2 {
            continue;
        }
        let indices: Vec<usize> = sounds.iter().filter_map(|p| row_of(preset, p)).collect();
        let was_piece = !old.is_empty() && indices.iter().any(|&i| preset.rows[i].piece.is_some());
        let Ok(piece) = preset.group_rows_as(&indices, Some(name)) else { continue };
        if !was_piece {
            folds.push(piece);
        }
        if old.is_empty()
            && let Some(main) = sounds.iter().find(|p| p.main).and_then(|p| preset.rows.iter().position(|r| r.id == p.id))
        {
            let _ = preset.make_main_row(main);
        }
    }
    // A removed sound can leave its lane with only one: an ordinary row again.
    let alone: Vec<usize> = (0..preset.rows.len()).filter(|&i| preset.rows[i].piece.as_deref().is_some_and(|p| preset.piece_rows(p).len() == 1)).collect();
    alone.into_iter().for_each(|i| preset.rows[i].piece = None);
}

fn row_of(preset: &DrumMap, sound: &Placed) -> Option<usize> {
    preset.rows.iter().position(|r| r.id == sound.id)
}

/// Adds one new sound to the lane of the sound it was split from, else to the drum's lane. Sounds
/// the mapper took out of that lane stay out.
fn join(preset: &mut DrumMap, sound: &Placed, old: &[&Placed], name: &str, folds: &mut Vec<String>) {
    let in_piece = |p: &&&Placed| row_of(preset, p).is_some_and(|i| preset.rows[i].piece.is_some());
    let to = old.iter().find(|p| p.item == sound.item).or_else(|| old.iter().find(in_piece)).or(old.first());
    let (Some(to), Some(at)) = (to.and_then(|p| row_of(preset, p)), row_of(preset, sound)) else { return };
    let alone = preset.rows[to].piece.is_none();
    let wanted = if preset.piece_rows(name).is_empty() { name.to_owned() } else { preset.rows[to].name.clone() };
    if let Ok(piece) = preset.group_rows_as(&[to, at], Some(&wanted))
        && alone
    {
        folds.push(piece);
    }
}

/// A hit that was drawn at the velocity a row had, and the velocity it gets.
pub(super) struct Restrike {
    pub lane: SampleIdentity,
    pub row: String,
    pub from: u8,
    pub to: u8,
}

/// The hits to change for the rows whose velocity is not what `before` has. Hits recorded at
/// another velocity keep theirs.
pub(super) fn restrikes(app: &Application, before: &DrumMap, after: &DrumMap) -> Vec<Restrike> {
    let Some(doc) = app.document() else { return Vec::new() };
    let hits = doc.composer.hitsounds();
    let changed = |row: &DrumRow| {
        let from = before.rows.iter().find(|r| r.id == row.id)?.strength?;
        let to = row.strength.filter(|&to| to != from)?;
        let lane = crate::drum_view_snapshot::resolve_row_lane_index(hits.lanes(), hits, row.lane.as_deref()?)?;
        Some(Restrike { lane: hits.lanes()[lane].identity.clone(), row: row.id.clone(), from, to })
    };
    after.rows.iter().filter_map(changed).collect()
}

pub(super) fn restrike(hits: &mut dawsu_hitsounding::Hitsounds, changes: &[Restrike]) {
    for change in changes {
        for at in 0..hits.moments().len() {
            let Some(strike) = hits.moments()[at].strike(&change.lane) else { continue };
            if strike.velocity == change.from && strike.row_id.as_ref() == Some(&change.row) {
                let strike = dawsu_hitsounding::model::DrumStrike { velocity: change.to, row_id: Some(change.row.clone()) };
                hits.set_strike(MomentId(at), &change.lane, strike);
            }
        }
    }
}

impl Application {
    /// New unfolding lanes start folded.
    pub(super) fn fold_pieces(&mut self, pieces: &[String]) {
        let mut layout = self.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
        let mut changed = false;
        for piece in pieces {
            changed |= layout.collapsed_families.insert(piece_fold_key(piece));
        }
        if changed {
            // Not worth refusing the kit for: the lanes just start unfolded.
            let _ = self.set_lane_layout(layout);
        }
    }
}
