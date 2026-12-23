//! The kit pieces and sounds an instrument reports, or its bundled table when it reports none.

use super::{RebuildKitGroup, RebuildKitItem};
use crate::{Application, drum_library};
use dawsu_hitsounding::drums::{
    Articulation, ArticulationFlags, CradleArticulation, CradleKitGroup, classify_articulation, kit_from_note_names, label, match_instrument_kit,
    parse_cradle_state_b64,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Every articulation of the loaded Drum VST3 by kit piece, from its cached note names or settings,
/// else from the bundled kit its name matches.
pub fn instrument_groups(app: &Application) -> Vec<RebuildKitGroup> {
    let Some(vst) = app.drum_vst() else { return Vec::new() };
    let groups = groups_from_note_names(app.cached_drum_vst_note_names());
    if !groups.is_empty() {
        return groups;
    }
    match app.cached_drum_vst_state_b64().and_then(parse_cradle_state_b64).filter(|cradle| !cradle.groups.is_empty()) {
        Some(cradle) => groups_from_cradle(cradle.groups),
        None => groups_from_articulations(&match_instrument_kit(&vst.plugin_name).1),
    }
}

fn kit_item(id: usize, display_name: String, midi_note: u8, flags: ArticulationFlags) -> RebuildKitItem {
    RebuildKitItem {
        id,
        is_choke: flags.is_choke,
        is_misc_snare: flags.is_misc_snare,
        is_flex: flags.is_flex,
        included: flags.default_included(),
        default_included: flags.default_included(),
        ..RebuildKitItem::new(display_name, midi_note)
    }
}

pub(super) fn groups_from_cradle(groups: Vec<CradleKitGroup>) -> Vec<RebuildKitGroup> {
    let mut next_id = 0usize;
    let mut item = |item: CradleArticulation| {
        next_id += 1;
        let flags = ArticulationFlags { is_choke: item.is_choke, is_misc_snare: item.is_misc_snare, is_flex: item.is_flex };
        RebuildKitItem {
            included: item.default_included,
            default_included: item.default_included,
            ..kit_item(next_id - 1, item.display_name, item.midi_note, flags)
        }
    };
    groups.into_iter().map(|g| RebuildKitGroup::new(g.name, g.items.into_iter().map(&mut item).collect())).collect()
}

pub(super) fn groups_from_note_names(note_names: &[(u8, String)]) -> Vec<RebuildKitGroup> {
    let map: BTreeMap<i32, String> = note_names.iter().map(|(n, name)| (i32::from(*n), name.clone())).collect();
    let art = kit_from_note_names(&map);
    let mut groups: Vec<RebuildKitGroup> = Vec::new();
    let mut group_idx: HashMap<String, usize> = HashMap::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut next_id = 0usize;

    for a in art {
        let Some(note) = a.note.filter(|&n| n <= 127) else {
            continue;
        };
        let raw = a.item.trim();
        if raw.is_empty() {
            continue;
        }
        let (group_name, display_name) = split_note_group_and_display(raw);
        let display_name = drum_library::truncate_utf16(&display_name, 128);
        if display_name.is_empty() || !seen_names.insert(display_name.to_ascii_lowercase()) {
            continue;
        }
        let flags = classify_articulation(&group_name, &display_name);
        let item = kit_item(next_id, display_name, note, flags);
        next_id += 1;
        let key = group_name.to_ascii_lowercase();
        if let Some(&idx) = group_idx.get(&key) {
            groups[idx].items.push(item);
        } else {
            group_idx.insert(key, groups.len());
            groups.push(RebuildKitGroup::new(group_name, vec![item]));
        }
    }
    groups
}

fn split_note_group_and_display(raw: &str) -> (String, String) {
    if let Some((head, tail)) = raw.split_once(": ") {
        let (h, t) = (head.trim(), tail.trim());
        if !h.is_empty() && !t.is_empty() {
            let display = if t.eq_ignore_ascii_case("hit") { h.to_string() } else { format!("{h} {t}") };
            return (h.to_string(), display);
        }
    }
    if let Some((head, tail)) = raw.split_once(" - ") {
        let (h, t) = (head.trim(), tail.trim().replace(" - ", " "));
        if !h.is_empty() && !t.is_empty() {
            let display = if t.eq_ignore_ascii_case("hit") { h.to_string() } else { format!("{h} {t}") };
            return (h.to_string(), display);
        }
    }
    if let Some(head) = raw.strip_suffix(" Choke").or_else(|| raw.strip_suffix(" choke")) {
        let h = head.trim();
        if !h.is_empty() {
            return (h.to_string(), raw.to_string());
        }
    }
    (raw.to_string(), raw.to_string())
}

pub(super) fn groups_from_articulations(art: &[Articulation]) -> Vec<RebuildKitGroup> {
    let mut groups: Vec<RebuildKitGroup> = Vec::new();
    let mut group_idx: HashMap<String, usize> = HashMap::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut next_id = 0usize;

    for a in art {
        let Some(note) = a.note.filter(|&n| n <= 127) else {
            continue;
        };
        let mut display_name = label(a);
        if display_name.is_empty() {
            continue;
        }
        let group_name = format_group_title(&a.group, &display_name);
        if !seen_names.insert(display_name.to_ascii_lowercase()) {
            if a.group.trim().is_empty() {
                continue;
            }
            display_name = format!("{group_name} {display_name}");
            if !seen_names.insert(display_name.to_ascii_lowercase()) {
                continue;
            }
        }
        let display_name = drum_library::truncate_utf16(&display_name, 128);
        if display_name.is_empty() {
            continue;
        }
        let flags = classify_articulation(&a.group, &display_name);
        // "Main Crash L: Hit" and "Main Crash R: Hit" of the group Crashes are two things to hit.
        let piece = a.item.rsplit_once(':').map(|(head, _)| head.trim()).filter(|head| !head.is_empty());
        let item = RebuildKitItem { piece: piece.map(str::to_owned), ..kit_item(next_id, display_name, note, flags) };
        next_id += 1;
        let key = group_name.to_ascii_lowercase();
        if let Some(&idx) = group_idx.get(&key) {
            groups[idx].items.push(item);
        } else {
            group_idx.insert(key, groups.len());
            groups.push(RebuildKitGroup::new(group_name, vec![item]));
        }
    }
    groups
}

fn format_group_title(group: &str, fallback: &str) -> String {
    let trimmed = group.trim();
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    let has_alpha = trimmed.chars().any(|c| c.is_ascii_alphabetic());
    let all_upper = has_alpha && !trimmed.chars().any(|c| c.is_ascii_lowercase());
    if !all_upper {
        return trimmed.to_string();
    }
    trimmed
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match (chars.next(), w.chars().count()) {
                (Some(first), n) if n > 1 => first.to_uppercase().chain(chars.as_str().to_lowercase().chars()).collect::<String>(),
                _ => w.to_uppercase(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
