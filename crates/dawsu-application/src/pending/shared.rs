//! Who else needs a sound file that is about to be replaced under its own name: another difficulty,
//! a storyboard, or hits that only dawsu! knows, such as the layers of a saved mix.

use super::{Ledger, Pending, listing, played_names};
use crate::mixes::StagedMix;
use crate::project::Project;
use crate::{layers, recovery, sweep};
use dawsu_foundation::{SampleIdentity, Sound};
use dawsu_hitsounding::rules::{ClientRules, Plays, object_samples_for, read_sample_file_name, sound_word, standard_plays};
use dawsu_osu_format::{FolderIndex, OsuFile, Read, path_on_disk};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The mapset and what is written into it.
pub(crate) struct Mapset<'a> {
    pub(crate) root: &'a Path,
    pub(crate) data_root: &'a Path,
    pub(crate) projects: Option<&'a Path>,
    /// The difficulties that are written with the new sound. Theirs are the hits it is meant for.
    pub(crate) written: &'a [&'a Path],
}

/// `name` without its folder's case and without its extension: osu! takes any extension it finds.
fn stem(name: &str) -> String {
    let name = name.replace('\\', "/").to_lowercase();
    name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem).to_owned()
}

fn is_difficulty(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))
}

impl Mapset<'_> {
    fn writes(&self, path: &Path) -> bool {
        let same = |written: &&Path| written.file_name().zip(path.file_name()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
        self.written.iter().any(same)
    }

    /// What everything but the written difficulties needs. `read` are the difficulties and
    /// storyboards among the `files` of the mapset. Storyboards count in every difficulty, also a
    /// written one.
    pub(crate) fn needs(&self, files: &[String], read: &[(String, Read)]) -> Needs {
        let mut needs = Needs::default();
        for (file, contents) in read {
            let difficulty = is_difficulty(file);
            let earlier = read.iter().filter(|(other, _)| !difficulty && is_difficulty(other));
            let mut events = contents.file.storyboard_samples();
            events.extend(earlier.flat_map(|(_, other)| contents.file.storyboard_samples_after(&other.file)));
            needs.add(file, events.iter().map(|event| stem(&event.path)));
            // A song is never part of a drum replacement, even in the difficulty being written.
            if difficulty && let Some(song) = contents.file.general("AudioFilename") {
                let name = song.trim().trim_matches('"');
                needs.add(file, std::iter::once(stem(name.rsplit(['/', '\\']).next().unwrap_or(name))));
            }
            if !difficulty || self.writes(Path::new(file)) {
                continue;
            }
            if let Err(error) = needs.add_difficulty(file, contents, files) {
                needs.unread.get_or_insert(error);
            }
        }
        self.projects_need(files, &mut needs);
        match recovery::copies_of_others(self.data_root, self.root, &|source| self.writes(source)) {
            Ok(copies) => {
                for (file, samples) in copies {
                    needs.add(&file, samples.iter().filter_map(backing_stem));
                }
            }
            // An unreadable copy could be of any mapset, and could need anything.
            Err(_) => needs.anything = Some("a recovery copy that could not be read".into()),
        }
        needs
    }

    /// The other difficulties whose projects have hits that their `.osu` does not show: the layers of
    /// a mix, a hit that Save left out, or one without an object.
    fn projects_need(&self, files: &[String], needs: &mut Needs) {
        let Some(projects) = self.projects else { return };
        let Ok(gone) = sweep::gone_difficulties(projects, self.data_root, self.root) else {
            needs.anything = Some("a project that could not be checked".into());
            return;
        };
        let maps = files.iter().filter(|file| is_difficulty(file)).map(|file| self.root.join(file)).chain(gone);
        let folder = FolderIndex::new(files);
        for map in maps.filter(|map| !self.writes(map)) {
            let file = map.file_name().unwrap_or_default().to_string_lossy();
            // Lane lists name every file of the mapset. Only explicit kit backings and hits count.
            let hits = Project::load(projects, None, &map).ok().and_then(|project| {
                let settings = &project.settings;
                needs.add_kit(&file, &project, &folder);
                serde_json::to_value((&settings.gain_recovery, &settings.unwritten, &settings.unanchored)).ok()
            });
            match hits {
                Some(hits) => {
                    let mut names = BTreeSet::new();
                    lanes_in(&hits, &mut names);
                    needs.add(&file, names);
                }
                // This one is of a difficulty of this mapset: its name in the store is made from the map.
                None => needs.anything = Some(file.into_owned()),
            }
        }
    }
}

