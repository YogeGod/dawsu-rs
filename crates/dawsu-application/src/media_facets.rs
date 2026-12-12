//! The sample browser's facets: which pack, which drum role and which osu! slot each indexed sample
//! has. Pure functions over the index's entries (no disk reads). A pack is the folder that matches
//! a built-in hitsound pack preset (with its credits), else the sample's top folder.

use crate::drum_classify::classify_sample_tag;
use crate::media_pool::MediaSampleEntry;
use dawsu_foundation::{SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::rules::{read_sample_file_name, sample_file_name};
use dawsu_sound_sets::pack_presets::{Basis, PackPreset, built_in_pack_presets};
use std::collections::HashMap;

/// Part of a preset's named files a folder must hold to count as that pack.
pub const PACK_MATCH_SHARE: f64 = 0.6;
/// A folder needs at least this many audio files to be checked against the presets.
const PACK_MIN_FILES: usize = 3;

/// A drum role the browser filters on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    Kick,
    Snare,
    Hat,
    Clap,
    Cymbal,
    Tom,
    Perc,
    Other,
}

impl Role {
    pub const ALL: [Self; 8] = [Self::Kick, Self::Snare, Self::Hat, Self::Clap, Self::Cymbal, Self::Tom, Self::Perc, Self::Other];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Kick => "Kick",
            Self::Snare => "Snare",
            Self::Hat => "Hat",
            Self::Clap => "Clap",
            Self::Cymbal => "Cymbal",
            Self::Tom => "Tom",
            Self::Perc => "Perc",
            Self::Other => "Other",
        }
    }

    /// Maps a free-text role (a pack preset's "High Tom", "Snare 2 or Clap", "Hi-Hat (open)",
    /// or the file-name classifier's "Perc") to a role. The first word that names a drum wins.
    pub fn from_text(text: &str) -> Self {
        let t = text.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
        if has(&["kick", "bass drum", "bd "]) {
            Self::Kick
        } else if has(&["snare", "rimshot", "rim shot", "side stick"]) {
            Self::Snare
        } else if has(&["clap"]) {
            Self::Clap
        } else if has(&["hat", "hh"]) {
            Self::Hat
        } else if has(&["crash", "ride", "china", "splash", "cymbal"]) {
            Self::Cymbal
        } else if has(&["tom"]) {
            Self::Tom
        } else if has(&["perc", "shaker", "cowbell", "conga", "bongo", "tamb", "block"]) {
            Self::Perc
        } else {
            Self::Other
        }
    }
}

/// How sure a sample's role is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleSource {
    /// The pack's own file names or readme say it.
    Pack,
    /// The pack preset says it, but nobody listened to the file (an author's guide, or dawsu!'s
    /// reading): "listen to check".
    PackListen,
    /// A guess from the file name.
    FileName,
}

/// One osu! sample slot: `soft-hitclap`, `drum-hitnormal2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Slot {
    pub set: SampleSet,
    pub sound: Sound,
    pub index: u32,
}

impl Slot {
    fn from_identity(identity: SampleIdentity) -> Option<Self> {
        match identity {
            SampleIdentity::Standard { set, sound, index } => Some(Self { set, sound, index: index.get() }),
            SampleIdentity::File(_) => None,
        }
    }

    /// The slot as osu! names its file, without extension.
    pub fn label(self) -> String {
        sample_file_name(self.set, self.sound, dawsu_foundation::CustomIndex::new(self.index))
            .map(|name| name.trim_end_matches(".wav").to_string())
            .unwrap_or_default()
    }
}

/// A pack's credits, from its built-in preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackCredit {
    pub preset_id: String,
    pub authors: String,
    pub source: String,
    pub license: String,
}

/// One pack the browser shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackInfo {
    /// The pack's folder under the place's root (`/` separators); empty for files at the root.
    pub folder: String,
    /// The preset's name, else the folder's name, else "(root)".
    pub name: String,
    pub credit: Option<PackCredit>,
    /// Presets this folder may be, when the match was not sure enough for credits.
    pub maybe: Vec<String>,
}

/// One sample's facets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleFacets {
    /// Index into [`FacetIndex::packs`].
    pub pack: usize,
    pub role: Role,
    pub role_source: RoleSource,
    pub slot: Option<Slot>,
}

/// The facets of a whole index, in the index's entry order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FacetIndex {
    pub packs: Vec<PackInfo>,
    pub samples: Vec<SampleFacets>,
}

