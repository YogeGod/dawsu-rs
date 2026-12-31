//! Placing a sound set from a `.dawsuset` file: its samples are copied as one snapshot (all files
//! or none) and its hits are placed as one undo step, linked to the set. The domain engine lives in
//! `dawsu-sound-sets`; this module connects it to `Application`.

use super::{Application, layers, safe_child};
use dawsu_audio::AudioClip;
use dawsu_editor::tools::ToolTarget;
use dawsu_editor_composer::SetHitnormal;
use dawsu_foundation::{SampleIdentity, SongTime, digest::sha256_hex};
use dawsu_hitsounding::MomentId;
use dawsu_hitsounding::sound_sets::SoundSet;
use dawsu_sound_sets::PreparedSaveSoundSet;
use dawsu_sound_sets::library::{
    PromptCheck, READING_TRY_AGAIN, audio_checksum, build_placement_view, compute_update_prompts, duplicate_refusal, library_list, library_listing,
    library_target, read_library_version, read_set_file, resolve_library_set_path,
};
pub(crate) use dawsu_sound_sets::links::build_links;
use dawsu_sound_sets::links::{accept_placement_records, validate_placement_gain};
use dawsu_sound_sets::placement::{
    HitnormalAsset, HitnormalRule, MovedHitnormal, collect_moved_hitnormals, find_unplaced_hitnormal, format_kept_hitnormals_note, placement_member_hits,
    plan_placement_snapshot, plan_rerender_updates, plan_update_snapshot,
};
use dawsu_sound_sets::save::{prepare_save_sound_set_items, validate_save_selection};
use dawsu_sound_sets::snapshot::{RecordFile, previous_in};
pub use dawsu_sound_sets::{LibrarySet, PlacementView, SaveSetError, SetUpdatePrompt, SoundSetLibrary};
pub(crate) use dawsu_sound_sets::{LinkRecord, Links, PlacementRecord, SnapshotEntry, execute_save_sound_set, live_placements};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The bytes the mapset would hold under `name`: a pending file's kept copy or the file on disk.
fn existing_bytes(root: &Path, pending: &crate::pending::Pending, name: &str) -> Option<Vec<u8>> {
    match pending.get(name) {
        Some(file) => std::fs::read(&file.path).ok(),
        None => safe_child(root, name).ok().and_then(|p| std::fs::read(p).ok()),
    }
}

/// Where a lane's file can be read: a pending file's kept copy or the mapset's file.
fn readable_path(root: &Path, pending: &crate::pending::Pending, name: &str) -> Result<PathBuf, String> {
    match pending.get(name) {
        Some(file) => Ok(file.path.clone()),
        None => safe_child(root, name),
    }
}

fn to_set_hitnormal(rule: HitnormalRule) -> SetHitnormal {
    match rule {
        HitnormalRule::Keep => SetHitnormal::Keep,
        HitnormalRule::ReplaceWithSet => SetHitnormal::ReplaceWithSet,
        HitnormalRule::Reindex(lane) => SetHitnormal::Reindex(lane),
    }
}

impl Application {
    /// The custom indexes a new snapshot must not take: those any difficulty or storyboard of the
    /// mapset uses, the open document's lanes and every snapshot the record holds.
    fn used_indexes(&self, root: &Path, files: &[String], record: &RecordFile) -> Result<std::collections::BTreeSet<u32>, String> {
        let (mut used, _) = layers::reservations(root, files)?;
        let document = self.doc_session.document.as_ref().expect("open document");
        used.extend(document.pending.taken_indexes());
        let model = document.composer.hitsounds();
        used.extend(document.composer.lanes.iter().chain(model.lanes().iter().map(|l| &l.identity)).filter_map(|lane| match lane {
            SampleIdentity::Standard { index, .. } if index.get() > 1 => Some(index.get()),
            _ => None,
        }));
        used.extend(record.indexes());
        Ok(used)
    }

    /// The one hitnormal on `moment` that no placement added (D6b), read from mapset or defaults.
    fn moment_hitnormal(&self, root: &Path, moment: Option<MomentId>) -> (Option<HitnormalAsset>, Option<String>) {
        let document = self.doc_session.document.as_ref().expect("open document");
        let defaults = &self.shell.preferences.default_samples;
        let defaults_list = crate::pending::sample_folder(defaults);
        find_unplaced_hitnormal(document.composer.hitsounds(), moment, |model| super::sample_path(model, root, &document.pending, defaults, &defaults_list))
    }

