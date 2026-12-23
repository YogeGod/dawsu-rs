//! The sounds an Export brings along: what the chosen difficulties play, compared with osu!, and
//! what that changes for the difficulties that stay as they are.

use super::plan::{Folder, Written};
use super::{Affected, FileWrite, Plan};
use crate::mixes::StagedMix;
use crate::{layers, pending};
use dawsu_foundation::SampleIdentity;
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::rules::read_sample_file_name;
use dawsu_osu_format::{OsuFile, Read, find_case_insensitive};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const ENDINGS: [&str; 3] = ["wav", "ogg", "mp3"];

fn is_sound(name: &str) -> bool {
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
pub(super) fn played(file: &OsuFile, names: &[String]) -> BTreeSet<String> {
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
    for sample in file.storyboard_samples() {
        let found = find_case_insensitive(names, &sample.path).map(str::to_owned);
        sounds.extend(found.or_else(|| names.iter().find(|name| is_sound(name) && stem(name) == stem(&sample.path)).cloned()));
    }
    sounds
}

/// Adds the sounds of `difficulties` to the plan. `others` are the difficulties in osu! that stay
/// as they are, by name. `ours` says whether a content is one the project came with or put there.
pub(super) fn plan(
    plan: &mut Plan,
    project: &Folder,
    osu: &Folder,
    difficulties: &[Written],
    others: &[(String, OsuFile)],
    mixes: &[StagedMix],
    ours: &dyn Fn(&str, &str) -> bool,
) -> Result<(), String> {
    let mixes: BTreeMap<String, &StagedMix> =
        mixes.iter().filter_map(|mix| Some((mix.path.file_name()?.to_str()?.to_owned(), mix))).filter(|(_, mix)| !mix.is_reused()).collect();
    let mut names = project.names.clone();
    names.extend(mixes.keys().cloned());
    names.sort();
    names.dedup();

    let plays: Vec<BTreeSet<String>> = difficulties.iter().map(|difficulty| played(&difficulty.file, &names)).collect();
    let wanted: BTreeMap<String, &String> = plays.iter().flatten().map(|name| (name.to_lowercase(), name)).collect();
    let mut after = osu.names.clone();
    for (key, name) in &wanted {
        let bytes = match mixes.get(*name) {
            Some(mix) => mix.wav_bytes().to_vec(),
            None => project.read(name)?,
        };
        let sha256 = sha256_hex(&bytes);
        let there = find_case_insensitive(&osu.names, name).map(str::to_owned);
        match there {
            None => {
                plan.added.push((*name).clone());
                after.push((*name).clone());
                plan.writes.push(FileWrite { path: osu.path(name), before: None, after: bytes });
            }
            Some(there) => {
                let before = osu.read(&there)?;
                let is = sha256_hex(&before);
                if is != sha256 {
                    let list = if ours(key, &is) { &mut plan.replaced } else { &mut plan.conflicts };
                    list.push(there.clone());
                    plan.writes.push(FileWrite { path: osu.path(&there), before: Some(before), after: bytes });
                }
            }
        }
        plan.exported.sounds.insert(key.clone(), sha256);
    }

    // The same difficulties, read with the files osu! will have.
    let mut still_play = BTreeSet::new();
    for (difficulty, here) in difficulties.iter().zip(&plays) {
        let here: BTreeSet<String> = here.iter().map(|name| name.to_lowercase()).collect();
        // An object that only osu! has can play a sound that only osu! has.
        let own = difficulty.in_osu.as_ref().filter(|_| !difficulty.whole).map(|file| played(file, &osu.names)).unwrap_or_default();
        still_play.extend(played(&difficulty.file, &after).into_iter().filter(|name| !here.contains(&name.to_lowercase()) && !own.contains(name)));
    }
    for (name, file) in others {
        let (before, now) = (played(file, &osu.names), played(file, &after));
        let replaced = before.iter().filter(|sound| plan.replaced.contains(sound) || plan.conflicts.contains(sound));
        let sounds: BTreeSet<&String> = before.symmetric_difference(&now).chain(replaced).collect();
        if !sounds.is_empty() {
            plan.affected.push(Affected { difficulty: name.clone(), sounds: sounds.into_iter().cloned().collect() });
        }
    }
    for name in osu.names.iter().filter(|name| is_sound(name) && !still_play.contains(*name) && find_case_insensitive(&names, name).is_none()) {
        if ours(&name.to_lowercase(), &sha256_hex(&osu.read(name)?)) {
            plan.leftovers.push(name.clone());
        }
    }
    plan.still_play = still_play.into_iter().collect();
    Ok(())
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
