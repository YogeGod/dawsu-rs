//! A map that osu! renamed or that was moved keeps what dawsu! knows about it. Everything in the
//! data folder is named after the path of a map or its folder, so on each open, before the map
//! loads, [`find`] and [`former`] look for work under an earlier name and [`bring`] gives it the
//! new one. Records move, and never go over something that is there. The map folder is only read.

mod bring;
pub(in crate::project_file) mod find;
mod former;

#[cfg(test)]
pub(in crate::project_file) use bring::STOP_AFTER;

use crate::export::transaction::settle::{self, Look};
use crate::open_project::{OpenFailed, Roots};
use crate::original_snapshot::snapshot_dir;
use crate::preferences::recent_key as text;
use crate::project::Project;
use crate::project_file::stores;
use dawsu_foundation::display_path;
use dawsu_foundation::path::difficulty_range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What the open worker needs for the search.
#[derive(Clone, Debug, Default)]
pub(crate) struct Search {
    /// `None`: no search.
    pub(crate) roots: Option<Roots>,
    /// Where Save keeps the older versions.
    pub(crate) backups: PathBuf,
    pub(crate) recent: Vec<PathBuf>,
    /// The mapper found this old folder at its new place with Locate.
    pub(crate) located: Option<(PathBuf, PathBuf)>,
    pub(crate) may_ask: bool,
    pub(crate) cancel: Arc<AtomicBool>,
}

/// Asked before a map opens that could have been another one before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedQuestion {
    /// The map to open.
    pub(crate) map: PathBuf,
    pub(crate) was: Was,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Was {
    /// One of these difficulties, the likeliest first.
    Called(Vec<PathBuf>),
    /// In this folder, with its whole mapset.
    In(PathBuf),
}

/// The mapper's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    New,
    Was(PathBuf),
    Folder(PathBuf),
}

/// A message about where the work of a map is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// It stays until the mapper closes it.
    pub stays: bool,
}

/// What came along for the map that opens.
#[derive(Clone, Debug, Default)]
pub(crate) struct Moved {
    /// Each difficulty whose work moved: the old name and the new one.
    pub(crate) maps: Vec<(PathBuf, PathBuf)>,
    /// The rows of Recent that name another place now.
    pub(crate) recent: Vec<(PathBuf, PathBuf)>,
    pub(crate) notices: Vec<Notice>,
    /// What to say about a cut-off write that was sorted out first.
    pub(crate) marker: Option<String>,
    /// The mapper said that the map is a new one.
    pub(crate) starts_new: bool,
}

/// The name of a difficulty as its file has it: the part in brackets.
pub fn difficulty_name(map: &Path) -> String {
    let stem = map.file_stem().unwrap_or_default().to_string_lossy();
    if let Some(name) = difficulty_range(&stem).filter(|name| name.end + 1 == stem.len() && stem[..name.start - 1].ends_with(' ')) {
        return stem[name].to_owned();
    }
    match stem.rsplit_once(" [") {
        Some((_, name)) => name.strip_suffix(']').unwrap_or(name).to_owned(),
        None => stem.into_owned(),
    }
}

pub(crate) fn is_same_path(a: &Path, b: &Path) -> bool {
    text(a) == text(b)
}

/// The difficulties of `folder` that are gone while dawsu! still has work for them. Until one opens
/// under its new name, that work needs its sounds. The session of an older dawsu! does not say which
/// map it is for, so it is looked for under the names of the original files.
pub(crate) fn gone_difficulties(projects: &Path, data: &Path, folder: &Path) -> Vec<PathBuf> {
    let mut maps = find::maps_with_work(projects);
    maps.retain(|map| map.parent().is_some_and(|parent| is_same_path(parent, folder)));
    for name in find::difficulties(&snapshot_dir(data, folder)) {
        let map = folder.join(name);
        if !maps.iter().any(|known| is_same_path(known, &map)) && Project::files(projects, &map)[0].is_file() {
            maps.push(map);
        }
    }
    maps.retain(|map| matches!(map.try_exists(), Ok(false)));
    maps
}

/// Whether another difficulty got the name `map` since `then`: [Hard] became [Insane], and [Normal]
/// became [Hard]. False when nothing proves it.
pub(crate) fn is_another_since(data: &Path, map: &Path, now: &dawsu_osu_format::OsuFile, then: std::time::SystemTime) -> bool {
    find::is_another(data, map, now, then)
}

/// Whether another dawsu! window has the mapset in `folder` open.
pub(crate) fn is_open_elsewhere(data: &Path, folder: &Path) -> bool {
    stores::open_marks(data, folder).iter().any(|marks| crate::pending::is_open_elsewhere(marks))
}

/// Whether the disk of `path` is connected.
fn disk_is_there(path: &Path) -> bool {
    path.ancestors().last().is_some_and(Path::exists)
}

