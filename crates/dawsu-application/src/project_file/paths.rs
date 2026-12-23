//! Takes every full path out of a session or keysound project, and puts back the ones this
//! computer knows. A plug-in is named by its ID and file name (`Vital.vst3`), a SoundFont or stem
//! by [`token`]. Neither is an absolute path, and dawsu!'s loaders open only absolute paths, so a
//! name nothing here stands for loads nothing and keeps its settings.
//!
//! The structures are taken apart field by field on purpose: a new field does not compile until
//! someone decides whether it can hold a path.

use super::{LocalPlaces, NeededFile, NeededPlugin};
use crate::project::{DrumVstSession, SessionSettings};
use dawsu_audio_instruments::scanner::uids_equivalent;
use dawsu_keysounding::{InstrumentSettings, KeysoundProject};
use dawsu_vst3::FxSlotConfig;
use std::collections::BTreeSet;
use std::path::Path;

const TOKEN: &str = "dawsuhs:";

/// The last part of a path in either spelling, without a trailing slash.
fn file_name(path: &str) -> &str {
    let name = path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("");
    // `C:Kit.sf2` is a path on drive C without a slash.
    name.rsplit(':').next().unwrap_or("")
}

/// `dawsuhs:<size>/<name>`: a SoundFont or stem without its folder.
fn token(file: &NeededFile) -> String {
    format!("{TOKEN}{}/{}", file.size, file.name)
}

fn read_token(text: &str) -> Option<NeededFile> {
    let (size, name) = text.strip_prefix(TOKEN)?.split_once('/')?;
    (!name.is_empty() && file_name(name) == name).then(|| NeededFile { name: name.to_owned(), size: size.parse().unwrap_or(0) })
}

/// Whether a saved keysound instrument path names a plug-in, not a SoundFont.
fn is_plugin(path: &str) -> bool {
    file_name(path).to_ascii_lowercase().ends_with(".vst3")
}

/// What the cleaned data needs on the computer that opens it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Needed {
    pub plugins: BTreeSet<NeededPlugin>,
    pub files: BTreeSet<NeededFile>,
}

/// The two directions: out of this computer into the file, and out of the file into this computer.
pub(super) enum Direction<'a> {
    Pack(LocalPlaces<'a>),
    Open(LocalPlaces<'a>),
}

pub(super) struct Cleaner<'a> {
    direction: Direction<'a>,
    /// Packing: everything named. Opening: only what this computer does not have.
    pub needed: Needed,
}

impl<'a> Cleaner<'a> {
    pub(super) fn new(direction: Direction<'a>) -> Self {
        Self { direction, needed: Needed::default() }
    }

