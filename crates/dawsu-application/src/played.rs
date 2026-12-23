//! Which files of a mapset folder a difficulty plays. Export to osu! brings them along, and so does
//! the Hitsound-only folder, which also takes what osu! plays without a hit.

use crate::unused_sounds::plays_by_name;
use crate::{layers, pending};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::rules::{ClientRules, Plays, object_samples_for, read_sample_file_name};
use dawsu_osu_format::{FolderIndex, OsuFile, Read, StoryboardSample};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const ENDINGS: [&str; 3] = ["wav", "ogg", "mp3"];

pub(crate) fn is_sound(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| ENDINGS.iter().any(|sound| e.eq_ignore_ascii_case(sound)))
}

/// A sound's name without its ending: osu! also finds a sound that has another one.
fn stem(name: &str) -> String {
    let name = name.replace('\\', "/").to_lowercase();
    match name.rsplit_once('.') {
        Some((stem, ending)) if ENDINGS.contains(&ending) => stem.to_owned(),
        _ => name,
    }
}

/// The files of `names` that `file` plays, with its timed sounds. dawsu! does not follow the hits
/// of taiko and mania: there it is every sound with an index or a name that the difficulty uses.
pub(crate) fn played(file: &OsuFile, names: &[String]) -> BTreeSet<String> {
    let mut sounds = pending::played_names(file, names);
    let mode = file.general("Mode").and_then(|mode| mode.trim().parse::<i32>().ok()).unwrap_or(0);
    if !matches!(mode, 0 | 2)
        && let Ok((indexes, used)) = layers::reservations_in([("difficulty.osu", &Read { file: file.clone(), warnings: Vec::new() })])
    {
        let used: BTreeSet<String> = used.iter().map(|name| stem(name)).collect();
        let can_play = |name: &str| {
            let name = name.to_lowercase();
            let standard = read_sample_file_name(name.strip_prefix("taiko-").unwrap_or(&name));
            // `used` has no folders.
            used.contains(&stem(name.rsplit('/').next().unwrap_or(&name)))
                || matches!(standard, Some(SampleIdentity::Standard { index, .. }) if indexes.contains(&index.get()))
        };
        sounds.extend(names.iter().filter(|name| is_sound(name) && can_play(name)).cloned());
    }
    sounds.extend(timed(&file.storyboard_samples(), names));
    sounds
}

/// The files of `names` that the timed sounds `samples` play.
fn timed(samples: &[StoryboardSample], names: &[String]) -> BTreeSet<String> {
    if samples.is_empty() {
        return BTreeSet::new();
    }
    let folder = FolderIndex::new(names);
    let mut stems: BTreeMap<String, &String> = BTreeMap::new();
    for name in names.iter().filter(|name| is_sound(name)) {
        stems.entry(stem(name)).or_insert(name);
    }
    samples
        .iter()
        .filter_map(|sample| folder.find(&sample.path).or_else(|| stems.get(&stem(&sample.path)).map(|name| name.as_str())))
        .map(str::to_owned)
        .collect()
}

/// The files of the mapset that the difficulties `files` need in a folder of their own: what they
/// play by the rules of osu!stable and osu!lazer, what osu! plays by its name alone, such as
/// `spinnerspin.wav`, and each of `storyboards` that plays a sound, with its sounds.
pub(crate) fn needed_alone(files: &[&OsuFile], storyboards: &[(String, OsuFile)], names: &[String]) -> BTreeSet<String> {
    let mut needed: BTreeSet<String> = names.iter().filter(|name| plays_by_name(name)).cloned().collect();
    for file in files {
        needed.extend(played(file, names));
        needed.extend(object_samples_for(file, names, ClientRules::Lazer).into_iter().filter_map(|sample| match sample.plays {
            Plays::BeatmapFile(name) => Some(name),
            Plays::Skin { .. } => None,
        }));
        for (name, storyboard) in storyboards {
            // osu! reads the storyboard after the difficulty, with the variables of the difficulty.
            let sounds = timed(&storyboard.storyboard_samples_after(file), names);
            if !sounds.is_empty() {
                needed.insert(name.clone());
                needed.extend(sounds);
            }
        }
    }
    needed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_is_found_by_its_name_with_any_ending() {
        let names = ["SB/Boom.ogg".to_owned(), "soft-hitclap2.wav".to_owned(), "boom.txt".to_owned()];
        let map = "osu file format v14\n\n[Events]\nSample,1000,0,\"sb\\boom.wav\",80\nSample,1500,0,\"gone.wav\",80\n";
        let file = OsuFile::read(map.as_bytes().to_vec()).file;
        assert_eq!(played(&file, &names), BTreeSet::from(["SB/Boom.ogg".to_owned()]));
        assert_eq!(stem("a.b/soft-hitclap2"), "a.b/soft-hitclap2");
    }

    #[test]
    fn taiko_and_mania_play_every_sound_with_an_index_or_name_they_use() {
        let names = ["other.wav", "soft-hitclap2.wav", "soft-hitclap3.wav", "sounds/Key.ogg", "taiko-drum-hitnormal2.wav"].map(str::to_owned);
        for mode in [1, 3] {
            let map = format!(
                "osu file format v14\n\n[General]\nMode: {mode}\n\n[TimingPoints]\n0,500,4,2,2,70,1,0\n\n[HitObjects]\n64,192,1000,1,0,0:0:0:0:sounds/key.wav\n"
            );
            let sounds = played(&OsuFile::read(map.into_bytes()).file, &names);
            assert_eq!(sounds, BTreeSet::from(["soft-hitclap2.wav", "sounds/Key.ogg", "taiko-drum-hitnormal2.wav"].map(str::to_owned)), "mode {mode}");
        }
    }
}
