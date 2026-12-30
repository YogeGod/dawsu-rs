//! Snapshot projection types and `build_decorated_view` builder for [`crate::drum_view`].

use crate::drum_library::{DrumMapLibrary, DrumMapListItem, builtin_id, lane_display_meta};
use crate::drum_view::{SceneLaneKeys, hit_counts_for, visible_lanes};
use crate::presentation::scene_lane_key;
use crate::{Application, lane_name};
use dawsu_hitsounding::{
    Lane,
    colors::drum_kind_color,
    drums::{BUILTIN_DRUM_MAPS, DrumMap, DrumViewRow, INSTRUMENT_KIT_PRESETS, drum_rows, lane_for_key, lane_key},
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignableLane {
    pub key: String,
    pub name: String,
    pub scene_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrumSetupRow {
    pub assigned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choke_group: Option<u8>,
    pub index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_note: Option<u8>,
    pub lane_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lane_set: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged_lane_keys: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub midi_channel: Option<u8>,
    pub midi_note: Option<u8>,
    pub muted: bool,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snap_divisor: Option<u32>,
    /// The row's own color (`#rrggbb`); `None` shows its lanes' color or `standard_color`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The standard color of the row's instrument kind.
    pub standard_color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrumViewSnapshot {
    pub active_id: String,
    pub auto_detect: bool,
    pub enabled: bool,
    pub hide_unassigned: bool,
    pub lanes: Vec<AssignableLane>,
    pub maps: Vec<DrumMapListItem>,
    pub name: String,
    pub presets: Vec<&'static str>,
    pub rows: Vec<DrumSetupRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrumRowSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drum_row_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub midi_note: Option<u8>,
    pub name: Option<String>,
    pub row: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<usize>,
    /// The drum row's own color; `None` shows its lanes' color, else `standard_color`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The standard color of the drum row's instrument kind; `None` on a lane with no drum row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard_color: Option<String>,
    /// The kit piece the row shares an unfolding lane with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
    /// The row's fixed velocity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DrumRowGroups {
    pub groups: Vec<Vec<usize>>,
    pub group_of_lane: HashMap<usize, usize>,
    /// For each lane of a folded piece, the lanes with the same sound.
    pub(crate) sounds: HashMap<usize, Vec<usize>>,
}

impl DrumRowGroups {
    pub fn from_rows<'a>(snapshots: impl IntoIterator<Item = &'a DrumRowSnapshot>) -> Self {
        let mut groups = Vec::new();
        let mut group_of_lane = HashMap::new();
        for snap in snapshots {
            let members: Vec<usize> = if !snap.rows.is_empty() {
                snap.rows.clone()
            } else if let Some(row) = snap.row {
                vec![row]
            } else {
                continue;
            };
            let g = groups.len();
            for &row in &members {
                group_of_lane.entry(row).or_insert(g);
            }
            groups.push(members);
        }
        Self { groups, group_of_lane, sounds: HashMap::new() }
    }

    pub fn members_for_row(&self, row: usize) -> Option<&[usize]> {
        let &g = self.group_of_lane.get(&row)?;
        Some(self.groups[g].as_slice())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoratedDrumView {
    pub drum_view: DrumViewSnapshot,
    pub drum_rows: Option<Vec<DrumRowSnapshot>>,
}

pub(crate) struct ViewBuildContext<'a> {
    pub preset: &'a DrumMap,
    pub enabled: bool,
    pub auto_detect: bool,
    pub hide_unassigned: bool,
    pub library: &'a DrumMapLibrary,
}

pub(crate) fn resolve_row_lane_index(lanes: &[Lane], model: &dawsu_hitsounding::Hitsounds, key: &str) -> Option<usize> {
    let mut slot_indices = Vec::new();
    let mut slot_lanes = Vec::new();
    for (i, lane) in lanes.iter().enumerate() {
        if let Some(slot_lane) = model.lane_slot(&lane.identity).and_then(|slot| model.lane(slot)) {
            slot_indices.push(i);
            slot_lanes.push(slot_lane.clone());
        }
    }
    lane_for_key(key, &slot_lanes).map(|pos| slot_indices[pos]).or_else(|| lane_for_key(key, lanes))
}

pub(crate) fn build_decorated_view(ctx: ViewBuildContext<'_>, app: &Application, scene_lanes: Option<SceneLaneKeys<'_>>) -> Option<DecoratedDrumView> {
    let document = app.document()?;
    let composer = &document.composer;
    let model = composer.hitsounds();
    let definitions: HashMap<_, _> = model.lanes().iter().map(|lane| (&lane.identity, lane)).collect();
    let hit_counts = hit_counts_for(document);
    let presets: Vec<&'static str> = BUILTIN_DRUM_MAPS.iter().map(|(name, _)| *name).chain(INSTRUMENT_KIT_PRESETS.iter().copied()).collect();
    let visible_lanes = visible_lanes(app);
    let assignable_lanes: Vec<AssignableLane> = visible_lanes
        .iter()
        .map(|lane| AssignableLane { key: lane_key(lane), name: lane_name(&lane.identity), scene_key: scene_lane_key(&lane.identity) })
        .collect();

    let active_id = if crate::drum_view::is_full_kit(ctx.preset) || ctx.library.contains_id(&ctx.preset.id) {
        ctx.preset.id.clone()
    } else if presets.contains(&ctx.preset.name.as_str()) {
        builtin_id(&ctx.preset.name)
    } else {
        ctx.preset.id.clone()
    };
    let maps = ctx.library.list_items(&active_id, &ctx.preset.name, ctx.preset.rows.len());

    let Some((lane_order, lane_keys)) = scene_lanes.filter(|_| ctx.enabled) else {
        let lane_refs: Vec<&Lane> = visible_lanes.iter().collect();
        let (groups, group_of) = crate::sound_groups::group_lanes_by_sound(&lane_refs, &|id| app.lane_clip(id), &hit_counts, true);
        let explicit_idxs: HashSet<usize> =
            ctx.preset.rows.iter().filter_map(|row| row.lane.as_deref().and_then(|key| lane_for_key(key, &visible_lanes))).collect();
        let mut claimed = explicit_idxs;
        let setup_rows: Vec<DrumSetupRow> = ctx
            .preset
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let matched_idx = row.lane.as_deref().and_then(|key| lane_for_key(key, &visible_lanes));
                let matched = matched_idx.map(|i| lane_key(&visible_lanes[i]));
                let mut merged_lane_keys = Vec::new();
                let mut member_idxs = Vec::new();
                if let Some(primary) = matched_idx {
                    member_idxs.push(primary);
                    if let Some(g) = group_of[primary] {
                        merged_lane_keys.push(lane_key(&visible_lanes[primary]));
                        for &sibling in &groups[g].member_indices {
                            if sibling != primary && claimed.insert(sibling) {
                                merged_lane_keys.push(lane_key(&visible_lanes[sibling]));
                                member_idxs.push(sibling);
                            }
                        }
                    }
                }
                let playing_idx = row.lane.as_deref().and_then(|key| resolve_row_lane_index(&visible_lanes, model, key)).or(matched_idx);
                let (sample_label, lane_set) = playing_idx.map(|i| lane_display_meta(&visible_lanes[i])).unwrap_or((None, None));
                let muted = if member_idxs.is_empty() { row.muted } else { member_idxs.iter().all(|&i| app.is_muted(&visible_lanes[i].identity)) };
                DrumSetupRow {
                    assigned: matched.is_some(),
                    choke_group: row.choke_group,
                    index,
                    input_note: row.input_note,
                    lane_key: matched.or_else(|| row.lane.clone()),
                    lane_set,
                    merged_lane_keys: if merged_lane_keys.len() > 1 { merged_lane_keys } else { Vec::new() },
                    midi_channel: row.midi_channel,
                    midi_note: row.midi_note,
                    muted,
                    name: row.name.clone(),
                    sample_label,
                    snap_divisor: row.snap_divisor,
                    color: row.color.clone(),
                    standard_color: drum_kind_color(row.kind).to_owned(),
                }
            })
            .collect();
        return Some(DecoratedDrumView {
            drum_view: DrumViewSnapshot {
                active_id,
                auto_detect: ctx.auto_detect,
                enabled: ctx.enabled,
                hide_unassigned: ctx.hide_unassigned,
                lanes: assignable_lanes,
                maps,
                name: ctx.preset.name.clone(),
                presets,
                rows: setup_rows,
            },
            drum_rows: None,
        });
    };

    let filled = |row: usize| {
        let (shown_key, shown_source_key) = lane_keys.get(row)?;
        let key = (shown_key != shown_source_key).then_some(shown_key.as_str())?;
        model.lanes().iter().find(|lane| scene_lane_key(&lane.identity) == key)
    };
    let visible_composer_rows: Vec<(usize, &Lane)> = lane_order
        .iter()
        .filter_map(|&row| {
            let identity = composer.lanes.get(row)?;
            Some((row, *definitions.get(identity)?))
        })
        .collect();
    let playing_refs: Vec<&Lane> = visible_composer_rows.iter().map(|(_, lane)| *lane).collect();
    let (audio_groups, audio_group_of) = crate::sound_groups::group_lanes_by_sound(&playing_refs, &|id| app.lane_clip(id), &hit_counts, true);
    let row_to_group: HashMap<usize, usize> =
        visible_composer_rows.iter().enumerate().filter_map(|(i, &(row, _))| audio_group_of[i].map(|g| (row, g))).collect();
    let group_rows: Vec<Vec<usize>> = audio_groups.iter().map(|group| group.member_indices.iter().map(|&idx| visible_composer_rows[idx].0).collect()).collect();

    let available: Vec<_> =
        visible_composer_rows.iter().copied().flat_map(|(row, lane)| std::iter::once((row, lane)).chain(filled(row).map(|slot| (row, slot)))).collect();
    let rows: HashMap<_, _> = available.iter().map(|(row, lane)| (&lane.identity, *row)).collect();
    let hidden = composer
        .lanes
        .iter()
        .filter(|lane| model.is_lane_hidden(lane))
        .flat_map(|lane| [Some(lane), model.lane_slot(lane)].into_iter().flatten())
        .filter(|lane| !rows.contains_key(lane))
        .filter_map(|lane| definitions.get(lane).copied());
    let lanes = available.iter().map(|(_, lane)| *lane).chain(hidden).cloned().collect::<Vec<_>>();
    let entries = drum_rows(Some(ctx.preset), &lanes);

    let explicit_rows: HashSet<usize> = entries
        .iter()
        .filter_map(|entry| match entry {
            DrumViewRow::Instrument { lane, .. } => rows.get(&lane.identity).copied(),
            _ => None,
        })
        .collect();
    let mut claimed_for_presets = explicit_rows.clone();
    let mut preset_members_by_index: Vec<Vec<usize>> = vec![Vec::new(); ctx.preset.rows.len()];
    let mut merged_by_primary: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, entry) in entries.iter().take(ctx.preset.rows.len()).enumerate() {
        if let DrumViewRow::Instrument { lane, .. } = entry
            && let Some(&primary) = rows.get(&lane.identity)
        {
            let mut members = vec![primary];
            if let Some(&g) = row_to_group.get(&primary) {
                for &sibling in &group_rows[g] {
                    if sibling != primary && claimed_for_presets.insert(sibling) {
                        members.push(sibling);
                    }
                }
            }
            merged_by_primary.entry(primary).or_insert_with(|| members.clone());
            preset_members_by_index[index] = members;
        }
    }

    let playing_lane_key = |composer_row: usize| -> Option<String> {
        let id = composer.lanes.get(composer_row)?;
        definitions.get(id).map(|l| lane_key(l))
    };
    let setup_rows: Vec<DrumSetupRow> = entries
        .iter()
        .take(ctx.preset.rows.len())
        .enumerate()
        .map(|(index, entry)| match entry {
            DrumViewRow::Instrument { row, lane } if rows.contains_key(&lane.identity) => {
                let primary = rows[&lane.identity];
                let member_rows = merged_by_primary.get(&primary);
                let merged = member_rows.filter(|m| m.len() > 1).map(|m| m.iter().filter_map(|&r| playing_lane_key(r)).collect()).unwrap_or_default();
                let muted = member_rows
                    .map(|m| m.iter().filter_map(|&r| composer.lanes.get(r)).all(|id| app.is_muted(id)))
                    .unwrap_or_else(|| app.is_muted(&lane.identity));
                let playing = composer.lanes.get(primary).and_then(|id| definitions.get(id).copied()).unwrap_or(lane);
                let (sample_label, lane_set) = lane_display_meta(playing);
                DrumSetupRow {
                    assigned: true,
                    choke_group: row.choke_group,
                    index,
                    input_note: row.input_note,
                    lane_key: Some(lane_key(lane)),
                    lane_set,
                    merged_lane_keys: merged,
                    midi_channel: row.midi_channel,
                    midi_note: row.midi_note,
                    muted,
                    name: row.name.clone(),
                    sample_label,
                    snap_divisor: row.snap_divisor,
                    color: row.color.clone(),
                    standard_color: drum_kind_color(row.kind).to_owned(),
                }
            }
            DrumViewRow::Instrument { row, .. } | DrumViewRow::Unassigned(row) => DrumSetupRow {
                assigned: false,
                choke_group: row.choke_group,
                index,
                input_note: row.input_note,
                lane_key: row.lane.clone(),
                lane_set: None,
                merged_lane_keys: Vec::new(),
                midi_channel: row.midi_channel,
                midi_note: row.midi_note,
                muted: row.muted,
                name: row.name.clone(),
                sample_label: None,
                snap_divisor: row.snap_divisor,
                color: row.color.clone(),
                standard_color: drum_kind_color(row.kind).to_owned(),
            },
            DrumViewRow::Other(_) => {
                unreachable!("first preset.rows.len() entries are preset rows")
            }
        })
        .collect();
    let mut names: HashMap<usize, Vec<&str>> = HashMap::new();
    for entry in &entries {
        if let DrumViewRow::Instrument { row, lane } = entry
            && let Some(&shown) = rows.get(&lane.identity)
        {
            names.entry(shown).or_default().push(&row.name);
        }
    }
    let mut shown_rows = HashSet::new();
    let mut shown = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match entry {
            DrumViewRow::Instrument { row: drum_row, lane } => {
                let Some(&primary) = rows.get(&lane.identity) else {
                    continue;
                };
                if !shown_rows.insert(primary) {
                    continue;
                }
                let members = preset_members_by_index[index].clone();
                for &m in &members {
                    shown_rows.insert(m);
                }
                shown.push(DrumRowSnapshot {
                    drum_row_index: Some(index),
                    midi_note: drum_row.midi_note,
                    name: Some(names[&primary].join(" / ")),
                    row: Some(primary),
                    rows: members,
                    color: drum_row.color.clone(),
                    standard_color: Some(drum_kind_color(drum_row.kind).to_owned()),
                    piece: drum_row.piece.clone(),
                    strength: drum_row.strength,
                });
            }
            DrumViewRow::Unassigned(row) => {
                if !ctx.hide_unassigned {
                    shown.push(DrumRowSnapshot {
                        drum_row_index: Some(index),
                        midi_note: row.midi_note,
                        name: Some(row.name.clone()),
                        row: None,
                        rows: Vec::new(),
                        color: row.color.clone(),
                        standard_color: Some(drum_kind_color(row.kind).to_owned()),
                        piece: row.piece.clone(),
                        strength: row.strength,
                    });
                }
            }
            DrumViewRow::Other(lane) => {
                let Some(&row) = rows.get(&lane.identity) else {
                    continue;
                };
                if shown_rows.contains(&row)
                    || (document.recovered_outputs.contains(&lane.identity) && !hit_counts.contains_key(&lane.identity) && !explicit_rows.contains(&row))
                {
                    continue;
                }
                let members: Vec<usize> = row_to_group
                    .get(&row)
                    .map(|&g| group_rows[g].iter().copied().filter(|m| !shown_rows.contains(m) && !explicit_rows.contains(m)).collect::<Vec<_>>())
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| vec![row]);
                let primary = members[0];
                for &m in &members {
                    shown_rows.insert(m);
                }
                shown.push(DrumRowSnapshot {
                    drum_row_index: None,
                    midi_note: None,
                    name: None,
                    row: Some(primary),
                    rows: members,
                    color: None,
                    standard_color: None,
                    piece: None,
                    strength: None,
                });
            }
        }
    }
    Some(DecoratedDrumView {
        drum_view: DrumViewSnapshot {
            active_id,
            auto_detect: ctx.auto_detect,
            enabled: ctx.enabled,
            hide_unassigned: ctx.hide_unassigned,
            lanes: assignable_lanes,
            maps,
            name: ctx.preset.name.clone(),
            presets,
            rows: setup_rows,
        },
        drum_rows: Some(crate::drum_view::gather_pieces(shown)),
    })
}
