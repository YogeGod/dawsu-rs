//! Finds the earlier work of a difficulty that osu! gave another file name. It only reads. Sure
//! means that the two difficulties have only each other: then the work is brought along. Anything
//! less is a question for the mapper.

use super::{Answer, MovedQuestion, Search, Was, former, text};
use crate::original_snapshot::snapshot_dir;
use crate::project::{HsCircleOwnership, Project, circles_by_time, parse};
use crate::project_file::{DataRoots, stores};
use dawsu_foundation::safe_write::{backups, newest_backup};
use dawsu_hitsounding::copy::own_changes::alike;
use dawsu_osu_format::OsuFile;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::SystemTime;

/// Fewer objects than this prove nothing.
const ENOUGH: usize = 10;
/// A folder with more difficulties than this is no mapset.
const MAX_FILES: usize = 64;
/// A larger file is no difficulty.
const MAX_BYTES: u64 = 32 * 1024 * 1024;
/// All difficulties of a folder together. What is over it is not read.
const MAX_TOTAL: u64 = 128 * 1024 * 1024;
/// How many old names a question offers.
const OFFERED: usize = 3;

/// Whether a difficulty is the one that was open under another name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::project_file) enum Same {
    No,
    Maybe,
    Sure,
}

/// `by_id`: the online ID can prove it. Anyone can write the ID of another map into a file, so in
/// another folder it cannot.
pub(in crate::project_file) fn same(old: &OsuFile, new: &OsuFile, by_id: bool) -> Same {
    // osu! writes 0 or -1 for a map that is not online.
    let id = |file: &OsuFile| file.value("Metadata", "BeatmapID").and_then(|id| id.trim().parse::<i64>().ok()).filter(|id| *id > 0);
    let mode = |file: &OsuFile| file.general("Mode").and_then(|mode| mode.trim().parse::<u8>().ok()).unwrap_or(0);
    let same_id = match (id(old), id(new)) {
        (Some(old), Some(new)) if old != new => return Same::No,
        (Some(_), Some(_)) => true,
        _ => false,
    };
    if mode(old) != mode(new) {
        return Same::No;
    }
    if old.original_bytes() == new.original_bytes() {
        return Same::Sure;
    }
    let (a, b) = (old.hit_objects().len(), new.hit_objects().len());
    let alike = alike(old, new);
    if a.min(b) >= ENOUGH && alike * 2 < a.min(b) {
        // One ID on two maps: a difficulty that was mapped anew, or a copy of another one.
        return if same_id { Same::Maybe } else { Same::No };
    }
    if same_id && by_id || alike >= ENOUGH && alike * 10 >= a.max(b) * 8 { Same::Sure } else { Same::Maybe }
}

/// Whether `now`, the file at `map`, is clearly another difficulty than the one that had this name
/// at `then`. The version kept last before `then` tells, else the original file.
pub(super) fn is_another(data: &Path, map: &Path, now: &OsuFile, then: SystemTime) -> bool {
    let is_older = |path: &PathBuf| std::fs::metadata(path).and_then(|meta| meta.modified()).is_ok_and(|written| written <= then);
    let kept = backups(map, &data.join("backups")).into_iter().rev().find(is_older);
    let original = || Some(snapshot_dir(data, map.parent()?).join(map.file_name()?));
    let version = kept.or_else(original).and_then(|path| std::fs::read(path).ok());
    version.is_some_and(|bytes| same(&OsuFile::read(bytes).file, now, true) == Same::No)
}

/// Whether nearly all circles that dawsu! made are in `new` at their times. A hitsound difficulty
/// that was saved once has no older version with objects. A map that is full of circles has them at
/// every time, so most of its circles have to be these.
fn has_circles(circles: &HsCircleOwnership, new: &OsuFile) -> bool {
    let now = circles_by_time(new);
    let recorded: Vec<i64> = circles.points().map(|circle| circle.time as i64).collect();
    let there = recorded.iter().filter(|time| now.range(**time - 1..=**time + 1).next().is_some()).count();
    circles.is_for(new) || there >= ENOUGH && there * 10 >= recorded.len().max(now.len()) * 8
}