struct PresetMatch<'a> {
    preset: &'a PackPreset,
    /// Lower-case file name (with and without extension variants) to the preset sample index.
    by_name: HashMap<String, usize>,
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

fn parent(rel: &str) -> &str {
    rel.rfind('/').map_or("", |i| &rel[..i])
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 3).map(str::to_lowercase).collect()
}

/// Builds the facets of `entries` with the built-in pack presets. `root_name` is the place's own
/// folder name, so a place that is itself a pack folder still gets the pack's credits.
pub fn build_facets(entries: &[MediaSampleEntry], root_name: &str) -> FacetIndex {
    build_facets_with(entries, root_name, &built_in_pack_presets())
}

/// Builds the facets of `entries` with `presets`.
pub fn build_facets_with(entries: &[MediaSampleEntry], root_name: &str, presets: &[PackPreset]) -> FacetIndex {
    let matchers: Vec<PresetMatch> = presets
        .iter()
        .map(|preset| {
            let mut by_name = HashMap::new();
            for (i, s) in preset.samples.iter().enumerate() {
                let wanted = s.file.clone().unwrap_or_else(|| format!("{}.wav", s.slot)).to_lowercase();
                // The preset's file and the same stem as .wav/.ogg/.mp3 (as `find_files` does).
                by_name.insert(stem(&wanted).to_string(), i);
            }
            PresetMatch { preset, by_name }
        })
        .collect();

    // Files per folder, counting one level of subfolders (as `find_files` looks).
    let mut folder_files: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in entries {
        let dir = parent(&e.rel_path);
        folder_files.entry(dir).or_default().push(&e.rel_path);
        let up = parent(dir);
        if !dir.is_empty() {
            folder_files.entry(up).or_default().push(&e.rel_path);
        }
    }
    let mut folder_preset: HashMap<&str, usize> = HashMap::new();
    let mut folder_maybe: HashMap<&str, Vec<usize>> = HashMap::new();
    for (folder, files) in &folder_files {
        if files.len() < PACK_MIN_FILES {
            continue;
        }
        let names: std::collections::HashSet<String> = files.iter().map(|f| stem(&f.rsplit('/').next().unwrap_or(f).to_lowercase()).to_string()).collect();
        let leaf = if folder.is_empty() { root_name } else { folder.rsplit('/').next().unwrap_or(folder) };
        let path_words = words(&format!("{root_name}/{folder}"));
        let mut scored: Vec<(usize, (bool, f64))> = Vec::new();
        for (pi, m) in matchers.iter().enumerate() {
            if m.by_name.is_empty() {
                continue;
            }
            let found = m.by_name.keys().filter(|k| names.contains(*k)).count();
            let share = found as f64 / m.by_name.len() as f64;
            if share < PACK_MATCH_SHARE {
                continue;
            }
            // osu!'s own slot names say nothing about who made a pack, so such a preset also needs
            // its name on the folder ("[BASIC] Anime") or its author's name in the path.
            let distinctive = m.preset.samples.iter().any(|s| s.file.as_deref().is_some_and(|f| read_sample_file_name(f).is_none()));
            let author: Vec<String> = m.preset.authors.iter().flat_map(|a| words(&a.name)).collect();
            let without = |w: Vec<String>| w.into_iter().filter(|x| !author.contains(x)).collect::<Vec<_>>();
            let (mut want, mut have) = (without(words(&m.preset.name)), without(words(leaf)));
            want.sort();
            have.sort();
            let name_equal = !want.is_empty() && want == have;
            let author_in_path = author.iter().any(|a| path_words.contains(a));
            if distinctive || name_equal || author_in_path {
                scored.push((pi, (name_equal, share)));
            }
        }
        scored.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(b.1.1.total_cmp(&a.1.1)));
        match scored.as_slice() {
            [] => {}
            [(pi, _)] => {
                folder_preset.insert(folder, *pi);
            }
            [(pi, best), (_, next), ..] if best != next => {
                folder_preset.insert(folder, *pi);
            }
            tied => {
                let top = tied[0].1;
                folder_maybe.insert(folder, tied.iter().filter(|(_, s)| *s == top).map(|(pi, _)| *pi).collect());
            }
        }
    }

    // A parent counts its children's files, so it matches whatever a child matched. The child is
    // the pack: drop the parent's copy, or the parent would lend its credits to unmatched siblings.
    // A parent whose own files match too (a pack with an `ogg/` copy inside) keeps its match.
    let direct_share = |folder: &str, pi: usize| {
        let by_name = &matchers[pi].by_name;
        let own: std::collections::HashSet<String> = entries
            .iter()
            .filter(|e| parent(&e.rel_path) == folder)
            .map(|e| stem(&e.file_name.to_lowercase()).to_string())
            .collect();
        by_name.keys().filter(|k| own.contains(*k)).count() as f64 / by_name.len().max(1) as f64
    };
    let child_hits: Vec<(&str, Option<usize>)> = folder_preset
        .iter()
        .filter(|(f, _)| !f.is_empty())
        .map(|(f, &pi)| (parent(f), Some(pi)))
        .chain(folder_maybe.keys().filter(|f| !f.is_empty()).map(|f| (parent(f), None)))
        .collect();
    for (up, pi) in child_hits {
        match pi {
            Some(pi) if folder_preset.get(up) == Some(&pi) => {
                if direct_share(up, pi) < PACK_MATCH_SHARE {
                    folder_preset.remove(up);
                }
            }
            _ => {
                folder_maybe.remove(up);
            }
        }
    }
    let named = |pi: usize, e: &MediaSampleEntry| matchers[pi].by_name.contains_key(stem(&e.file_name.to_lowercase()));

    let mut packs: Vec<PackInfo> = Vec::new();
    // Keyed by folder and kind (plain, maybe, preset): an unnamed file whose top folder is a
    // matched folder gets its own pack without credits.
    let mut pack_of_folder: HashMap<(String, Option<Option<usize>>), usize> = HashMap::new();
    let mut samples = Vec::with_capacity(entries.len());
    for e in entries {
        // The nearest folder above the file that matched a preset (or may be one), else the top
        // folder. A folder above the file's own folder counts only for files the preset names.
        let own = parent(&e.rel_path);
        let mut dir = own;
        let mut matched = None;
        loop {
            if let Some(&pi) = folder_preset.get(dir)
                && (dir == own || named(pi, e))
            {
                matched = Some((dir, Some(pi)));
                break;
            }
            if let Some(maybe) = folder_maybe.get(dir)
                && (dir == own || maybe.iter().any(|&pi| named(pi, e)))
            {
                matched = Some((dir, None));
                break;
            }
            if dir.is_empty() {
                break;
            }
            dir = parent(dir);
        }
        let (folder, preset, kind) = match matched {
            Some((dir, pi)) => (dir.to_string(), pi.map(|pi| &matchers[pi]), Some(pi)),
            None => (crate::media_pool_query::top_folder(&e.rel_path).to_string(), None, None),
        };
        let pack = *pack_of_folder.entry((folder.clone(), kind)).or_insert_with(|| {
            let name = match preset {
                Some(m) => m.preset.name.clone(),
                None if folder.is_empty() && root_name.is_empty() => "(root)".to_string(),
                None if folder.is_empty() => root_name.to_string(),
                None => folder.rsplit('/').next().unwrap_or(&folder).to_string(),
            };
            let credit = preset.map(|m| PackCredit {
                preset_id: m.preset.id.clone(),
                authors: m.preset.authors.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
                source: m.preset.source.clone(),
                license: m.preset.license.clone(),
            });
            let maybe = if kind == Some(None) {
                folder_maybe.get(folder.as_str()).map(|v| v.iter().map(|&pi| matchers[pi].preset.name.clone()).collect()).unwrap_or_default()
            } else {
                Vec::new()
            };
            packs.push(PackInfo { folder: folder.clone(), name, credit, maybe });
            packs.len() - 1
        });

        let name_slot = read_sample_file_name(&e.file_name).and_then(Slot::from_identity);
        let preset_sample = preset.and_then(|m| m.by_name.get(stem(&e.file_name.to_lowercase())).map(|&i| (m.preset, &m.preset.samples[i])));
        let (role, role_source, slot) = match preset_sample {
            Some((p, s)) => {
                let listen = matches!(p.roles_from, Basis::AuthorGuide | Basis::Dawsu);
                let slot = name_slot.or_else(|| read_sample_file_name(&format!("{}.wav", s.slot)).and_then(Slot::from_identity));
                (Role::from_text(&s.role), if listen { RoleSource::PackListen } else { RoleSource::Pack }, slot)
            }
            None => (Role::from_text(classify_sample_tag(&e.rel_path, None)), RoleSource::FileName, name_slot),
        };
        samples.push(SampleFacets { pack, role, role_source, slot });
    }
    FacetIndex { packs, samples }
}

#[cfg(test)]
mod tests;