    /// Edit > Place sound set: copies the picked `.dawsuset` into the library, copies its samples
    /// into the mapset (or reuses an earlier snapshot of the same version), and places it at the
    /// snapped playhead as one undo step, linked to the set. Every check runs before the first
    /// write, so a refusal leaves no file behind.
    pub fn place_sound_set_file(&mut self, map: &Path, file: &Path) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before placing a saved hit.".into());
        }
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        if document.path != map {
            return Err("The difficulty changed while choosing a saved hit.".into());
        }
        let library = self.shell.preferences.hitsound_library.clone().ok_or("Choose a hitsound library folder first: saved hits are kept there.")?;
        let (bytes, set) = read_set_file(file)?;
        // M10: a set whose id more than one library file holds can't be placed, picked from the
        // list or browsed to.
        let (listed, _, reading) = library_listing(&library);
        if reading {
            return Err(READING_TRY_AGAIN.into());
        }
        let copies = listed.iter().filter(|(_, listed)| listed.id == set.id).count();
        if copies > 1 {
            return Err(duplicate_refusal(copies, &set.name));
        }
        let at = self.position_ms();
        let composer = &self.doc_session.document.as_ref().expect("open document").composer;
        let time = composer.snap(SongTime::from_ms(at)).ms();
        if composer.is_set_placed_at(time, &set.id, 5.0) {
            return Err(format!("\"{}\" is already placed here.", set.name));
        }
        // Written once, just before the first mapset write; taken back if that write fails.
        let mut library_copy = Some(library_target(&library, file, &bytes, &set)?);
        let mut library_created = None;
        let set_digest = sha256_hex(&bytes);
        let root = document.path.parent().ok_or("Missing mapset folder")?.to_path_buf();
        let record = RecordFile::open(&self.shell.data_root, &root)?;
        let audio = audio_checksum(&set);
        let mut previous = self.previous_snapshot(&record, &set, &audio);
        // D6b: a set with only additions takes the moment's own hitnormal along to its index.
        let set_has_hitnormal = set.members.iter().any(|m| m.slot.ends_with("-hitnormal"));
        let (own_hitnormal, note) = if set_has_hitnormal { (None, None) } else { self.moment_hitnormal(&root, composer.moment_at(time, 5.0)) };
        // A name another program takes between planning and writing is planned again once.
        let mut attempt = 0;
        let (planned, clips) = loop {
            attempt += 1;
            let pending = self.doc_session.document.as_ref().expect("open document").pending.clone();
            let files = crate::pending::listing(&root, &pending)?;
            let used = self.used_indexes(&root, &files, &record)?;
            let existing = |name: &str| existing_bytes(&root, &pending, name);
            let planned = plan_placement_snapshot(&set, &audio, &files, &used, &mut previous, own_hitnormal.as_ref(), &existing)?;
            if planned.writes.is_empty() {
                if let Some(copy) = library_copy.take() {
                    copy.write()?;
                }
                break (planned, Vec::new());
            }
            if attempt == 1 && planned.writes.iter().any(|(name, _)| root.join(name).exists()) {
                continue;
            }
            if let Some(copy) = library_copy.take() {
                library_created = copy.write()?;
            }
            let entry = planned.entry.clone().expect("non-empty writes build an entry");
            match self.keep_snapshot(entry, &planned.writes) {
                Ok(clips) => break (planned, clips),
                // A name another window claimed in between is planned again once.
                Err(_) if attempt == 1 => continue,
                Err(error) => {
                    if let Some(path) = &library_created {
                        let _ = std::fs::remove_file(path);
                    }
                    return Err(error);
                }
            }
        };
        // Reused files may have no decoded audio yet.
        self.register_snapshot_samples(&root, clips, planned.snapshot.set.members.iter().map(|m| &m.lane.name).chain(planned.extra_name.as_ref()))?;
        let composer = &mut self.doc_session.document.as_mut().expect("open document").composer;
        composer
            .place_sound_set(time, &set.id, &set_digest, 100, &planned.hits, to_set_hitnormal(planned.hitnormal), 5.0)
            .ok_or("The set was placed here while its files were copied.")?;
        composer.audition_requests.extend(planned.hits.iter().map(|(_, lane, _)| lane.clone()));
        self.shell.status = format!("Placed \"{}\".", set.name);
        if let Some(note) = note {
            self.shell.status = format!("{} {note}", self.shell.status);
        }
        self.sync_audio();
        self.bump_view_revision();
        Ok(())
    }

    /// Edit > Place sound set: the library's sets, this map's first, and the files that could not
    /// be read. Reads no set file on this thread (see `library_listing`). An error names a library
    /// folder that is gone; a library with no "Sound sets" folder yet is an empty list.
    pub fn sound_set_library(&self) -> Result<SoundSetLibrary, String> {
        let Some(library) = &self.shell.preferences.hitsound_library else {
            return Ok(SoundSetLibrary { configured: false, sets: Vec::new(), unreadable: Vec::new(), reading: false });
        };
        if !library.is_dir() {
            return Err(format!("Hitsound library folder not found: {}", library.display()));
        }
        let used: std::collections::HashSet<&str> = self
            .doc_session
            .document
            .as_ref()
            .map(|d| {
                let hits = d.composer.hitsounds();
                hits.placements().iter().filter(|p| hits.is_placement_live(p)).map(|p| p.set_id.as_str()).collect()
            })
            .unwrap_or_default();
        let (found, unreadable, reading) = library_listing(library);
        Ok(library_list(found, unreadable, reading, used))
    }

    /// Places the library set with this id, as `place_sound_set_file` does. A set whose id more
    /// than one library file holds is refused (M10).
    pub fn place_library_sound_set(&mut self, map: &Path, id: &str) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before placing a saved hit.".into());
        }
        let library = self.shell.preferences.hitsound_library.clone().ok_or("Choose a hitsound library folder first: saved hits are kept there.")?;
        let path = resolve_library_set_path(&library, id)?;
        self.place_sound_set_file(map, &path)
    }

    /// Edit > Save selection as sound set: a new `.dawsuset` in the library's "Sound sets" folder
    /// with each selected hit's sample audio, role and volume (the old app's capture rules). The
    /// hits stay ordinary hits, so no undo step is made. A sound set name the library already has
    /// asks for another; no file is ever overwritten.
    pub fn save_sound_set_from_selection(&mut self, map: &Path, name: &str) -> Result<(), SaveSetError> {
        let prepared = self.prepare_save_sound_set_from_selection(map, name)?;
        let (saved_name, silent) = execute_save_sound_set(prepared)?;
        self.apply_save_sound_set_success(&saved_name, silent);
        Ok(())
    }

    pub(crate) fn prepare_save_sound_set_from_selection(&self, map: &Path, name: &str) -> Result<PreparedSaveSoundSet, SaveSetError> {
        let refused = |why: String| SaveSetError::Refused(why);
        if self.jobs.busy || self.is_stroke_open() {
            return Err(refused("Finish the current operation before saving the hit.".into()));
        }
        let document = self.doc_session.document.as_ref().ok_or_else(|| refused("Open a difficulty first.".into()))?;
        if document.path != map {
            return Err(refused("The difficulty changed while naming the saved hit.".into()));
        }
        let library = self
            .shell
            .preferences
            .hitsound_library
            .clone()
            .ok_or_else(|| refused("Choose a hitsound library folder first: saved hits are kept there.".into()))?;
        if !library.is_dir() {
            return Err(refused(format!("Hitsound library folder not found: {}", library.display())));
        }
        let hits = document.composer.hitsounds();
        let selected: Vec<(MomentId, SampleIdentity)> = document.composer.selected.items().iter().map(|key| (MomentId(key.moment), key.lane.clone())).collect();
        let validation = validate_save_selection(hits, &selected, name)?;
        let root = document.path.parent().ok_or_else(|| refused("The difficulty's folder was not found.".into()))?;
        let defaults = &self.shell.preferences.default_samples;
        let defaults_list = crate::pending::sample_folder(defaults);
        prepare_save_sound_set_items(library, validation, hits, |model| super::sample_path(model, root, &document.pending, defaults, &defaults_list))
    }

    pub(crate) fn apply_save_sound_set_success(&mut self, name: &str, silent: usize) {
        self.shell.status = format!("Saved hit \"{name}\".");
        if silent > 0 {
            self.shell.status += &format!(" Left out {silent} silent {}.", if silent == 1 { "sound" } else { "sounds" });
        }
        self.bump_view_revision();
    }
}