/// A difficulty that is in the folder.
pub(super) struct Now {
    pub(super) map: PathBuf,
    /// `None`: it cannot be read, so it can be any of them.
    pub(super) file: Option<OsuFile>,
    /// dawsu! has no work for it.
    pub(super) free: bool,
}

/// A name that dawsu! has work for.
pub(super) struct Old {
    pub(super) map: PathBuf,
    /// What is known of the difficulty, the newest version first.
    pub(super) versions: Vec<OsuFile>,
    pub(super) circles: Option<HsCircleOwnership>,
    /// Whether the online ID can prove that it is another file ([`same`]).
    pub(super) by_id: bool,
    /// When its session was written.
    pub(super) written: SystemTime,
    /// It has a session. Without one, only an Export into it is known.
    pub(super) work: bool,
}

impl Old {
    /// `snapshot`: the folder with the original files of its mapset. `there`: the file at the old
    /// place is an older version of the same difficulty.
    pub(super) fn read(roots: &DataRoots<'_>, backups: &Path, map: PathBuf, snapshot: &Path, there: bool) -> Self {
        let session = session(roots, &map);
        let work = session.is_file();
        let original = map.file_name().map(|name| snapshot.join(name));
        let versions = [there.then(|| map.clone()), newest_backup(&map, backups), original];
        let versions = versions.into_iter().flatten().filter_map(|path| std::fs::read(path).ok()).map(|bytes| OsuFile::read(bytes).file);
        // Export kept the exact file that it wrote.
        let exported = if work { None } else { stores::exported_file(roots, &map) };
        let versions = exported.into_iter().chain(versions).collect();
        let settings = std::fs::read(&session).ok().and_then(|bytes| parse(&bytes).ok());
        let written = std::fs::metadata(&session).and_then(|meta| meta.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        Self { map, versions, circles: settings.and_then(|settings| settings.hs_circle_ownership), by_id: true, written, work }
    }

    /// Whether it is each of `news`.
    pub(super) fn answers<'a>(&self, news: impl Iterator<Item = &'a Now>) -> Vec<Same> {
        let news: Vec<Option<&OsuFile>> = news.map(|now| now.file.as_ref()).collect();
        let mut best = None;
        for version in &self.versions {
            let row = news.iter().map(|new| new.map_or(Same::Maybe, |new| same(version, new, self.by_id)));
            let row: Vec<Same> = match &best {
                None => row.collect(),
                Some(best) => row.zip(best).map(|(a, b): (Same, &Same)| a.max(*b)).collect(),
            };
            // An older version can be of another difficulty that had this name before.
            let sure = row.contains(&Same::Sure);
            best = Some(row);
            if sure {
                break;
            }
        }
        let mut best = best.unwrap_or_else(|| vec![Same::Maybe; news.len()]);
        for (answer, new) in best.iter_mut().zip(news) {
            if *answer == Same::Maybe && self.circles.as_ref().zip(new).is_some_and(|(circles, new)| has_circles(circles, new)) {
                *answer = Same::Sure;
            }
        }
        best
    }
}

/// Old names against the difficulties that are there now.
pub(super) struct Table {
    pub(super) olds: Vec<Old>,
    /// For each old name, the answer for each difficulty.
    pub(super) answers: Vec<Vec<Same>>,
    /// The difficulties that the original files have under the same name already, so none of the
    /// old names became theirs.
    stayed: Vec<Option<PathBuf>>,
}

