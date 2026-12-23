//! Index/name occupancy checks and all-or-nothing sample publication with rollback.

use super::{StagedMix, name_is_reserved};
use crate::pending::{Pending, listing};
use dawsu_foundation::{SampleIdentity, safe_write};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

/// The custom indexes a new mix must not take: those the mapset's files and maps use, and those
/// of pending files and of names claimed for them.
pub(crate) fn occupied_indexes(root: &Path, pending: &Pending) -> Result<BTreeSet<u32>, String> {
    use dawsu_hitsounding::rules::read_sample_file_name;
    let files = listing(root, pending)?;
    let (mut reserved, _) = crate::layers::reservations(root, &files)?;
    reserved.extend(pending.taken_indexes());
    reserved.extend(files.iter().filter_map(|name| match read_sample_file_name(name.rsplit(['/', '\\']).next()?)? {
        SampleIdentity::Standard { index, .. } => Some(index.get()),
        SampleIdentity::File(_) => None,
    }));
    Ok(reserved)
}

pub(crate) struct PublishedMixes<'a> {
    staged: Vec<&'a StagedMix>,
    /// `(index_in_staged, previous_bytes_if_overwritten)` for rollback.
    created: Vec<(usize, Option<Vec<u8>>)>,
    /// The ledger, the entries this publish added, and the earlier entries those replaced:
    /// a rollback drops its own and puts the earlier ones back.
    ledger: Option<(crate::pending::Ledger, Vec<String>, Vec<crate::pending::PendingSample>)>,
}

/// Refuses staged files whose name or index is taken by another sound.
fn check_places(staged: &[&StagedMix]) -> Result<(), String> {
    // One index holds one sound per file: a file staged twice in a plan must be the same
    // reused WAV, never two different sounds or two new writes.
    let mut files = HashMap::<String, &StagedMix>::new();
    for mix in staged.iter().filter(|mix| mix.index.is_some()) {
        let name = mix.path.to_string_lossy().to_lowercase();
        if let Some(earlier) = files.insert(name, mix)
            && (earlier.wav != mix.wav || !(earlier.reuse && mix.reuse))
        {
            return Err(format!("Sample index {} would hold two different sounds. Review again before applying.", mix.index.unwrap_or_default()));
        }
    }
    let mut indexed = staged.iter().filter(|mix| !mix.reuse && mix.index.is_some()).peekable();
    if let Some(first) = indexed.peek() {
        let root = first.path.parent().ok_or("Missing mapset folder")?;
        // The files being published are not taken by themselves.
        let reserved = occupied_indexes(root, &Pending::default())?;
        // An index this plan reuses may take a new file (a default copy the review writes back).
        let reused: BTreeSet<u32> = staged.iter().filter(|mix| mix.reuse).filter_map(|mix| mix.index).collect();
        let shared: Vec<_> = indexed.copied().filter(|mix| mix.index.is_some_and(|index| reserved.contains(&index) && !reused.contains(&index))).collect();
        if !shared.is_empty() {
            super::silent::check_shared(root, &shared)?;
        }
    }
    let mut direct = staged.iter().filter(|mix| !mix.reuse && mix.overwrite_digest.is_none() && mix.index.is_none()).peekable();
    if let Some(first) = direct.peek() {
        let root = first.path.parent().ok_or("Missing mapset folder")?;
        let reserved = reserved_mix_names(root, &[], &Pending::default())?;
        if let Some(collision) = direct.find(|mix| mix.path.file_name().is_some_and(|name| name_is_reserved(&name.to_string_lossy(), &reserved))) {
            return Err(format!("{} is now used in this mapset. Review again before applying.", collision.path.display()));
        }
    }
    Ok(())
}

/// The refusals of `publish` for files that go into an archive of the mapset and not into its folder.
pub(crate) fn check_for_archive<'a>(staged: impl IntoIterator<Item = &'a StagedMix>) -> Result<(), String> {
    let staged: Vec<&'a StagedMix> = staged.into_iter().collect();
    check_places(&staged)?;
    for mix in staged {
        let fits = match (fs::read(&mix.path), &mix.overwrite_digest) {
            (Ok(bytes), _) if mix.reuse => bytes == mix.wav,
            (Ok(bytes), Some(expected)) => dawsu_foundation::digest::sha256_hex(&bytes) == *expected,
            (Err(error), None) if !mix.reuse => error.kind() == std::io::ErrorKind::NotFound,
            _ => false,
        };
        if !fits {
            return Err(format!("{} changed since the last check. Try again.", dawsu_foundation::display_path(&mix.path)));
        }
    }
    Ok(())
}