impl Application {
    /// On open: one question per set whose library version is newer than its placements' and
    /// than the version the mapper kept them on (M9). Nothing is written. While the library
    /// index is still being read, the check waits for `poll`.
    pub(crate) fn ask_about_set_versions(&mut self) {
        self.save_export.sound_set_prompts.clear();
        self.save_export.sound_set_check_pending = false;
        let Some(document) = self.doc_session.document.as_ref() else { return };
        if document.project_save_block.is_some() {
            return;
        }
        let hits = document.composer.hitsounds();
        let accepted = self.doc_session.project.as_ref().map(|p| &p.accepted_versions);
        let data_root = &self.shell.data_root;
        let doc_path = &document.path;
        match compute_update_prompts(self.shell.preferences.hitsound_library.as_deref(), hits, accepted, || {
            doc_path.parent().and_then(|root| RecordFile::open(data_root, root).ok()).map(|r| r.record.entries).unwrap_or_default()
        }) {
            PromptCheck::StillReading => self.save_export.sound_set_check_pending = true,
            PromptCheck::Ready(prompts) => {
                if !prompts.is_empty() {
                    self.save_export.sound_set_prompts = prompts;
                    self.editor_view.view_revision = self.editor_view.view_revision.wrapping_add(1);
                }
            }
        }
    }

