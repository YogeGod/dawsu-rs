//! Built-in hitsound pack presets: for a hitsound pack that other people made and share (Lasse's
//! samples, Net0's folder and so on), which of its files goes on which osu! sample slot, and a drum
//! map that names each one. A preset holds only that mapping and the pack's credits, never audio:
//! the user downloads the pack from its author. The data is in `hitsound-packs/` beside this
//! crate's `Cargo.toml` (`hitsound-packs/CREDITS.md` says who made each pack).
//!
//! Presets map samples to slots only. They never place a hit (osu! Ranking Criteria, ADR on
//! automated hitsound placement).

use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::{SampleIdentity, Sound};
use dawsu_hitsounding::drums::{DrumMap, DrumRow, write_dawsudrum};
use dawsu_hitsounding::rules::read_sample_file_name;
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

macro_rules! define_pack_presets {
    ($($file:literal => $drum_map:literal),* $(,)?) => {
        /// The built-in pack presets as `(file name, JSON text)`, in the order they are listed.
        pub const BUILT_IN_PACK_PRESETS: &[(&str, &str)] = &[
            $(($file, include_str!(concat!("../hitsound-packs/", $file))),)*
        ];

        /// Each pack preset's drum map as `(file name, .dawsudrum text)`, in the same order.
        pub const BUILT_IN_PACK_DRUM_MAPS: &[(&str, &str)] = &[
            $(($drum_map, include_str!(concat!("../hitsound-packs/drum-maps/", $drum_map))),)*
        ];
    };
}

define_pack_presets!(
    "lasse-technique-1.json" => "Lasse technique 1 (kick and snare on claps).dawsudrum",
    "lasse-technique-2.json" => "Lasse technique 2 (kick on normal-hitnormal).dawsudrum",
    "midorijeon-basic-anime.json" => "midorijeon [BASIC] Anime.dawsudrum",
    "midorijeon-basic-anime-expanded.json" => "midorijeon [BASIC] Anime Expanded.dawsudrum",
    "midorijeon-basic-electronic.json" => "midorijeon [BASIC] Electronic.dawsudrum",
    "midorijeon-basic-metal.json" => "midorijeon [BASIC] Metal.dawsudrum",
    "midorijeon-basic-metal-expanded.json" => "midorijeon [BASIC] Metal Expanded.dawsudrum",
    "midorijeon-basic-midorijeon.json" => "midorijeon [BASIC] midorijeon.dawsudrum",
    "midorijeon-basic-midorijeon-expanded.json" => "midorijeon [BASIC] midorijeon Expanded.dawsudrum",
    "midorijeon-n-hc-kicks-anime.json" => "midorijeon [N-HC KICKS] Anime.dawsudrum",
    "midorijeon-n-hn-snares-anime.json" => "midorijeon [N-HN SNARES] Anime.dawsudrum",
    "drum-hitnormal-practice-1.json" => "Drum-Hitnormal Practice 1.dawsudrum",
    "serendipity-custom-sampleset.json" => "Serendipity custom sampleset (2014).dawsudrum",
);

/// The pack preset file format this build reads.
pub const PACK_PRESET_FORMAT: u32 = 1;

/// Whether the pack's audio may be copied into dawsu!'s own files and shipped with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Redistribution {
    /// The pack's licence lets anyone share copies.
    Allowed,
    /// The author shares it for use in maps but says nothing about sharing copies.
    NotStated,
    /// The author or licence says not to share copies.
    NotAllowed,
}

/// Where a preset's roles or slots come from, so dawsu! can say how sure they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// The pack's own file or folder names say it (`Kick.wav`, `soft-hitclap.ogg`).
    FileName,
    /// The pack's readme or the author's post about the pack says it.
    AuthorReadme,
    /// The author's hitsounding guide says what each slot holds; nobody listened to these files.
    AuthorGuide,
    /// The author's own ranked maps use the pack's samples on these slots.
    AuthorMaps,
    /// dawsu! chose it from common osu! practice (see the pack's `layout`).
    Dawsu,
}

/// One person who made a pack.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackAuthor {
    /// The osu! username.
    pub name: String,
    /// The osu! profile page, when known.
    #[serde(default)]
    pub profile: Option<String>,
}

