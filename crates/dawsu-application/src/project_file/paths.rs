//! Takes every full path out of a session or keysound project, and puts back the ones this
//! computer knows. A plug-in is named by its ID and file name (`Vital.vst3`), a SoundFont or stem
//! by [`token`]. Neither is an absolute path, and dawsu!'s loaders open only absolute paths, so a
//! name nothing here stands for loads nothing and keeps its settings.
//!
//! The structures are taken apart field by field on purpose: a new field does not compile until
//! someone decides whether it can hold a path.

use super::local_file::is_local_file;
use super::{LocalPlaces, NeededFile, NeededPlugin};
use crate::project::{DrumVstSession, SessionSettings};
use dawsu_audio_instruments::SampleInstrument;
use dawsu_audio_instruments::scanner::uids_equivalent;
use dawsu_keysounding::{InstrumentSettings, KeysoundProject};
use dawsu_vst3::FxSlotConfig;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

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

/// A keysound track keeps the name of a plug-in with a number of dawsu!'s own: `Vital (vst3-3)`.
fn without_number(label: &str) -> &str {
    label.rfind(" (vst3-").filter(|_| label.ends_with(')')).map_or(label, |at| &label[..at])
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
    /// Packing only: where those files are on this computer.
    pub places: BTreeMap<NeededFile, PathBuf>,
}

