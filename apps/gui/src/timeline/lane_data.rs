use super::*;

use crate::lanes::{header_rows, lane_caption, lane_sound};
use dawsu_application::view::SceneSnapshot;

/// One lane with its hits' times, in the composer's lane order.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The lane's row in the scene (`SceneSnapshot::lanes`), which the editor's tools take.
    pub scene_row: usize,
    /// The scene's lane key, which mute and solo name the lane by.
    pub key: String,
    /// The lanes the row shows (one, a drum's merged lanes, or a main lane and its folded layers) as scene rows and lane keys.
    pub members: Vec<usize>,
    pub keys: Vec<String>,
    /// The lane layout's key for this lane's colour and name, and the colour the mapper picked.
    pub colour_key: String,
    pub member_colour_keys: Vec<String>,
    pub colour: Option<String>,
    /// The header's name ("Clap 2", or the mapper's own name), optional resolved sample filename
    /// subtitle ("soft-hitclap.wav"), tag ("Soft", "File"), and per-lane sound icon.
    pub name: String,
    pub caption: Option<String>,
    pub set: String,
    pub icon: LaneIcon,
    pub group: Option<&'static str>,
    pub muted: bool,
    pub solo: bool,
    /// The lane family (a sample and its numbered layers) and the row's place in it: the main lane
    /// with a fold arrow, or a layer under it (Tauri `familyParents`, `familyLayers`).
    pub family: Option<String>,
    pub family_head: bool,
    pub layer: bool,
    /// + adds a numbered layer; − removes the lane (`None`: no − at all, as for a drum row).
    pub can_add_layer: bool,
    pub remove: Option<bool>,
    /// The lane's sample can be replaced (and cloned); false for slider lanes (`SceneLane::can_replace`).
    pub can_replace: bool,
    /// The lane's own name before any rename (`SceneLane::name`), which a rename back to it clears.
    pub default_name: String,
    /// The lane's hits in the map (`SceneLane::hit_count`), not counting folded layers.
    pub hit_count: usize,
    /// The scene's key for the lane's sample, which removing it names.
    pub source_key: String,
    /// The drum VST3 tag: `Some(true)` when the lane plays through the instrument, `Some(false)`
    /// when it has a note but is bypassed, `None` when it has no note or no instrument is on.
    pub vst: Option<bool>,
    pub hits_ms: Vec<f64>,
    /// Each hit's volume (its own gain, else its moment's), or `None` when it is muted.
    pub volumes: Vec<Option<i32>>,
    /// Each hit's volume even when muted, and whether an object sits at its time (the hit card).
    pub gains: Vec<i32>,
    pub on_object: Vec<bool>,
    pub selected: Vec<bool>,
    pub hit_colors: Vec<Option<[u8; 3]>>,
    /// The sounds of a kit piece this row shows, and which of them each hit is.
    pub piece: Option<PieceHits>,
}

impl Row {
    /// Whether the name of the row is that of the lane at scene row `lane`: its own, or that of the
    /// drum it is a part of. The row of a folded family has the name of its main lane.
    pub fn names(&self, lane: usize) -> bool {
        self.scene_row == lane || self.members.contains(&lane) && (!self.family_head || self.piece.is_some())
    }
}

/// The lanes that have hits and the header rows that lay them out in sample-set folders.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lanes {
    pub rows: Vec<Row>,
    pub header: Vec<HeaderRow>,
    /// Display rows whose default Other swatch belongs to the drum header only.
    pub(crate) neutral_drums: std::collections::BTreeSet<usize>,
    /// The default skin lanes the map hides (Tauri `hiddenSkinCount`): 'Show N default lanes'.
    pub hidden_skin: usize,
    /// Custom sample-set folder header colours (`normal`, `soft`, `drum` -> `#rrggbb`).
    pub folder_colours: std::collections::BTreeMap<String, String>,
    /// The lanes under the "Other lanes in this map" divider.
    pub others: crate::lanes::OtherLanes,
    /// File provenance, indexed by scene row, also for folded layers.
    pub(crate) rendered: std::collections::BTreeSet<usize>,
    /// Each moment's time, volume and the scene rows of its hits, for the overview's lane dots.
    pub overview: Vec<(f64, i32, Vec<usize>)>,
}

/// The lanes that have at least one hit, in the scene's order (the same view snapshot the Tauri app
/// draws from, MAP.md W0-2), named and foldered as the Tauri lane headers do (MAP.md W1-3).
#[cfg(test)]
pub fn lanes(app: &Application) -> Lanes {
    dawsu_application::view::snapshot_scene(app, true).as_ref().map_or_else(Lanes::default, lanes_of)
}

/// [`lanes`] from a scene already built (see `Native::sync_frame_scene`).
#[cfg(test)]
pub fn lanes_of(scene: &SceneSnapshot) -> Lanes {
    let mut rows = lane_rows(scene, true);
    rows.retain(|row| !row.hits_ms.is_empty());
    finish(scene, rows)
}

