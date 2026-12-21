//! Local, audio-free mapping for one plugin and exact preset state.
use super::{Application, DrumView, RebuildKitGroup, RebuildKitItem, RebuildKitPreview, RebuildKitSource};
use dawsu_foundation::{digest::sha256_hex, safe_write};
use dawsu_hitsounding::drums::{DrumMap, read_dawsudrum, write_dawsudrum};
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

pub(super) fn checklist(map: DrumMap, plugin_name: String) -> RebuildKitPreview {
    let items = map
        .rows
        .into_iter()
        .enumerate()
        .filter_map(|(id, row)| {
            Some(RebuildKitItem {
                id,
                display_name: row.name,
                midi_note: row.midi_note?,
                is_choke: false,
                is_misc_snare: false,
                is_flex: false,
                included: true,
                default_included: true,
            })
        })
        .collect();
    RebuildKitPreview {
        source: RebuildKitSource::Confirmed,
        source_label: map.name.clone(),
        suggested_preset_name: map.name,
        plugin_name,
        groups: vec![RebuildKitGroup { name: "Confirmed rows".into(), items }],
    }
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
