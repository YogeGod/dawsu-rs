//! A new sound under the name of a file the mapset has: the osu! slot of a drum row. The mapset gets
//! it with the next Save, and only over the very file it was made to replace.

use super::*;
use crate::document::SlotOverwriteHistory;

impl PendingFile {
    /// The kept bytes, checked.
    pub(crate) fn kept_bytes(&self) -> Result<Vec<u8>, String> {
        let bytes = std::fs::read(&self.path).map_err(|_| format!("The kept copy of {} is missing. Nothing was saved.", self.name))?;
        if sha256_hex(&bytes) != self.sha256 {
            return Err(format!("The kept copy of {} changed. Nothing was saved.", self.name));
        }
        Ok(bytes)
    }
}

impl Pending {
    /// Returns true if any pending file is an intentional in-place slot replacement awaiting Save.
    pub(crate) fn has_overwrite(&self) -> bool {
        !self.skin_returns.is_empty() || self.files.values().any(|file| file.overwrite)
    }

    /// The names of those replacements in lower case, also of slots that had no file before.
    pub(crate) fn slot_names(&self) -> BTreeSet<String> {
        self.files.values().filter(|file| file.overwrite).map(|file| file.name.to_ascii_lowercase()).collect()
    }

    /// Refuses a kept copy that changed, of the pending files the drawn hits play. A sound that goes
    /// into a mix is in no other check; rendering finds one that is missing.
    pub(crate) fn check_kept(&self, hits: &Hitsounds) -> Result<(), String> {
        if self.is_empty() {
            return Ok(());
        }
        for file in hit_files(hits).iter().filter_map(|name| self.get(name)) {
            if std::fs::read(&file.path).is_ok_and(|bytes| sha256_hex(&bytes) != file.sha256) {
                return Err(format!("The kept copy of {} changed. Nothing was saved.", file.name));
            }
        }
        Ok(())
    }

    /// Stages `bytes` directly under `name` (replacing any previous pending copy for `name` in
    /// this window and marking it to replace an existing mapset file of the same name on Save).
    pub(crate) fn replace_in_place(&mut self, name: &str, bytes: &[u8]) -> Result<PendingFile, String> {
        bare_name(name)?;
        let store = self.store.as_ref().ok_or("The open map has no data folder for new samples.")?;
        // A second replacement still takes the place of the file that the first one found.
        let before = match self.get(name).and_then(|file| file.recovered_before.clone()) {
            Some(before) => before,
            None => slot_digest(&store.mapset, name)?,
        };
        if self.skin_returns.iter().any(|entry| entry.name.eq_ignore_ascii_case(name) && before.as_ref() != Some(&entry.sha256)) {
            return Err(format!("{name} changed outside dawsu! The new file was kept."));
        }
        let sha256 = sha256_hex(bytes);
        let extension = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("wav").to_ascii_lowercase();
        let path = store.samples.join(format!("{sha256}.{extension}"));
        std::fs::create_dir_all(&store.claims).map_err(|e| format!("Could not keep {name}: {e}"))?;
        let lower = name.to_ascii_lowercase();
        let claim = store.claims.join(&lower);
        let kept = || std::fs::read(&path).is_ok_and(|stored| stored == bytes);
        let _prune_lock = removed_samples_lock(store.samples.parent().ok_or("Missing sample folder")?)?;
        let stored = std::fs::create_dir_all(&store.samples).map_err(|e| e.to_string()).and_then(|()| {
            if kept() {
                touch(&path);
                return Ok(());
            }
            match safe_write::create(&path, bytes) {
                Err(_) if kept() => Ok(()),
                result => result.map_err(|e| e.to_string()),
            }
        });
        stored.map_err(|error| format!("Could not keep {name}: {error}"))?;
        // Never relinquish the prior claim until the replacement bytes are safe.
        match std::fs::read(&claim) {
            Ok(owner) if self.files.get(&lower).is_some_and(|prior| owner == prior.sha256.as_bytes()) => {
                safe_write::write_new(&claim, sha256.as_bytes()).map_err(|e| format!("Could not update claim for {name}: {e}"))?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                safe_write::create(&claim, sha256.as_bytes()).map_err(|e| format!("Could not claim {name}: {e}"))?;
            }
            _ => return Err(format!("{name} is claimed by another sample.")),
        }
        let file = PendingFile { name: name.to_string(), sha256, path, overwrite: true, recovered_before: Some(before) };
        self.skin_returns.retain(|entry| !entry.name.eq_ignore_ascii_case(name));
        Arc::make_mut(&mut self.files).insert(lower, file.clone());
        self.revision = next_revision();
        Ok(file)
    }