fn backing_stem(lane: &SampleIdentity) -> Option<String> {
    match lane {
        SampleIdentity::File(name) => Some(stem(name)),
        SampleIdentity::Standard { index, .. } => (index.get() > 0).then(|| crate::lane_name(lane)),
    }
}

fn rule_stems(rules: &dawsu_hitsounding::choke::Rules) -> impl Iterator<Item = String> + '_ {
    rules.keys().map(|name| stem(name)).chain(rules.values().flat_map(|rule| rule.triggers.iter().filter_map(backing_stem)))
}

impl crate::Document {
    /// Reserve the current kit and sample stop rules even before their first Save.
    pub(crate) fn output_pending(&self) -> Pending {
        let mut active_kit: BTreeSet<_> = self.kit_lanes().iter().filter_map(backing_stem).collect();
        active_kit.extend(rule_stems(self.composer.hitsounds().choke_rules()));
        Pending { active_kit: std::sync::Arc::new(active_kit), ..self.pending.clone() }
    }
}

/// A generated file can take a numbered drum away from the skin even when no note uses it.
pub(crate) fn check_active_kit(active: &BTreeSet<String>, generated: &[StagedMix]) -> Result<(), String> {
    for mix in generated.iter().filter(|mix| !mix.is_reused()) {
        let name = mix.path.file_name().and_then(|name| name.to_str()).ok_or("Missing sample name")?;
        if active.contains(&stem(name)) {
            return Err(format!("Creating {name} would change a drum in the open kit. Nothing was written."));
        }
    }
    Ok(())
}

/// Who needs which sound of a mapset, by its name without the extension.
#[derive(Debug, Default)]
pub(crate) struct Needs {
    names: BTreeMap<String, String>,
    /// Numbers whose every sound is needed: osu!taiko and osu!mania rules are not worked out here.
    indexes: BTreeMap<u32, String>,
    /// Timing points reserve whole banks for new files, but allow replacing an existing slot.
    banks: BTreeMap<u32, String>,
    /// What can't be read and could need anything.
    anything: Option<String>,
    /// Why a difficulty can't be checked.
    unread: Option<String>,
}

impl Needs {
    fn add_kit(&mut self, file: &str, project: &Project, folder: &FolderIndex<'_>) {
        // An absent trigger or target can still be part of a saved rule.
        self.add(file, rule_stems(&project.settings.choke_rules));
        let lanes = project.settings.saved_kit_lanes();
        self.add(file, lanes.iter().filter_map(backing_stem));
        // A bare sample can take over a skin or replace the current fallback.
        // An existing numbered file wins before that fallback.
        for lane in lanes {
            if let SampleIdentity::Standard { set, sound: Sound::Hit(role), index } = lane
                && index.get() > 0
            {
                let bare = sound_word(Sound::Hit(role));
                if standard_plays(folder, set, role, index.get() as i32).is_none_or(|name| stem(&name) == bare) {
                    self.add(file, [bare.to_owned()]);
                }
            }
        }
    }

    pub(super) fn add_difficulty(&mut self, file: &str, contents: &Read, files: &[String]) -> Result<(), String> {
        let (indexes, names) = layers::reservations_in([(file, contents)])?;
        self.banks.extend(timing_banks(&contents.file).map(|index| (index, file.to_owned())));
        let mode = contents.file.general("Mode").and_then(|mode| mode.trim().parse::<i32>().ok()).unwrap_or(0);
        if matches!(mode, 0 | 2) {
            self.add(file, asked_for(&contents.file, files, &indexes));
        } else {
            self.add(file, names.iter().map(|name| stem(name)));
            self.indexes.extend(indexes.into_iter().map(|index| (index, file.to_owned())));
        }
        Ok(())
    }

    fn add(&mut self, user: &str, names: impl IntoIterator<Item = String>) {
        for name in names {
            self.names.entry(name).or_insert_with(|| user.to_owned());
        }
    }

    pub(crate) fn timing_banks(&self) -> BTreeSet<u32> {
        self.banks.keys().copied().collect()
    }

    pub(super) fn user_of_new(&self, name: &str) -> Result<Option<&str>, String> {
        if let Some(SampleIdentity::Standard { index, .. }) = read_sample_file_name(name)
            && let Some(file) = self.banks.get(&index.get())
        {
            return Ok(Some(file));
        }
        self.user_of(name)
    }

