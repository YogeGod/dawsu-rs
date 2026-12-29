//! Drums view: a new sound for a row goes into the row's own osu! file, so the mapset gets no second
//! one. When something else needs that file, the row gets a file of its own instead.

use crate::document::SlotOverwriteSnapshot;
use crate::lane_edit::StagedSample;
use crate::pending::{Seen, shared};
use crate::{Application, layers};
use dawsu_foundation::SampleIdentity;

// Only replace_in_slot writes this step. It discards the old branch before storing its snapshot.
const SLOT_STEP: &str = "Replace drum slot sample";

impl crate::Document {
    /// Undo followed by an unrelated edit reuses a position. Drop that position's old
    /// sample and every discarded redo before touching a claim or a loaded clip.
    pub(crate) fn prune_slot_history(&mut self) {
        if self.slot_overwrite_history.is_empty() {
            return;
        }
        let history = &self.composer.history;
        let steps = history.steps();
        let first = history.evicted() + 1;
        self.slot_overwrite_history.retain(|&key, _| key >= first && steps.get((key - first) as usize) == Some(&SLOT_STEP));
    }
}

impl Application {
    /// Puts `staged` on the rows of `member_lanes`, whose osu! sound is `logical` and whose file is
    /// that of `slot`, in one undoable step. Returns the lane the hits are on then.
    pub(super) fn replace_in_slot(
        &mut self,
        member_lanes: &[SampleIdentity],
        logical: &SampleIdentity,
        slot: &SampleIdentity,
        staged: StagedSample,
    ) -> Result<SampleIdentity, String> {
        let name = format!("{}.{}", crate::lane_name(slot), staged.ext);
        let document = self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
        document.prune_slot_history();
        let root = document.path.parent().ok_or("Missing mapset folder")?;
        let seen = document.pending.others().seen()?;
        // An earlier sound that waits for the slot can be a file of another type.
        let waiting = document.pending.files().find(|file| file.overwrite && shared::is_other_type(&file.name, &name)).map(|file| file.name.clone());
        let other_type = shared::has_other_type(root, &name) || document.pending.files().any(|file| shared::is_other_type(&file.name, &name));
        let other_row = self.another_row_plays(member_lanes, slot);
        let needed = other_row || other_type || seen.needs.user_of(&name)?.is_some();
        let name = waiting.unwrap_or(name);
        let before = self.slot_state(&name, slot);
        let replacement = if needed {
            let replacement = self.stage_beside_slot(logical, staged, &seen)?;
            // An earlier sound for the slot has no row any more, and must not wait for the next Save.
            if !other_row && before.pending.as_ref().is_some_and(|file| file.overwrite) {
                self.leave_slot(&name);
            }
            replacement
        } else {
            self.stage_backing_in_slot(slot, staged)?
        };
        let (old_evicted, old_global) = {
            let history = &self.doc_session.document.as_ref().expect("open document").composer.history;
            (history.evicted(), history.evicted().saturating_add(history.position() as u64))
        };
        if member_lanes != [replacement.clone()] {
            self.swap_member_lanes(member_lanes, &replacement, Some(SLOT_STEP));
        } else {
            // The hits stay as they are: Save looks at the sound itself to find the mixes with it.
            let document = self.doc_session.document.as_mut().expect("open document");
            let _ = document.composer.history.apply::<(), ()>(SLOT_STEP, true, |_| Ok(()));
        }
        let after = self.slot_state(&name, slot);
        let document = self.doc_session.document.as_mut().expect("open document");
        document.slot_overwrite_history.retain(|&step, _| step > old_evicted && step <= old_global);
        let new_evicted = document.composer.history.evicted();
        let new_global = new_evicted.saturating_add(document.composer.history.position() as u64);
        document.slot_overwrite_history.retain(|&step, _| step > new_evicted);
        if before.pending != after.pending {
            document.slot_overwrite_history.insert(new_global, (before, after));
        }
        Ok(replacement)
    }

    fn slot_state(&self, name: &str, slot: &SampleIdentity) -> SlotOverwriteSnapshot {
        SlotOverwriteSnapshot {
            name: name.to_owned(),
            lane: slot.clone(),
            pending: self.document().and_then(|document| document.pending.get(name).cloned()),
            returning_to_skin: self.document().is_some_and(|doc| doc.pending.skin_returns.iter().any(|entry| entry.name.eq_ignore_ascii_case(name))),
            clip: self.clip_for_lane(slot).cloned(),
        }
    }

    /// Whether a row that is not replaced has hits on `slot`.
    fn another_row_plays(&self, member_lanes: &[SampleIdentity], slot: &SampleIdentity) -> bool {
        let moments = self.document().map_or(&[][..], |document| document.composer.hitsounds().moments());
        !member_lanes.contains(slot) && moments.iter().any(|moment| moment.has_hit(slot))
    }

    /// Keeps `staged` as a new file for the row of `logical`, under a number that was free at the last
    /// look at the mapset. Save checks the number again.
    fn stage_beside_slot(&mut self, logical: &SampleIdentity, staged: StagedSample, seen: &Seen) -> Result<SampleIdentity, String> {
        let document = self.document().ok_or("Open a difficulty first.")?;
        let mut files = [seen.files.as_slice(), document.files.as_slice()].concat();
        files.extend(document.pending.files().map(|file| file.name.clone()));
        files.sort();
        files.dedup();
        let name = layers::backing_name(document, logical, &staged.ext, &staged.bytes, (false, true), &files, seen.reserved.clone())?;
        self.stage_backing_as(name, staged)
    }

    /// The mapset's own file is the sound of `name` again.
    fn leave_slot(&mut self, name: &str) {
        let Some(document) = self.doc_session.document.as_mut() else { return };
        // A chain of pending replacements has the same on-disk original. Go back to its first
        // snapshot, or to an earlier saved step with exactly those bytes after an Undo.
        let prior = document.pending.get(name).and_then(|file| file.recovered_before.as_ref()).and_then(Option::as_ref);
        let history = &document.composer.history;
        let cursor = history.evicted().saturating_add(history.position() as u64);
        let loaded = prior.and_then(|digest| {
            document.slot_overwrite_history.range(..=cursor).rev().find_map(|(_, (before, after))| {
                if !after.name.eq_ignore_ascii_case(name) {
                    return None;
                }
                let file = after.pending.as_ref()?;
                if file.sha256 == *digest {
                    after.clip.clone()
                } else if before.pending.is_none() && file.recovered_before.as_ref().and_then(Option::as_ref) == Some(digest) {
                    before.clip.clone()
                } else {
                    None
                }
            })
        });
        document.pending.release(name);
        let key = SampleIdentity::File(name.to_owned());
        if let Some(clip) = loaded {
            self.playback.samples.insert(key, clip);
        } else {
            // After recovery or history eviction, leave the decode to the folder watch.
            self.playback.samples.remove(&key);
            document.files.retain(|file| !file.eq_ignore_ascii_case(name));
        }
    }
}