/// Out of this computer into the file, or out of a file into this computer.
pub(super) enum Direction<'a> {
    Pack(LocalPlaces<'a>),
    Open(LocalPlaces<'a>),
    /// In a project that is open: only what has no place yet. A full path is the mapper's own choice.
    Find(LocalPlaces<'a>),
    /// Out of a `.dawsuks` file, which has full paths: as `Open`, but a SoundFont that is there stays.
    Keysounds(LocalPlaces<'a>),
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

    /// Nothing to clean: no path at all, or one that stays as it is.
    fn is_done(&self, path: &mut String) -> bool {
        if path.trim().is_empty() {
            path.clear();
        }
        path.is_empty() || matches!(self.direction, Direction::Find(_)) && Path::new(path.as_str()).is_absolute()
    }

    fn plugin(&mut self, path: &mut String, uid: &mut Option<String>, label: Option<&str>) {
        if self.is_done(path) {
            return;
        }
        let name = file_name(path).to_owned();
        let shown = |label: Option<&str>| label.map_or(name.trim_end_matches(".vst3"), without_number).to_owned();
        match self.direction {
            Direction::Pack(places) => {
                let scanned =
                    places.plugins.iter().find(|p| p.path == Path::new(path.as_str()) && uid.as_deref().is_none_or(|uid| uids_equivalent(&p.uid, uid)));
                if uid.is_none() {
                    *uid = scanned.map(|p| p.uid.clone());
                }
                let shown = scanned.map_or_else(|| shown(label), |p| p.name.clone());
                self.needed.plugins.insert(NeededPlugin { uid: uid.clone(), name: shown });
                *path = name;
            }
            Direction::Open(places) | Direction::Find(places) | Direction::Keysounds(places) => {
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
        // Any other file that is here could be a plug-in in disguise.
        let stays = |path: &Path| SampleInstrument::is_soundfont_path(path) && is_local_file(path);
        if self.is_done(path) || matches!(self.direction, Direction::Keysounds(_)) && stays(Path::new(path.as_str())) {
            return;
        }
        let known = read_token(path);
        match self.direction {
            Direction::Pack(_) => {
                let file =
                    known.unwrap_or_else(|| NeededFile { name: file_name(path).to_owned(), size: std::fs::metadata(path.as_str()).map_or(0, |m| m.len()) });
                if Path::new(path.as_str()).is_absolute() {
                    self.needed.places.insert(file.clone(), PathBuf::from(path.as_str()));
                }
                *path = token(&file);
                self.needed.files.insert(file);
            }
            Direction::Open(places) | Direction::Find(places) | Direction::Keysounds(places) => {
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
            // With the times of the circles.
            hs_circle_ownership: _,
            choke_rules: _,
            gain_recovery: _,
            // With what the map plays at each left-out spot.
            unwritten: _,
            sound_sets: _,
            pending_samples: _,
            time_signatures: _,
            export_settings: _,
            export_choices: _,
            drum_map_json: _,
            drum_view_enabled: _,
            // Drum rows by id and name, with lane keys.
            silent_rows: _,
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
            let FxSlotConfig { plugin_path, plugin_uid, name, slot_id: _, bypassed: _, wet_dry: _, active_bank: _, state_a_b64: _, state_b_b64: _, pinned: _ } =
                slot;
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
            let InstrumentSettings { soundfont_path, vst3_plugin_uid, name, program: _, channel: _, is_drum: _, vst3_state_b64: _, gain_db: _ } =
                &mut track.instrument;
            match soundfont_path {
                Some(path) if is_plugin(path) => self.plugin(path, vst3_plugin_uid, Some(name)),
                Some(path) => self.file(path),
                None => {}
            }
        }
    }
}

/// Whether a saved path stands for a SoundFont or stem that is not on this computer.
pub(crate) fn is_missing_file(path: &str) -> bool {
    read_token(path).is_some()
}

/// The session as a project file holds it.
pub(crate) fn session_without_paths(settings: &mut SessionSettings) {
    Cleaner::new(Direction::Pack(LocalPlaces::default())).session(settings);
}

/// The keysound project as a project file holds it.
pub(crate) fn keysounds_without_paths(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut keysounds = KeysoundProject::from_json(std::str::from_utf8(bytes).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Cleaner::new(Direction::Pack(LocalPlaces::default())).keysounds(&mut keysounds);
    keysounds.to_json().map(String::into_bytes).map_err(|e| e.to_string())
}

/// Puts the plug-ins and files that this computer has now in an open project that lacked them, and
/// returns the names of those that are still missing.
pub(crate) fn find_missing(settings: &mut SessionSettings, keysounds: &mut KeysoundProject, here: LocalPlaces<'_>) -> Vec<String> {
    let mut cleaner = Cleaner::new(Direction::Find(here));
    cleaner.session(settings);
    // It also clears a name that nothing reads, which is no part of this.
    let song_path = std::mem::take(&mut keysounds.song_path);
    cleaner.keysounds(keysounds);
    keysounds.song_path = song_path;
    let Needed { plugins, files, places: _ } = cleaner.needed;
    plugins.into_iter().map(|plugin| plugin.name).chain(files.into_iter().map(|file| file.name)).collect()
}

/// Before the tracks of a `.dawsuks` file, which anyone can have made, come into a difficulty: no
/// path in it starts a plug-in that was not scanned here, or reaches into the network. Returns the
/// names of the plug-ins and of the SoundFonts that are not here; they keep their settings.
pub(crate) fn clean_opened_keysounds(keysounds: &mut KeysoundProject, plugins: &[crate::vst3::Vst3PluginInfo]) -> [Vec<String>; 2] {
    let mut cleaner = Cleaner::new(Direction::Keysounds(LocalPlaces { plugins, files: None }));
    cleaner.keysounds(keysounds);
    let Needed { plugins, files, places: _ } = cleaner.needed;
    [plugins.into_iter().map(|plugin| plugin.name).collect(), files.into_iter().map(|file| file.name).collect()]
}

/// Before `settings` take the place of `there`: a plug-in or stem that they only name, because it
/// is not on this computer, stays as `there` has it.
pub(crate) fn keep_places(settings: &mut SessionSettings, there: &SessionSettings) {
    let lacks = |mut part: SessionSettings| !find_missing(&mut part, &mut KeysoundProject::new("", ""), LocalPlaces::default()).is_empty();
    if there.drum_vst.is_some() && lacks(SessionSettings { drum_vst: settings.drum_vst.clone(), ..SessionSettings::default() }) {
        settings.drum_vst.clone_from(&there.drum_vst);
    }
    if there.mixer_fx.is_some() && lacks(SessionSettings { mixer_fx: settings.mixer_fx.clone(), ..SessionSettings::default() }) {
        settings.mixer_fx.clone_from(&there.mixer_fx);
    }
    if settings.drum_stem_path.as_deref().is_some_and(is_missing_file) {
        settings.drum_stem_path.clone_from(&there.drum_stem_path);
    }
}

/// Whether a saved keysound project only names a plug-in or SoundFont, because it is not on this
/// computer.
pub(crate) fn keysounds_lack_files(bytes: &[u8]) -> Result<bool, String> {
    let mut keysounds = KeysoundProject::from_json(std::str::from_utf8(bytes).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(!find_missing(&mut SessionSettings::default(), &mut keysounds, LocalPlaces::default()).is_empty())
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