impl Search {
    /// Brings the earlier work of `map` and of its mapset along, or asks. An error ends the open:
    /// opened as a new map, it would get new work beside the old.
    pub(crate) fn run(&self, map: &Path, answer: Option<&Answer>) -> Result<Moved, OpenFailed> {
        let Some(roots) = self.roots.as_ref().map(Roots::as_ref) else { return Ok(Moved::default()) };
        // A map that is not there is the load's to tell.
        let Ok(map) = map.canonicalize() else { return Ok(Moved::default()) };
        let folder = map.parent().ok_or("Missing mapset folder")?;
        let failed = |error: String| {
            let reason = error.trim_end_matches('.');
            format!("dawsu! found earlier work for this map but could not bring it along: {reason}. Nothing is lost. Try again.")
        };
        let plan = find::plan(self, &roots, &map, answer);
        if self.cancel.load(Ordering::Relaxed) {
            return Err("Open cancelled".into());
        }
        let plan = plan.map_err(failed)?;
        if let Some(question) = plan.question {
            return Err(OpenFailed::AskMoved(question));
        }
        if plan.folder.is_none() && plan.pairs.is_empty() {
            return Ok(Moved { starts_new: answer == Some(&Answer::New), ..Moved::default() });
        }
        let marker = match settle::look(roots.data, folder, settle::Clear::OnOpen) {
            Ok(Look::Cleared(text)) => text,
            _ => None,
        };
        let brought = bring::bring(&roots, self, &plan, &map).map_err(failed)?;
        let recent = self.recent_rows(&plan, folder, &brought.maps);
        let notices = notices(&plan, &brought, &map, find::has_work(&roots, &map));
        Ok(Moved { maps: brought.maps, recent, notices, marker, starts_new: answer == Some(&Answer::New) })
    }

    /// The difficulty that `old`, which was open, is now.
    pub(crate) fn new_name(&self, old: &Path) -> Result<PathBuf, String> {
        let new = match self.roots.as_ref().map(Roots::as_ref) {
            Some(roots) => find::new_name(self, &roots, old)?,
            None => None,
        };
        new.ok_or_else(|| format!("[{}] is not in its folder any more. Open another difficulty to go on.", difficulty_name(old)))
    }

    /// The rows of the maps that moved, also of those dawsu! had no work for.
    fn recent_rows(&self, plan: &find::Plan, folder: &Path, maps: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, PathBuf)> {
        let new_place = |row: &PathBuf| {
            if let Some((_, new)) = maps.iter().find(|(old, _)| is_same_path(old, row)) {
                return Some(new.clone());
            }
            let old = [plan.folder.as_ref().map(|old| &old.folder), self.located.as_ref().map(|(old, _)| old)];
            let was_there = plan.folder.is_some() && old.into_iter().flatten().any(|old| row.parent().is_some_and(|parent| is_same_path(parent, old)));
            was_there.then(|| folder.join(row.file_name().unwrap_or_default())).filter(|new| find::is_difficulty(new) && new.is_file())
        };
        self.recent.iter().filter_map(|row| Some((row.clone(), new_place(row)?))).collect()
    }
}

/// `has_work`: the opened map has work now, not only what Export remembers of it.
fn notices(plan: &find::Plan, brought: &bring::Brought, map: &Path, has_work: bool) -> Vec<Notice> {
    let mut notices = Vec::new();
    let kept: Vec<String> = plan.kept.iter().chain(&brought.kept).map(|old| format!("[{}]", difficulty_name(old))).collect();
    if plan.folder.is_some() {
        if !brought.maps.is_empty() && kept.is_empty() {
            let is_all = !plan.unclear && !brought.mapset_stayed;
            let all = if is_all { " All difficulties have their lanes, hits and keysounds again." } else { "" };
            notices.push(Notice { title: "Found this map's earlier work".into(), body: format!("Its folder was moved or renamed.{all}"), stays: false });
        }
    } else if let Some((old, _)) = brought.maps.iter().find(|(_, new)| has_work && is_same_path(new, map)) {
        notices.push(Notice {
            title: "Found this difficulty's earlier work".into(),
            body: format!("It was called [{}] before. Your lanes, hits and keysounds are here again.", difficulty_name(old)),
            stays: false,
        });
    }
    if !kept.is_empty() {
        let place = if plan.folder.is_some() { "for the old folder" } else { "under its old name" };
        notices.push(Notice {
            title: "Some difficulties already have work here".into(),
            body: format!("dawsu! did not replace it. The work for {} is still kept {place}.", kept.join(", ")),
            stays: true,
        });
    }
    notices
}

impl MovedQuestion {
    pub fn title(&self) -> &'static str {
        match self.was {
            Was::Called(_) => "Was this difficulty renamed?",
            Was::In(_) => "Did you move this map here?",
        }
    }

    pub fn text(&self) -> String {
        match &self.was {
            Was::Called(_) => format!(
                "dawsu! still has lanes and hits of a difficulty that is not in this folder any more. Is [{}] the same one?",
                difficulty_name(&self.map)
            ),
            Was::In(folder) => format!("dawsu! has lanes and hits for this map from {}. That folder is gone.", display_path(folder)),
        }
    }

    /// What the mapper can say yes to, the likeliest first.
    pub fn answers(&self) -> Vec<String> {
        match &self.was {
            Was::Called(names) => names.iter().map(|old| format!("Yes, it was [{}]", difficulty_name(old))).collect(),
            Was::In(_) => vec!["Yes, bring them here".into()],
        }
    }

    pub(crate) fn yes(&self, at: usize) -> Option<Answer> {
        match &self.was {
            Was::Called(names) => names.get(at).cloned().map(Answer::Was),
            Was::In(folder) => (at == 0).then(|| Answer::Folder(folder.clone())),
        }
    }
}
