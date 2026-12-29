//! Undo of a drum sample that filled an empty slot. The lane immediately goes back to the
//! skin. Only a successful Save may move the verified, unshared file to removed-samples.

use super::{Ledger, Pending, PendingSample, keep_removed, listing, next_revision, removed_samples_lock, shared, slot_digest};
use crate::{layers, original_snapshot::recovery_set::optional, sweep};
use dawsu_foundation::{SampleIdentity, Sound, digest::sha256_hex, safe_write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl Pending {
    pub(crate) fn hide_returned(&self, files: &mut Vec<String>) {
        if !self.skin_returns.is_empty() {
            files.retain(|file| !self.skin_returns.iter().any(|entry| file.eq_ignore_ascii_case(&entry.name)));
        }
    }

    pub(crate) fn returned(&mut self, saved: &[PendingSample], files: &mut Vec<String>) {
        if !saved.is_empty() {
            files.retain(|file| !saved.iter().any(|entry| file.eq_ignore_ascii_case(&entry.name)));
            self.skin_returns.retain(|entry| !saved.contains(entry));
            self.revision = next_revision();
        }
    }
}

/// A recovery copy is never authority to remove a file. Check its name, the independent
/// creation ledger and the live bytes, including on the worker just before writing.
pub(crate) fn check(map: &Path, ledger: Option<&Ledger>, returns: &[PendingSample]) -> Result<(), String> {
    if returns.is_empty() {
        return Ok(());
    }
    let root = map.parent().ok_or("Missing mapset folder")?;
    let ledger = ledger.ok_or("Cannot verify the original drum samples.")?;
    let data_root = ledger.data_root().ok_or("Missing data folder")?;
    let owned = ledger.strict_entries()?;
    let files = listing(root, &Pending::default())?;
    let read = layers::read_beatmap_files(root, &files)?;
    let projects = data_root.join("projects");
    let needs = shared::Mapset { root, data_root, projects: Some(&projects), written: &[map] }.needs(&files, &read);
    for entry in returns {
        let name = &entry.name;
        if !is_slot(Path::new(name)) || !owned.contains(entry) || slot_digest(root, name)?.as_ref() != Some(&entry.sha256) {
            return Err(format!("Cannot restore the skin sound because {name} changed or no longer belongs to dawsu!."));
        }
        if shared::has_other_type(root, name) {
            return Err(format!("Another file would play instead of the skin sound for {name}."));
        }
        if let Some(user) = needs.user_of(name)? {
            return Err(format!("{name} is needed by {user}. Save stopped before removing it."));
        }
    }
    Ok(())
}

pub(crate) fn is_slot(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return false };
    matches!(dawsu_hitsounding::rules::read_sample_file_name(name), Some(SampleIdentity::Standard { sound: Sound::Hit(_), index, .. }) if index.get() > 0)
}

/// The saved side of the "Restore recovery copy" step. Decode it on the open worker
/// so Undo can play the old file even after Save moved it to removed-samples.
pub(crate) struct SavedSlot {
    sample: PendingSample,
    bytes: Vec<u8>,
    clip: Arc<dawsu_audio::AudioClip>,
}

pub(crate) fn restore(document: &mut crate::Document, returns: &[PendingSample]) -> Result<(), String> {
    if returns.is_empty() {
        return Ok(());
    }
    check(&document.path, document.pending.ledger().as_ref(), returns)?;
    let root = document.path.parent().ok_or("Missing mapset folder")?;
    let mut names = Vec::new();
    for sample in returns {
        let path = root.join(&sample.name);
        let bytes = optional(&path)?.filter(|b| sha256_hex(b) == sample.sha256).ok_or_else(|| format!("{} changed during recovery.", sample.name))?;
        let clip = dawsu_audio::decode_bytes(bytes.clone(), path.extension().and_then(|e| e.to_str()))?;
        document.restored_slots.push(SavedSlot { sample: sample.clone(), bytes, clip });
        names.push(sample.name.clone());
    }
    document.pending.skin_returns = returns.to_vec();
    document.composer.history.update_external(|hits| hits.forget_folder_samples(&names));
    Ok(())
}