/// One file of the pack and the slot it goes on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackSample {
    /// The file's name in the pack as the author ships it, `/` between folders. `None` when the
    /// file list was not seen: the pack is said to use osu!'s own sample names, so dawsu! looks
    /// for the slot's name.
    #[serde(default)]
    pub file: Option<String>,
    /// What the sample is, shown as the drum map row's name: `Kick`, `Snare`, `Crash`...
    pub role: String,
    /// The osu! sample it becomes, without extension: `soft-hitclap`, `drum-hitnormal2`.
    pub slot: String,
    /// The General MIDI drum note of a drum render; `None` for a melodic or whistle sample.
    #[serde(default)]
    pub midi_note: Option<u8>,
}

/// One built-in pack preset.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackPreset {
    pub format: u32,
    /// A short lower-case id, the file name without `.json`.
    pub id: String,
    /// The pack's name as dawsu! shows it.
    pub name: String,
    pub authors: Vec<PackAuthor>,
    /// Where the user downloads the pack.
    pub source: String,
    /// The guide that says how the author lays the pack out, when there is one.
    #[serde(default)]
    pub guide: Option<String>,
    /// The licence or terms of use, in the author's words where they gave any.
    pub license: String,
    pub redistribution: Redistribution,
    /// The layout the mapping follows, in one line.
    pub layout: String,
    /// Where each sample's role comes from.
    pub roles_from: Basis,
    /// Where each sample's slot comes from.
    pub slots_from: Basis,
    /// The drum map file in `hitsound-packs/drum-maps/`.
    pub drum_map: String,
    pub samples: Vec<PackSample>,
}

fn guid(seed: &str) -> String {
    let hex = sha256_hex(seed.as_bytes());
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

fn is_slot(slot: &str) -> bool {
    !slot.is_empty() && slot == slot.to_ascii_lowercase() && read_sample_file_name(&format!("{slot}.wav")).is_some()
}

/// A slider sound (`slidertick`, `sliderslide`, `sliderwhistle`): a drum map has no row for it.
fn is_slider_slot(slot: &str) -> bool {
    matches!(read_sample_file_name(&format!("{slot}.wav")), Some(SampleIdentity::Standard { sound: Sound::Slider(_), .. }))
}

/// Reads and checks one pack preset's JSON text.
pub fn read_pack_preset(text: &str) -> Result<PackPreset, String> {
    let preset: PackPreset = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text)).map_err(|e| format!("not a pack preset: {e}"))?;
    preset.validate()?;
    Ok(preset)
}

