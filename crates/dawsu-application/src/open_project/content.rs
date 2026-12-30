//! What counts as work in a project: everything its file holds, without the view. Two of these are
//! the same when saving the project again would change nothing the mapper made.

use super::Roots;
use crate::project::{Project, SessionSettings, encode, parse};
use crate::project_file::{keysounds_without_paths, last_export_path, records_of_map, records_of_mapset, session_without_paths};
use dawsu_foundation::digest::sha256_hex;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The project's parts by name, each with a mark that changes when the part does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Content(BTreeMap<String, String>);

fn session_key(difficulty: &str) -> String {
    format!("session {difficulty}")
}

impl Content {
    pub(super) fn session(&self, difficulty: &str) -> Option<&String> {
        self.0.get(&session_key(difficulty))
    }

    pub(super) fn set_session(&mut self, difficulty: &str, mark: String) {
        self.0.insert(session_key(difficulty), mark);
    }
}

/// The mark of a session. It goes through the file format first, as a session on disk has, so the
/// same settings give the same mark from both.
pub(super) fn session_mark(settings: &SessionSettings) -> Result<String, String> {
    disk_session_mark(&encode(settings)?)
}

fn disk_session_mark(bytes: &[u8]) -> Result<String, String> {
    let mut settings = without_view(parse(bytes)?);
    // A plug-in or stem that is found again on this computer is the same plug-in or stem.
    session_without_paths(&mut settings);
    Ok(sha256_hex(&encode(&settings)?))
}

/// The settings without what only says how the mapper looks at the map. The structure is taken
/// apart field by field on purpose: a new field does not compile until someone decides on it.
fn without_view(settings: SessionSettings) -> SessionSettings {
    let SessionSettings {
        song_offset: _,
        song_offset_v2: _,
        song_offset_v3: _,
        locator_left: _,
        locator_right: _,
        cycle: _,
        zoom: _,
        row_height: _,
        active_slot: _,
        active_tool: _,
        view_start: _,
        snap_mode: _,
        drum_view_enabled: _,
        wave_gain: _,
        bookmarks,
        unanchored,
        lane_layout,
        lane_slots,
        hidden_lanes,
        hs_mode,
        starter_mode,
        hs_circle_ownership,
        choke_rules,
        gain_recovery,
        unwritten,
        sound_sets,
        pending_samples,
        time_signatures,
        export_settings,
        export_choices,
        drum_vst,
        drum_map_json,
        silent_rows,
        mixer_fx,
        drum_stem_path,
        export_index_schema,
        hit_colors,
        lane_gains,
        pending_overwrites,
    } = settings;
    SessionSettings {
        choke_rules,
        bookmarks,
        unanchored: unanchored.filter(|hits| !hits.is_empty()),
        lane_layout,
        lane_slots: lane_slots.filter(|slots| !slots.is_empty()),
        // The first save of a session writes "none hidden" where it had nothing before.
        hidden_lanes: hidden_lanes.filter(|lanes| !lanes.is_empty()),
        hs_mode,
        starter_mode,
        hs_circle_ownership,
        gain_recovery,
        unwritten,
        sound_sets,
        pending_samples,
        time_signatures,
        export_settings,
        // Opening the Export window writes down its standard choices where there were none.
        export_choices: export_choices.filter(|choices| *choices != crate::ExportChoices::default()),
        drum_vst,
        drum_map_json,
        silent_rows,
        mixer_fx,
        drum_stem_path,
        export_index_schema,
        hit_colors,
        lane_gains,
        pending_overwrites,
        ..Default::default()
    }
}

/// Reads the content of a project from its working folder and the data folder.
#[derive(Clone, Debug)]
pub(super) struct Reading {
    pub(super) roots: Roots,
    /// The canonical `map` folder.
    pub(super) folder: PathBuf,
    /// The open difficulty and its live session, which the disk may not have yet.
    pub(super) open: Option<(String, Box<SessionSettings>)>,
    /// The open keysound project, when it is kept somewhere else than dawsu!'s own place for it.
    pub(super) open_keysounds: Option<PathBuf>,
}

impl Reading {
    /// Something that can't be read is a part of its own, so it counts as a change.
    pub(super) fn read(&self) -> Content {
        let mut content = Content::default();
        let mut add = |name: String, mark: Result<Option<String>, String>| {
            if let Some(mark) = mark.unwrap_or_else(|error| Some(format!("unreadable: {error}"))) {
                content.0.insert(name, mark);
            }
        };
        let dawsu_osu_format::MapsetTree { files, empty_folders } = match dawsu_osu_format::mapset_tree(&self.folder) {
            Ok(tree) => tree,
            Err(error) => {
                add("map".into(), Err(error.to_string()));
                return content;
            }
        };
        for name in empty_folders {
            add(format!("folder {name}"), Ok(Some(String::new())));
        }
        let roots = self.roots.as_ref();
        for name in &files {
            add(format!("file {name}"), stamp(&self.folder.join(name)));
            if name.contains('/') || !name.to_ascii_lowercase().ends_with(".osu") {
                continue;
            }
            let map = self.folder.join(name);
            let open = self.open.as_ref().filter(|(open, _)| open == name);
            add(
                session_key(name),
                match open {
                    Some((_, settings)) => session_mark(settings).map(Some),
                    None => read(&Project::files(roots.projects, &map)[0]).and_then(|bytes| bytes.map(|b| disk_session_mark(&b)).transpose()),
                },
            );
            let [bound, generated] = records_of_map(&roots, &map);
            let keysounds = self.open_keysounds.as_ref().filter(|_| open.is_some()).unwrap_or(&bound);
            add(format!("keysounds {name}"), read(keysounds).and_then(|bytes| bytes.map(|b| keysounds_mark(&b)).transpose()));
            add(format!("generated {name}"), read(&generated).map(|bytes| bytes.map(|b| sha256_hex(&b))));
            let last_export = last_export_path(&roots, &map).and_then(|path| read(&path));
            add(format!("last export {name}"), last_export.map(|bytes| bytes.map(|b| sha256_hex(&b))));
        }
        for (name, record) in records_of_mapset(&roots, &self.folder) {
            add(format!("record {name}"), record.map(|bytes| bytes.map(|b| sha256_hex(&b))));
        }
        content
    }
}

fn keysounds_mark(bytes: &[u8]) -> Result<String, String> {
    keysounds_without_paths(bytes).map(|bytes| sha256_hex(&bytes))
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Size and time: a map can have hundreds of files, and dawsu! asks once a second.
fn stamp(path: &Path) -> Result<Option<String>, String> {
    let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let time = metadata.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default();
    Ok(Some(format!("{} {}", metadata.len(), time.as_nanos())))
}