impl Table {
    /// `originals`: the folders with the original files of the mapset.
    pub(super) fn new(olds: Vec<Old>, files: &[Now], originals: &[PathBuf]) -> Self {
        let answers = olds.iter().map(|old| old.answers(files.iter())).collect();
        let had_name = |now: &Now| {
            let original = |folder: &PathBuf| Some(OsuFile::read(std::fs::read(folder.join(now.map.file_name()?)).ok()?).file);
            now.file.as_ref().is_some_and(|file| originals.iter().filter_map(original).any(|original| same(&original, file, true) != Same::No))
        };
        let stayed = files.iter().map(|now| (!olds.is_empty() && had_name(now)).then(|| now.map.clone())).collect();
        Self { olds, answers, stayed }
    }

    /// Whether `new` can have got its name after `old` lost it. Two difficulties with the same objects
    /// can be there from the start.
    pub(super) fn can_follow(&self, old: usize, new: usize) -> bool {
        self.stayed[new].as_ref().is_none_or(|map| same_name(&self.olds[old].map, map))
    }

    pub(super) fn is_sure(&self, old: usize, new: usize) -> bool {
        self.answers[old][new] == Same::Sure && self.can_follow(old, new)
    }

    /// The old names and difficulties that have only each other. `open`: the difficulties that work
    /// can go to. One that has work of its own still counts against a match.
    pub(super) fn certain(&self, open: &[bool]) -> Vec<(usize, usize)> {
        let sure = |old: usize, new: usize| self.answers[old][new] == Same::Sure;
        let only = |old: usize| {
            let mut news = (0..open.len()).filter(|new| sure(old, *new));
            news.next().filter(|_| news.next().is_none())
        };
        let olds = 0..self.olds.len();
        olds.clone()
            .filter_map(|old| Some((old, only(old)?)))
            .filter(|(old, new)| open[*new] && self.can_follow(*old, *new) && olds.clone().filter(|old| sure(*old, *new)).count() == 1)
            .collect()
    }

    /// The old names that the difficulty `new` could have had, the best one first. `taken`: they
    /// go to another difficulty.
    pub(super) fn offer(&self, new: usize, taken: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
        let mut offered: Vec<(Same, &Old)> = Vec::new();
        for (at, (old, answers)) in self.olds.iter().zip(&self.answers).enumerate() {
            let is_another = answers[new] == Same::Maybe && (0..answers.len()).any(|new| self.is_sure(at, new));
            if old.work && answers[new] != Same::No && !is_another && !taken(&old.map) {
                offered.push((answers[new], old));
            }
        }
        offered.sort_by_key(|(answer, old)| std::cmp::Reverse((*answer, old.written)));
        offered.into_iter().take(OFFERED).map(|(_, old)| old.map.clone()).collect()
    }
}

/// What to bring along, or what to ask first.
#[derive(Default)]
pub(super) struct Plan {
    /// The folder the mapset was in before.
    pub(super) folder: Option<Former>,
    /// Each old name and the difficulty it is now.
    pub(super) pairs: Vec<(PathBuf, PathBuf)>,
    /// Old names from the former folder that none of the difficulties is for sure. They wait in the
    /// new folder under the same file name.
    pub(super) waiting: Vec<(PathBuf, PathBuf)>,
    /// Some old name of the former folder is none of the difficulties for sure.
    pub(super) unclear: bool,
    /// The old names whose work stays, because the difficulty has work here already.
    pub(super) kept: Vec<PathBuf>,
    pub(super) question: Option<MovedQuestion>,
}

pub(super) struct Former {
    pub(super) folder: PathBuf,
    /// No difficulty is left there, so what belongs to the whole mapset comes along, too.
    pub(super) whole: bool,
}

/// The names of the difficulties in a folder.
pub(super) fn difficulties(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok).map(|entry| entry.path());
    let mut names: Vec<String> =
        entries.filter(|path| is_difficulty(path) && path.is_file()).filter_map(|path| Some(path.file_name()?.to_str()?.to_owned())).collect();
    names.sort();
    names
}

pub(super) fn is_difficulty(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))
}

pub(super) fn same_name(a: &Path, b: &Path) -> bool {
    a.file_name().zip(b.file_name()).is_some_and(|(a, b)| text(Path::new(a)) == text(Path::new(b)))
}

