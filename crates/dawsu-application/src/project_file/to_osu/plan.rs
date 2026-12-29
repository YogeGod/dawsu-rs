//! What an Export would do to each difficulty and sound. Nothing is written here.

use super::newer::{self, Both};
use super::{CANCELLED, Cancel, Choices, FileWrite, Plan, Request, Row, State, copy, is_difficulty, is_storyboard, sounds};
use crate::export::transaction::settle::{self, Clear};
use crate::project_file::links::{self, ExportedDifficulty};
use crate::{original_snapshot, output, pending, practice};
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::copy::own_changes::OwnChanges;
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// A mapset folder as it was listed once.
pub(super) struct Folder {
    root: PathBuf,
    pub(super) names: Vec<String>,
}

impl Folder {
    fn list(root: &Path) -> Result<Self, String> {
        Ok(Self { root: root.to_path_buf(), names: pending::listing(root, &Default::default())? })
    }

    pub(super) fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub(super) fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let path = self.path(name);
        std::fs::read(&path).map_err(|e| format!("Reading {}: {e}", dawsu_foundation::display_path(&path)))
    }

    /// The files here and those that only `other` has.
    fn names_with(&self, other: &Folder) -> Vec<String> {
        let here: HashSet<String> = self.names.iter().map(|name| name.to_lowercase()).collect();
        let mut names = self.names.clone();
        names.extend(other.names.iter().filter(|name| !here.contains(&name.to_lowercase())).cloned());
        names.sort();
        names
    }

    fn difficulties(&self) -> Result<Vec<Difficulty>, String> {
        let names = self.names.iter().filter(|name| is_difficulty(name));
        names
            .map(|name| {
                let bytes = self.read(name)?;
                let file = OsuFile::read(bytes.clone()).file;
                let label = output::difficulty_label(&file, Path::new(name));
                Ok(Difficulty { name: name.clone(), label, bytes, file })
            })
            .collect()
    }
}

struct Difficulty {
    name: String,
    /// The name the mapper gave it.
    label: String,
    bytes: Vec<u8>,
    file: OsuFile,
}

/// A chosen difficulty as osu! will have it.
pub(super) struct Written {
    pub(super) file: OsuFile,
    pub(super) whole: bool,
    /// As osu! has it now.
    pub(super) in_osu: Option<OsuFile>,
}

/// Each difficulty of the project with the one in osu!, and those only osu! has. osu! renames the
/// file when the title, artist or name changes, so what has no file of its name is looked up by the
/// name of the difficulty.
fn pair(project: Vec<Difficulty>, mut osu: Vec<Difficulty>) -> (Vec<(Difficulty, Option<Difficulty>)>, Vec<Difficulty>) {
    let mut pairs: Vec<_> = project
        .into_iter()
        .map(|ours| {
            let same = osu.iter().position(|theirs| theirs.name.to_lowercase() == ours.name.to_lowercase());
            (ours, same.map(|at| osu.remove(at)))
        })
        .collect();
    let mut seen = HashSet::new();
    let unpaired = pairs.iter().filter(|(_, theirs)| theirs.is_none()).map(|(ours, _)| &ours.label);
    let twice: HashSet<String> = unpaired.filter(|label| !seen.insert(*label)).cloned().collect();
    for (ours, theirs) in pairs.iter_mut().filter(|(ours, theirs)| theirs.is_none() && !twice.contains(&ours.label)) {
        let mut same = osu.iter().enumerate().filter(|(_, theirs)| theirs.label == ours.label).map(|(at, _)| at);
        if let (Some(at), None) = (same.next(), same.next()) {
            *theirs = Some(osu.remove(at));
        }
    }
    (pairs, osu)
}