    fn plugin(&mut self, path: &mut String, uid: &mut Option<String>, label: Option<&str>) {
        if path.trim().is_empty() {
            path.clear();
            return;
        }
        let name = file_name(path).to_owned();
        let shown = |label: Option<&str>| label.unwrap_or(name.trim_end_matches(".vst3")).to_owned();
        match self.direction {
            Direction::Pack(places) => {
                let scanned = places.plugins.iter().find(|p| p.path == Path::new(path.as_str()) && uid.as_deref().is_none_or(|uid| uids_equivalent(&p.uid, uid)));
                if uid.is_none() {
                    *uid = scanned.map(|p| p.uid.clone());
                }
                let shown = scanned.map_or_else(|| shown(label), |p| p.name.clone());
                self.needed.plugins.insert(NeededPlugin { uid: uid.clone(), name: shown });
                *path = name;
            }
            Direction::Open(places) => {
                let same_file = |p: &&crate::vst3::Vst3PluginInfo| p.path.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(&name));
                let found = match uid.as_deref() {
                    // One file can hold several plug-ins, and one plug-in can be installed twice.
                    Some(uid) => {
                        let mut same = places.plugins.iter().filter(|p| uids_equivalent(&p.uid, uid));
                        same.clone().find(same_file).or_else(|| same.next())
                    }
                    None => places.plugins.iter().find(same_file),
                };
                match found.filter(|p| p.path.is_absolute()) {
                    Some(plugin) => *path = plugin.path.to_string_lossy().into_owned(),
                    None => {
                        self.needed.plugins.insert(NeededPlugin { uid: uid.clone(), name: shown(label) });
                        *path = name;
                    }
                }
            }
        }
    }

    fn file(&mut self, path: &mut String) {
        if path.trim().is_empty() {
            path.clear();
            return;
        }
        let known = read_token(path);
        match self.direction {
            Direction::Pack(_) => {
                let file = known.unwrap_or_else(|| NeededFile {
                    name: file_name(path).to_owned(),
                    size: std::fs::metadata(path.as_str()).map_or(0, |m| m.len()),
                });
                *path = token(&file);
                self.needed.files.insert(file);
            }
            Direction::Open(places) => {
                let file = known.unwrap_or_else(|| NeededFile { name: file_name(path).to_owned(), size: 0 });
                match places.files.and_then(|files| files.get(&file)).filter(|p| p.is_absolute()) {
                    Some(here) => *path = here.to_string_lossy().into_owned(),
                    None => {
                        *path = token(&file);
                        self.needed.files.insert(file);
                    }
                }
            }
        }
    }

    pub(super) fn session(&mut self, settings: &mut SessionSettings) {
        let SessionSettings {
            drum_vst,
            mixer_fx,
            drum_stem_path,
            // Times, sounds, names, colors and choices: none of these holds a path.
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
            bookmarks: _,
            unanchored: _,
            lane_layout: _,
            lane_slots: _,
            hidden_lanes: _,
            hs_mode: _,
            starter_mode: _,
            snap_mode: _,
            hs_circle_ownership: _,
            gain_recovery: _,
            unwritten: _,
            sound_sets: _,
            pending_samples: _,
            time_signatures: _,
            export_settings: _,
            export_choices: _,
            drum_map_json: _,
            drum_view_enabled: _,
            export_index_schema: _,
            hit_colors: _,
            wave_gain: _,
            lane_gains: _,
            pending_overwrites: _,
        } = settings;
        if let Some(DrumVstSession { plugin_path, plugin_uid, enabled: _, state_b64: _ }) = drum_vst {
            self.plugin(plugin_path, plugin_uid, None);
        }
        for slot in mixer_fx.iter_mut().flat_map(|fx| fx.strips.values_mut()).flatten() {
            let FxSlotConfig {
                plugin_path,
                plugin_uid,
                name,
                slot_id: _,
                bypassed: _,
                wet_dry: _,
                active_bank: _,
                state_a_b64: _,
                state_b_b64: _,
                pinned: _,
            } = slot;
            self.plugin(plugin_path, plugin_uid, Some(name));
        }
        if let Some(path) = drum_stem_path {
            self.file(path);
        }
    }

    pub(super) fn keysounds(&mut self, project: &mut KeysoundProject) {
        let KeysoundProject { song_path, document, version: _, target_difficulty: _, export_settings: _ } = project;
        // The full path of the map it was made for; nothing reads it.
        song_path.clear();
        for track in &mut document.tracks {
            let InstrumentSettings {
                soundfont_path,
                vst3_plugin_uid,
                name,
                program: _,
                channel: _,
                is_drum: _,
                vst3_state_b64: _,
                gain_db: _,
            } = &mut track.instrument;
            match soundfont_path {
                Some(path) if is_plugin(path) => self.plugin(path, vst3_plugin_uid, Some(name)),
                Some(path) => self.file(path),
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_last_part_of_every_kind_of_path() {
        for (path, name) in [
            (r"C:\VST3\Vital.vst3", "Vital.vst3"),
            ("C:/VST3/Synth.VST3/", "Synth.VST3"),
            (r"\\server\share\Kit.sf2", "Kit.sf2"),
            (r"\\?\C:\Kit.sf2", "Kit.sf2"),
            ("/home/me/Kit.sf2", "Kit.sf2"),
            ("C:Kit.sf2", "Kit.sf2"),
            ("Kit.sf2", "Kit.sf2"),
            (r"C:\", ""),
        ] {
            assert_eq!(file_name(path), name, "{path}");
        }
    }

    #[test]
    fn a_token_reads_back_and_never_carries_a_folder() {
        let file = NeededFile { name: "Grand Piano.sf2".into(), size: 1234 };
        assert_eq!(token(&file), "dawsuhs:1234/Grand Piano.sf2");
        assert_eq!(read_token(&token(&file)), Some(file));
        for bad in ["dawsuhs:1/", "dawsuhs:1/../x.sf2", r"dawsuhs:1/\\server\x.sf2", "dawsuhs:1/C:x.sf2", "Kit.sf2", "dawsuhs:Kit.sf2"] {
            assert_eq!(read_token(bad), None, "{bad}");
        }
        assert!(!Path::new("dawsuhs:1234/Grand Piano.sf2").is_absolute() && !Path::new("Vital.vst3").is_absolute());
    }
}