impl crate::Application {
    pub(crate) fn cross_restored_slots(&mut self, redo: bool) -> Result<(), String> {
        let Some(doc) = self.doc_session.document.as_mut().filter(|d| !d.restored_slots.is_empty()) else { return Ok(()) };
        let history = &doc.composer.history;
        let step = if redo { Some(history.position()) } else { history.position().checked_sub(1) };
        if step.and_then(|i| history.steps().get(i).copied()) != Some(crate::drum_view::RESTORED) {
            return Ok(());
        }

        // Check the whole group before moving the cursor or changing any claims.
        let root = doc.path.parent().ok_or("Missing mapset folder")?;
        let mut on_disk = Vec::new();
        let mut absent = Vec::new();
        for saved in &doc.restored_slots {
            let PendingSample { name, sha256 } = &saved.sample;
            let pending = doc.pending.get(name);
            match slot_digest(root, name)? {
                Some(now) if &now == sha256 && pending.is_none() => on_disk.push(saved.sample.clone()),
                None if redo && pending.is_some_and(|p| &p.sha256 == sha256 && p.recovered_before == Some(None)) => absent.push(saved),
                None if !redo && pending.is_none() && !doc.pending.skin_returns.contains(&saved.sample) => absent.push(saved),
                _ => return Err(format!("{name} changed outside dawsu! The recovered edit was left alone.")),
            }
        }
        if redo {
            for saved in absent {
                doc.pending.release_matching(&saved.sample.name, &saved.sample.sha256);
            }
            doc.pending.skin_returns.extend(on_disk);
            let names: Vec<_> = doc.restored_slots.iter().map(|s| s.sample.name.clone()).collect();
            doc.composer.history.update_external(|hits| hits.forget_folder_samples(&names));
            for name in names {
                self.playback.samples.remove(&SampleIdentity::File(name));
            }
            doc.pending.revision = next_revision();
        } else {
            for (index, saved) in absent.iter().enumerate() {
                let name = &saved.sample.name;
                let staged = doc.pending.replace_in_place(name, &saved.bytes);
                if !matches!(&staged, Ok(file) if file.recovered_before == Some(None)) {
                    for undo in &absent[..=index] {
                        doc.pending.release_matching(&undo.sample.name, &undo.sample.sha256);
                    }
                    return Err(staged.err().unwrap_or_else(|| format!("{name} changed while restoring it.")));
                }
            }
            doc.pending.skin_returns.retain(|sample| !on_disk.contains(sample));
            doc.pending.revision = next_revision();
            let samples = doc.restored_slots.iter().map(|s| (s.sample.name.clone(), s.clip.clone())).collect();
            self.register_samples(samples, false);
        }
        Ok(())
    }
}

/// Alongside the normal publication guard. The transaction journal covers a stopped process.
#[derive(Default)]
pub(crate) struct Archived(Vec<(PathBuf, Vec<u8>)>);

impl Archived {
    pub(crate) fn keep(mut self) {
        self.0.clear();
    }
}

impl Drop for Archived {
    fn drop(&mut self) {
        for (path, bytes) in self.0.drain(..).rev() {
            // Never replace a file another editor put there during the write.
            let _ = safe_write::create(&path, &bytes);
        }
    }
}

pub(crate) fn archive(map: &Path, ledger: Option<&Ledger>, returns: &[PendingSample]) -> Result<Archived, String> {
    let mut archived = Archived::default();
    if returns.is_empty() {
        return Ok(archived);
    }
    let root = map.parent().ok_or("Missing mapset folder")?;
    let data = ledger.and_then(Ledger::data_root).ok_or("Missing sample backup folder")?;
    let _turn = sweep::moves_turn();
    check(map, ledger, returns)?;
    let _lock = removed_samples_lock(data)?;
    for entry in returns {
        let name = &entry.name;
        let path = root.join(name);
        let aside = sweep::moving_name(&path).ok_or("Invalid sample name")?;
        let changed = || format!("{name} changed while restoring its skin sound.");
        let bytes = optional(&path)?.ok_or_else(changed)?;
        if sha256_hex(&bytes) != entry.sha256 || optional(&aside)?.is_some() {
            return Err(changed());
        }
        keep_removed(data, name, &entry.sha256, &bytes)?;
        safe_write::rename_waiting(&path, &aside).map_err(|e| e.to_string())?;
        let moved = || {
            if optional(&aside)?.as_deref() != Some(bytes.as_slice()) || optional(&path)?.is_some() {
                return Err(changed());
            }
            safe_write::remove_waiting(&aside).map_err(|e| e.to_string())
        };
        if let Err(error) = moved() {
            sweep::put_back(&aside, &path);
            return Err(error);
        }
        archived.0.push((path, bytes));
    }
    Ok(archived)
}