    /// A file that needs the sound `name` as it is, or that would start to play it. One that can't be
    /// read could need it.
    pub(crate) fn user_of(&self, name: &str) -> Result<Option<&str>, String> {
        let index = match read_sample_file_name(name) {
            Some(SampleIdentity::Standard { index, .. }) => Some(index.get()),
            _ => None,
        };
        let user = self.names.get(&stem(name)).or_else(|| self.indexes.get(&index?)).or(self.anything.as_ref());
        match (user, &self.unread) {
            (None, Some(error)) => Err(error.clone()),
            (user, _) => Ok(user.map(String::as_str)),
        }
    }
}

/// The names of the lanes in a project record, which has a lane as its kind, a line, and its file. A
/// lane of the skin has no file.
fn lanes_in(record: &serde_json::Value, names: &mut BTreeSet<String>) {
    let mut add = |text: &str| {
        let text = text.to_lowercase();
        let files = text.match_indices('|').map(|(at, _)| &text[at + 1..]);
        names.extend(files.flat_map(|file| file.match_indices('.').map(move |(at, _)| file[..at].to_owned())));
    };
    match record {
        serde_json::Value::String(text) => add(text),
        serde_json::Value::Array(items) => items.iter().for_each(|item| lanes_in(item, names)),
        serde_json::Value::Object(fields) => {
            fields.keys().for_each(|key| add(key));
            fields.values().for_each(|value| lanes_in(value, names));
        }
        _ => {}
    }
}

/// A timing point reserves its entire bank for new samples, including sounds with no current hit.
fn timing_banks(file: &OsuFile) -> impl Iterator<Item = u32> {
    file.timing_points().into_iter().filter_map(|point| point.sample_index()).filter(|&index| index > 0).map(|index| index as u32)
}

/// The names under which osu! looks for the sounds of `file`, up to the first one that `folder` has:
/// a new file under any of them would play. `indexes` are the numbers that `file` uses.
fn asked_for(file: &OsuFile, folder: &[String], indexes: &BTreeSet<u32>) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    // Stable suppresses claps on named circles. Lazer can still ask for them.
    let samples = [ClientRules::Stable, ClientRules::Lazer].into_iter().flat_map(|client| object_samples_for(file, folder, client));
    for sample in samples.filter(|sample| sample.lazer.use_beatmap_samples) {
        let found = match &sample.plays {
            Plays::BeatmapFile(name) => Some(stem(name)),
            Plays::Skin { .. } => None,
        };
        for name in sample.lazer.legacy_lookup_names(true) {
            let name = stem(&name);
            let last = found.as_ref() == Some(&name);
            names.insert(name);
            if last {
                break;
            }
        }
    }
    // Which ticks play is only worked out for files that are there.
    let ticks = indexes.iter().filter(|index| **index >= 2).flat_map(|index| ["normal", "soft", "drum"].map(|set| format!("{set}-slidertick{index}.wav")));
    let ticks: Vec<_> = ticks.collect();
    if !ticks.is_empty() {
        names.extend(played_names(file, &[folder, ticks.as_slice()].concat()).iter().map(|name| stem(name)));
    }
    names
}

/// The place of a sound file in osu!'s search for the sound `wanted`, which takes the first it finds.
fn search_place(file: &str, wanted: &str) -> Option<usize> {
    let file = file.to_lowercase();
    ["", ".wav", ".mp3", ".ogg"].iter().position(|extension| file.strip_suffix(extension) == Some(wanted))
}

/// Whether `file` has the sound of `name` too, as a file of another type.
pub(crate) fn is_other_type(file: &str, name: &str) -> bool {
    !file.eq_ignore_ascii_case(name) && search_place(file, &stem(name)).is_some()
}

/// Whether the mapset has the sound of `name` in a file of another type. Asks for those files alone.
pub(crate) fn has_other_type(root: &Path, name: &str) -> bool {
    let sound = stem(name);
    let others = ["", ".wav", ".mp3", ".ogg"].map(|extension| format!("{sound}{extension}"));
    others.iter().filter(|other| is_other_type(other, name)).any(|other| !matches!(path_on_disk(root, other).try_exists(), Ok(false)))
}