    /// Runs the open-time check once the library index has read every set file.
    pub(crate) fn check_set_versions_when_read(&mut self) {
        if self.save_export.sound_set_check_pending && !self.jobs.busy && self.doc_session.document.is_some() {
            self.ask_about_set_versions();
        }
    }

    /// The open-time questions still waiting for an answer.
    pub fn sound_set_prompts(&self) -> &[SetUpdatePrompt] {
        &self.save_export.sound_set_prompts
    }

    /// Which open the questions belong to: a question closed without an answer comes back only
    /// when this changes.
    pub fn sound_set_prompt_open(&self) -> u64 {
        self.doc_session.opens
    }

    /// Answers the open-time question about `set_id`: Update plays the library's version on
    /// every placement as one undo step; Keep notes the version in the project, with no edit to
    /// the document, so only a newer one asks again, and writes no mapset file.
    pub fn answer_sound_set_prompt(&mut self, set_id: &str, update: bool) -> Result<(), String> {
        let Some(index) = self.save_export.sound_set_prompts.iter().position(|p| p.set_id == set_id) else { return Ok(()) };
        if let Some(problem) = self.document().and_then(|d| d.project_save_block.as_ref()) {
            return Err(problem.clone());
        }
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before updating a saved hit.".into());
        }
        if update {
            self.update_sound_set(set_id)?;
            self.save_export.sound_set_prompts.retain(|p| p.set_id != set_id);
            self.bump_view_revision();
            return Ok(());
        }
        let prompt = self.save_export.sound_set_prompts.remove(index);
        if let (Some(mut settings), Some(_)) = (self.session_settings(None, None, None, None), self.doc_session.project.as_ref()) {
            if let Some(links) = settings.sound_sets.as_mut() {
                links.accept_version(&prompt.set_id, &prompt.digest);
            }
            let project = self.doc_session.project.as_mut().expect("a project");
            accept_placement_records(&mut project.kept_links, &prompt.set_id, &prompt.digest);
            project.accepted_versions.insert(prompt.set_id.clone(), prompt.digest.clone());
            project.save(settings).map_err(|e| format!("Saving session settings: {e}"))?;
        }
        self.shell.status = format!("Kept this version of \"{}\".", prompt.name);
        self.bump_view_revision();
        Ok(())
    }

    /// The moved hitnormals (D6b) of every live placement of `set_id`, read from the mapset.
    fn moved_hitnormals(&self, set_id: &str) -> Result<Vec<MovedHitnormal>, String> {
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let root = document.path.parent().ok_or("Missing mapset folder")?;
        collect_moved_hitnormals(document.composer.hitsounds(), set_id, |name| readable_path(root, &document.pending, name))
    }

    /// The set on its files in this mapset, with each moved hitnormal's lane at the set's index:
    /// the last snapshot of this version when its files are unchanged, else a new snapshot at a
    /// new index with the moved hitnormals, all files or none (M6, M7), through the same
    /// name-clash check as placing. With `write` false, None when files would be written. Also
    /// returns whether files were written.
    #[allow(clippy::type_complexity)]
    fn snapshot_set(
        &mut self,
        set: &SoundSet,
        write: bool,
        moved: &[MovedHitnormal],
    ) -> Result<Option<(SoundSet, std::collections::BTreeMap<SampleIdentity, SampleIdentity>, bool)>, String> {
        let root = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?.path.parent().ok_or("Missing mapset folder")?.to_path_buf();
        let record = RecordFile::open(&self.shell.data_root, &root)?;
        let audio = audio_checksum(set);
        let mut previous = self.previous_snapshot(&record, set, &audio);
        let mut attempt = 0;
        let (planned, clips) = loop {
            attempt += 1;
            let pending = self.doc_session.document.as_ref().expect("open document").pending.clone();
            let files = crate::pending::listing(&root, &pending)?;
            let used = self.used_indexes(&root, &files, &record)?;
            let existing = |name: &str| existing_bytes(&root, &pending, name);
            let planned = plan_update_snapshot(set, &audio, &files, &used, &mut previous, moved, write, &existing)?;
            if planned.writes.is_empty() {
                break (planned, Vec::new());
            }
            if !write {
                return Ok(None);
            }
            // A name another program takes between planning and writing is planned again once.
            if attempt == 1 && planned.writes.iter().any(|(name, _)| root.join(name).exists()) {
                continue;
            }
            let entry = planned.entry.clone().expect("write=true with non-empty writes builds an entry");
            match self.keep_snapshot(entry, &planned.writes) {
                Ok(clips) => break (planned, clips),
                Err(_) if attempt == 1 => continue,
                Err(error) => return Err(error),
            }
        };
        let wrote = !clips.is_empty();
        self.register_snapshot_samples(&root, clips, planned.set.members.iter().map(|m| &m.lane.name).chain(planned.extra_names.iter()))?;
        Ok(Some((planned.set, planned.lanes, wrote)))
    }

    /// The last snapshot of this version of the set: one this document keeps pending, else the
    /// record's last finished one.
    fn previous_snapshot(&self, record: &RecordFile, set: &SoundSet, audio: &str) -> Option<SoundSet> {
        let document = self.doc_session.document.as_ref()?;
        previous_in(document.pending_sets.iter(), set, audio).or_else(|| record.previous(set, audio))
    }

    /// Keeps a snapshot's new files as pending files, all or none, and remembers the snapshot
    /// until a Save writes its files. Returns the files with their decoded audio.
    fn keep_snapshot(&mut self, entry: SnapshotEntry, files: &[(String, Vec<u8>)]) -> Result<Vec<(String, Arc<AudioClip>)>, String> {
        let document = self.doc_session.document.as_mut().expect("open document");
        let mut clips = Vec::new();
        let mut failure = None;
        for (name, bytes) in files {
            match document.pending.add(name, bytes) {
                Ok(file) => {
                    clips.push((name.clone(), None));
                    match dawsu_audio::decode(&file.path) {
                        Ok(clip) => clips.last_mut().expect("just pushed").1 = Some(clip),
                        Err(error) => {
                            failure = Some(format!("{name}: {error}"));
                            break;
                        }
                    }
                }
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
        if let Some(error) = failure {
            for (name, _) in &clips {
                document.pending.release(name);
            }
            return Err(error);
        }
        document.pending_sets.retain(|e| !(e.set_id == entry.set_id && e.audio == entry.audio));
        document.pending_sets.push(entry);
        Ok(clips.into_iter().map(|(name, clip)| (name, clip.expect("decoded"))).collect())
    }

    /// Registers a snapshot's samples: the files just kept, then any reused file whose audio is
    /// not decoded yet. Pending files stay out of the document's mapset files.
    fn register_snapshot_samples<'a>(
        &mut self,
        root: &Path,
        kept: Vec<(String, Arc<AudioClip>)>,
        names: impl Iterator<Item = &'a String>,
    ) -> Result<(), String> {
        let pending = self.doc_session.document.as_ref().expect("open document").pending.clone();
        let (mut in_pending, mut on_disk): (Vec<_>, Vec<_>) = kept.into_iter().partition(|(name, _)| pending.get(name).is_some());
        for name in names {
            if !in_pending.iter().chain(&on_disk).any(|(n, _)| n == name) && !self.playback.samples.contains_key(&SampleIdentity::File(name.clone())) {
                let path = readable_path(root, &pending, name)?;
                let clip = dawsu_audio::decode(&path).map_err(|e| format!("{name}: {e}"))?;
                if pending.get(name).is_some() { in_pending.push((name.clone(), clip)) } else { on_disk.push((name.clone(), clip)) }
            }
        }
        self.register_samples(in_pending, false);
        self.register_added_samples(on_disk);
        Ok(())
    }

    /// After a Save keeps its writes: records the snapshot files it wrote, adding to the
    /// record's entry for the same files, and forgets the snapshots whose files are all written.
    /// A set only partly written is copied again at a new index the next time it is placed in
    /// another session (M7).
    pub(crate) fn record_written_sets(&mut self, written: &[String]) -> Result<(), String> {
        let Some(document) = self.doc_session.document.as_mut() else { return Ok(()) };
        if written.is_empty() || document.pending_sets.is_empty() {
            return Ok(());
        }
        let written: std::collections::BTreeSet<String> = written.iter().map(|n| n.to_ascii_lowercase()).collect();
        let root = document.path.parent().ok_or("Missing mapset folder")?.to_path_buf();
        let mut record = RecordFile::open(&self.shell.data_root, &root)?;
        let mut changed = false;
        for entry in &document.pending_sets {
            changed |= record.record.add_written(entry, &written);
        }
        let pending = &document.pending;
        document.pending_sets.retain(|e| e.files.iter().any(|f| pending.get(&f.name).is_some()));
        if changed {
            record.write()?;
        }
        Ok(())
    }

    /// Plays the library's version of `set_id` on its placements as one undo step named `label`.
    /// With `only` (a placement and its new gain), only that placement changes, unless the set's
    /// files had to be copied again: then every placement moves to them (M7).
    fn rerender_set(&mut self, set_id: &str, label: impl FnOnce(&str) -> String, only: Option<(u64, i32)>) -> Result<(SoundSet, String), String> {
        let (set, digest) = read_library_version(self.shell.preferences.hitsound_library.as_deref(), set_id)?;
        let placements: Vec<_> = {
            let hits = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?.composer.hitsounds();
            hits.placements().iter().filter(|p| p.set_id == set_id && hits.is_placement_live(p)).cloned().collect()
        };
        if placements.is_empty() {
            return Ok((set, String::new()));
        }
        let set_has_hitnormal = set.members.iter().any(|m| m.slot.ends_with("-hitnormal"));
        let moved = if set_has_hitnormal { Vec::new() } else { self.moved_hitnormals(set_id)? };
        let (snapshot, lanes, wrote) = self.snapshot_set(&set, true, &moved)?.expect("a written snapshot");
        let updates = plan_rerender_updates(&placements, &snapshot, &digest, &lanes, only, wrote)?;
        let composer = &mut self.doc_session.document.as_mut().expect("open document").composer;
        let kept = composer.update_placements(&label(&set.name), &updates);
        self.sync_audio();
        Ok((set, format_kept_hitnormals_note(&kept)))
    }

    /// Updates every placement of `set_id` in the open difficulty to the library's version as
    /// one undo step, "Update sound set <name>" (M5: the hits play the mapset copies).
    pub fn update_sound_set(&mut self, set_id: &str) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before updating a saved hit.".into());
        }
        let count = self.doc_session.document.as_ref().map_or(0, |d| {
            let hits = d.composer.hitsounds();
            hits.placements().iter().filter(|p| p.set_id == set_id && hits.is_placement_live(p)).count()
        });
        let (set, note) = self.rerender_set(set_id, |name| format!("Update saved hit {name}"), None)?;
        self.shell.status = format!("Updated {count} {} of \"{}\".{note}", if count == 1 { "placement" } else { "placements" }, set.name);
        self.bump_view_revision();
        Ok(())
    }

    fn placement(&self, id: u64) -> Result<dawsu_hitsounding::sound_sets::SoundSetPlacement, String> {
        let hits = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?.composer.hitsounds();
        hits.placements().iter().find(|p| p.id == id && hits.is_placement_live(p)).cloned().ok_or_else(|| "That saved hit placement is gone.".into())
    }

    /// The Sound set placement dialog's view of one placement, from the library index.
    pub fn sound_set_placement(&self, id: u64) -> Result<PlacementView, String> {
        let p = self.placement(id)?;
        let (edited, sounds) = self.doc_session.document.as_ref().expect("open document").composer.placement_edits(id).unwrap_or_default();
        Ok(build_placement_view(self.shell.preferences.hitsound_library.as_deref(), &p, edited, sounds))
    }

    /// Set volume %: plays the placement's set at `gain` as one undo step. Sounds edited by hand
    /// keep their hits. Needs the set's version in the library.
    pub fn set_sound_set_placement_gain(&mut self, id: u64, gain: i32) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before changing a saved hit.".into());
        }
        validate_placement_gain(gain)?;
        let p = self.placement(id)?;
        let (set, digest) = read_library_version(self.shell.preferences.hitsound_library.as_deref(), &p.set_id)?;
        if digest != p.set_digest {
            return Err(format!("The library has another version of \"{}\". Update the set first.", set.name));
        }
        let (set, note) = self.rerender_set(&p.set_id, |_| "Set saved hit volume".into(), Some((id, gain)))?;
        self.shell.status = format!("{} set to {gain}%.{note}", set.name);
        self.bump_view_revision();
        Ok(())
    }

    /// Reset edits: puts the sounds edited by hand back as placed, one undo step. With the set's
    /// version in the library and its files in the mapset, they follow its values.
    pub fn reset_sound_set_placement(&mut self, id: u64) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before changing a saved hit.".into());
        }
        let p = self.placement(id)?;
        let current = match read_library_version(self.shell.preferences.hitsound_library.as_deref(), &p.set_id) {
            Ok((set, digest)) if digest == p.set_digest => {
                let moved = if set.members.iter().any(|m| m.slot.ends_with("-hitnormal")) { Vec::new() } else { self.moved_hitnormals(&p.set_id)? };
                match self.snapshot_set(&set, false, &moved)? {
                    Some((snapshot, lanes, _)) => Some((digest, placement_member_hits(&snapshot, p.gain, &p, &lanes)?)),
                    None => None,
                }
            }
            _ => None,
        };
        let composer = &mut self.doc_session.document.as_mut().expect("open document").composer;
        composer.reset_placement(id, current.as_ref().map(|(d, h)| (d.as_str(), h.as_slice())));
        self.shell.status = "Saved hit edits reset.".into();
        self.sync_audio();
        self.bump_view_revision();
        Ok(())
    }

    /// Unlink: removes the placement's link as one undo step; its hits stay.
    pub fn unlink_sound_set_placement(&mut self, id: u64) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before changing a saved hit.".into());
        }
        self.placement(id)?;
        self.doc_session.document.as_mut().expect("open document").composer.unlink_placement(id);
        self.shell.status = "Saved hit unlinked. Its hits stay.".into();
        self.bump_view_revision();
        Ok(())
    }
}

/// Puts the links of the record for the opened file back, once its hits are, without an undo step.
/// `step`: by how many ms osu! moved the whole map since.
pub(crate) fn restore_links(document: &mut super::Document, links: &mut Links, step: i64) -> (Vec<PlacementRecord>, Option<String>) {
    let restored = dawsu_sound_sets::links::restore_links(&document.file, document.composer.hitsounds(), links, step);
    if let Some(placements) = restored.placements {
        document.composer.history.update_external(|hits| hits.restore_placements(placements.clone()));
        let (hits, file) = (document.composer.hitsounds(), &document.file);
        links.follow(build_links(hits, file, file, &Default::default(), false, &restored.kept, &Default::default()));
    }
    (restored.kept, restored.warning)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/sound_sets.rs"]
pub(crate) mod tests;
