//! Looks at the marker that a cut-off write left behind. When everything or nothing was written, the
//! marker is cleared. Anything else is a question for the mapper, [`CutOff`]. Nothing here changes a
//! map folder. Only workers call it: it reads the files and waits for held ones.

use super::marker::{Kind, Marker, Now, Step};
use super::*;
use crate::original_snapshot::{folder_name, interrupted, recovery_set::update_records};
use crate::pending::{Pending, ownership::try_exclusive};

/// Which markers a look may clear.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Clear {
    /// A map opens. A marker with a receipt beside it is not cleared: the same Save finishes it.
    OnOpen,
    /// As `OnOpen`, with a recovery copy. That can be this very Save, so nothing is asked either.
    Restoring,
    /// A Save that leaves the difficulty's bytes as they are, which can be that same Save.
    SameMap,
    /// After a refusal: as `SameMap`, but a receipt that did not fit holds nothing back.
    Refused,
    All,
}

pub(crate) enum Look {
    Nothing,
    /// With what to tell the mapper, if anything.
    Cleared(Option<String>),
    Ask(Box<CutOff>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutOffKind {
    /// Some files are new and others still old.
    Half,
    /// Only a sound was replaced. The saved hits still need the old one.
    OnlySounds,
    /// A file changed after the write stopped.
    Changed,
    Unreadable,
}

/// The question about a write that was cut off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CutOff {
    pub kind: CutOffKind,
    /// The name of the map's folder.
    pub name: String,
    pub new: Vec<String>,
    pub old: Vec<String>,
    pub changed: Vec<String>,
    /// Where the older copies are.
    pub copies: Option<PathBuf>,
    pub(crate) folder: PathBuf,
    /// The SHA-256 of the marker this is about.
    pub(super) marker: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    /// No difficulty and no replaced sound was written.
    Unstarted,
    Finished,
    Ask(CutOffKind),
}

/// A marker with the state of its files. The mapsets it names are locked as long as this lives, so
/// no write is running in them.
pub(super) struct Found {
    pub(super) folder: PathBuf,
    pub(super) sha256: String,
    states: Vec<Now>,
    bytes: Vec<u8>,
    marker: Marker,
    keys: BTreeSet<String>,
    _locks: Vec<fs::File>,
}

fn key(data: &Path, folder: &Path) -> String {
    original_snapshot::snapshot_dir(data, folder).file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn lock_path(data: &Path, key: &str) -> PathBuf {
    data.join("mapset-locks").join(key)
}

fn marker_path(data: &Path, key: &str) -> PathBuf {
    lock_path(data, key).with_extension("journal")
}

/// Whether a write to the canonical `folder` is running or was cut off, or that cannot be told.
pub(crate) fn is_unsettled(data: &Path, folder: &Path) -> bool {
    marker_path(data, &key(data, folder)).try_exists().unwrap_or(true)
}

fn is_in(folder: &Path, step: &Step) -> bool {
    step.path.parent().and_then(|parent| parent.canonicalize().ok()).is_some_and(|parent| parent == folder)
}

impl Found {
    /// `None` without a marker, and while a write runs in one of its mapsets.
    pub(super) fn open(data: &Path, folder: &Path) -> Result<Option<Self>, String> {
        let folder = folder.canonicalize().map_err(err)?;
        let own = key(data, &folder);
        if !marker_path(data, &own).try_exists().map_err(err)? {
            return Ok(None);
        }
        let held = |error: String| format!("{} {error}", interrupted(&folder));
        let Ok(lock) = try_exclusive(&lock_path(data, &own)) else { return Ok(None) };
        let Some(bytes) = optional(&marker_path(data, &own)).map_err(held)? else { return Ok(None) };
        let marker = Marker::read(&bytes);
        let (mut keys, mut locks) = (BTreeSet::from([own]), vec![lock]);
        for key in marker.mapsets() {
            if keys.contains(&key) {
                continue;
            }
            let Ok(lock) = try_exclusive(&lock_path(data, &key)) else { return Ok(None) };
            locks.push(lock);
            keys.insert(key);
        }
        let states = marker.steps.iter().map(Step::now).collect::<Result<_, _>>().map_err(held)?;
        Ok(Some(Self { sha256: sha256_hex(&bytes), folder, states, bytes, marker, keys, _locks: locks }))
    }

    pub(super) fn kind(&self) -> Kind {
        self.marker.kind
    }

    pub(super) fn copies(&self) -> Option<&Path> {
        self.marker.copies.as_deref()
    }

    pub(super) fn steps(&self) -> impl Iterator<Item = (&Step, Now)> {
        self.marker.steps.iter().zip(self.states.iter().copied())
    }

    pub(super) fn read_again(&mut self) -> Result<(), String> {
        self.states = self.marker.steps.iter().map(Step::now).collect::<Result<_, _>>()?;
        Ok(())
    }

    pub(super) fn verdict(&self) -> Result<Verdict, String> {
        let any = |now: Now| self.states.contains(&now);
        match self.marker.kind {
            Kind::Unreadable => return Ok(Verdict::Ask(CutOffKind::Unreadable)),
            Kind::Lists => return Ok(Verdict::Finished),
            _ if any(Now::Changed) => return Ok(Verdict::Ask(CutOffKind::Changed)),
            _ if !any(Now::New) => return Ok(Verdict::Unstarted),
            Kind::Revert => return Ok(if any(Now::Old) { Verdict::Ask(CutOffKind::Half) } else { Verdict::Finished }),
            Kind::Write => {}
        }
        let is_new = |which: &dyn Fn(&Step) -> bool| self.steps().any(|(step, now)| now == Now::New && which(step));
        let complete = if any(Now::Old) { Verdict::Ask(CutOffKind::Half) } else { Verdict::Finished };
        if is_new(&Step::is_map) {
            return Ok(complete);
        }
        // The sounds come before the difficulties. New ones hurt nobody, a replaced one can.
        let has_maps = self.marker.unchanged_map || self.marker.steps.iter().any(Step::is_map);
        let waits = if self.marker.same_map() { any(Now::Old) || self.marker.session_waits()? } else { has_maps };
        if !is_new(&|step| step.before.is_some()) {
            return Ok(if waits || any(Now::Old) { Verdict::Unstarted } else { complete });
        }
        Ok(if waits { Verdict::Ask(CutOffKind::OnlySounds) } else { complete })
    }

    /// What the mapper reads after a marker went by itself.
    fn text(&self, verdict: Verdict) -> Option<String> {
        if self.marker.kind == Kind::Lists {
            return None;
        }
        if verdict == Verdict::Unstarted {
            let again = if self.marker.kind == Kind::Revert { "Try again." } else { "Save or export again." };
            return Some(format!("The last write to this map was cut off before it changed a difficulty. {again}"));
        }
        let mut text = "The last write to this map was cut off at the very end. All files are complete.".to_owned();
        // The record of an Export into that difficulty.
        let is_export = |step: &Step| step.path.extension().is_some_and(|e| e == "last");
        if self.marker.records.iter().any(|step| is_export(step) && matches!(step.now(), Ok(Now::Old))) {
            text.push_str(" The next Export can list its hits as your changes.");
        }
        Some(text)
    }

    /// The names of the files in this state, for the mapper.
    pub(super) fn names(&self, state: Now) -> Vec<String> {
        let mut names = Vec::new();
        for (step, _) in self.steps().filter(|(_, now)| *now == state) {
            // A new sound stays whatever the answer is.
            if state == Now::New && self.marker.kind == Kind::Write && !step.is_map() && step.before.is_none() {
                continue;
            }
            let own = self.marker.kind == Kind::Revert && !is_in(&self.folder, step);
            let name = if own { "dawsu!'s own records".to_owned() } else { step.name() };
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    fn question(&self, kind: CutOffKind) -> CutOff {
        CutOff {
            kind,
            name: folder_name(&self.folder),
            new: self.names(Now::New),
            old: self.names(Now::Old),
            changed: self.names(Now::Changed),
            copies: self.marker.copies.clone(),
            folder: self.folder.clone(),
            marker: self.sha256.clone(),
        }
    }

    /// Makes dawsu!'s lists fit the files, then takes the marker away. `kept`: the older copies stay.
    pub(super) fn clear(&self, data: &Path, kept: bool) -> Result<(), String> {
        if self.marker.kind != Kind::Revert || kept {
            let mut folders = vec![self.folder.clone()];
            for step in &self.marker.steps {
                if let Some(folder) = step.path.parent().and_then(|parent| parent.canonicalize().ok())
                    && !folders.contains(&folder)
                    && self.keys.contains(&key(data, &folder))
                {
                    folders.push(folder);
                }
            }
            folders.iter().try_for_each(|folder| self.fix_lists(data, folder))?;
        }
        for key in &self.keys {
            let marker = marker_path(data, key);
            if optional(&marker)?.as_ref() == Some(&self.bytes) {
                // Never a receipt without its marker: the next marker would seem to wait for a Save.
                safe_write::remove_waiting(&marker.with_extension("retry")).map_err(err)?;
                safe_write::remove_waiting(&marker).map_err(err)?;
            }
        }
        if self.marker.kind == Kind::Write && !kept {
            self.remove_copies(data);
        }
        Ok(())
    }

    /// dawsu!'s lists name each sound with what it holds. One that is gone, or that somebody else
    /// changed, is not dawsu!'s any more, and neither is a file that the lists did not name as it was
    /// before the write: that is the mapper's own. A new difficulty is written down for Revert.
    fn fix_lists(&self, data: &Path, folder: &Path) -> Result<(), String> {
        let sounds: BTreeMap<_, _> =
            self.steps().filter(|(step, _)| !step.is_map() && is_in(folder, step)).map(|(step, now)| (step.name().to_ascii_lowercase(), (step, now))).collect();
        // The list as it was: a write names its sounds there before it writes them.
        let list = pending::ledger_path(data, folder);
        let list = self.marker.records.iter().find(|record| record.path == list).and_then(|record| record.copy.as_deref());
        let earlier = list.map(optional).transpose()?.flatten().and_then(|bytes| pending::Ledger::decode(&bytes).ok()).unwrap_or_default();
        let was_listed = |name: &str, hash: &str| earlier.iter().any(|entry| entry.name.eq_ignore_ascii_case(name) && entry.sha256 == hash);
        // What a list has to say about this sound. `None` takes it off.
        let holds = |name: &str, listed: &str| -> Option<String> {
            if matches!(folder.join(name).try_exists(), Ok(false)) {
                return None;
            }
            let Some((step, now)) = sounds.get(&name.to_ascii_lowercase()) else { return Some(listed.to_owned()) };
            let (before, after) = (step.before.as_deref(), step.after.as_deref());
            match now {
                Now::Old => before.filter(|before| listed == *before || Some(listed) == after && was_listed(name, before)),
                Now::New => after.filter(|after| listed == *after || Some(listed) == before),
                Now::Changed => None,
            }
            .map(str::to_owned)
        };
        let ledger = Pending::for_mapset(data, folder).ledger().ok_or("The list of dawsu!'s own sounds has no place.")?;
        // A damaged list is an error, and not a new empty one.
        ledger.strict_entries()?;
        ledger.update(|entries| entries.retain_mut(|entry| holds(&entry.name, &entry.sha256).map(|hash| entry.sha256 = hash).is_some()))?;
        let mut manifest = strict(data, folder)?;
        let before = manifest.owned_samples.clone();
        manifest.owned_samples.retain(|name, listed| holds(name, listed).map(|hash| *listed = hash).is_some());
        if manifest.owned_samples != before {
            export_manifest::save_manifest(data, folder, &manifest)?;
        }
        if self.marker.kind == Kind::Write {
            for (step, _) in self.steps().filter(|(step, now)| *now == Now::New && step.is_map() && is_in(folder, step)) {
                let after = step.after.clone().ok_or("The interrupted write has no difficulty to record.")?;
                original_snapshot::created::Write { before: step.before.clone(), after }.record(data, &step.path)?;
            }
        }
        update_records(data, folder)
    }

    /// The folder stays when it also holds something else.
    fn remove_copies(&self, data: &Path) {
        let locks = data.join("mapset-locks");
        let is_ours = |dir: &Path| dir.parent() == Some(locks.as_path()) && dir.file_name().is_some_and(|name| name.to_string_lossy().starts_with("write-"));
        let Some(dir) = self.copies().filter(|dir| is_ours(dir)) else { return };
        for copy in self.marker.all().filter_map(|step| step.copy.as_ref()).filter(|copy| copy.parent() == Some(dir)) {
            let _ = fs::remove_file(copy);
        }
        let _ = fs::remove_dir(dir);
    }
}

/// Clears the marker of `folder` where that is certain, and else says what to ask.
pub(crate) fn look(data: &Path, folder: &Path, clear: Clear) -> Result<Look, String> {
    let Some(found) = Found::open(data, folder)? else { return Ok(Look::Nothing) };
    let receipt = marker_path(data, &key(data, &found.folder)).with_extension("retry").try_exists().map_err(err)?;
    if clear == Clear::Restoring && receipt {
        return Ok(Look::Nothing);
    }
    let verdict = found.verdict()?;
    if let Verdict::Ask(kind) = verdict {
        return Ok(Look::Ask(Box::new(found.question(kind))));
    }
    if clear == Clear::OnOpen && receipt {
        return Ok(Look::Nothing);
    }
    let same_save = verdict == Verdict::Unstarted && found.marker.same_map();
    if same_save && (clear == Clear::SameMap || clear == Clear::Refused && !receipt) {
        return Ok(Look::Nothing);
    }
    let text = found.text(verdict);
    found.clear(data, false)?;
    Ok(Look::Cleared(text))
}