/// The timeline's lanes: every lane, or the Used only snapshot, that matches the lane filter
/// (Tauri `renderLanes`' `eligible`), in folders unless the layout is a plain list.
pub fn lanes_with(scene: &SceneSnapshot, options: &crate::popovers::LaneOptions) -> Lanes {
    let mut rows = lane_rows(scene, true);
    rows.retain(|row| {
        let lane = &scene.lanes[row.scene_row];
        options.used.as_ref().is_none_or(|keys| keys.contains(&lane.key))
            && !(options.kit_only && scene.other_lane_rows.contains(&row.scene_row))
            && crate::popovers::lane_matches(&[row.name.as_str(), lane.name.as_str(), lane.sample.as_deref().unwrap_or("")], &options.filter)
    });
    finish(scene, rows)
}

/// [`finish_listed`] on the listed lanes, then the scene's other lanes under the "Other lanes in
/// this map" divider, outside folders, families and folding, so none of their hits hide.
fn finish(scene: &SceneSnapshot, rows: Vec<Row>) -> Lanes {
    let (rows, others): (Vec<Row>, Vec<Row>) = rows.into_iter().partition(|r| !scene.other_lane_rows.contains(&r.scene_row));
    let mut lanes = finish_listed(scene, rows);
    lanes.others = crate::lanes::append_other_lanes(&mut lanes.header, &mut lanes.rows, others, others_folded(scene));
    lanes
}

pub(super) fn others_folded(scene: &SceneSnapshot) -> bool {
    scene.lane_layout.as_ref().is_some_and(|l| l.folder_collapsed(crate::lanes::OTHER_LANES_FOLDER))
}

fn finish_listed(scene: &SceneSnapshot, mut rows: Vec<Row>) -> Lanes {
    let layout = scene.lane_layout.as_ref();
    fold_families(scene, &mut rows);
    // The default skin lanes left out of the scene's lane order (Tauri `hiddenSkinCount`).
    let hidden_skin = scene.lanes.iter().enumerate().filter(|(i, l)| !scene.lane_order.contains(i) && l.index == Some(0) && l.group.is_some()).count();
    let folder_colours: std::collections::BTreeMap<String, String> =
        ["normal", "soft", "drum"].into_iter().filter_map(|g| layout.and_then(|l| l.folder_colour(g)).map(|c| (g.to_owned(), c.to_owned()))).collect();
    if layout.is_some_and(|l| l.plain_list()) {
        let header = (0..rows.len()).map(HeaderRow::Lane).collect();
        return Lanes { rows, header, hidden_skin, folder_colours, ..Lanes::from_scene(scene) };
    }
    let default_order = ["normal", "soft", "drum"].map(String::from);
    let order: Vec<&str> = layout.map_or(&default_order[..], |l| l.folder_order()).iter().map(String::as_str).collect();
    let groups: Vec<Option<&str>> = rows.iter().map(|r| r.group).collect();
    let mut header = header_rows(&groups, &order);
    // A folded folder keeps its row and hides its lanes (Tauri `collapsedFolders`).
    header.retain(|h| !matches!(h, HeaderRow::Lane(i) if rows[*i].group.is_some_and(|g| layout.is_some_and(|l| l.folder_collapsed(g)))));
    Lanes { rows, header, hidden_skin, folder_colours, ..Lanes::from_scene(scene) }
}

/// `familyMains`: each family's main lane among `lanes` (family, index): its lane 1, else its first
/// lane 0.
pub fn family_mains(lanes: &[(Option<&str>, Option<u32>)]) -> Vec<(String, usize)> {
    let mut mains: Vec<(String, usize)> = Vec::new();
    for (row, (family, index)) in lanes.iter().enumerate() {
        let Some(family) = family else { continue };
        let known = mains.iter().position(|m| m.0 == *family);
        match (index, known) {
            (Some(1), Some(at)) => mains[at].1 = row,
            (Some(1), None) | (Some(0), None) => mains.push((family.to_string(), row)),
            _ => {}
        }
    }
    mains
}

