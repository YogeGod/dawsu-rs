//! Placing a sound set from a `.dawsuset` file (F056-F058, slice A of the sound-sets plan). The set
//! is copied into the hitsound library's "Sound sets" folder first, its samples are copied into the
//! mapset as one snapshot (all files or none), and its hits are placed at the snapped playhead as
//! one undo step, linked to the set. The domain engine (library, prompts, snapshot/D6b planning,
//! selection validation, and link build/restore) lives in `dawsu-sound-sets`; this module is the
//! glue to `Application` state, undo, pending files, audio decoding, and view revision.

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
            self.shell.status = format!("\"{}\" is already placed here.", set.name);
            return Ok(());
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
pub(crate) mod tests {
    use super::*;
    use dawsu_editor_composer::MOMENT_HITNORMAL;
    use dawsu_hitsounding::sound_sets::{Kept, SetLane, SetMember, SetSource, read_dawsuset, write_dawsuset};
    use dawsu_osu_format::list_folder;
    use dawsu_sound_sets::SnapshotRecord;
    use dawsu_sound_sets::library::{LIBRARY_FOLDER, MAX_SET_BYTES, index_holds};
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    pub(crate) const SET_ID: &str = "9e7b1d18-3186-4778-9a6a-b6baef95cbe7";
    pub(crate) const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

    pub(crate) fn wav(frame: i16) -> Vec<u8> {
        let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
        wav.extend(frame.to_le_bytes());
        wav
    }

    pub(crate) fn set_text(name: &str, frames: &[(&str, i16)]) -> String {
        set_text_at(name, frames, 60)
    }

    pub(crate) fn set_text_at(name: &str, frames: &[(&str, i16)], volume: i32) -> String {
        let members = frames
            .iter()
            .enumerate()
            .map(|(i, (lane, frame))| SetMember {
                id: format!("aaaaaaaa-0000-4000-8000-{i:012}"),
                original_key: format!("BeatmapFile|{lane}"),
                lane: SetLane { source: SetSource::File, name: lane.to_string(), missing: false, kept: Kept::default() },
                slot: lane.trim_end_matches(".wav").to_string(),
                volume,
                audio: wav(*frame),
                kept: Kept::default(),
            })
            .collect();
        write_dawsuset(&SoundSet { id: SET_ID.into(), name: name.into(), members, library_id: None, kept: Kept::default() }).unwrap()
    }

    pub(crate) struct Fixture {
        pub scratch: Scratch,
        pub map: PathBuf,
        pub set: PathBuf,
    }

    pub(crate) fn fixture(name: &str) -> Fixture {
        let scratch = Scratch::new(name);
        let mapset = scratch.path("mapset");
        std::fs::create_dir(&mapset).unwrap();
        let map = mapset.join("a.osu");
        std::fs::write(&map, MAP).unwrap();
        let set = scratch.path("Kick and clap.dawsuset");
        std::fs::write(&set, set_text("Kick and clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)])).unwrap();
        Fixture { scratch, map, set }
    }

    pub(crate) fn app(f: &Fixture) -> Application {
        let mut app = Application::with_data_root(f.scratch.path("data"));
        app.shell.error = None;
        // No audio device: the playhead is then exactly where a test puts it.
        app.playback.audio = None;
        app.doc_session.project_root = Some(f.scratch.path("projects"));
        app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
        // The skin's own sounds, for a hit whose sound isn't in the mapset folder.
        let skin = f.scratch.path("skin-sounds");
        if !skin.is_dir() {
            std::fs::create_dir(&skin).unwrap();
            for bank in ["normal", "soft", "drum"] {
                for sound in ["hitnormal", "hitwhistle", "hitfinish", "hitclap"] {
                    std::fs::write(skin.join(format!("{bank}-{sound}.wav")), wav(2000)).unwrap();
                }
            }
        }
        app.shell.preferences.default_samples = skin;
        app
    }

    fn app_for(f: &Fixture) -> Application {
        app(f)
    }

    pub(crate) fn wait(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline, "{}", app.shell.status);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Opens the map and returns the path the document uses, which commands name.
    pub(crate) fn open(app: &mut Application, map: &Path) -> PathBuf {
        app.request_open(map.to_path_buf());
        wait(app);
        assert!(app.document().is_some(), "{:?}", app.shell.error);
        // Sound-set placement tests seek to arbitrary beat-grid times (e.g. 1500 ms, 2000 ms)
        // on a 1-circle fixture; use Grid snap explicitly rather than Path 3's Objects default.
        if let Some(doc) = app.doc_session.document.as_mut() {
            doc.composer.snap_mode = dawsu_editor::tempo::SnapMode::Grid;
        }
        app.document().unwrap().path.clone()
    }

    /// The files the editor sees: the mapset's and the pending ones.
    fn editor_files(app: &Application, f: &Fixture) -> Vec<String> {
        crate::pending::listing(&f.map.with_file_name(""), &app.document().unwrap().pending).unwrap()
    }

    fn bytes_of(app: &Application, f: &Fixture, name: &str) -> Vec<u8> {
        existing_bytes(&f.map.with_file_name(""), &app.document().unwrap().pending, name).unwrap()
    }

    #[allow(clippy::disallowed_methods)]
    fn mapset_files(f: &Fixture) -> Vec<String> {
        let mut files = list_folder(&f.map.with_file_name("")).unwrap();
        files.sort();
        files
    }

    fn record_entries(f: &Fixture) -> Vec<SnapshotEntry> {
        let folder = f.scratch.path("data").join("sound-set-snapshots");
        std::fs::read_dir(folder)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                    .flat_map(|e| serde_json::from_slice::<SnapshotRecord>(&std::fs::read(e.path()).unwrap()).unwrap().entries)
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn placing_keeps_the_sets_samples_pending_and_save_writes_them_at_one_index() {
        let f = fixture("place-set");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        // Nothing reaches the mapset or the snapshot record until a Save plays the set.
        assert_eq!(mapset_files(&f), ["a.osu"]);
        assert!(record_entries(&f).is_empty());
        let pending = &app.document().unwrap().pending;
        assert_eq!(pending.get("drum-hitnormal2.wav").map(|file| std::fs::read(&file.path).unwrap()), Some(wav(8000)));
        assert!(pending.get("drum-hitclap2.wav").is_some());
        let library = f.scratch.path("library").join(LIBRARY_FOLDER).join("Kick and clap.dawsuset");
        assert_eq!(std::fs::read(&library).unwrap(), std::fs::read(&f.set).unwrap());
        let hits = app.document().unwrap().composer.hitsounds();
        let p = &hits.placements()[0];
        assert_eq!((p.moment.0, p.set_id.as_str()), (0, SET_ID), "on the circle at the playhead");
        assert_eq!(p.set_digest, sha256_hex(&std::fs::read(&f.set).unwrap()));
        assert!(p.applied.iter().all(|a| a.added && a.volume == 60));
        assert_eq!(
            hits.moment(p.moment).hits().map(crate::lane_name).collect::<Vec<_>>(),
            ["drum-hitnormal2", "drum-hitclap2"],
            "the set's hitnormal replaces the circle's (D6)"
        );
        assert!(app.is_dirty());
        // Playback plays both sounds from their kept copies.
        let sounds = app.scheduled_sounds(app.document().unwrap());
        assert_eq!(sounds.iter().filter(|s| s.at_ms == 1000.0).count(), 2);
        // Placing again after Undo reuses the pending files.
        app.command("undo");
        assert!(app.document().unwrap().composer.hitsounds().placements().is_empty());
        app.place_sound_set_file(&map, &f.set).unwrap();
        assert_eq!(app.document().unwrap().pending.files().count(), 2, "no new file");
        assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1);
        save(&mut app, &f);
        assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"]);
        assert_eq!(std::fs::read(f.map.with_file_name("drum-hitnormal2.wav")).unwrap(), wav(8000));
        let entries = record_entries(&f);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].done);
        assert_eq!(entries[0].files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["drum-hitnormal2.wav", "drum-hitclap2.wav"]);
        assert!(app.document().unwrap().pending.files().next().is_none());
    }