fn session(roots: &DataRoots<'_>, map: &Path) -> PathBuf {
    Project::files(roots.projects, map).swap_remove(0)
}

pub(super) fn has_work(roots: &DataRoots<'_>, map: &Path) -> bool {
    session(roots, map).is_file()
}

/// Whether Export remembers what it wrote into `map`.
pub(super) fn has_export(roots: &DataRoots<'_>, map: &Path) -> bool {
    stores::export_of(roots, map).is_some_and(|record| record.is_file())
}

/// The maps that the session files name.
pub(super) fn maps_with_work(projects: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(projects).into_iter().flatten().filter_map(Result::ok).map(|entry| entry.path());
    // The folder also has records of whole mapsets and backups.
    let is_session = |path: &PathBuf| {
        path.extension().is_some_and(|e| e == "json")
            && path.file_stem().and_then(|stem| stem.to_str()).is_some_and(|stem| stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    files.filter(is_session).filter_map(|file| Project::map_of(&file)).collect()
}

/// Only the difficulty that opens has to be readable.
fn read(search: &Search, roots: &DataRoots<'_>, folder: &Path, names: &[String], opened: Option<&Path>) -> Result<Vec<Now>, String> {
    let (mut files, mut total) = (Vec::new(), 0);
    for name in names {
        if search.cancel.load(Ordering::Relaxed) {
            return Err("Open cancelled".into());
        }
        let map = folder.join(name);
        let opens = opened.is_some_and(|opened| text(opened) == text(&map));
        let size = std::fs::metadata(&map).map_or(0, |meta| meta.len());
        if size > MAX_BYTES {
            continue;
        }
        total += size;
        let file = match (opens || total <= MAX_TOTAL).then(|| std::fs::read(&map)) {
            Some(Ok(bytes)) => Some(OsuFile::read(bytes).file),
            Some(Err(e)) if opens => return Err(format!("Reading {name}: {e}")),
            _ => None,
        };
        files.push(Now { free: !has_work(roots, &map), file, map });
    }
    Ok(files)
}

/// The names that were in `folder` and are not there now, out of `known` maps and the original
/// files that Revert keeps.
fn gone(roots: &DataRoots<'_>, folder: &Path, names: &[String], known: &[PathBuf]) -> Vec<PathBuf> {
    let here = known.iter().filter(|map| map.parent().is_some_and(|parent| text(parent) == text(folder))).filter_map(|map| map.file_name());
    let mut maps: BTreeMap<String, PathBuf> = here.map(|name| folder.join(name)).map(|map| (text(&map), map)).collect();
    for name in difficulties(&stores::snapshot(roots, folder)) {
        let map = folder.join(name);
        maps.entry(text(&map)).or_insert(map);
    }
    for name in names {
        maps.remove(&text(&folder.join(name)));
    }
    maps.into_values().collect()
}

/// The gone names against the difficulties of the folder, and which of these work can go to.
/// `all_gone` has the names without work, too.
fn in_folder(search: &Search, roots: &DataRoots<'_>, folder: &Path, gone: Vec<PathBuf>, all_gone: &[PathBuf], files: &[Now]) -> (Table, Vec<bool>) {
    let snapshot = stores::snapshot(roots, folder);
    let old = |map: &PathBuf| Old::read(roots, &search.backups, map.clone(), &snapshot, false);
    let mut olds: Vec<Old> = gone.iter().map(old).collect();
    let mut open: Vec<bool> = files.iter().map(|now| now.free).collect();
    // [Hard] became [Insane] and [Normal] became [Hard]: the work under [Hard] is of [Insane]. One
    // that was only mapped anew keeps its work, also beside a copy of its old version.
    let took_the_name = |now: &Now| {
        let has_enough = |gone: &Old| gone.versions.iter().any(|version| version.hit_objects().len() >= ENOUGH);
        all_gone.iter().map(old).any(|gone| has_enough(&gone) && gone.answers(std::iter::once(now)) != [Same::No])
    };
    for (now, open) in files.iter().zip(&mut open).filter(|(now, _)| !now.free) {
        let old = old(&now.map);
        if !old.versions.is_empty() && old.answers(std::iter::once(now)) == [Same::No] && took_the_name(now) {
            *open = true;
            olds.push(old);
        }
    }
    (Table::new(olds, files, &[snapshot]), open)
}

pub(super) fn plan(search: &Search, roots: &DataRoots<'_>, map: &Path, answer: Option<&Answer>) -> Result<Plan, String> {
    let folder = map.parent().ok_or("Missing mapset folder")?;
    let names = difficulties(folder);
    let is_new = !has_work(roots, map);
    let known = search.recent.iter().cloned().chain(if is_new { maps_with_work(roots.projects) } else { Vec::new() });
    let known: Vec<PathBuf> = known.filter(|map| is_difficulty(map) && map.is_absolute()).collect();
    let all_gone = gone(roots, folder, &names, &known);
    let former = former::folders(search, roots, map, &names, &known, is_new, answer);
    if names.len() > MAX_FILES || all_gone.is_empty() && former.is_empty() {
        return Ok(Plan::default());
    }

    let files = read(search, roots, folder, &names, Some(map))?;
    let Some(opened) = files.iter().position(|now| text(&now.map) == text(map)) else { return Ok(Plan::default()) };
    let mut gone = all_gone.clone();
    gone.retain(|map| has_work(roots, map) || has_export(roots, map));
    let (table, open) = in_folder(search, roots, folder, gone, &all_gone, &files);
    let mut plan = Plan::default();
    let pairs = table.certain(&open).into_iter().map(|(old, new)| (table.olds[old].map.clone(), files[new].map.clone()));
    plan.pairs = pairs.collect();
    if let Some(Answer::Was(old)) = answer
        && is_new
        && table.olds.iter().any(|known| text(&known.map) == text(old))
    {
        plan.pairs.retain(|(from, to)| text(from) != text(old) && text(to) != text(map));
        plan.pairs.push((old.clone(), files[opened].map.clone()));
    }
    let asks = is_new && search.may_ask && !matches!(answer, Some(Answer::New | Answer::Was(_)));
    if asks && !plan.pairs.iter().any(|(_, to)| text(to) == text(map)) {
        let offer = table.offer(opened, |old| plan.pairs.iter().any(|(from, _)| from == old) || old.is_file());
        if !offer.is_empty() {
            plan.question = Some(MovedQuestion { map: map.to_path_buf(), was: Was::Called(offer) });
            return Ok(plan);
        }
    }
    former::add(search, roots, &mut plan, &former, &files, opened, asks, answer);
    Ok(plan)
}

/// The difficulty that `old`, which was open and is gone, is now.
pub(super) fn new_name(search: &Search, roots: &DataRoots<'_>, old: &Path) -> Result<Option<PathBuf>, String> {
    if old.is_file() {
        return Ok(Some(old.to_path_buf()));
    }
    let folder = old.parent().ok_or("Missing mapset folder")?;
    let names = difficulties(folder);
    let mut all_gone = gone(roots, folder, &names, &search.recent);
    all_gone.retain(|map| text(map) != text(old));
    all_gone.insert(0, old.to_path_buf());
    if names.len() > MAX_FILES {
        return Ok(None);
    }
    let files = read(search, roots, folder, &names, None)?;
    let mut gone = all_gone.clone();
    gone.retain(|map| map == old || has_work(roots, map));
    let (table, open) = in_folder(search, roots, folder, gone, &all_gone, &files);
    let sure = table.certain(&open).into_iter().find(|(old, _)| *old == 0).map(|(_, new)| new);
    // The only one it can be is opened, and the open asks whether it is.
    let mut possible = (0..files.len()).filter(|new| files[*new].free && table.answers[0][*new] != Same::No);
    let possible = possible.next().filter(|_| possible.next().is_none());
    Ok(sure.or(possible).map(|new| files[new].map.clone()))
}