/// Marks each family's main lane and its layers: a family of two or more shown lanes under a shown
/// main lane. A folded family's layers leave the list and their hits show on the main lane.
fn fold_families(scene: &SceneSnapshot, rows: &mut Vec<Row>) {
    let info: Vec<(Option<&str>, Option<u32>)> = rows.iter().map(|r| (r.family.as_deref(), scene.lanes[r.scene_row].index)).collect();
    let mains = family_mains(&info);
    let mut folded: Vec<(usize, usize)> = Vec::new();
    for (family, main) in &mains {
        let members: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].family.as_deref() == Some(family.as_str())).collect();
        if members.len() < 2 {
            continue;
        }
        rows[*main].family_head = true;
        let collapsed = scene.lane_layout.as_ref().is_some_and(|l| l.family_collapsed(family));
        for &i in members.iter().filter(|&&i| i != *main) {
            rows[i].layer = true;
            if collapsed {
                folded.push((i, *main));
            }
        }
    }
    for &(layer, main) in &folded {
        let from = rows[layer].clone();
        let moved: Vec<_> = (0..from.hits_ms.len())
            .map(|h| (from.hits_ms[h], from.volumes[h], from.selected[h], from.gains[h], from.on_object[h], from.hit_colors.get(h).copied().flatten()))
            .collect();
        let head = &mut rows[main];
        head.members.extend(from.members);
        head.keys.extend(from.keys);
        if !head.member_colour_keys.contains(&from.colour_key) {
            head.member_colour_keys.push(from.colour_key);
        }
        let mut all: Vec<_> = (0..head.hits_ms.len())
            .map(|h| (head.hits_ms[h], head.volumes[h], head.selected[h], head.gains[h], head.on_object[h], head.hit_colors.get(h).copied().flatten()))
            .chain(moved)
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        head.hits_ms = all.iter().map(|h| h.0).collect();
        head.volumes = all.iter().map(|h| h.1).collect();
        head.selected = all.iter().map(|h| h.2).collect();
        head.gains = all.iter().map(|h| h.3).collect();
        head.on_object = all.iter().map(|h| h.4).collect();
        head.hit_colors = all.iter().map(|h| h.5).collect();
    }
    let hidden: Vec<usize> = folded.iter().map(|f| f.0).collect();
    let mut index = 0..;
    rows.retain(|_| index.next().is_some_and(|i| !hidden.contains(&i)));
}

/// The lane header's VST tag (Tauri `vstRouted` / `vstBypassed`): lit, dim, or none.
pub fn vst_tag(routed: Option<bool>, bypassed: Option<bool>) -> Option<bool> {
    match (routed, bypassed) {
        (Some(true), _) => Some(true),
        (_, Some(true)) => Some(false),
        _ => None,
    }
}

/// The lanes' rows with their hits: those that show (`visible`, Tauri `laneOrder`) or every lane in
/// scene order (the Drums view looks lanes up by scene row).
pub(super) fn lane_rows(scene: &SceneSnapshot, visible: bool) -> Vec<Row> {
    let layout = scene.lane_layout.as_ref();
    // The lanes that show, in the scene's order (Tauri `laneOrder`). None when every lane is removed.
    let order: Vec<usize> = if !visible { (0..scene.lanes.len()).collect() } else { scene.lane_order.clone() };
    // Shown lanes follow the mapper's moves, layers under their main lane (Tauri `orderedLaneRows`);
    // the Drums view (`!visible`) indexes rows by scene row, so it keeps scene order.
    let order = if visible { family_order(scene, saved_order(scene, order)) } else { order };
    let mut rows: Vec<Row> = order
        .into_iter()
        .filter_map(|scene_row| scene.lanes.get(scene_row).map(|lane| (scene_row, lane)))
        .map(|(scene_row, lane)| {
            let sound = lane_sound(&lane.name, lane.group, lane.index, lane.family.as_deref());
            let name = layout.and_then(|l| l.lane_name(&lane.colour_key)).map_or(sound.name, str::to_string);
            let caption = lane_caption(lane.sample.as_deref(), &name, false);
            let colour = layout.and_then(|l| l.lane_colour(&lane.colour_key)).map(str::to_string);
            Row {
                scene_row,
                key: lane.key.clone(),
                members: vec![scene_row],
                keys: vec![lane.key.clone()],
                colour_key: lane.colour_key.clone(),
                member_colour_keys: vec![lane.colour_key.clone()],
                colour,
                name,
                caption,
                set: sound.set,
                icon: sound.icon,
                group: lane.group,
                muted: lane.muted,
                solo: lane.solo,
                family: lane.family.clone(),
                family_head: false,
                layer: false,
                can_add_layer: lane.can_add_layer,
                remove: Some(lane.can_delete),
                can_replace: lane.can_replace,
                default_name: lane.name.clone(),
                hit_count: lane.hit_count,
                source_key: lane.source_key.clone(),
                vst: vst_tag(lane.vst_routed, lane.vst_bypassed),
                hits_ms: Vec::new(),
                volumes: Vec::new(),
                gains: Vec::new(),
                on_object: Vec::new(),
                selected: Vec::new(),
                hit_colors: Vec::new(),
                piece: None,
            }
        })
        .collect();
    let mut row_by_scene_row = vec![None; scene.lanes.len()];
    for (idx, row) in rows.iter().enumerate() {
        if let Some(slot) = row_by_scene_row.get_mut(row.scene_row) {
            slot.get_or_insert(idx);
        }
    }
    for ((time, volume, hits), (_, on_object)) in scene.moments.hits_by_time().zip(scene.moments.times()) {
        for hit in hits {
            // A hit on a hidden lane has no row.
            let Some(row_idx) = row_by_scene_row.get(hit.row).and_then(|&idx| idx) else { continue };
            let row = &mut rows[row_idx];
            row.hits_ms.push(time);
            row.volumes.push((!hit.muted).then_some(hit.gain.unwrap_or(volume)));
            row.gains.push(hit.gain.unwrap_or(volume));
            row.on_object.push(on_object);
            row.selected.push(hit.selected);
            row.hit_colors.push(hit.color);
        }
    }
    rows
}