/// Writes the staged files, all or none. With a `ledger`, every file this publish creates is listed
/// there before it is created, so dawsu! knows it made the file.
pub(crate) fn publish<'a>(
    staged: impl IntoIterator<Item = &'a StagedMix>,
    ledger: Option<&crate::pending::Ledger>,
    cancel: &dyn Fn() -> bool,
) -> Result<PublishedMixes<'a>, String> {
    let staged: Vec<&'a StagedMix> = staged.into_iter().collect();
    check_places(&staged)?;
    let ledger = match ledger {
        Some(ledger) => {
            let overwrites: HashMap<_, _> = staged.iter().filter_map(|mix| Some((mix.path.file_name()?.to_str()?, mix.overwrite_digest.as_ref()?))).collect();
            let mut entries: Vec<crate::pending::PendingSample> = staged
                .iter()
                .filter(|mix| !mix.reuse)
                .filter_map(|mix| Some(crate::pending::PendingSample { name: mix.path.file_name()?.to_str()?.to_owned(), sha256: mix.digest() }))
                .collect();
            // The ledger grants permission to sweep a file. Replacing an
            // existing sample must never transfer that permission to us.
            let replaced = ledger.add_filtered(&mut entries, |file, prior| {
                overwrites
                    .get(file.name.as_str())
                    .is_none_or(|digest| prior.iter().any(|old| old.name.eq_ignore_ascii_case(&file.name) && &old.sha256 == *digest))
            })?;
            Some((ledger.clone(), entries.into_iter().map(|entry| entry.name).collect(), replaced))
        }
        None => None,
    };
    let mut publication = PublishedMixes { staged: staged.clone(), created: Vec::new(), ledger };
    for (index, mix) in staged.iter().enumerate() {
        if cancel() {
            return Err(publication.failed("Sample mix publishing cancelled".into()));
        }
        if mix.reuse {
            if !fs::read(&mix.path).is_ok_and(|bytes| bytes == mix.wav) {
                return Err(publication.failed(format!("{} changed since sample review", mix.path.display())));
            }
        } else if let Some(expected) = &mix.overwrite_digest {
            let backup = || -> Result<Vec<u8>, String> {
                let root = publication.ledger.as_ref().and_then(|(ledger, _, _)| ledger.data_root()).ok_or("Missing sample backup folder")?;
                let name = mix.path.file_name().and_then(|n| n.to_str()).ok_or("Invalid sample name")?;
                let _lock = crate::pending::removed_samples_lock(root)?;
                let previous = fs::read(&mix.path).map_err(|error| error.to_string())?;
                if dawsu_foundation::digest::sha256_hex(&previous) != *expected {
                    return Err(format!("{name} changed since sample review"));
                }
                crate::pending::keep_removed(root, name, expected, &previous)?;
                if cancel() || !fs::read(&mix.path).is_ok_and(|bytes| bytes == previous) {
                    return Err(format!("Replacement cancelled or {name} changed during backup"));
                }
                safe_write::write_new(&mix.path, &mix.wav).map_err(|error| error.to_string())?;
                Ok(previous)
            };
            let previous = match backup() {
                Ok(previous) => previous,
                Err(error) => return Err(publication.failed(error)),
            };
            publication.created.push((index, Some(previous)));
        } else {
            if let Err(error) = safe_write::create(&mix.path, &mix.wav) {
                return Err(publication.failed(error.to_string()));
            }
            publication.created.push((index, None));
        }
    }
    Ok(publication)
}

impl PublishedMixes<'_> {
    pub(crate) fn keep(mut self) {
        self.created.clear();
        self.ledger = None;
    }

    pub(crate) fn failed(mut self, error: String) -> String {
        let kept = self.rollback();
        if kept.is_empty() { error } else { format!("{error}. Sample files kept during rollback: {}", kept.join(", ")) }
    }

    fn rollback(&mut self) -> Vec<String> {
        let mut kept = Vec::new();
        // Files that stay because they couldn't be removed (a lock), unless confirmed changed:
        // their ledger entries stay, so a later cleanup tries again.
        let mut still_ours = Vec::new();
        for (index, previous) in self.created.drain(..).rev() {
            let mix = &self.staged[index];
            let result = match fs::read(&mix.path) {
                Ok(bytes) if bytes == mix.wav => match previous {
                    Some(prev) => safe_write::write_new(&mix.path, &prev).map_err(std::io::Error::other),
                    None => fs::remove_file(&mix.path),
                },
                Err(error) => Err(error),
                Ok(_) => {
                    kept.push(mix.path.display().to_string());
                    continue;
                }
            };
            if let Err(error) = result
                && error.kind() != std::io::ErrorKind::NotFound
            {
                kept.push(mix.path.display().to_string());
                // Only a file confirmed changed leaves the ledger; one that can't be read stays listed.
                let changed = fs::read(&mix.path).is_ok_and(|bytes| bytes != mix.wav);
                if !changed && let Some(name) = mix.path.file_name() {
                    still_ours.push(name.to_string_lossy().into_owned());
                }
            }
        }
        // A file removed, never made, or changed by someone else leaves the ledger.
        if let Some((ledger, names, replaced)) = self.ledger.take() {
            let gone: Vec<String> = names.into_iter().filter(|name| !still_ours.iter().any(|ours| ours.eq_ignore_ascii_case(name))).collect();
            let _ = ledger.update(|entries| {
                entries.retain(|entry| !gone.iter().any(|name| name.eq_ignore_ascii_case(&entry.name)));
                entries.extend(replaced.into_iter().filter(|earlier| gone.iter().any(|name| name.eq_ignore_ascii_case(&earlier.name))));
            });
        }
        kept
    }
}

impl Drop for PublishedMixes<'_> {
    fn drop(&mut self) {
        self.rollback();
    }
}

pub(crate) fn reserved_mix_names(root: &Path, staged: &[StagedMix], pending: &Pending) -> Result<BTreeSet<String>, String> {
    let files = listing(root, pending)?;
    let (_, mut names) = crate::layers::reservations(root, &files)?;
    reserve_folder_names(root, pending, &mut names)?;
    names.extend(staged.iter().filter_map(|mix| mix.path.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase())));
    Ok(names)
}

pub(crate) fn reserve_folder_names(root: &Path, pending: &Pending, names: &mut BTreeSet<String>) -> Result<(), String> {
    names.extend(pending.taken_names());

    // Directory entries also claim names, including case-only variants on case-sensitive systems.
    for entry in fs::read_dir(root).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        names.insert(entry.file_name().to_string_lossy().to_ascii_lowercase());
    }
    Ok(())
}
