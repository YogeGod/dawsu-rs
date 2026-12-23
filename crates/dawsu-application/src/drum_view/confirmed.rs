//! Local, audio-free mapping for one plugin and exact preset state.
use super::velocity_zones::ZoneRow;
use super::{Application, DrumView, RebuildKitGroup, RebuildKitItem, RebuildKitPreview, RebuildKitSource, VelocityZones};
use dawsu_foundation::{digest::sha256_hex, safe_write};
use dawsu_hitsounding::drums::{DrumMap, DrumRow, read_dawsudrum, same_piece, write_dawsudrum};
use std::path::PathBuf;

fn location(app: &Application) -> Option<PathBuf> {
    let vst = app.drum_vst()?;
    let state = app.cached_drum_vst_state_b64()?.trim();
    if state.is_empty() || vst.plugin_path.trim().is_empty() {
        return None;
    }
    let identity = format!("{}\0{}\0{}", vst.plugin_path, vst.plugin_uid.as_deref().unwrap_or_default(), sha256_hex(state.as_bytes()));
    Some(app.data_root().join("instrument-mappings").join(format!("{}.dawsudrum", sha256_hex(identity.as_bytes()))))
}

pub(super) fn load(app: &Application) -> Option<DrumMap> {
    let path = location(app)?;
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 2 * 1024 * 1024 {
        return None;
    }
    let map = read_dawsudrum(&std::fs::read_to_string(path).ok()?).ok()?;
    (map.audio.is_empty() && !map.rows.is_empty()).then_some(map)
}

/// The remembered rows by kit piece. Rows of one note with velocities of their own are its parts.
pub(super) fn checklist(map: DrumMap, plugin_name: String) -> RebuildKitPreview {
    let mut groups: Vec<RebuildKitGroup> = Vec::new();
    let zone_row = |row: &DrumRow| ZoneRow { id: row.id.clone(), name: row.name.clone(), strength: row.strength, range: row.input_velocity, has_hits: false };
    let mut read: Vec<usize> = Vec::new();
    for (id, row) in map.rows.iter().enumerate() {
        let Some(note) = row.midi_note.filter(|_| !read.contains(&id)) else { continue };
        let same: Vec<usize> = (id..map.rows.len()).filter(|&i| map.rows[i].midi_note == Some(note) && !read.contains(&i)).collect();
        let parts = VelocityZones::from_rows(&row.name, same.iter().map(|&i| zone_row(&map.rows[i])).collect());
        read.extend(if parts.is_some() { same } else { vec![id] });
        let zones = parts.or_else(|| VelocityZones::from_rows(&row.name, vec![zone_row(row)]));
        let mut item = RebuildKitItem { id, ..RebuildKitItem::new(row.name.clone(), note) };
        item.zones = zones.unwrap_or(item.zones);
        item.zones.set_first(&row.id);
        let name = row.piece.clone().unwrap_or_else(|| row.name.clone());
        match groups.iter_mut().find(|g| row.piece.as_ref().is_some_and(|p| same_piece(p, &g.name)) && g.one_lane) {
            Some(group) => group.items.push(item),
            None => groups.push(RebuildKitGroup { one_lane: row.piece.is_some(), ..RebuildKitGroup::new(name, vec![item]) }),
        }
    }
    RebuildKitPreview { source: RebuildKitSource::Confirmed, source_label: map.name.clone(), suggested_preset_name: map.name, plugin_name, groups }
}

impl DrumView {
    pub fn can_remember_instrument(&self, app: &Application) -> bool {
        app.drum_vst().is_some_and(|v| !v.plugin_path.trim().is_empty()) && app.cached_drum_vst_state_b64().is_some_and(|s| !s.trim().is_empty())
    }

    pub fn remember_instrument_mapping(&self, app: &Application) -> Result<(), String> {
        let path = location(app).ok_or("Select an instrument preset first.")?;
        let mut map = self.map_before(app).ok_or("Choose a drum map first.")?;
        map.audio.clear();
        map.rows.retain(|row| row.midi_note.is_some());
        if map.rows.is_empty() {
            return Err("Map a MIDI note before remembering this kit.".into());
        }
        for row in &mut map.rows {
            row.lane = None;
            row.slot = None;
            row.muted = false;
        }
        let text = write_dawsudrum(&map).map_err(|e| e.to_string())?;
        if text.len() > 2 * 1024 * 1024 {
            return Err("The mapping exceeds 2 MiB.".into());
        }
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        safe_write::write_new(&path, text.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn reset_instrument_mapping(&self, app: &Application) -> Result<(), String> {
        let path = location(app).ok_or("Select an instrument preset first.")?;
        safe_write::write_new(&path, b"").map_err(|e| e.to_string())
    }
}