impl PackPreset {
    /// A known format, an id, a name, at least one author with a name, a source link, unique
    /// slots that are osu! sample names, and a role on every sample.
    pub fn validate(&self) -> Result<(), String> {
        let who = &self.id;
        if self.format != PACK_PRESET_FORMAT {
            return Err(format!("{who}: pack preset format {} is not {PACK_PRESET_FORMAT}", self.format));
        }
        if self.id.is_empty() || !self.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            return Err(format!("\"{who}\": an id is lower-case letters, digits and '-'"));
        }
        if self.name.trim().is_empty() || self.authors.is_empty() || self.authors.iter().any(|a| a.name.trim().is_empty()) {
            return Err(format!("{who}: a pack needs a name and the names of its authors"));
        }
        if !self.source.starts_with("http") || self.license.trim().is_empty() || !self.drum_map.ends_with(".dawsudrum") {
            return Err(format!("{who}: a pack needs a source link, its licence and a drum map file"));
        }
        if self.samples.is_empty() {
            return Err(format!("{who}: a pack maps at least one sample"));
        }
        let mut slots = HashSet::new();
        for s in &self.samples {
            if !is_slot(&s.slot) {
                return Err(format!("{who}: \"{}\" is not an osu! sample name such as soft-hitclap", s.slot));
            }
            if !slots.insert(s.slot.as_str()) {
                return Err(format!("{who}: {} has two samples", s.slot));
            }
            if let Some(f) = s.file.as_deref() {
                if f.trim().is_empty()
                    || f.contains(['\\', ':'])
                    || f.starts_with('/')
                    || f.split('/').any(|part| part.is_empty() || part == "." || part == "..")
                {
                    return Err(format!("{who}: the file for {} needs a plain name inside the pack", s.slot));
                }
                // `find_files` lists the pack folder and one level of subfolders, no deeper.
                if f.matches('/').count() > 1 {
                    return Err(format!("{who}: the file for {} is at most one folder deep in the pack", s.slot));
                }
            }
            if s.role.trim().is_empty() || s.midi_note.is_some_and(|n| n > 127) {
                return Err(format!("{who}: the sample on {} needs a role and a MIDI note of 0-127", s.slot));
            }
            if s.midi_note.is_some() && is_slider_slot(&s.slot) {
                return Err(format!("{who}: {} is a slider sound, so it gets no MIDI note: a drum map has no row for it", s.slot));
            }
        }
        Ok(())
    }

    /// The pack's drum map: one row per hit sample, in the preset's order, named for its role and
    /// assigned to the sample's slot. Slider sounds get no row: a drum map cannot assign them.
    /// Ids are fixed, made from the pack id and slot.
    pub fn drum_map(&self) -> DrumMap {
        let rows = self
            .samples
            .iter()
            .filter(|s| !is_slider_slot(&s.slot))
            .map(|s| {
                let key = format!("BeatmapFile|{}.wav", s.slot);
                DrumRow {
                    id: guid(&format!("dawsu-pack-preset|{}|{}", self.id, s.slot)),
                    name: s.role.clone(),
                    lane: Some(key.clone()),
                    slot: Some(key),
                    midi_note: s.midi_note,
                    choke_group: None,
                    input_note: None,
                    midi_channel: None,
                    strength: None,
                    input_velocity: None,
                    snap_divisor: None,
                    muted: false,
                    piece: None,
                    kind: dawsu_hitsounding::drums::DrumKind::from_name(&s.role),
                    color: None,
                }
            })
            .collect();
        DrumMap { id: guid(&format!("dawsu-pack-preset|{}", self.id)), name: self.drum_map.trim_end_matches(".dawsudrum").to_string(), rows, audio: Vec::new() }
    }

    /// The drum map as dawsu! saves it, with one line break at the end.
    pub fn drum_map_text(&self) -> Result<String, String> {
        write_dawsudrum(&self.drum_map()).map(|text| text + "\n").map_err(|e| format!("{}: {e}", self.id))
    }

    /// Finds the pack's files in a folder the user downloaded: each sample's file by name in any
    /// case, or the same name as `.wav`, `.ogg` or `.mp3`. Reads the folder listing only.
    pub fn find_files(&self, folder: &Path) -> PackFiles {
        let mut names: Vec<(String, PathBuf)> = Vec::new();
        let mut list = |dir: &Path, prefix: &str| {
            let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
            let mut dirs = Vec::new();
            for entry in entries.flatten() {
                // NTFS-safe: `file_type()`, never `entry.metadata()`.
                let Ok(kind) = entry.file_type() else { continue };
                let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
                let relative = format!("{prefix}{name}");
                if kind.is_file() {
                    names.push((relative.to_lowercase(), entry.path()));
                } else if kind.is_dir() {
                    dirs.push((entry.path(), format!("{relative}/")));
                }
            }
            dirs
        };
        for (dir, prefix) in list(folder, "") {
            list(&dir, &prefix);
        }
        let mut found = Vec::new();
        let mut missing = Vec::new();
        for s in &self.samples {
            let wanted = s.file.clone().unwrap_or_else(|| format!("{}.wav", s.slot)).to_lowercase();
            // The extension is only in the last part: `v1.2/kick` has none.
            let name_start = wanted.rfind('/').map_or(0, |i| i + 1);
            let stem = wanted[name_start..].rfind('.').map_or(wanted.as_str(), |dot| &wanted[..name_start + dot]);
            let candidates = [wanted.clone(), format!("{stem}.wav"), format!("{stem}.ogg"), format!("{stem}.mp3")];
            match candidates.iter().find_map(|c| names.iter().find(|(n, _)| n == c)) {
                Some((_, path)) => found.push((s.slot.clone(), path.clone())),
                None => missing.push(s.file.clone().unwrap_or_else(|| format!("{}.wav", s.slot))),
            }
        }
        PackFiles { found, missing }
    }
}

/// What [`PackPreset::find_files`] found in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackFiles {
    /// `(slot, file)` for each sample found, in the preset's order.
    pub found: Vec<(String, PathBuf)>,
    /// The pack file names not found (the slot's own name for a sample with no `file`).
    pub missing: Vec<String>,
}

/// The built-in pack presets, read. A built-in that does not read is a bug a test catches.
pub fn built_in_pack_presets() -> Vec<PackPreset> {
    BUILT_IN_PACK_PRESETS.iter().map(|(file, text)| read_pack_preset(text).unwrap_or_else(|e| panic!("the built-in pack preset {file}: {e}"))).collect()
}

#[cfg(test)]
mod tests;