    /// Reclaim an undo/redo snapshot before moving the history cursor. It is a replacement of what
    /// the mapset has now, when a Save of a sound in `history` can have written that. Any other file
    /// there is not the one it was made to replace, and the next Save says so.
    pub(crate) fn reclaim_slot(&mut self, file: &PendingFile, history: &SlotOverwriteHistory) -> Result<(), String> {
        let bytes = std::fs::read(&file.path).map_err(|error| error.to_string())?;
        if sha256_hex(&bytes) != file.sha256 {
            return Err(format!("The kept copy of {} changed.", file.name));
        }
        let waits = self.get(&file.name).is_some_and(|file| file.recovered_before.is_some());
        let staged = self.replace_in_place(&file.name, &bytes)?;
        // A new file, which was never in the mapset, is still one.
        if !file.overwrite && staged.recovered_before == Some(None) {
            self.adopt(file.clone());
            return Ok(());
        }
        let snapshots = history.values().flat_map(|(before, after)| [before, after]).filter_map(|snap| snap.pending.as_ref());
        let known = snapshots.chain([file]).filter(|known| known.name.eq_ignore_ascii_case(&file.name));
        let known: BTreeSet<_> = known.flat_map(|known| [Some(&known.sha256), known.recovered_before.as_ref().and_then(Option::as_ref)]).flatten().collect();
        if !waits && staged.recovered_before.as_ref().and_then(Option::as_ref).is_some_and(|now| !known.contains(now)) {
            self.adopt(PendingFile { recovered_before: Some(file.recovered_before.clone().flatten()), ..staged });
        }
        Ok(())
    }

    /// Undo of a `replacement` that a Save wrote since: the sound it took the place of waits for the
    /// next Save. Does nothing when the mapset still has that sound, or one that dawsu! did not write.
    pub(crate) fn bring_back(&mut self, replacement: &PendingFile, returning_to_skin: bool) -> Result<(), String> {
        let name = &replacement.name;
        let (Some(original), Some(store)) = (&replacement.recovered_before, &self.store) else { return Ok(()) };
        // The disk digest guards publication. Undo restores what the row actually played.
        let original = if returning_to_skin { &None } else { original };
        let now = slot_digest(&store.mapset, name)?;
        // After several steps the mapset has the sound of a later one, which the one waiting now replaces.
        let ours =
            now.as_ref() == Some(&replacement.sha256) || self.get(name).is_some_and(|file| file.overwrite && file.recovered_before.as_ref() == Some(&now));
        if now == *original {
            return Ok(());
        }
        let Some(original) = original else {
            if !ours {
                return Err(format!("{name} changed outside dawsu! so Undo stopped. The new file was kept."));
            }
            if let Some(sha256) = now {
                self.release(name);
                self.skin_returns.retain(|entry| !entry.name.eq_ignore_ascii_case(name));
                self.skin_returns.push(PendingSample { name: name.clone(), sha256 });
                self.revision = next_revision();
            }
            return Ok(());
        };
        if !ours {
            return Ok(());
        }
        let extension = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("wav").to_ascii_lowercase();
        let removed = store.samples.parent().ok_or("Missing sample folder")?.join("removed-samples");
        let filename = format!("{original}.{extension}");
        let bytes = [&removed, &store.samples]
            .into_iter()
            .filter_map(|folder| std::fs::read(folder.join(&filename)).ok())
            .find(|bytes| sha256_hex(bytes) == *original)
            .ok_or_else(|| format!("The sound that {name} had before is gone, so Undo stopped."))?;
        self.replace_in_place(name, &bytes).map(drop)
    }
}