pub(crate) fn plan(request: &Request<'_>, choices: &Choices, cancel: Cancel<'_>, progress: &mut dyn FnMut(usize, usize)) -> Result<Plan, String> {
    let Request { origin, roots, folder, .. } = *request;
    settle::look(roots.data, folder, Clear::All)?;
    let _lock = original_snapshot::lock(roots.data, folder)?;
    let last = links::read(roots.data, &origin.project_id)?.exported;
    let (last, elsewhere) = match last {
        Some(last) if practice::same_normalized_path(&last.folder, folder) => (Some(last), None),
        elsewhere => (None, elsewhere),
    };
    let known_folder = last.is_some();
    let last = last.unwrap_or_default();
    let (project, osu) = (Folder::list(request.project)?, Folder::list(folder)?);
    if !osu.names.iter().any(|name| is_difficulty(name)) {
        return Err("There is no difficulty in that folder. Choose the map's folder in osu!'s Songs folder.".into());
    }
    let imported: BTreeMap<String, &String> = origin.imported.iter().map(|(name, sha256)| (name.to_lowercase(), sha256)).collect();
    let is_imported = |name: &str, sha256: &str| imported.get(&name.to_lowercase()).is_some_and(|known| **known == sha256);
    // Any map can have a difficulty named Hard, or a sound that the project has, too.
    let ours: HashSet<String> = project.names.iter().filter(|name| is_difficulty(name)).map(|name| name.to_lowercase()).collect();
    let unknown_map = !known_folder && !osu.names.iter().any(|name| ours.contains(&name.to_lowercase()));

    let mut plan = Plan { unknown_map, agreed: choices.agreed.clone(), exported: last.clone(), ..Plan::default() };
    plan.exported.folder = folder.to_path_buf();
    let both = project.names_with(&osu);
    let theirs = osu.difficulties()?;
    plan.stays = theirs.iter().map(|theirs| (osu.path(&theirs.name), sha256_hex(&theirs.bytes))).collect();
    let (pairs, only_in_osu) = pair(project.difficulties()?, theirs);
    let (mut written, mut mixes, mut writes, total) = (Vec::new(), Vec::new(), Vec::new(), pairs.len());
    // What osu! has and this Export does not write.
    let mut others: Vec<(String, OsuFile)> = Vec::new();
    for (done, (ours, theirs)) in pairs.into_iter().enumerate() {
        if cancel() {
            return Err(CANCELLED.into());
        }
        let before = last.difficulties.get(&ours.name);
        let state = match &theirs {
            None => State::Missing,
            Some(theirs) if theirs.bytes == ours.bytes => State::Same,
            Some(theirs) => {
                let is = sha256_hex(&theirs.bytes);
                // After an Export only that one counts: the first version back in osu! is a change of the mapper.
                let untouched = before.map_or_else(|| is_imported(&ours.name, &is), |before| before.sha256 == is);
                // After an Export of only the hitsounds, osu! has objects that the project does not.
                if untouched && before.is_none_or(|before| before.whole) { State::Same } else { State::Changed }
            }
        };
        let mut row = Row::new(ours.name.clone(), ours.label, state);
        let choice = choices.difficulties.get(&ours.name).copied();
        row.chosen = choice.unwrap_or(state != State::Missing && !unknown_map);
        let path = osu.path(theirs.as_ref().map_or(&ours.name, |theirs| &theirs.name));
        let (bytes, in_osu) = theirs.map_or((None, None), |theirs| (Some(theirs.bytes), Some(theirs.file)));
        let copied = match (&bytes, &in_osu) {
            (Some(bytes), Some(file)) if state == State::Changed && (row.chosen || !unknown_map) => {
                // A record without the difficulty does not say that dawsu! never wrote it: it can have sat out.
                let record = if known_folder { Some(&last) } else { elsewhere.as_ref() };
                let there = record.map(|record| record.difficulties.get(&ours.name));
                let imported = imported
                    .get(&ours.name.to_lowercase())
                    .copied()
                    .filter(|imported| there.is_none_or(|there| there.is_some_and(|there| there.sha256 == **imported)));
                let changed = newer::changes(request, &Both { ours: &ours.bytes, theirs: file, last: before, imported }, &both, cancel);
                row.unsure = changed.is_none() && !OwnChanges::all_hitsounds(file, &both, cancel).is_empty();
                // What dawsu! wrote into another folder is known, too, while osu! has exactly that.
                let wrote = before.or_else(|| there.flatten().filter(|there| there.sha256 == sha256_hex(bytes)));
                let last = wrote.map(|wrote| wrote.timed.clone()).unwrap_or_default();
                let mut deleted = if changed.is_some() { copy::deleted(&last, file, &ours.file) } else { Default::default() };
                let mut own = changed.unwrap_or_default();
                if choices.replace.contains(&ours.name) {
                    row.replaced = !own.is_empty() || !deleted.is_empty();
                    (own, deleted) = Default::default();
                }
                // One that is off only has to know whether the Export would change it.
                (row.chosen || row.unsure)
                    .then(|| {
                        let (from, onto) = ((ours.name.as_str(), &ours.file), path.clone());
                        copy::hitsounds(&project, request.defaults, from, onto, bytes.clone(), (&last, &deleted), own, &both, mixes.clone(), cancel)
                    })
                    .transpose()
            }
            _ => Ok(None),
        };
        // Without a change, or with a problem, there is nothing to decide.
        row.unsure &= matches!(&copied, Ok(Some(copied)) if bytes.as_ref() != Some(&copied.file.to_bytes()));
        row.chosen &= !row.unsure || choice == Some(true);
        if row.chosen {
            match copied {
                Err(problem) => {
                    (row.chosen, row.problem) = (false, Some(problem));
                    others.extend(in_osu.map(|file| (row.name.clone(), file)));
                }
                Ok(copied) => {
                    let (whole, timed) = (copied.is_none(), copy::timed(&ours.file));
                    let (file, after, own) = match copied {
                        None => (ours.file, ours.bytes, OwnChanges::default()),
                        Some(copied) => {
                            (row.no_object, row.left_out) = (copied.no_object, copied.left_out);
                            (row.timed_in_osu, row.timed_deleted) = (copied.timed_in_osu, copied.timed_deleted);
                            row.kept = copied.kept;
                            mixes = copied.mixes;
                            let after = copied.file.bytes_to_write();
                            (copied.file, after, copied.own)
                        }
                    };
                    let sha256 = sha256_hex(&after);
                    plan.exported.versions.insert(sha256.clone(), (after.clone(), own));
                    plan.exported.difficulties.insert(ours.name.clone(), ExportedDifficulty { sha256, whole, timed });
                    if whole {
                        plan.whole.push((ours.name, path.clone()));
                    }
                    row.changes = bytes.as_ref() != Some(&after);
                    // osu! can have become the same as the project after the click.
                    row.replaced &= row.changes;
                    if row.changes {
                        writes.push(FileWrite { path, before: bytes, after });
                    }
                    written.push(Written { file, whole, in_osu });
                }
            }
        } else if let Some(file) = in_osu {
            others.push((row.name.clone(), file));
        }
        plan.difficulties.push(row);
        progress(done + 1, total);
    }
    for Difficulty { name, label, file, .. } in only_in_osu {
        plan.difficulties.push(Row::new(name, label.clone(), State::OnlyInOsu));
        others.push((label, file));
    }
    for name in osu.names.iter().filter(|name| is_storyboard(name)) {
        let bytes = osu.read(name)?;
        plan.stays.push((osu.path(name), sha256_hex(&bytes)));
        others.push((name.clone(), OsuFile::read(bytes).file));
    }

    let ours = |name: &str, sha256: &str| is_imported(name, sha256) || last.sounds.get(name).is_some_and(|known| known == sha256);
    sounds::plan(&mut plan, &project, &osu, &written, &others, &mixes, &ours)?;
    // The sounds are there before a difficulty plays them.
    plan.writes.append(&mut writes);
    plan.stays.retain(|(path, _)| !plan.writes.iter().any(|file| file.path == *path));
    if cancel() { Err(CANCELLED.into()) } else { Ok(plan) }
}
