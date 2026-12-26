//! Finds the folder a mapset was in before it was moved or renamed. One difficulty that is surely
//! the same proves the folder, and so does the mapper's word.

use super::find::{Former, Now, Old, Plan, Same, Table, difficulties, has_work, same_name};
use super::{Answer, MovedQuestion, Search, Was, disk_is_there, text};
use crate::osu_link::is_lazer_external_edit_path;
use crate::project_file::{DataRoots, stores, working};
use dawsu_foundation::path::difficulty_range;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A folder the mapset could have been in.
pub(super) struct Candidate {
    folder: PathBuf,
    /// Its difficulties that dawsu! has work for and that are gone.
    maps: Vec<PathBuf>,
    whole: bool,
    /// The mapper said that it is this folder.
    said: bool,
    /// The mapper found the map with Locate, by the file names.
    located: bool,
}

/// `path` as it was before a folder in it went away: the nearest folder that is there gives the
/// spelling, and the rest is added.
fn resolved(path: &Path) -> PathBuf {
    let real = path.ancestors().skip(1).find_map(|parent| Some(parent.canonicalize().ok()?.join(path.strip_prefix(parent).ok()?)));
    real.unwrap_or_else(|| path.to_path_buf())
}

/// Whether the mapset that is in `now` is not in `folder` any more.
fn is_gone(folder: &Path, now: &Path) -> bool {
    // osu!lazer has one mapset open at a time, and can fail to delete the folder of the last one.
    let is_lazer = |folder: &Path| is_lazer_external_edit_path(&folder.join("map.osu"));
    if is_lazer(folder) && is_lazer(now) || folder.canonicalize().is_ok_and(|real| text(&real) == text(now)) {
        return true;
    }
    match std::fs::read_dir(folder) {
        Ok(_) => difficulties(folder).is_empty(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound || !disk_is_there(folder),
    }
}

impl Candidate {
    fn new(roots: &DataRoots<'_>, old: &Path, now: &Path, names: &[String], known: &[PathBuf]) -> Self {
        let maps = |folder: &Path| {
            let here = known.iter().filter(|map| map.parent().is_some_and(|parent| text(parent) == text(folder)));
            let here = here.filter_map(|map| map.file_name()?.to_str().map(str::to_owned));
            let all = here.chain(names.iter().cloned()).chain(difficulties(&stores::snapshot(roots, folder)));
            let maps: BTreeMap<String, PathBuf> = all.map(|name| folder.join(name)).filter(|map| has_work(roots, map)).map(|map| (text(&map), map)).collect();
            maps.into_values().collect::<Vec<_>>()
        };
        // Records are named after the path as it was then.
        let spelled = [old.to_path_buf(), resolved(old)].into_iter().filter(|folder| text(folder) != text(now)).map(|folder| (maps(&folder), folder));
        let (mut maps, folder) = spelled.max_by_key(|(maps, _)| !maps.is_empty()).unwrap_or_else(|| (Vec::new(), old.to_path_buf()));
        let whole = is_gone(&folder, now);
        maps.retain(|map| whole || !map.is_file());
        Self { folder, maps, whole, said: false, located: false }
    }
}

/// "Artist - Title (Creator)" of a file that osu! named.
fn song(map: &Path) -> Option<String> {
    let name = text(Path::new(map.file_name()?));
    let song = difficulty_range(&name).and_then(|version| name[..version.start - 1].strip_suffix(' '));
    song.or_else(|| name.rsplit_once(" [").map(|(song, _)| song)).filter(|song| !song.is_empty()).map(str::to_owned)
}

pub(super) fn folders(
    search: &Search,
    roots: &DataRoots<'_>,
    map: &Path,
    names: &[String],
    known: &[PathBuf],
    is_new: bool,
    answer: Option<&Answer>,
) -> Vec<Candidate> {
    let Some(now) = map.parent() else { return Vec::new() };
    let candidate = |old: &Path| Candidate::new(roots, old, now, names, known);
    let said = match answer {
        Some(Answer::Folder(old)) => Some(old.as_path()),
        Some(Answer::Was(old)) => old.parent().filter(|old| text(old) != text(now)),
        _ => None,
    };
    if let Some(old) = said {
        return vec![Candidate { said: true, ..candidate(old) }];
    }
    if let Some((old, _)) = search.located.as_ref().filter(|(old, new)| text(new) == text(now) && text(old) != text(now)) {
        return vec![Candidate { said: true, located: true, ..candidate(old) }];
    }
    if !is_new {
        return Vec::new();
    }
    let fits = |old: &Path| names.iter().map(Path::new).any(|name| same_name(old, name) || song(old).is_some_and(|old| song(name) == Some(old)));
    let mut folders: BTreeMap<String, PathBuf> =
        known.iter().filter(|map| fits(map)).filter_map(|map| map.parent()).map(|old| (text(old), old.to_path_buf())).collect();
    // A whole Songs folder that moved: the mapset had the same folder name in it.
    let songs: BTreeMap<String, &Path> = known.iter().filter_map(|map| map.parent()?.parent()).map(|songs| (text(songs), songs)).collect();
    for songs in songs.into_values() {
        let old = songs.join(now.file_name().unwrap_or_default());
        if names.iter().any(|name| has_work(roots, &old.join(name))) {
            folders.insert(text(&old), old);
        }
    }
    folders.remove(&text(now));
    // The working folder of a project file is no place a mapset moves out of.
    let folders = folders.into_values().filter(|old| !working::is_inside(roots.data, old));
    folders.map(|old| candidate(&old)).filter(|old| old.whole && !old.maps.is_empty()).collect()
}

/// Adds what comes along from the former folder to `plan`, or the question about it.
#[expect(clippy::too_many_arguments, reason = "one call, with what the plan has found out so far")]
pub(super) fn add(
    search: &Search,
    roots: &DataRoots<'_>,
    plan: &mut Plan,
    candidates: &[Candidate],
    files: &[Now],
    opened: usize,
    asks: bool,
    answer: Option<&Answer>,
) {
    let map = &files[opened].map;
    let open: Vec<bool> = files.iter().map(|now| now.free && !plan.pairs.iter().any(|(_, to)| *to == now.map)).collect();
    let (mut proven, mut possible) = (None::<(SystemTime, &Candidate, Table)>, None::<(SystemTime, &Candidate)>);
    // What fits in the folder itself comes first.
    for candidate in candidates.iter().filter(|candidate| candidate.said || open[opened]) {
        let snapshot = stores::snapshot(roots, &candidate.folder);
        let read = |map: &PathBuf| Old { by_id: false, ..Old::read(roots, &search.backups, map.clone(), &snapshot, map.is_file()) };
        // After a move that was cut off, they can be at the new place already.
        let originals = [snapshot.clone(), stores::snapshot(roots, map.parent().unwrap_or(map))];
        let table = Table::new(candidate.maps.iter().map(read).collect(), files, &originals);
        let newest = table.olds.iter().map(|old| old.written).max().unwrap_or(SystemTime::UNIX_EPOCH);
        let is_proof = |new: usize| open[new] && (0..table.olds.len()).any(|old| table.is_sure(old, new));
        let can_be = table.answers.iter().any(|answers| answers[opened] != Same::No);
        if candidate.said || (0..files.len()).any(is_proof) {
            if proven.as_ref().is_none_or(|(before, ..)| newest > *before) {
                proven = Some((newest, candidate, table));
            }
        } else if can_be && possible.as_ref().is_none_or(|(before, _)| newest > *before) {
            possible = Some((newest, candidate));
        }
    }
    let Some((_, candidate, table)) = proven else {
        if asks && let Some((_, candidate)) = possible {
            plan.question = Some(MovedQuestion { map: map.clone(), was: Was::In(candidate.folder.clone()) });
        }
        return;
    };
    plan.folder = Some(Former { folder: candidate.folder.clone(), whole: candidate.whole });

    let mut matching = Matching { left: vec![true; table.olds.len()], open, files, table };
    if let Some(Answer::Was(was)) = answer
        && matching.open[opened]
        && let Some(old) = matching.table.olds.iter().position(|old| text(&old.map) == text(was))
    {
        plan.pairs.push(matching.pair(old, opened));
    }
    for old in 0..matching.left.len() {
        let name = &matching.table.olds[old].map;
        let Some(new) = files.iter().position(|now| same_name(&now.map, name)) else { continue };
        if !files[new].free {
            plan.kept.push(name.clone());
            matching.left[old] = false;
        } else if matching.left[old] && matching.open[new] && (candidate.located || matching.table.answers[old][new] != Same::No) {
            plan.pairs.push(matching.pair(old, new));
        }
    }
    for (old, new) in matching.table.certain(&matching.open) {
        if matching.left[old] {
            plan.pairs.push(matching.pair(old, new));
        }
    }
    // The mapper knows the folder, and there is one difficulty left on each side.
    if candidate.said
        && let (Some(old), Some(new)) = (only(&matching.left), only(&matching.open))
        && matching.table.answers[old][new] != Same::No
        && matching.table.can_follow(old, new)
    {
        plan.pairs.push(matching.pair(old, new));
    }
    plan.unclear = matching.left.contains(&true);
    if candidate.whole {
        for (old, _) in matching.table.olds.iter().zip(&matching.left).filter(|(_, left)| **left) {
            let new = map.with_file_name(old.map.file_name().unwrap_or_default());
            if matches!(new.try_exists(), Ok(false)) && !has_work(roots, &new) {
                plan.waiting.push((old.map.clone(), new));
            }
        }
    }
    if asks && matching.open[opened] {
        let offer = matching.table.offer(opened, |old| plan.kept.iter().any(|kept| kept == old));
        if !offer.is_empty() {
            plan.question = Some(MovedQuestion { map: map.clone(), was: Was::Called(offer) });
        }
    }
}

/// The old names and the difficulties that have no partner yet.
struct Matching<'a> {
    table: Table,
    files: &'a [Now],
    left: Vec<bool>,
    open: Vec<bool>,
}

impl Matching<'_> {
    fn pair(&mut self, old: usize, new: usize) -> (PathBuf, PathBuf) {
        (self.left[old], self.open[new]) = (false, false);
        // Neither counts for the others any more.
        self.table.answers[old].fill(Same::No);
        self.table.answers.iter_mut().for_each(|answers| answers[new] = Same::No);
        (self.table.olds[old].map.clone(), self.files[new].map.clone())
    }
}

/// The one that is set, when it is the only one.
fn only(flags: &[bool]) -> Option<usize> {
    let mut set = (0..flags.len()).filter(|at| flags[*at]);
    set.next().filter(|_| set.next().is_none())
}