/// Generated sounds never intentionally replace a kit backing, even on a selected
/// difficulty. Reserve only the names the saved rows need, not their whole banks.
pub(crate) fn saved_kit_names(root: &Path, ledger: Option<&Ledger>, files: &[String]) -> Result<BTreeMap<String, String>, String> {
    let Some(data) = ledger.and_then(Ledger::data_root) else { return Ok(BTreeMap::new()) };
    let projects = data.join("projects");
    let gone = sweep::gone_difficulties(&projects, data, root)?;
    let folder = FolderIndex::new(files);
    let mut kits = Needs::default();
    for map in files.iter().filter(|file| is_difficulty(file)).map(|file| root.join(file)).chain(gone) {
        let file = map.file_name().unwrap_or_default().to_string_lossy();
        let project = Project::load(&projects, None, &map).map_err(|_| format!("Could not check the saved kit for {file}. Nothing was written."))?;
        kits.add_kit(&file, &project, &folder);
    }
    Ok(kits.names)
}

/// A kit may have changed since preview. Reusing an existing file cannot change its sound.
pub(crate) fn check_generated(root: &Path, ledger: Option<&Ledger>, generated: &[StagedMix]) -> Result<(), String> {
    if ledger.is_none() || generated.iter().all(StagedMix::is_reused) {
        return Ok(());
    }
    let files = listing(root, &Pending::default())?;
    let kits = saved_kit_names(root, ledger, &files)?;
    for mix in generated.iter().filter(|mix| !mix.is_reused()) {
        let name = mix.path.file_name().and_then(|name| name.to_str()).ok_or("Missing sample name")?;
        if let Some(file) = kits.get(&stem(name)) {
            return Err(format!("Creating {name} would change a saved drum in {file}. Nothing was written."));
        }
    }
    Ok(())
}

/// Checks right before a write that nothing but the `written` difficulties needs a file that
/// `staged` adds or replaces (including new kit files), and that osu! will
/// play the new file. `open` is the difficulty on the screen when it is not written itself: its
/// hits are meant to get the new sound, but the mixes it saved have the old one until its next Save.
pub(crate) fn check_replacements(
    root: &Path,
    ledger: Option<&Ledger>,
    written: &[&Path],
    open: Option<&Path>,
    staged: &[StagedMix],
    slots: &BTreeSet<String>,
) -> Result<(), String> {
    let names: Vec<_> = staged.iter().filter(|mix| !mix.is_reused()).filter_map(|mix| mix.path.file_name()?.to_str()).collect();
    let Some(data_root) = ledger.and_then(Ledger::data_root).filter(|_| !names.is_empty()) else { return Ok(()) };
    let projects = data_root.join("projects");
    let export_source = open;
    let open = open.filter(|open| !written.contains(open));
    let skipped: Vec<_> = written.iter().copied().chain(open).collect();
    let files = listing(root, &Pending::default())?;
    let read = layers::read_beatmap_files(root, &files)?;
    let mut needs = Mapset { root, data_root, projects: Some(&projects), written: &skipped }.needs(&files, &read);
    // Export intentionally changes target hits, but does not update their saved kits.
    if let Some(source) = export_source {
        let folder = FolderIndex::new(&files);
        for target in written.iter().copied().filter(|target| *target != source) {
            let file = target.file_name().unwrap_or_default().to_string_lossy();
            let project = Project::load(&projects, None, target).map_err(|_| format!("Could not check the saved kit for {file}. Nothing was written."))?;
            needs.add_kit(&file, &project, &folder);
        }
    }
    for name in names {
        let user = if slots.contains(&name.to_ascii_lowercase()) { needs.user_of(name)? } else { needs.user_of_new(name)? };
        let sound = stem(name);
        if let Some(open) = open
            && Project::load(&projects, None, open).map_or(true, |project| {
                project.settings.choke_rules.keys().any(|name| stem(name) == sound)
                    || project.settings.gain_recovery.is_some_and(|record| record.mixes_from(&sound))
            })
        {
            let open = open.file_name().unwrap_or_default().to_string_lossy();
            return Err(format!("{open} has saved mixes with the old sound of {name}. Save that difficulty first, then export. Nothing was written."));
        }
        let place = search_place(name, &sound);
        if let Some(first) = files.iter().find(|file| search_place(file, &sound).is_some_and(|other| Some(other) < place)) {
            return Err(format!(
                "{first} is in the mapset too, and osu! would play it instead of {name}. Replace the sample again and it gets a file of its own. Nothing was written."
            ));
        }
        if let Some(user) = user {
            return Err(format!(
                "{name} is needed by {user} too, so the new sound cannot take its place. Replace the sample again and it gets a file of its own. Nothing was written."
            ));
        }
    }
    Ok(())
}