    #[test]
    fn a_save_writes_the_placed_set_and_leaves_the_unused_layer_out() {
        let f = fixture("place-set-and-layer");
        let defaults = f.scratch.path("skin");
        std::fs::create_dir(&defaults).unwrap();
        std::fs::write(defaults.join("soft-hitclap.wav"), wav(300)).unwrap();
        let mut app = app(&f);
        app.shell.preferences.default_samples = defaults;
        let map = open(&mut app, &f.map);
        let before = mapset_files(&f);
        let family = SampleIdentity::Standard {
            set: dawsu_foundation::SampleSet::Soft,
            sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap),
            index: dawsu_foundation::CustomIndex::new(0),
        };
        app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &family).unwrap();
        app.command("addNumberedLayer");
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        let pending: Vec<_> = app.document().unwrap().pending.files().map(|file| file.name.clone()).collect();
        assert_eq!(mapset_files(&f), before, "nothing written before Save");
        save(&mut app, &f);
        let after = mapset_files(&f);
        println!("before: {before:?}\npending before Save: {pending:?}\nafter: {after:?}");
        assert_eq!(after, ["a.osu", "drum-hitclap3.wav", "drum-hitnormal3.wav"]);
        let left: Vec<_> = app.document().unwrap().pending.files().map(|file| file.name.clone()).collect();
        assert_eq!(left, ["soft-hitclap2.wav"], "the unused layer stays pending");
    }

    /// No file dawsu! made sits unplayed in the mapset, and every hit on a file still plays. While
    /// the map is open, a file an undo or redo state plays counts as played; at close none does.
    fn no_unplayed_dawsu_file(f: &Fixture, app: &Application, step: &str) {
        let root = f.map.with_file_name("").canonicalize().unwrap();
        let ledger = crate::pending::Pending::for_mapset(&app.shell.data_root, &root).ledger().unwrap();
        let disk = mapset_files(f);
        let map = OsuFileForTest::read(std::fs::read(&f.map).unwrap()).file;
        let mut played: Vec<String> = crate::pending::played_names(&map, &disk).into_iter().map(|n| n.to_ascii_lowercase()).collect();
        if let Some(document) = app.document() {
            // Only the files no current hit plays: a file a current hit plays belongs in pending.
            let current = crate::pending::hit_files(document.composer.hitsounds());
            played.extend(document.composer.history.states().flat_map(crate::pending::hit_files).filter(|name| !current.contains(name)));
        }
        for entry in ledger.entries().unwrap() {
            if disk.iter().any(|name| name.eq_ignore_ascii_case(&entry.name)) {
                assert!(played.contains(&entry.name.to_ascii_lowercase()), "{step}: {} is in the mapset but nothing plays it ({disk:?})", entry.name);
            }
        }
        if let Some(document) = app.document() {
            let hits = document.composer.hitsounds();
            for lane in hits.moments().iter().flat_map(|moment| moment.hits()) {
                if matches!(hits.lane(lane).map(|l| &l.source), Some(dawsu_hitsounding::LaneSource::File(_))) {
                    assert!(app.clip_for_lane(lane).is_some(), "{step}: {} has no sound", crate::lane_name(lane));
                }
            }
        }
    }

    use dawsu_osu_format::OsuFile as OsuFileForTest;

    #[test]
    fn after_every_save_and_close_no_file_dawsu_made_sits_unplayed_in_the_mapset() {
        let f = fixture("end-state");
        let defaults = f.scratch.path("skin");
        std::fs::create_dir(&defaults).unwrap();
        std::fs::write(defaults.join("soft-hitclap.wav"), wav(300)).unwrap();
        let external = f.scratch.path("replacement.wav");
        std::fs::write(&external, wav(1234)).unwrap();
        let mut app = app(&f);
        app.shell.preferences.default_samples = defaults;
        let map = open(&mut app, &f.map);
        let soft_clap = SampleIdentity::Standard {
            set: dawsu_foundation::SampleSet::Soft,
            sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap),
            index: dawsu_foundation::CustomIndex::new(0),
        };
        // Add a layer and place a set.
        app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &soft_clap).unwrap();
        app.command("addNumberedLayer");
        let layer = lane_of("soft-hitclap2.wav");
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        no_unplayed_dawsu_file(&f, &app, "place");
        // Update the set to new audio.
        std::fs::write(library_set(&f), set_text("Kick and clap", &[("drum-hitnormal.wav", 9000), ("drum-hitclap.wav", 4000)])).unwrap();
        listed(&app);
        app.update_sound_set(SET_ID).unwrap();
        save(&mut app, &f);
        no_unplayed_dawsu_file(&f, &app, "update");
        // Replace the set's clap with another sample.
        let clap = app
            .document()
            .unwrap()
            .composer
            .hitsounds()
            .moment(dawsu_hitsounding::MomentId(0))
            .hits()
            .find(|lane| crate::lane_name(lane).starts_with("drum-hitclap"))
            .unwrap()
            .clone();
        app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &clap).unwrap();
        app.replace_lane_sample(&map, &clap, &external).unwrap();
        save(&mut app, &f);
        no_unplayed_dawsu_file(&f, &app, "replace");
        // The layer joins at another volume: a mixed Save.
        app.doc_session.document.as_mut().unwrap().composer.apply("Layer", |h| {
            h.add_hit(dawsu_hitsounding::MomentId(0), layer.clone());
            h.set_hit_volume(dawsu_hitsounding::MomentId(0), &layer, 30);
        });
        save(&mut app, &f);
        no_unplayed_dawsu_file(&f, &app, "mixed");
        // Change the mix.
        app.doc_session.document.as_mut().unwrap().composer.apply("Louder", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &layer, 45));
        save(&mut app, &f);
        no_unplayed_dawsu_file(&f, &app, "change the mix");
        // Delete the hits.
        app.doc_session.document.as_mut().unwrap().composer.apply("Delete", |h| {
            for lane in h.moment(dawsu_hitsounding::MomentId(0)).hits().cloned().collect::<Vec<_>>() {
                h.remove_hit(dawsu_hitsounding::MomentId(0), &lane);
            }
        });
        save(&mut app, &f);
        no_unplayed_dawsu_file(&f, &app, "delete");
        app.save_session().unwrap();
        app.close_document();
        no_unplayed_dawsu_file(&f, &app, "close");
        println!("end state: {:?}", mapset_files(&f));
    }

    #[test]
    fn a_set_placed_and_undone_before_save_writes_nothing() {
        let f = fixture("place-set-undone");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        app.command("undo");
        app.doc_session.document.as_mut().unwrap().composer.add(
            1000.0,
            SampleIdentity::Standard {
                set: dawsu_foundation::SampleSet::Soft,
                sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap),
                index: dawsu_foundation::CustomIndex::new(0),
            },
            100,
            5.0,
        );
        save(&mut app, &f);
        assert_eq!(mapset_files(&f), ["a.osu"]);
        assert!(record_entries(&f).is_empty());
    }

    #[test]
    fn a_changed_snapshot_file_is_never_overwritten_and_the_set_is_copied_again() {
        let f = fixture("place-set-changed");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        std::fs::write(f.map.with_file_name("drum-hitclap2.wav"), wav(1)).unwrap();
        app.seek(1500.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        assert_eq!(std::fs::read(f.map.with_file_name("drum-hitclap2.wav")).unwrap(), wav(1));
        let pending: Vec<_> = app.document().unwrap().pending.files().map(|file| file.name.clone()).collect();
        assert_eq!(pending, ["drum-hitclap3.wav", "drum-hitnormal3.wav"]);
    }

    #[test]
    fn a_failed_copy_leaves_no_file_and_no_record_entry() {
        let f = fixture("place-set-fails");
        // The second member's audio does not decode, so the first file is taken back.
        std::fs::write(
            &f.set,
            set_text("Broken", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)])
                .replace(&dawsu_hitsounding::drums::base64_encode(&wav(4000)), &dawsu_hitsounding::drums::base64_encode(b"not audio")),
        )
        .unwrap();
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        let version = app.document().unwrap().composer.history.version();
        assert!(app.place_sound_set_file(&map, &f.set).is_err());
        assert_eq!(mapset_files(&f), ["a.osu"]);
        assert_eq!(app.document().unwrap().composer.history.version(), version, "nothing placed");
        assert!(app.document().unwrap().pending.files().next().is_none(), "the first file is taken back");
        assert!(record_entries(&f).is_empty());
        let library = f.scratch.path("library").join(LIBRARY_FOLDER);
        assert!(std::fs::read_dir(&library).map_or(true, |mut entries| entries.next().is_none()), "no set left in the library");
    }

    #[test]
    fn without_a_library_placing_asks_for_one_and_a_different_version_in_the_library_is_not_overwritten() {
        let f = fixture("place-set-library");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.shell.preferences.hitsound_library = None;
        assert!(app.place_sound_set_file(&map, &f.set).unwrap_err().contains("hitsound library"));
        app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
        let folder = f.scratch.path("library").join(LIBRARY_FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        let other = set_text("Kick and clap", &[("drum-hitnormal.wav", 1)]);
        std::fs::write(folder.join("older.dawsuset"), &other).unwrap();
        listed(&app);
        assert!(app.place_sound_set_file(&map, &f.set).unwrap_err().contains("another version"));
        assert_eq!(std::fs::read_to_string(folder.join("older.dawsuset")).unwrap(), other);
        assert_eq!(mapset_files(&f), ["a.osu"]);
    }

    // ------------------------------------------------------------ links through Save and reopen

    pub(crate) fn save(app: &mut Application, f: &Fixture) {
        app.save_with_backups(f.scratch.path("backups"));
        wait(app);
        if app.save_problem_review() {
            app.answer_save_review(true);
            wait(app);
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    }

    fn reopen(f: &Fixture) -> Application {
        let mut app = app(f);
        open(&mut app, &f.map);
        app
    }

    fn links(app: &Application) -> Vec<(usize, String)> {
        app.document().unwrap().composer.hitsounds().placements().iter().map(|p| (p.moment.0, p.set_id.clone())).collect()
    }

    fn project_bytes(f: &Fixture) -> Vec<Vec<u8>> {
        let mut files: Vec<_> = walk(&f.scratch.path("projects"));
        files.sort();
        files.into_iter().filter(|p| !p.to_string_lossy().contains("backups")).map(|p| std::fs::read(p).unwrap()).collect()
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| entries.flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_placement_survives_save_a_view_change_another_save_and_reopen() {
        let f = fixture("links-reopen");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        // M1: a session write and a second Save keep the link written by the first.
        app.editor_view.zoom = 0.5;
        app.save_session().unwrap();
        save(&mut app, &f);
        let (osu, project) = (std::fs::read(&f.map).unwrap(), project_bytes(&f));
        save(&mut app, &f);
        assert_eq!((std::fs::read(&f.map).unwrap(), project_bytes(&f)), (osu, project), "saving again changes neither file");
        let reopened = reopen(&f);
        assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
        assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
        assert!(!reopened.is_dirty(), "restoring the link is no edit");
        let p = &reopened.document().unwrap().composer.hitsounds().placements()[0];
        assert_eq!(
            p.applied.iter().map(|a| (crate::lane_name(&a.lane), a.volume, a.added)).collect::<Vec<_>>(),
            [("drum-hitnormal2".to_string(), 60, true), ("drum-hitclap2".to_string(), 60, true)]
        );
    }

    #[test]
    fn a_placement_with_no_object_comes_back_from_the_project_and_in_hs_mode_from_its_circle() {
        for hs in [false, true] {
            let f = fixture(if hs { "links-loose-hs" } else { "links-loose" });
            let mut app = app(&f);
            let map = open(&mut app, &f.map);
            app.set_hs_mode(hs);
            app.seek(1500.0);
            app.place_sound_set_file(&map, &f.set).unwrap();
            save(&mut app, &f);
            if hs {
                // The set saves natively: one circle at the set's index, no rendered mix.
                let text = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
                let circle = text.lines().find(|l| l.starts_with("256,192,1500,")).expect("the circle the set became");
                assert_eq!(circle, "256,192,1500,1,8,3:0:2:60:", "drum hitnormal and clap at index 2, volume 60");
                assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"]);
            }
            let reopened = reopen(&f);
            let hits = reopened.document().unwrap().composer.hitsounds();
            assert_eq!(hits.placements().len(), 1, "hs {hs}: {:?}", reopened.shell.warnings);
            assert_eq!(hits.moment(hits.placements()[0].moment).time().ms(), 1500.0);
            assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
        }
    }

    #[test]
    fn unlinking_with_the_map_unchanged_still_writes_the_project() {
        let f = fixture("links-unlink");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        let osu = std::fs::read(&f.map).unwrap();
        let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
        app.doc_session.document.as_mut().unwrap().composer.unlink_placement(id);
        save(&mut app, &f);
        assert_eq!(std::fs::read(&f.map).unwrap(), osu);
        assert!(links(&reopen(&f)).is_empty());
    }

    #[test]
    fn a_link_comes_back_after_a_save_in_osu_that_left_its_hits_alone() {
        let f = fixture("links-followed");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        let mut edited = std::fs::read(&f.map).unwrap();
        edited.extend(b"300,200,3000,1,0,0:0:0:0:\n");
        std::fs::write(&f.map, &edited).unwrap();
        let stored = project_bytes(&f);
        let mut reopened = reopen(&f);
        assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
        assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
        assert_eq!((std::fs::read(&f.map).unwrap(), project_bytes(&f)), (edited, stored), "opening writes nothing");
        save(&mut reopened, &f);
        assert_eq!(links(&reopen(&f)), [(0, SET_ID.to_string())]);
    }

    #[test]
    fn a_link_that_followed_a_save_in_osu_survives_a_save_that_is_cut_off() {
        let f = fixture("links-followed-then-cut-off");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        // A new circle before it gives the hit's object another number.
        let saved = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
        let edited = saved.replace("256,192,1000,", "300,200,500,1,0,0:0:0:0:\n256,192,1000,");
        std::fs::write(&f.map, &edited).unwrap();
        let mut reopened = reopen(&f);
        assert_eq!(links(&reopened), [(1, SET_ID.to_string())]);
        // What a Save stores before it writes the map. Then the power goes out.
        let project = reopened.doc_session.project.as_mut().unwrap();
        let mut settings = project.settings.clone();
        settings.sound_sets.as_mut().unwrap().stage(edited.as_bytes(), Default::default());
        project.save(settings).unwrap();
        drop(reopened);
        let again = reopen(&f);
        assert_eq!(links(&again), [(1, SET_ID.to_string())], "{:?}", again.shell.warnings);
        assert!(again.shell.warnings.is_empty(), "{:?}", again.shell.warnings);
    }

    #[test]
    fn a_new_offset_moves_the_link_of_an_object_and_not_that_of_a_loose_hit() {
        let f = fixture("links-offset");
        let mut text = String::from_utf8(MAP.to_vec()).unwrap();
        (2..6).for_each(|n| text.push_str(&format!("256,192,{n}000,1,0,0:0:0:0:\n")));
        std::fs::write(&f.map, &text).unwrap();
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        // Layered hits on the circles say by how much the map moved.
        app.doc_session.document.as_mut().unwrap().composer.apply("Layers", |hits| {
            for id in 1..5 {
                let clap = dawsu_hitsounding::rules::lane_identity("Skin|soft-hitclap").unwrap();
                hits.add_hit_with_volume(MomentId(id), clap, 30);
            }
        });
        for time in [1000.0, 1500.0] {
            app.seek(time);
            app.place_sound_set_file(&map, &f.set).unwrap();
        }
        save(&mut app, &f);
        let saved = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
        std::fs::write(&f.map, crate::tests::moved_in_osu(&saved, 6)).unwrap();
        let reopened = reopen(&f);
        let hits = reopened.document().unwrap().composer.hitsounds();
        let times: Vec<_> = hits.placements().iter().map(|p| hits.moment(p.moment).time().ms()).collect();
        assert_eq!(times, [1006.0, 1500.0], "{:?}", reopened.shell.warnings);
    }

    #[test]
    fn a_hit_changed_in_osu_keeps_its_sound_drops_the_link_warns_and_keeps_the_record() {
        let f = fixture("links-changed");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        let saved = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
        assert!(saved.contains("256,192,1000,1,8,3:0:2:60:"), "the set's hitnormal replaced the circle's (D6), so it saved natively: {saved}");
        std::fs::write(&f.map, saved.replace("256,192,1000,1,8,3:0:2:60:", "256,192,1000,1,2,2:0:0:60:")).unwrap();
        let reopened = reopen(&f);
        assert!(links(&reopened).is_empty());
        assert!(reopened.shell.warnings.iter().any(|w| w.contains("Link not restored") && w.contains("00:01.000")), "{:?}", reopened.shell.warnings);
        let hits = reopened.document().unwrap().composer.hitsounds();
        assert_eq!(
            hits.moment(dawsu_hitsounding::MomentId(0)).hits().map(crate::lane_name).collect::<Vec<_>>(),
            ["soft-hitnormal", "soft-hitwhistle"],
            "what osu! saved stays"
        );
        assert!(!reopened.doc_session.project.as_ref().unwrap().settings.sound_sets.as_ref().unwrap().is_empty(), "the record is kept");
    }

    #[test]
    fn an_old_project_without_the_field_loads() {
        let settings: crate::project::SessionSettings = serde_json::from_str(r#"{"song_offset":0,"zoom":0.3}"#).unwrap();
        assert!(settings.sound_sets.is_none());
        let json = serde_json::to_value(crate::project::SessionSettings::default()).unwrap();
        assert!(json.get("sound_sets").is_none(), "no field is written without links");
    }

    #[test]
    fn without_a_project_save_refuses_rather_than_drop_the_link() {
        let f = fixture("links-no-project");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        app.doc_session.project = None;
        app.save_with_backups(f.scratch.path("backups"));
        wait(&mut app);
        assert!(app.shell.error.as_deref().is_some_and(|e| e.contains("editor project")), "{:?}", app.shell.error);
        assert_eq!(std::fs::read(&f.map).unwrap(), MAP);
    }

    #[test]
    fn gain_recovery_keeps_a_placed_moment_at_one_volume_only_when_the_save_mixes_it() {
        let f = fixture("links-gain-recovery");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        let pending = app.document().unwrap().pending.clone();
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let moment = composer.hitsounds().placements()[0].moment;
        composer.apply("One volume", |h| h.set_volume(moment, 60));
        let hits = composer.hitsounds();
        assert!(!hits.moment(moment).has_hit_volume_overrides());
        let defaults = f.scratch.path("defaults");
        std::fs::create_dir(&defaults).unwrap();
        std::fs::write(defaults.join("normal-hitnormal.wav"), wav(100)).unwrap();
        let circle = match hits.moment(moment).place() {
            dawsu_hitsounding::Place::Circle(id) => (id.line(), None),
            other => panic!("{other:?}"),
        };
        let read = |mixed: &crate::gain_recovery::Locations| {
            crate::gain_recovery::Captured::read(hits, map.parent().unwrap(), &pending, &defaults, mixed).unwrap().needs_recovery()
        };
        assert!(read(&[circle].into()), "a placed moment the Save mixes");
        assert!(!read(&Default::default()), "a placed moment written natively needs no record");
    }

    #[test]
    fn a_recovery_copy_carries_the_links_of_the_working_hits_and_of_the_last_save() {
        for reopened in [false, true] {
            let f = fixture("links-recovery");
            let mut app = app(&f);
            let map = open(&mut app, &f.map);
            app.seek(1500.0);
            app.place_sound_set_file(&map, &f.set).unwrap();
            save(&mut app, &f);
            if reopened {
                app = reopen(&f);
            }
            app.seek(2000.0);
            app.place_sound_set_file(&map, &f.set).unwrap();
            app.poll();
            let offer = app.write_recovery_copy().unwrap().unwrap();
            let mut restored = Application::create(crate::Preferences::default(), false, None, None, false, f.scratch.path("data"));
            restored.doc_session.project_root = app.doc_session.project_root.clone();
            restored.restore_recovery(&offer.id).unwrap();
            wait(&mut restored);
            assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
            let times = |app: &Application| {
                let hits = app.document().unwrap().composer.hitsounds();
                hits.placements().iter().map(|p| hits.moment(p.moment).time().ms()).collect::<Vec<_>>()
            };
            assert_eq!(times(&restored), [1500.0, 2000.0]);
            restored.command("undo");
            assert_eq!(times(&restored), [1500.0], "undo returns to the last Save, with its link");
        }
    }

    #[test]
    fn a_link_of_an_earlier_version_of_the_file_does_not_count_twice_after_a_crash() {
        for followed in [true, false] {
            let f = fixture("links-recovery-changed");
            let mut app = app(&f);
            let map = open(&mut app, &f.map);
            app.seek(1000.0);
            app.place_sound_set_file(&map, &f.set).unwrap();
            save(&mut app, &f);
            let saved = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
            let osu = if followed { format!("{saved}300,200,3000,1,0,0:0:0:0:\n") } else { saved.replace(",1,8,3:0:2:60:", ",1,2,2:0:0:60:") };
            std::fs::write(&f.map, osu).unwrap();
            // The link is live on the changed file, and the project has it for the earlier one.
            let mut app = reopen(&f);
            assert_eq!(links(&app).len(), usize::from(followed));
            if !followed {
                app.seek(1000.0);
                app.place_sound_set_file(&map, &f.set).unwrap();
            }
            app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |hits| {
                let loose = hits.add_moment(dawsu_foundation::SongTime::from_ms(2000.0), 50);
                hits.add_hit(loose, dawsu_hitsounding::rules::lane_identity("Skin|soft-hitclap").unwrap());
            });
            app.poll();
            let offer = app.write_recovery_copy().unwrap().unwrap();
            let mut restored = Application::create(crate::Preferences::default(), false, None, None, false, f.scratch.path("data"));
            restored.doc_session.project_root = app.doc_session.project_root.clone();
            restored.restore_recovery(&offer.id).unwrap();
            wait(&mut restored);
            assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
            save(&mut restored, &f);
            assert_eq!(links(&reopen(&f)), [(0, SET_ID.to_string())], "followed {followed}");
        }
    }

    #[test]
    fn a_placement_whose_hits_were_all_deleted_is_not_recorded_and_reopens_without_a_warning() {
        let f = fixture("links-deleted");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        app.doc_session.document.as_mut().unwrap().composer.remove_selected();
        assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1, "the link outlives its hits until Save");
        save(&mut app, &f);
        let reopened = reopen(&f);
        assert!(links(&reopened).is_empty());
        assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
    }

    #[test]
    fn a_partly_deleted_set_on_an_object_keeps_its_link() {
        let f = fixture("links-partly-deleted");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let clap = composer.hitsounds().placements()[0].applied[1].lane.clone();
        composer.selected.replace([dawsu_editor_composer::HitKey { moment: 0, lane: clap }]);
        composer.remove_selected();
        save(&mut app, &f);
        let reopened = reopen(&f);
        assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
        assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
    }

    #[test]
    fn removing_every_lane_a_placement_added_says_its_link_no_longer_applies_and_undo_restores_it() {
        let f = fixture("links-removed-lanes");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        let added: Vec<_> = app.document().unwrap().composer.hitsounds().placements()[0].applied.iter().filter(|a| a.added).map(|a| a.lane.clone()).collect();
        assert_eq!(added.len(), 2);
        let remove = |app: &mut Application, lane: &SampleIdentity| {
            let revision = app.document().unwrap().composer.history.version();
            app.delete_lane(&map, lane, revision).unwrap();
        };
        let live = |app: &Application| live_placements(app.document().unwrap().composer.hitsounds());
        // One of its lanes left: the link still applies.
        remove(&mut app, &added[0]);
        assert_eq!(app.shell.status, "Removed Normal 2 and 1 hit. Undo restores them.");
        assert_eq!(live(&app), 1);
        remove(&mut app, &added[1]);
        assert_eq!(app.shell.status, "Removed Clap 2 and 1 hit. 1 saved hit link no longer applies. Undo restores them.");
        assert_eq!(live(&app), 0);
        app.command("undo");
        assert_eq!(live(&app), 1);
        assert_eq!(links(&app), [(0, SET_ID.to_string())]);
    }

    // ------------------------------------------------------------ D6b: additions only

    /// A soft map with a soft hitnormal file in the mapset, circles at 1000 and 1500, and a set
    /// holding only a drum clap at the map's volume.
    fn additions_fixture(name: &str) -> Fixture {
        let scratch = Scratch::new(name);
        let mapset = scratch.path("mapset");
        std::fs::create_dir(&mapset).unwrap();
        let map = mapset.join("a.osu");
        std::fs::write(
            &map,
            b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,2,1,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n",
        )
        .unwrap();
        std::fs::write(mapset.join("soft-hitnormal.wav"), wav(500)).unwrap();
        let set = scratch.path("Clap.dawsuset");
        std::fs::write(&set, set_text_at("Clap", &[("drum-hitclap.wav", 4000)], 70)).unwrap();
        Fixture { scratch, map, set }
    }

    #[test]
    fn d6b_an_additions_only_set_copies_the_moments_hitnormal_to_its_index_and_saves_natively() {
        for hs in [false, true] {
            let f = additions_fixture(if hs { "d6b-hs" } else { "d6b" });
            let mut app = app(&f);
            let map = open(&mut app, &f.map);
            app.set_hs_mode(hs);
            app.seek(1000.0);
            app.place_sound_set_file(&map, &f.set).unwrap();
            assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav"]);
            assert_eq!(bytes_of(&app, &f, "soft-hitnormal2.wav"), wav(500), "the moment's own hitnormal sound");
            let hits = app.document().unwrap().composer.hitsounds();
            let moment = hits.moment(dawsu_hitsounding::MomentId(0));
            assert_eq!(moment.hits().map(crate::lane_name).collect::<Vec<_>>(), ["soft-hitnormal2", "drum-hitclap2"]);
            assert_eq!(moment.hit_volume(&dawsu_hitsounding::rules::read_sample_file_name("soft-hitnormal2.wav").unwrap()), 70);
            app.command("undo");
            assert!(
                app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).hits().map(crate::lane_name).eq(["soft-hitnormal"]),
                "one undo step"
            );
            app.command("redo");
            save(&mut app, &f);
            assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav"], "hs {hs}: no rendered mix");
            let written = crate::Document::read(&f.map).unwrap();
            let decoded = written.composer.hitsounds().moment(dawsu_hitsounding::MomentId(0));
            assert_eq!(decoded.hits().map(crate::lane_name).collect::<Vec<_>>(), ["soft-hitnormal2", "drum-hitclap2"], "hs {hs}: plain osu! hitsounds");
            assert_eq!(links(&reopen(&f)), [(0, SET_ID.to_string())]);
        }
    }

    #[test]
    fn d6b_the_copied_hitnormal_is_reused_by_its_checksum() {
        let f = additions_fixture("d6b-reuse");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        app.seek(1500.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav"], "no new file");
        assert!(
            app.document()
                .unwrap()
                .composer
                .hitsounds()
                .moment(dawsu_hitsounding::MomentId(1))
                .hits()
                .map(crate::lane_name)
                .eq(["soft-hitnormal2", "drum-hitclap2"])
        );
        // A changed copy in the mapset is never overwritten: the whole set goes to a new index.
        save(&mut app, &f);
        std::fs::write(f.map.with_file_name("soft-hitnormal2.wav"), wav(1)).unwrap();
        app.command("undo");
        app.place_sound_set_file(&map, &f.set).unwrap();
        assert_eq!(std::fs::read(f.map.with_file_name("soft-hitnormal2.wav")).unwrap(), wav(1));
        assert_eq!(
            editor_files(&app, &f),
            ["a.osu", "drum-hitclap2.wav", "drum-hitclap3.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav", "soft-hitnormal3.wav"]
        );
    }

    #[test]
    fn d6b_a_moment_with_no_hitnormal_copies_nothing_extra() {
        let f = additions_fixture("d6b-none");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(2000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "soft-hitnormal.wav"]);
    }

    // ------------------------------------------------------------ checks before writes

    #[test]
    fn a_refused_placement_leaves_no_file_behind() {
        let f = fixture("place-refused");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        // A changed copy would make a new snapshot; placing on the same moment is refused first.
        std::fs::write(f.map.with_file_name("drum-hitnormal2.wav"), wav(1)).unwrap();
        app.place_sound_set_file(&map, &f.set).unwrap();
        assert!(app.shell.status.contains("already placed"), "{}", app.shell.status);
        assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"]);
        // A refusal before any write also leaves the library alone.
        let g = fixture("place-refused-library");
        let mut other = app_for(&g);
        let map = open(&mut other, &g.map);
        std::fs::write(&g.set, b"{}").unwrap();
        assert!(other.place_sound_set_file(&map, &g.set).is_err());
        assert!(!g.scratch.path("library").join(LIBRARY_FOLDER).exists());
        assert_eq!(mapset_files(&g), ["a.osu"]);
    }

    #[test]
    fn a_skin_hitnormal_with_no_default_file_plays_the_shipped_sound() {
        let f = fixture("d6b-skin-missing");
        std::fs::write(&f.set, set_text("Clap", &[("drum-hitclap.wav", 4000)])).unwrap();
        let mut app = app(&f);
        app.shell.preferences.default_samples = f.scratch.path("no-defaults");
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        // As with a chosen default sounds folder, the moment's hitnormal is kept as its own file.
        assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "normal-hitnormal2.wav"]);
        assert_eq!(bytes_of(&app, &f, "normal-hitnormal2.wav"), shipped("normal-hitnormal.wav"));
        assert!(!app.shell.status.contains("saves as a mix"), "{}", app.shell.status);
        assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1);
    }

    #[test]
    fn a_set_file_over_96_mb_is_refused_before_it_is_read() {
        let f = fixture("set-too-large");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        let big = f.scratch.path("big.dawsuset");
        std::fs::File::create(&big).unwrap().set_len(MAX_SET_BYTES + 1).unwrap();
        assert!(app.place_sound_set_file(&map, &big).unwrap_err().contains("over 96 MB"));
    }

    // ------------------------------------------------------------ slice 2: save selection, library list

    /// A map whose circle at 1000 plays drum hitnormal and clap at index 2, volume 50, with both
    /// files in the mapset; a soft whistle from the skin is added at volume 80, and the three hits
    /// are selected. The skin's sounds are in `defaults`.
    fn selection_fixture(name: &str) -> (Fixture, Application, PathBuf) {
        let f = fixture(name);
        std::fs::write(&f.map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,8,3:0:2:50:\n256,192,1500,1,0,0:0:0:0:\n").unwrap();
        std::fs::write(f.map.with_file_name("drum-hitnormal2.wav"), wav(8000)).unwrap();
        std::fs::write(f.map.with_file_name("drum-hitclap2.wav"), wav(4000)).unwrap();
        let defaults = f.scratch.path("defaults");
        std::fs::create_dir(&defaults).unwrap();
        std::fs::write(defaults.join("soft-hitwhistle.wav"), wav(300)).unwrap();
        std::fs::create_dir(f.scratch.path("library")).unwrap();
        let mut app = app(&f);
        app.shell.preferences.default_samples = defaults;
        let map = open(&mut app, &f.map);
        let whistle = skin_lane("soft-hitwhistle");
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.apply("Whistle", |h| h.add_hit_with_volume(dawsu_hitsounding::MomentId(0), whistle.clone(), 80));
        let keys: Vec<_> = composer
            .hitsounds()
            .moment(dawsu_hitsounding::MomentId(0))
            .hits()
            .map(|lane| dawsu_editor_composer::HitKey { moment: 0, lane: lane.clone() })
            .collect();
        assert_eq!(keys.len(), 3);
        composer.selected.replace(keys);
        (f, app, map)
    }

    /// The bytes of a default sound dawsu! ships.
    fn shipped(name: &str) -> Vec<u8> {
        std::fs::read(crate::default_sounds::path(name).unwrap()).unwrap()
    }

    fn skin_lane(name: &str) -> SampleIdentity {
        match dawsu_hitsounding::rules::read_sample_file_name(&format!("{name}.wav")).unwrap() {
            SampleIdentity::Standard { set, sound, .. } => SampleIdentity::Standard { set, sound, index: dawsu_foundation::CustomIndex::new(0) },
            other => other,
        }
    }

    /// The library set named `name`.
    fn saved(f: &Fixture, name: &str) -> SoundSet {
        library_files(f)
            .into_iter()
            .map(|file| read_dawsuset(&std::fs::read_to_string(f.scratch.path("library").join(LIBRARY_FOLDER).join(file)).unwrap()).unwrap())
            .find(|set| set.name == name)
            .unwrap_or_else(|| panic!("no set named {name}"))
    }

    #[allow(clippy::disallowed_methods)]
    fn library_files(f: &Fixture) -> Vec<String> {
        let mut files = list_folder(&f.scratch.path("library").join(LIBRARY_FOLDER)).unwrap_or_default();
        files.sort();
        files
    }

    #[test]
    fn saving_the_selection_writes_a_set_with_each_hits_sample_role_and_volume_and_changes_no_hit() {
        let (f, mut app, map) = selection_fixture("save-set");
        let version = app.document().unwrap().composer.history.version();
        let dirty = app.is_dirty();
        app.save_sound_set_from_selection(&map, "  Kick: clap/whistle ").unwrap();
        let set = saved(&f, "Kick: clap/whistle");
        assert_eq!(library_files(&f), [format!("Kick_ clap_whistle-{}.dawsuset", set.id)], "characters a file name can't hold become _");
        assert_eq!(set.name, "Kick: clap/whistle");
        let mut members: Vec<_> = set.members.iter().map(|m| (m.slot.as_str(), m.volume, m.audio.clone(), m.original_key.as_str(), m.lane.key())).collect();
        members.sort();
        assert_eq!(
            members,
            [
                ("drum-hitclap", 50, wav(4000), "BeatmapFile|drum-hitclap2.wav", "BeatmapFile|drum-hitclap2.wav".to_string()),
                ("drum-hitnormal", 50, wav(8000), "BeatmapFile|drum-hitnormal2.wav", "BeatmapFile|drum-hitnormal2.wav".to_string()),
                ("soft-hitwhistle", 80, wav(300), "Skin|soft-hitwhistle", "Skin|soft-hitwhistle".to_string()),
            ]
        );
        // The hits stay ordinary hits: no undo step, no link, nothing to save.
        let document = app.document().unwrap();
        assert_eq!(document.composer.history.version(), version);
        assert!(document.composer.hitsounds().placements().is_empty());
        assert_eq!(app.is_dirty(), dirty);
        assert!(app.shell.status.contains("Kick: clap/whistle"), "{}", app.shell.status);
        // Two sets saved from the same hits get their own ids.
        app.save_sound_set_from_selection(&map, "Again").unwrap();
        let again = saved(&f, "Again");
        assert_ne!(again.id, set.id);
        assert!(again.members.iter().all(|m| set.members.iter().all(|n| n.id != m.id)));
    }

    #[test]
    fn a_name_the_library_already_has_is_refused_and_the_file_is_never_overwritten() {
        let (f, mut app, map) = selection_fixture("save-set-clash");
        app.save_sound_set_from_selection(&map, "Kick").unwrap();
        let path = f.scratch.path("library").join(LIBRARY_FOLDER).join(&library_files(&f)[0]);
        let first = std::fs::read(&path).unwrap();
        for name in ["Kick", "kick", " KICK "] {
            assert!(matches!(app.save_sound_set_from_selection(&map, name), Err(SaveSetError::NameTaken(_))), "{name}");
        }
        assert_eq!(std::fs::read(&path).unwrap(), first);
        // A set of that name in a file of another name counts too.
        std::fs::rename(&path, path.with_file_name("old.dawsuset")).unwrap();
        assert!(matches!(app.save_sound_set_from_selection(&map, "Kick"), Err(SaveSetError::NameTaken(_))));
        assert_eq!(library_files(&f), ["old.dawsuset"]);
    }

    #[test]
    fn saving_needs_a_library_and_sounds_at_one_time_that_can_be_read() {
        let (f, mut app, map) = selection_fixture("save-set-refused");
        let refused = |app: &mut Application| match app.save_sound_set_from_selection(&map, "Set") {
            Err(SaveSetError::Refused(why)) => why,
            other => panic!("{other:?}"),
        };
        app.shell.preferences.hitsound_library = None;
        assert!(refused(&mut app).contains("hitsound library"));
        app.shell.preferences.hitsound_library = Some(f.scratch.path("gone"));
        assert_eq!(refused(&mut app), format!("Hitsound library folder not found: {}", f.scratch.path("gone").display()));
        app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
        app.jobs.busy = true;
        assert!(refused(&mut app).contains("Finish"));
        app.jobs.busy = false;
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let mut keys: Vec<_> = composer.selected.items().iter().cloned().collect();
        composer.apply("Clap at 1500", |h| h.add_hit(dawsu_hitsounding::MomentId(1), skin_lane("soft-hitclap")));
        keys.push(dawsu_editor_composer::HitKey { moment: 1, lane: skin_lane("soft-hitclap") });
        composer.selected.replace(keys);
        assert!(refused(&mut app).contains("one time"));
        app.doc_session.document.as_mut().unwrap().composer.selected.replace([]);
        assert!(refused(&mut app).contains("Select"));
        // A skin sound the default samples don't have: osu!'s own sound, shipped with dawsu!.
        app.doc_session.document.as_mut().unwrap().composer.selected.replace([dawsu_editor_composer::HitKey { moment: 1, lane: skin_lane("soft-hitclap") }]);
        app.save_sound_set_from_selection(&map, "Shipped clap").unwrap();
        let set = saved(&f, "Shipped clap");
        assert_eq!(
            set.members.iter().map(|m| (m.lane.key(), m.audio.clone())).collect::<Vec<_>>(),
            [("Skin|soft-hitclap".to_string(), shipped("soft-hitclap.wav"))]
        );
        // A numbered sound whose file is missing plays the skin's sound: the default samples'
        // file when they have it, else the shipped one.
        std::fs::remove_file(f.map.with_file_name("drum-hitclap2.wav")).unwrap();
        let mut app = super::tests::app(&f);
        app.shell.preferences.default_samples = f.scratch.path("defaults");
        let map = open(&mut app, &f.map);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let clap = composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).hits().find(|l| crate::lane_name(l) == "drum-hitclap2").unwrap().clone();
        composer.selected.replace([dawsu_editor_composer::HitKey { moment: 0, lane: clap }]);
        app.save_sound_set_from_selection(&map, "Shipped").unwrap();
        let set = saved(&f, "Shipped");
        assert_eq!(
            set.members.iter().map(|m| (m.lane.key(), m.audio.clone())).collect::<Vec<_>>(),
            [("Skin|drum-hitclap".to_string(), shipped("drum-hitclap.wav"))]
        );
        std::fs::write(f.scratch.path("defaults").join("drum-hitclap.wav"), wav(11)).unwrap();
        app.save_sound_set_from_selection(&map, "Set").unwrap();
        let set = saved(&f, "Set");
        assert_eq!(set.members.iter().map(|m| (m.lane.key(), m.audio.clone())).collect::<Vec<_>>(), [("Skin|drum-hitclap".to_string(), wav(11))]);
    }

    #[test]
    fn a_skin_sound_that_is_not_a_wav_file_is_refused() {
        let (f, mut app, map) = selection_fixture("save-set-ogg-skin");
        let defaults = f.scratch.path("defaults");
        std::fs::remove_file(defaults.join("soft-hitwhistle.wav")).unwrap();
        std::fs::write(defaults.join("soft-hitwhistle.ogg"), b"OggS").unwrap();
        match app.save_sound_set_from_selection(&map, "Set") {
            Err(SaveSetError::Refused(why)) => assert!(why.contains("soft-hitwhistle") && why.contains(".wav"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_sound_at_index_1_with_no_file_is_the_skins_sound_and_can_be_saved() {
        let f = fixture("save-set-index-1");
        std::fs::write(
            &f.map,
            b"osu file format v14
[General]
Mode:0
[TimingPoints]
0,500,4,1,1,70,1,0
[HitObjects]
256,192,1000,1,0,0:0:0:0:
",
        )
        .unwrap();
        let defaults = f.scratch.path("defaults");
        std::fs::create_dir(&defaults).unwrap();
        std::fs::write(defaults.join("normal-hitnormal.wav"), wav(700)).unwrap();
        std::fs::create_dir(f.scratch.path("library")).unwrap();
        let mut app = app(&f);
        app.shell.preferences.default_samples = defaults;
        let map = open(&mut app, &f.map);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let lane = composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).hits().next().unwrap().clone();
        assert!(matches!(lane, SampleIdentity::Standard { index, .. } if index.get() == 1), "{lane:?}");
        composer.selected.replace([dawsu_editor_composer::HitKey { moment: 0, lane }]);
        app.save_sound_set_from_selection(&map, "Plain").unwrap();
        let set = saved(&f, "Plain");
        assert_eq!(
            set.members.iter().map(|m| (m.lane.key(), m.original_key.as_str(), m.audio.clone())).collect::<Vec<_>>(),
            [("Skin|normal-hitnormal".to_string(), "Skin|normal-hitnormal", wav(700))]
        );
    }

    fn write_library_set(f: &Fixture, file: &str, id: &str, name: &str, sounds: usize) {
        let folder = f.scratch.path("library").join(LIBRARY_FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        let frames: Vec<_> = [("drum-hitnormal.wav", 1), ("drum-hitclap.wav", 2), ("drum-hitfinish.wav", 3)].into_iter().take(sounds).collect();
        std::fs::write(folder.join(file), set_text(name, &frames).replace(SET_ID, id)).unwrap();
    }

    const OTHER_ID: &str = "1c0ffee0-0000-4000-8000-000000000001";
    const THIRD_ID: &str = "1c0ffee0-0000-4000-8000-000000000002";

    #[test]
    fn the_library_lists_this_maps_sets_first_then_the_rest_by_name_and_flags_duplicate_ids() {
        let f = fixture("library-list");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.shell.preferences.hitsound_library = None;
        assert!(!app.sound_set_library().unwrap().configured);
        app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
        assert!(app.sound_set_library().unwrap_err().starts_with("Hitsound library folder not found: "), "the library folder is gone");
        std::fs::create_dir(f.scratch.path("library")).unwrap();
        assert_eq!(listed(&app).sets, [], "no Sound sets folder yet is an empty list");
        write_library_set(&f, "zz kick.dawsuset", SET_ID, "Kick and clap", 2);
        write_library_set(&f, "b.dawsuset", OTHER_ID, "Bell", 1);
        write_library_set(&f, "c.dawsuset", THIRD_ID, "Crash", 3);
        write_library_set(&f, "c copy.dawsuset", THIRD_ID, "Crash", 3);
        std::fs::write(f.scratch.path("library").join(LIBRARY_FOLDER).join("broken.dawsuset"), "{}").unwrap();
        app.seek(1000.0);
        listed(&app);
        app.place_library_sound_set(&map, SET_ID).unwrap();
        let library = listed(&app);
        assert_eq!(library.unreadable, ["broken.dawsuset"], "a file that can't be read is listed by name");
        let sets: Vec<_> = library.sets.into_iter().map(|s| (s.name, s.sounds, s.in_map, s.duplicate)).collect();
        assert_eq!(
            sets,
            [("Kick and clap".to_string(), 2, true, false), ("Bell".to_string(), 1, false, false), ("Crash".to_string(), 3, false, true),],
            "a duplicate id is listed once, with a warning"
        );
        assert_eq!(library_files(&f).len(), 5, "placing from the library copies nothing into it");
        // A duplicate id can't be placed.
        app.seek(2000.0);
        let refused = app.place_library_sound_set(&map, THIRD_ID).unwrap_err();
        assert!(refused.contains("Crash"), "{refused}");
        assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1);
        assert!(app.place_library_sound_set(&map, "1c0ffee0-0000-4000-8000-000000000009").is_err(), "an id no file holds");
        // Browsing to either file, or to an outside copy, is refused too.
        let folder = f.scratch.path("library").join(LIBRARY_FOLDER);
        let outside = f.scratch.path("outside.dawsuset");
        std::fs::copy(folder.join("c.dawsuset"), &outside).unwrap();
        for file in [folder.join("c.dawsuset"), outside] {
            assert!(app.place_sound_set_file(&map, &file).unwrap_err().contains("Two library files contain \"Crash\""), "{file:?}");
        }
        assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 1);
    }

    /// The library list once the background reads are done.
    fn listed(app: &Application) -> SoundSetLibrary {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let library = app.sound_set_library().unwrap();
            if !library.reading {
                return library;
            }
            assert!(Instant::now() < deadline, "the library is still being read");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_list_reads_no_file_itself_and_reads_a_failed_file_again() {
        let f = fixture("library-background");
        std::fs::create_dir_all(f.scratch.path("library").join(LIBRARY_FOLDER)).unwrap();
        write_library_set(&f, "a.dawsuset", SET_ID, "Kick and clap", 2);
        let broken = f.scratch.path("library").join(LIBRARY_FOLDER).join("later.dawsuset");
        // Broken and fixed contents of the same size, written with the same modified time.
        let fixed = set_text("Later", &[("drum-hitclap.wav", 9)]).replace(SET_ID, OTHER_ID);
        std::fs::write(&broken, format!("{{{}", " ".repeat(fixed.len() - 1))).unwrap();
        let modified = std::fs::metadata(&broken).unwrap().modified().unwrap();
        let mut app = app(&f);
        open(&mut app, &f.map);
        let first = app.sound_set_library().unwrap();
        assert!(first.reading && first.sets.is_empty(), "a cold list returns at once and reads in the background: {first:?}");
        let library = listed(&app);
        assert_eq!((library.sets.len(), library.unreadable.clone()), (1, vec!["later.dawsuset".to_string()]));
        // The broken file is fixed with the same time and size: it is read again, not remembered.
        std::fs::write(&broken, &fixed).unwrap();
        assert_eq!(std::fs::metadata(&broken).unwrap().len() as usize, fixed.len());
        std::fs::File::options().write(true).open(&broken).unwrap().set_modified(modified).unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        while listed(&app).sets.len() < 2 {
            assert!(Instant::now() < deadline, "the fixed file is read again");
            std::thread::sleep(Duration::from_millis(5));
        }
        // A deleted file leaves the index.
        std::fs::remove_file(&broken).unwrap();
        assert_eq!(listed(&app).sets.len(), 1);
        assert!(!index_holds(&broken));
    }

    #[test]
    fn a_sound_selected_twice_at_one_time_goes_in_once_or_is_refused_at_two_volumes() {
        let (f, _, _) = selection_fixture("save-set-twice");
        std::fs::write(&f.map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,8,3:0:2:50:\n100,100,1000,1,8,3:0:2:50:\n").unwrap();
        let mut app = super::tests::app(&f);
        let map = open(&mut app, &f.map);
        assert_eq!(app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(1)).time().ms(), 1000.0);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let keys: Vec<_> = [0, 1]
            .into_iter()
            .flat_map(|m| {
                composer
                    .hitsounds()
                    .moment(dawsu_hitsounding::MomentId(m))
                    .hits()
                    .map(move |lane| dawsu_editor_composer::HitKey { moment: m, lane: lane.clone() })
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(keys.len(), 4);
        composer.selected.replace(keys);
        app.save_sound_set_from_selection(&map, "Twice").unwrap();
        let file = library_files(&f).into_iter().find(|n| n.starts_with("Twice-")).unwrap();
        let set = read_dawsuset(&std::fs::read_to_string(f.scratch.path("library").join(LIBRARY_FOLDER).join(file)).unwrap()).unwrap();
        assert_eq!(set.members.len(), 2, "each sound once");
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let clap = composer.hitsounds().moment(dawsu_hitsounding::MomentId(1)).hits().find(|l| crate::lane_name(l) == "drum-hitclap2").unwrap().clone();
        composer.apply("Quieter", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(1), &clap, 20));
        match app.save_sound_set_from_selection(&map, "Twice again") {
            Err(SaveSetError::Refused(why)) => assert_eq!(why, "drum-hitclap2 is selected twice at this time."),
            other => panic!("{other:?}"),
        }
    }

    // ------------------------------------------------------------ links: mixes, kept links, left-out moments

    fn set_with_volumes(name: &str, members: &[(&str, i16, i32)]) -> String {
        let members = members
            .iter()
            .enumerate()
            .map(|(i, (lane, frame, volume))| SetMember {
                id: format!("aaaaaaaa-0000-4000-8000-{i:012}"),
                original_key: format!("BeatmapFile|{lane}"),
                lane: SetLane { source: SetSource::File, name: lane.to_string(), missing: false, kept: Kept::default() },
                slot: lane.trim_end_matches(".wav").to_string(),
                volume: *volume,
                audio: wav(*frame),
                kept: Kept::default(),
            })
            .collect();
        write_dawsuset(&SoundSet { id: SET_ID.into(), name: name.into(), members, library_id: None, kept: Kept::default() }).unwrap()
    }

    fn sounds_at(app: &Application, moment: usize) -> Vec<(String, i32)> {
        let m = app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(moment));
        m.hits().map(|l| (crate::lane_name(l), m.hit_volume(l))).collect()
    }

    #[test]
    fn a_set_saved_as_a_mix_reopens_with_its_sounds_and_a_link_whose_hits_changed_is_kept_until_they_come_back() {
        let f = fixture("links-mixed");
        std::fs::write(&f.set, set_with_volumes("Kick and clap", &[("drum-hitnormal.wav", 8000, 60), ("drum-hitclap.wav", 4000, 30)])).unwrap();
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        // The set's copies are mix sources: they stay in dawsu!'s data folder.
        assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap3.wav", "drum-hitnormal3.wav"], "the hitnormal and clap merged at one index");
        // Saving again with nothing changed writes no project record and keeps no new backup.
        let (project, backups) = (project_bytes(&f), walk(&f.scratch.path("projects")).len());
        save(&mut app, &f);
        assert_eq!((project_bytes(&f), walk(&f.scratch.path("projects")).len()), (project, backups));
        let reopened = reopen(&f);
        assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
        assert_eq!(sounds_at(&reopened, 0), [("drum-hitnormal2".to_string(), 60), ("drum-hitclap2".to_string(), 30)]);
        // A copied sample changed (its kept copy in dawsu!'s data folder): gain recovery can't put
        // the sounds back, so neither can the link.
        let clap = reopened.document().unwrap().pending.get("drum-hitclap2.wav").unwrap().path.clone();
        let original = std::fs::read(&clap).unwrap();
        std::fs::write(&clap, wav(1)).unwrap();
        let mut changed = reopen(&f);
        assert!(links(&changed).is_empty());
        assert!(changed.shell.warnings.iter().any(|w| w.contains("Link not restored")), "{:?}", changed.shell.warnings);
        // The next Save must preserve the link and its source recovery record together.
        let before = project_bytes(&f);
        changed.save_with_backups(f.scratch.path("backups"));
        wait(&mut changed);
        assert!(changed.shell.error.as_deref().is_some_and(|e| e.contains("protect editable hits")));
        assert_eq!(project_bytes(&f), before);
        let record = serde_json::to_value(changed.doc_session.project.as_ref().unwrap().settings.sound_sets.as_ref().unwrap()).unwrap();
        assert_eq!(record["current"]["placements"].as_array().map(Vec::len), Some(1), "{record}");
        assert!(reopen(&f).shell.warnings.iter().any(|w| w.contains("Link not restored")), "still named on the next open");
        std::fs::write(&clap, original).unwrap();
        let recovered = reopen(&f);
        assert_eq!(links(&recovered), links(&reopened));
        assert_eq!(sounds_at(&recovered, 0), sounds_at(&reopened, 0));
    }

    #[test]
    fn a_set_saved_only_as_mix_sources_is_reused_after_reopen() {
        let f = fixture("links-mixed-reuse");
        std::fs::write(&f.set, set_with_volumes("Kick and clap", &[("drum-hitnormal.wav", 8000, 60), ("drum-hitclap.wav", 4000, 30)])).unwrap();
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap3.wav", "drum-hitnormal3.wav"]);
        let mut reopened = reopen(&f);
        settle(&mut reopened);
        let id = reopened.document().unwrap().composer.hitsounds().placements()[0].id;
        reopened.set_sound_set_placement_gain(id, 50).unwrap();
        assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
        let names: Vec<_> = sounds_at(&reopened, 0).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["drum-hitnormal2", "drum-hitclap2"], "the kept copies are reused, not copied again");
        assert_eq!(reopened.document().unwrap().pending.files().count(), 2);
    }

    #[test]
    fn a_set_written_natively_saves_no_gain_recovery() {
        let f = fixture("links-native-no-recovery");
        // At the map's own volume, so no hit has a volume of its own either.
        std::fs::write(&f.set, set_text_at("Kick and clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)], 70)).unwrap();
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        let bytes = std::fs::read(&f.map).unwrap();
        let settings = &app.doc_session.project.as_ref().unwrap().settings;
        assert!(!settings.gain_recovery.as_ref().is_some_and(|r| r.has_authored_for(&bytes)), "nothing to recover");
        assert!(settings.sound_sets.as_ref().is_some_and(|l| !l.is_empty()));
    }

    #[test]
    fn without_a_project_a_loose_placement_is_refused_by_name() {
        let f = fixture("links-no-project-loose");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1500.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        app.doc_session.project = None;
        app.save_with_backups(f.scratch.path("backups"));
        wait(&mut app);
        assert!(app.shell.error.as_deref().is_some_and(|e| e.contains("Saved hit links need a writable editor project")), "{:?}", app.shell.error);
        assert_eq!(std::fs::read(&f.map).unwrap(), MAP);
    }

    /// A circle and a slider, with a green line 3 ms after the slider's tail: it sits inside the
    /// 6 ms a green line for the tail would need (ADR 0042 point 4).
    const CROWDED_TAIL_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n2505,-100,4,1,0,70,0,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|200:100,1,140\r\n";

    /// HS mode; a set placed on a slider tail that also has a soft clap. Beside the set's drum
    /// sounds that needs a mix with an index of its own, and the green line for it has no room
    /// before the next timing line, so Save leaves the tail out (F052).
    fn left_out_placement(name: &str) -> (Fixture, Application, Vec<(String, i32)>) {
        let f = fixture(name);
        std::fs::write(&f.map, CROWDED_TAIL_MAP).unwrap();
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.set_hs_mode(true);
        let tail = app
            .document()
            .unwrap()
            .composer
            .hitsounds()
            .moments()
            .iter()
            .position(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 1, .. }))
            .unwrap();
        let time = app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(tail)).time().ms();
        app.seek(time);
        app.place_sound_set_file(&map, &f.set).unwrap();
        assert_eq!(app.document().unwrap().composer.hitsounds().placements()[0].moment.0, tail);
        app.doc_session.document.as_mut().unwrap().composer.apply("Soft clap", |h| {
            h.add_hit(
                dawsu_hitsounding::MomentId(tail),
                dawsu_hitsounding::rules::read_sample_file_name("soft-hitclap.wav")
                    .map(|l| match l {
                        SampleIdentity::Standard { set, sound, .. } => SampleIdentity::Standard { set, sound, index: dawsu_foundation::CustomIndex::new(0) },
                        other => other,
                    })
                    .unwrap(),
            );
        });
        let drawn = sounds_at(&app, tail);
        save(&mut app, &f);
        assert!(!app.document().unwrap().left_out.is_empty(), "the tail is left out");
        (f, app, drawn)
    }

    #[test]
    fn a_placement_on_a_moment_save_leaves_out_comes_back_with_the_moment() {
        let (f, app, drawn) = left_out_placement("links-left-out");
        let tail = app.document().unwrap().composer.hitsounds().placements()[0].moment.0;
        let reopened = reopen(&f);
        assert_eq!(sounds_at(&reopened, tail), drawn);
        assert_eq!(links(&reopened), [(tail, SET_ID.to_string())], "{:?}", reopened.shell.warnings);
    }

    #[test]
    fn a_recovery_copy_after_a_save_that_left_the_placement_out_restores_the_drawn_link() {
        let (f, mut app, drawn) = left_out_placement("links-left-out-recovery");
        let tail = app.document().unwrap().composer.hitsounds().placements()[0].moment.0;
        app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 33));
        app.poll();
        let offer = app.write_recovery_copy().unwrap().unwrap();
        let copy: serde_json::Value =
            serde_json::from_slice(&std::fs::read(crate::recovery::pending_path(&f.scratch.path("data"), &offer.id).unwrap()).unwrap()).unwrap();
        assert!(copy["checkpoint"]["last_save"]["drawn"]["placements"].as_array().is_some_and(|p| p.len() == 1), "the drawn hits carry the link");
        let mut restored = Application::with_data_root(f.scratch.path("data"));
        restored.shell.error = None;
        restored.playback.audio = None;
        restored.doc_session.project_root = app.doc_session.project_root.clone();
        restored.shell.preferences.default_samples = app.shell.preferences.default_samples.clone();
        restored.restore_recovery(&offer.id).unwrap();
        wait(&mut restored);
        assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
        restored.command("undo");
        // A recovery copy keeps no volumes of single hits, so only the sounds are compared.
        let names = |sounds: Vec<(String, i32)>| sounds.into_iter().map(|s| s.0).collect::<Vec<_>>();
        assert_eq!(names(sounds_at(&restored, tail)), names(drawn), "undo returns to the hits as drawn at that Save");
        assert_eq!(links(&restored), [(tail, SET_ID.to_string())]);
    }

    #[test]
    fn a_failed_record_write_names_every_record_it_held() {
        assert_eq!(crate::unfinished_record(true, false, false), "Gain recovery could not be finalized.");
        assert_eq!(crate::unfinished_record(false, true, false), "Left-out moments could not be recorded.");
        assert_eq!(crate::unfinished_record(true, true, false), "Gain recovery and left-out moments could not be recorded.");
        assert_eq!(crate::unfinished_record(false, false, true), "Saved hit links could not be recorded.");
        assert_eq!(crate::unfinished_record(true, true, true), "Gain recovery, left-out moments and saved hit links could not be recorded.");
    }

    #[test]
    fn a_set_mixed_at_one_volume_reopens_with_its_sounds_and_link() {
        let f = fixture("links-mixed-one-volume");
        // Claps from two banks at the map's volume: one object can't play both, so Save mixes them.
        std::fs::write(&f.set, set_text_at("Claps", &[("drum-hitclap.wav", 4000), ("soft-hitclap.wav", 3000)], 70)).unwrap();
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        let placed = sounds_at(&app, 0);
        assert!(!app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).has_hit_volume_overrides());
        let before = mapset_files(&f);
        save(&mut app, &f);
        assert_eq!(mapset_files(&f).len(), before.len() + 2, "a hitnormal and one clap file: {:?}", mapset_files(&f));
        let reopened = reopen(&f);
        assert_eq!(sounds_at(&reopened, 0), placed, "{:?}", reopened.shell.warnings);
        assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
    }

    #[test]
    fn a_kept_link_never_lands_on_another_object_that_now_has_its_ordinal() {
        for hit_changed in [false, true] {
            let f = fixture("links-kept-ordinal");
            let mut app = app(&f);
            let map = open(&mut app, &f.map);
            app.seek(1000.0);
            app.place_sound_set_file(&map, &f.set).unwrap();
            save(&mut app, &f);
            // Another program puts a circle playing the set's sounds before it.
            let text = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
            let own = "256,192,1000,1,8,3:0:2:60:";
            assert!(text.contains(own), "{text}");
            let now = if hit_changed { "256,192,1000,1,0,2:0:0:60:" } else { own };
            std::fs::write(&f.map, text.replace(own, &format!("256,192,500,1,8,3:0:2:60:\n{now}"))).unwrap();
            let on_its_own_hit = |app: &Application| {
                let hits = app.document().unwrap().composer.hitsounds();
                hits.placements().iter().map(|p| hits.moment(p.moment).time().ms()).collect::<Vec<_>>()
            };
            let mut changed = reopen(&f);
            assert_eq!(on_its_own_hit(&changed), if hit_changed { vec![] } else { vec![1000.0] });
            changed.doc_session.document.as_mut().unwrap().composer.apply("Edit", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 59));
            save(&mut changed, &f);
            assert_eq!(on_its_own_hit(&reopen(&f)), if hit_changed { vec![] } else { vec![1000.0] });
        }
    }

    // ------------------------------------------------------------ step 3: update, keep, gain, reset, unlink

    fn library_set(f: &Fixture) -> PathBuf {
        f.scratch.path("library").join(LIBRARY_FOLDER).join("Kick and clap.dawsuset")
    }

    /// Places the fixture's set on the circle, saves, and changes the library's copy to `text`.
    fn placed_then_changed(name: &str, text: Option<String>) -> Fixture {
        let f = fixture(name);
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        if let Some(text) = text {
            std::fs::write(library_set(&f), text).unwrap();
        }
        f
    }

    fn louder() -> String {
        set_text_at("Kick and clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)], 80)
    }

    /// Waits for the open-time check, which waits for the library index's background read.
    fn settle(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.save_export.sound_set_check_pending {
            app.poll();
            assert!(Instant::now() < deadline, "the library is still being read");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn prompt(app: &mut Application) -> Option<(String, usize)> {
        settle(app);
        app.sound_set_prompts().first().map(|p| (p.name.clone(), p.placements))
    }

    #[test]
    fn an_older_version_asks_on_open_and_update_re_renders_every_placement_as_one_undo_step() {
        let f = placed_then_changed("update-volumes", Some(louder()));
        let files = mapset_files(&f);
        let mut app = reopen(&f);
        assert_eq!(prompt(&mut app), Some(("Kick and clap".to_string(), 1)));
        assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [60, 60], "nothing changes before Update");
        let at = app.document().unwrap().composer.history.position();
        app.answer_sound_set_prompt(SET_ID, true).unwrap();
        assert!(app.sound_set_prompts().is_empty());
        assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [80, 80]);
        let composer = &app.document().unwrap().composer;
        assert_eq!(composer.history.position(), at + 1);
        assert_eq!(composer.history.steps().last().copied(), Some("Update saved hit Kick and clap"));
        assert_eq!(mapset_files(&f), files, "only volumes changed: the snapshot is reused");
        app.command("undo");
        assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [60, 60], "undo takes the update back");
        app.command("redo");
        save(&mut app, &f);
        let mut reopened = reopen(&f);
        assert_eq!(prompt(&mut reopened), None, "the saved placement uses the new version");
        assert_eq!(sounds_at(&reopened, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [80, 80]);
        let digest = sha256_hex(&std::fs::read(library_set(&f)).unwrap());
        assert_eq!(reopened.document().unwrap().composer.hitsounds().placements()[0].set_digest, digest);
    }

    #[test]
    fn blocked_project_cannot_keep_a_library_update_from_the_fallback_view() {
        let f = placed_then_changed("blocked-update", Some(louder()));
        let mut app = reopen(&f);
        assert!(prompt(&mut app).is_some());
        let before = project_bytes(&f);
        app.doc_session.document.as_mut().unwrap().project_save_block = Some("Restore the missing sample".into());
        let result = app.answer_sound_set_prompt(SET_ID, false);
        assert_eq!(project_bytes(&f), before);
        assert!(result.is_err());
        app.ask_about_set_versions();
        assert_eq!(prompt(&mut app), None);
        assert!(app.session_settings(None, None, None, None).is_none());
        assert_eq!(project_bytes(&f), before);
        assert!(prompt(&mut reopen(&f)).is_some());
    }

    #[test]
    fn keep_then_reopen_asks_again_only_for_a_newer_version() {
        let f = placed_then_changed("update-keep", Some(louder()));
        let (files, osu) = (mapset_files(&f), std::fs::read(&f.map).unwrap());
        let mut app = reopen(&f);
        assert!(prompt(&mut app).is_some());
        app.answer_sound_set_prompt(SET_ID, false).unwrap();
        assert!(app.sound_set_prompts().is_empty());
        assert!(!app.is_dirty(), "Keep is no edit");
        assert_eq!((mapset_files(&f), std::fs::read(&f.map).unwrap()), (files.clone(), osu), "Keep writes no mapset file");
        assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [60, 60]);
        drop(app);
        let mut again = reopen(&f);
        assert_eq!(prompt(&mut again), None, "the kept version doesn't ask again");
        // A Save that rewrites the difficulty keeps the choice too.
        let osu = std::fs::read(&f.map).unwrap();
        again.doc_session.document.as_mut().unwrap().composer.apply("Edit", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 59));
        save(&mut again, &f);
        assert_ne!(std::fs::read(&f.map).unwrap(), osu);
        assert_eq!(prompt(&mut reopen(&f)), None);
        std::fs::write(library_set(&f), set_text_at("Kick and clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)], 90)).unwrap();
        assert_eq!(prompt(&mut reopen(&f)), Some(("Kick and clap".to_string(), 1)), "a newer version asks again");
    }

    #[test]
    fn changed_audio_gets_a_new_index_and_no_file_is_overwritten() {
        let f = placed_then_changed("update-audio", Some(set_text("Kick and clap", &[("drum-hitnormal.wav", 9000), ("drum-hitclap.wav", 4000)])));
        let mut app = reopen(&f);
        assert_eq!(prompt(&mut app), Some(("Kick and clap".to_string(), 1)));
        assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"], "nothing is written before Update");
        app.answer_sound_set_prompt(SET_ID, true).unwrap();
        assert_eq!(
            editor_files(&app, &f),
            ["a.osu", "drum-hitclap2.wav", "drum-hitclap3.wav", "drum-hitnormal2.wav", "drum-hitnormal3.wav"],
            "the whole set at a new index"
        );
        assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"], "nothing is written before Save");
        assert_eq!(std::fs::read(f.map.with_file_name("drum-hitnormal2.wav")).unwrap(), wav(8000), "the old file stays as it was");
        assert_eq!(bytes_of(&app, &f, "drum-hitnormal3.wav"), wav(9000));
        assert_eq!(
            sounds_at(&app, 0).iter().map(|s| s.0.as_str()).collect::<Vec<_>>(),
            ["drum-hitnormal3", "drum-hitclap3"],
            "the hits moved to the new files"
        );
        // Playback finds the new files.
        let sounds = app.scheduled_sounds(app.document().unwrap());
        assert_eq!(sounds.iter().filter(|s| s.at_ms == 1000.0).count(), 2);
        save(&mut app, &f);
        let mut reopened = reopen(&f);
        assert_eq!(prompt(&mut reopened), None);
        assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
    }

    #[test]
    fn a_set_not_in_the_library_is_frozen_listed_by_id_and_can_still_be_unlinked() {
        let f = placed_then_changed("update-missing", None);
        std::fs::remove_file(library_set(&f)).unwrap();
        let mut app = reopen(&f);
        assert_eq!(prompt(&mut app), None, "a missing set never asks");
        let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
        let view = app.sound_set_placement(id).unwrap();
        assert_eq!(
            (view.name.as_deref(), view.set_id.as_str(), view.frozen.as_deref(), view.edited, view.sounds),
            (None, SET_ID, Some("Not in library"), 0, 2)
        );
        let version = app.document().unwrap().composer.history.version();
        assert!(app.set_sound_set_placement_gain(id, 50).unwrap_err().contains("Not in library"));
        assert!(app.update_sound_set(SET_ID).is_err());
        assert_eq!(app.document().unwrap().composer.history.version(), version, "frozen: nothing changes");
        let library = listed(&app);
        assert_eq!(
            library.sets.iter().map(|s| (s.id.as_str(), s.name.as_str(), s.in_map, s.missing)).collect::<Vec<_>>(),
            [(SET_ID, "", true, true)],
            "listed in this map by its id, never as its name"
        );
        app.unlink_sound_set_placement(id).unwrap();
        assert!(links(&app).is_empty());
        assert_eq!(sounds_at(&app, 0).len(), 2, "the hits stay");
    }

    #[test]
    fn set_volume_and_reset_edits_each_take_one_undo_step_and_keep_through_save() {
        let f = placed_then_changed("placement-gain", None);
        let mut app = reopen(&f);
        let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
        assert_eq!(app.sound_set_placement(id).unwrap().frozen, None);
        app.set_sound_set_placement_gain(id, 50).unwrap();
        assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [30, 30]);
        let clap = app.document().unwrap().composer.hitsounds().placements()[0].applied[1].lane.clone();
        app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &clap, 90));
        let view = app.sound_set_placement(id).unwrap();
        assert_eq!((view.edited, view.sounds, view.gain), (1, 2, 50));
        let at = app.document().unwrap().composer.history.position();
        app.reset_sound_set_placement(id).unwrap();
        assert_eq!(app.document().unwrap().composer.history.position(), at + 1);
        assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [30, 30]);
        save(&mut app, &f);
        let reopened = reopen(&f);
        let p = &reopened.document().unwrap().composer.hitsounds().placements()[0];
        assert_eq!((p.gain, p.applied.iter().map(|a| a.volume).collect::<Vec<_>>()), (50, vec![30, 30]));
    }

    #[test]
    fn a_set_saved_as_a_mix_reopens_unedited_and_updates() {
        let f = fixture("update-mixed");
        std::fs::write(&f.set, set_with_volumes("Kick and clap", &[("drum-hitnormal.wav", 8000, 60), ("drum-hitclap.wav", 4000, 30)])).unwrap();
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        std::fs::write(library_set(&f), set_with_volumes("Kick and clap", &[("drum-hitnormal.wav", 8000, 70), ("drum-hitclap.wav", 4000, 40)])).unwrap();
        let mut app = reopen(&f);
        let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
        assert_eq!(app.sound_set_placement(id).unwrap().edited, 0, "the mix reopens as placed");
        assert_eq!(prompt(&mut app), Some(("Kick and clap".to_string(), 1)));
        app.answer_sound_set_prompt(SET_ID, true).unwrap();
        assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [70, 40]);
    }

    // ------------------------------------------------------------ step 3 review fixes

    fn lane_of(name: &str) -> SampleIdentity {
        dawsu_hitsounding::rules::read_sample_file_name(name).unwrap()
    }

    #[test]
    fn d6b_the_moved_hitnormal_is_recorded_survives_a_recovery_copy_and_moves_with_an_update_to_a_new_index() {
        let f = additions_fixture("d6b-update");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        let p = app.document().unwrap().composer.hitsounds().placements()[0].clone();
        assert!(p.applied.iter().any(|a| a.member_id == MOMENT_HITNORMAL && a.lane == lane_of("soft-hitnormal2.wav") && a.added), "{:?}", p.applied);
        // A recovery copy carries the recorded hitnormal.
        app.poll();
        let offer = app.write_recovery_copy().unwrap().unwrap();
        let mut restored = Application::create(crate::Preferences::default(), false, None, None, false, f.scratch.path("data"));
        restored.doc_session.project_root = app.doc_session.project_root.clone();
        restored.restore_recovery(&offer.id).unwrap();
        wait(&mut restored);
        assert_eq!(restored.document().unwrap().composer.hitsounds().placements()[0].applied, p.applied);
        // New audio in the library: the set and its moved hitnormal go to index 3 together.
        save(&mut app, &f);
        std::fs::write(f.scratch.path("library").join(LIBRARY_FOLDER).join("Clap.dawsuset"), set_text_at("Clap", &[("drum-hitclap.wav", 4100)], 70)).unwrap();
        let mut app = reopen(&f);
        assert_eq!(prompt(&mut app), Some(("Clap".to_string(), 1)));
        let at = app.document().unwrap().composer.history.position();
        app.answer_sound_set_prompt(SET_ID, true).unwrap();
        assert_eq!(app.document().unwrap().composer.history.position(), at + 1, "one undo step");
        assert_eq!(
            editor_files(&app, &f),
            ["a.osu", "drum-hitclap2.wav", "drum-hitclap3.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav", "soft-hitnormal3.wav"]
        );
        assert_eq!(bytes_of(&app, &f, "soft-hitnormal3.wav"), wav(500));
        assert_eq!(sounds_at(&app, 0), [("soft-hitnormal3".to_string(), 70), ("drum-hitclap3".to_string(), 70)], "the object still saves as plain hitsounds");
    }

    #[test]
    fn a_volume_below_5_percent_is_refused() {
        let f = placed_then_changed("gain-floor", None);
        let mut app = reopen(&f);
        settle(&mut app);
        let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
        let version = app.document().unwrap().composer.history.version();
        assert_eq!(app.set_sound_set_placement_gain(id, 4).unwrap_err(), "Volume must be at least 5%.");
        assert_eq!(app.document().unwrap().composer.history.version(), version);
        app.set_sound_set_placement_gain(id, 5).unwrap();
        assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [5, 5], "60% of 5 is 3, played at 5");
        assert_eq!(app.shell.status, "Kick and clap set to 5%.");
    }

    #[test]
    fn keep_is_no_edit_and_no_new_recovery_revision() {
        let f = placed_then_changed("keep-quiet", Some(louder()));
        let mut app = reopen(&f);
        assert!(prompt(&mut app).is_some());
        app.poll();
        let version = app.document().unwrap().composer.history.version();
        app.answer_sound_set_prompt(SET_ID, false).unwrap();
        app.poll();
        assert_eq!(app.document().unwrap().composer.history.version(), version, "Keep leaves the document alone");
        assert!(!app.is_dirty());
    }

    #[test]
    fn the_question_stays_until_update_succeeds() {
        let f = placed_then_changed("update-fails", Some(louder()));
        let mut app = reopen(&f);
        assert!(prompt(&mut app).is_some());
        std::fs::write(library_set(&f), "not a set").unwrap();
        assert!(app.answer_sound_set_prompt(SET_ID, true).is_err());
        assert_eq!(app.sound_set_prompts().len(), 1, "still asked");
    }

    #[test]
    fn the_question_names_edited_sounds_that_keep_their_own_files() {
        let f = placed_then_changed("update-edited", None);
        let mut app = reopen(&f);
        let clap = lane_of("drum-hitclap2.wav");
        app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &clap, 20));
        save(&mut app, &f);
        std::fs::write(library_set(&f), louder()).unwrap();
        let mut volumes = reopen(&f);
        settle(&mut volumes);
        assert_eq!(volumes.sound_set_prompts()[0].edited_keep_files, 0, "the same files: nothing to say");
        std::fs::write(library_set(&f), set_text("Kick and clap", &[("drum-hitnormal.wav", 9000), ("drum-hitclap.wav", 4000)])).unwrap();
        let mut audio = reopen(&f);
        settle(&mut audio);
        assert_eq!(audio.sound_set_prompts()[0].edited_keep_files, 1);
    }

    #[test]
    fn set_volume_that_copies_the_set_again_moves_every_placement() {
        let f = fixture("gain-moves-all");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        app.seek(1500.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        // The snapshot's clap file is changed by another program, so it can't be used.
        std::fs::write(f.map.with_file_name("drum-hitclap2.wav"), wav(1)).unwrap();
        let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
        settle(&mut app);
        let at = app.document().unwrap().composer.history.position();
        app.set_sound_set_placement_gain(id, 50).unwrap();
        assert_eq!(app.document().unwrap().composer.history.position(), at + 1);
        let hits = app.document().unwrap().composer.hitsounds();
        for p in hits.placements() {
            assert!(hits.moment(p.moment).has_hit(&lane_of("drum-hitclap3.wav")), "every placement plays the new files");
        }
        assert_eq!(hits.placements().iter().map(|p| p.gain).collect::<Vec<_>>(), [50, 100]);
    }

    #[test]
    fn a_set_is_called_missing_only_when_it_is() {
        let f = placed_then_changed("not-missing", None);
        let mut app = reopen(&f);
        settle(&mut app);
        let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
        app.shell.preferences.hitsound_library = None;
        assert_eq!(app.sound_set_placement(id).unwrap().frozen.as_deref(), Some("Choose the hitsound library folder."));
        app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
        std::fs::write(f.scratch.path("library").join(LIBRARY_FOLDER).join("broken.dawsuset"), "{}").unwrap();
        std::fs::remove_file(library_set(&f)).unwrap();
        listed(&app);
        assert_eq!(app.sound_set_placement(id).unwrap().frozen.as_deref(), Some("Could not read broken.dawsuset."));
    }

    // ------------------------------------------------------------ step 3 re-review fixes

    fn clap_library_file(f: &Fixture) -> PathBuf {
        f.scratch.path("library").join(LIBRARY_FOLDER).join("Clap.dawsuset")
    }

    #[test]
    fn an_update_keeps_a_hand_edited_moved_hitnormal_and_says_so() {
        let f = additions_fixture("update-own-hitnormal");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        let moved = lane_of("soft-hitnormal2.wav");
        app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &moved, 40));
        std::fs::write(clap_library_file(&f), set_text_at("Clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)], 70)).unwrap();
        listed(&app);
        app.update_sound_set(SET_ID).unwrap();
        let sounds = sounds_at(&app, 0);
        assert!(sounds.contains(&("soft-hitnormal2".to_string(), 40)), "{sounds:?}");
        assert!(!sounds.iter().any(|s| s.0.starts_with("drum-hitnormal")), "{sounds:?}");
        assert!(app.shell.status.contains("Kept your own hitnormal at 00:01.000."), "{}", app.shell.status);
    }

    #[test]
    fn an_update_gives_moved_hitnormals_with_different_sounds_in_one_bank_their_own_files() {
        let f = additions_fixture("update-two-hitnormals");
        std::fs::write(
            &f.map,
            b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,2,1,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:5:0:\n",
        )
        .unwrap();
        std::fs::write(f.map.with_file_name("soft-hitnormal5.wav"), wav(600)).unwrap();
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        app.seek(1500.0);
        listed(&app);
        app.place_sound_set_file(&map, &f.set).unwrap();
        assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 2);
        std::fs::write(clap_library_file(&f), set_text_at("Clap", &[("drum-hitclap.wav", 4100)], 70)).unwrap();
        listed(&app);
        app.update_sound_set(SET_ID).unwrap();
        let hits = app.document().unwrap().composer.hitsounds();
        let normals: Vec<String> = hits
            .placements()
            .iter()
            .map(|p| {
                let a = p.applied.iter().find(|a| a.member_id == MOMENT_HITNORMAL).unwrap();
                assert!(hits.moment(p.moment).has_hit(&a.lane));
                crate::lane_name(&a.lane)
            })
            .collect();
        assert_ne!(normals[0], normals[1], "{normals:?}");
        for (name, frame) in normals.iter().zip([500, 600]) {
            assert_eq!(bytes_of(&app, &f, &format!("{name}.wav")), wav(frame), "{name}");
        }
    }

    #[test]
    fn saving_a_selection_leaves_silent_sounds_out() {
        let (f, mut app, map) = selection_fixture("save-set-silent");
        let whistle = skin_lane("soft-hitwhistle");
        app.doc_session.document.as_mut().unwrap().composer.apply("Silence", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &whistle, 0));
        app.save_sound_set_from_selection(&map, "Quiet").unwrap();
        assert_eq!(saved(&f, "Quiet").members.len(), 2);
        assert!(app.shell.status.ends_with("Left out 1 silent sound."), "{}", app.shell.status);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.apply("Silence all", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 0));
        assert!(matches!(app.save_sound_set_from_selection(&map, "Nothing"), Err(SaveSetError::Refused(why)) if why.contains("silent")));
    }

    #[test]
    fn the_question_key_changes_on_open_but_not_on_save() {
        let f = fixture("prompt-open-key");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        let first = app.sound_set_prompt_open();
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        save(&mut app, &f);
        assert_eq!(app.sound_set_prompt_open(), first, "Save is no new open");
        open(&mut app, &f.map);
        assert_ne!(app.sound_set_prompt_open(), first);
    }

    #[test]
    fn placing_waits_for_the_library_to_be_read() {
        let f = fixture("place-reading");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        let folder = f.scratch.path("library").join(LIBRARY_FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(&f.set, folder.join("Kick and clap.dawsuset")).unwrap();
        app.seek(1000.0);
        assert_eq!(app.place_library_sound_set(&map, SET_ID).unwrap_err(), "Still reading the saved hits. Try again.");
        listed(&app);
        app.place_library_sound_set(&map, SET_ID).unwrap();
    }

    #[test]
    fn a_second_copy_still_being_read_keeps_the_set_unsure() {
        let f = placed_then_changed("duplicate-reading", None);
        let mut app = reopen(&f);
        settle(&mut app);
        let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
        assert_eq!(app.sound_set_placement(id).unwrap().frozen, None);
        std::fs::copy(library_set(&f), f.scratch.path("library").join(LIBRARY_FOLDER).join("copy.dawsuset")).unwrap();
        assert_eq!(app.sound_set_placement(id).unwrap().frozen.as_deref(), Some("Still reading the saved hits."));
    }

    #[test]
    fn set_volume_that_copies_the_set_again_leaves_placements_kept_on_an_older_version() {
        let f = fixture("gain-leaves-kept");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(1000.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        app.seek(1500.0);
        app.place_sound_set_file(&map, &f.set).unwrap();
        let placements = app.document().unwrap().composer.hitsounds().placements().to_vec();
        let kept = placements[1].clone();
        let hits: Vec<_> = kept.applied.iter().map(|a| (a.member_id.clone(), a.lane.clone(), a.volume)).collect();
        app.doc_session.document.as_mut().unwrap().composer.apply("Older", |h| {
            h.update_placement(kept.id, "an older version", kept.gain, &hits);
        });
        std::fs::write(f.map.with_file_name("drum-hitclap2.wav"), wav(1)).unwrap();
        settle(&mut app);
        app.set_sound_set_placement_gain(placements[0].id, 50).unwrap();
        let hits = app.document().unwrap().composer.hitsounds();
        let older = hits.placements().iter().find(|p| p.id == kept.id).unwrap();
        assert!(hits.moment(older.moment).has_hit(&lane_of("drum-hitclap2.wav")), "the kept placement stays on its files");
        assert_eq!(older.set_digest, "an older version");
    }
}
