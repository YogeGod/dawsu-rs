//! Bulk lane edits on the lane selection (P2-04 S2): a header's M / S / colour / remove applies to
//! every selected lane when the clicked lane is one of them, else to that lane only. Bulk remove
//! checks the history version once and removes every lane that may go in one undo step, so a lane
//! that cannot go (a slider lane, protected hitnormals) is skipped without leaving history open.

use crate::Application;
use crate::lane_edit::lane_label;
use crate::pending::ownership::{Ownership, try_exclusive, try_mapset};
use dawsu_foundation::SampleIdentity;
use std::path::{Path, PathBuf};

pub(crate) struct DeletedSample {
    pub target: PathBuf,
    pub backup: crate::pending::PendingFile,
    pub was_ledgered: bool,
    direct: Option<String>,
    data: PathBuf,
}

impl Application {
    /// The lanes a header action on `clicked` applies to.
    pub fn header_targets(&self, clicked: &SampleIdentity) -> Vec<SampleIdentity> {
        if self.is_lane_selected(clicked) { self.selected_lanes() } else { vec![clicked.clone()] }
    }

    /// M or S on a lane header ("mute" / "solo"): the clicked lane decides on or off for all.
    pub fn mix_from_header(&mut self, clicked: SampleIdentity, operation: &str) {
        let lanes = self.header_targets(&clicked);
        crate::presentation::mix_lanes(self, lanes, operation, Some(clicked));
    }

    /// M or S on a folded row of several lanes: the row's lanes plus, when any of them is
    /// selected, the whole lane selection. The row's first lane decides on or off for all.
    pub fn mix_row_from_header(&mut self, row: Vec<SampleIdentity>, operation: &str) {
        let Some(clicked) = row.first().cloned() else { return };
        let mut lanes = row;
        if lanes.iter().any(|lane| self.is_lane_selected(lane)) {
            for lane in self.selected_lanes() {
                if !lanes.contains(&lane) {
                    lanes.push(lane);
                }
            }
        }
        crate::presentation::mix_lanes(self, lanes, operation, Some(clicked));
    }

    /// Sample files dropped from the OS or the Media tab (P2-04 S6): the first replaces `replace`'s
    /// sample when given, the rest become lanes, all in one undo step. A file that fails is named
    /// in the status and the others still go in. The transaction is always closed.
    pub fn drop_samples(&mut self, expected_map: &Path, replace: Option<SampleIdentity>, files: &[std::path::PathBuf]) -> Result<(), String> {
        self.lane_edit_document(expected_map)?;
        let label = if files.len() == 1 { "Add sample".to_string() } else { format!("Add {} samples", files.len()) };
        self.doc_session.document.as_mut().expect("open map was just validated").composer.history.begin(&label);
        let mut failed = Vec::new();
        let mut added = 0;
        for (i, file) in files.iter().enumerate() {
            let result = match (&replace, i) {
                (Some(lane), 0) => self.replace_lane_sample(expected_map, lane, file),
                _ => self.add_lane_from_file(expected_map, file).map(|_| ()),
            };
            match result {
                Ok(()) => added += 1,
                Err(why) => failed.push(format!("{} ({why})", file.file_name().unwrap_or_default().to_string_lossy())),
            }
        }
        if let Some(doc) = self.doc_session.document.as_mut()
            && doc.composer.history.is_transaction_open()
        {
            doc.composer.history.commit();
        }
        if files.len() > 1 || !failed.is_empty() {
            let mut status = format!("Added {added} of {} samples.", files.len());
            if !failed.is_empty() {
                status.push_str(&format!(" Not added: {}.", failed.join(", ")));
            }
            self.shell.status = status;
        }
        self.bump_view_revision();
        Ok(())
    }

    /// Fits `files` into the open map in one undo step: files whose osu! hitsound slot name
    /// (`drum-hitnormal.wav`, `soft-hitclap2.wav`, ...) matches an existing lane replace that
    /// lane's sample in place (preserving all hits, volumes, and drum-map links); remaining files
    /// are added as new lanes.
    pub fn auto_fit_samples(&mut self, expected_map: &Path, files: &[std::path::PathBuf]) -> Result<(), String> {
        self.lane_edit_document(expected_map)?;
        let saved_active = self.editor_view.active_lane;
        let label = format!("Auto-fit {} samples", files.len());
        self.doc_session.document.as_mut().expect("open map was just validated").composer.history.begin(&label);
        let mut matched_slots = std::collections::HashSet::new();
        let mut replaced = 0usize;
        let mut added = 0usize;
        let mut failed = Vec::new();
        for file in files {
            let file_slot = file
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(dawsu_hitsounding::rules::read_sample_file_name)
                .map(|id| crate::drum_preset_jobs::lane_slot_identity(&id));
            let target_lane = file_slot.and_then(|want| {
                if matched_slots.contains(&want) {
                    return None;
                }
                let doc = self.doc_session.document.as_ref()?;
                let model = doc.composer.hitsounds();
                doc.composer.lanes.iter().enumerate().find_map(|(idx, lane)| {
                    let slot = crate::drum_preset_jobs::lane_slot_identity(model.lane_slot(lane).unwrap_or(lane));
                    (slot == want).then(|| (idx, lane.clone(), want.clone()))
                })
            });
            let result = if let Some((idx, lane, want)) = target_lane {
                self.editor_view.active_lane = idx;
                match self.replace_lane_sample(expected_map, &lane, file) {
                    Ok(()) => {
                        matched_slots.insert(want);
                        replaced += 1;
                        Ok(())
                    }
                    Err(err) => Err(err),
                }
            } else {
                self.add_lane_from_file(expected_map, file).map(|_| added += 1)
            };
            if let Err(why) = result {
                failed.push(format!("{} ({why})", file.file_name().unwrap_or_default().to_string_lossy()));
            }
        }
        if let Some(doc) = self.doc_session.document.as_mut() {
            if doc.composer.history.is_transaction_open() {
                doc.composer.history.commit();
            }
            self.editor_view.active_lane = saved_active.min(doc.composer.lanes.len().saturating_sub(1));
        }
        let mut status = match (replaced, added) {
            (r, 0) if r > 0 => format!("Auto-fit {r} sample(s) into matching lanes."),
            (0, a) => format!("Added {a} of {} samples.", files.len()),
            (r, a) => format!("Auto-fit {r} sample(s) into matching lanes and added {a} new lane(s)."),
        };
        if !failed.is_empty() {
            status.push_str(&format!(" Not added: {}.", failed.join(", ")));
        }
        self.shell.status = status;
        self.bump_view_revision();
        Ok(())
    }

    /// Removes `lanes` and their hits in one undo step, skipping (and naming in the status) the
    /// lanes that may not go. `expected_revision` is the history version the caller showed.
    pub fn delete_lanes(&mut self, expected_map: &Path, lanes: &[SampleIdentity], expected_revision: u64) -> Result<(), String> {
        let slot = self.active_lane_slot();
        let doc = self.lane_edit_document(expected_map)?;
        if doc.composer.history.version() != expected_revision {
            return Err("The hits changed before deletion. Review the lanes again".into());
        }
        let hits = doc.composer.hitsounds();
        let count = |lane: &SampleIdentity| hits.moments().iter().filter(|m| m.has_hit(lane)).count();
        let names: Vec<(SampleIdentity, String, usize)> =
            lanes.iter().map(|lane| (lane.clone(), lane_label(doc, hits.lane_slot(lane).unwrap_or(lane)), count(lane))).collect();
        let doc = self.doc_session.document.as_mut().expect("open map was just validated");
        let skipped = doc.composer.delete_lanes(lanes);
        self.restore_active_lane(slot);
        let removed: Vec<_> = names.iter().filter(|(lane, ..)| !skipped.iter().any(|(s, _)| s == lane)).collect();
        let removed_hits: usize = removed.iter().map(|(.., n)| n).sum();
        let mut status = match removed.len() {
            0 => String::from("Removed no lanes."),
            1 => format!("Removed {} and {removed_hits} hits.", removed[0].1),
            n => format!("Removed {n} lanes and {removed_hits} hits."),
        };
        if !skipped.is_empty() {
            let named: Vec<String> = skipped
                .iter()
                .map(|(lane, why)| {
                    let name = names.iter().find(|(l, ..)| l == lane).map_or_else(String::new, |(_, n, _)| n.clone());
                    format!("{name} ({why})")
                })
                .collect();
            status.push_str(&format!(" Skipped {}.", named.join(", ")));
        }
        if !removed.is_empty() {
            status.push_str(" Undo restores them.");
        }
        self.shell.status = status;
        self.bump_view_revision();
        Ok(())
    }

    /// Deletes audio sample files from the open mapset folder (never outside it, never the map's
    /// song audio), archiving each file's bytes into `<data_root>/removed-samples/` before
    /// deleting from disk. Removes matching pending entries, cached clips, and corresponding lanes
    /// (in one Undo step `"Delete mapset samples"` if any lane was removed).
    pub fn delete_mapset_samples(&mut self, expected_map: &Path, rel_paths: &[String]) -> Result<String, String> {
        let doc = self.lane_edit_document(expected_map)?;
        let folder = doc.path.parent().ok_or("Missing mapset folder")?.canonicalize().map_err(|e| format!("Opening mapset folder: {e}"))?;
        let song_audio = doc.file.general("AudioFilename").map(|s| s.trim().replace('\\', "/").trim_start_matches("./").to_string());
        let song_canonical = song_audio.as_deref().filter(|s| !s.is_empty()).and_then(|s| crate::safe_child(&folder, s).ok());

        let mut seen = std::collections::HashSet::new();
        let mut unique: Vec<String> = Vec::new();
        for raw in rel_paths {
            // Not trimmed: ` voice.wav` and `voice.wav` are two files.
            let norm = raw.replace('\\', "/");
            if !norm.trim().is_empty() && seen.insert(norm.to_ascii_lowercase()) {
                unique.push(norm);
            }
        }
        if unique.is_empty() {
            return Err("No samples selected to delete.".into());
        }

        let _guard = try_mapset(&self.shell.data_root, &folder)?;
        let mut ownership = Ownership::try_read(&self.shell.data_root, &folder)?;
        let mut disk_undo = Vec::new();
        std::fs::create_dir_all(self.shell.data_root.join("removed-samples")).map_err(|e| e.to_string())?;
        let removed_lock = try_exclusive(&self.shell.data_root.join("removed-samples.lock"))?;
        let mut deleted = 0usize;
        let mut deleted_names: Vec<String> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        let mut lanes_to_remove: Vec<SampleIdentity> = Vec::new();

        for norm in unique {
            let file_name = Path::new(&norm).file_name().and_then(|n| n.to_str()).unwrap_or(&norm).to_string();
            let is_audio = Path::new(&norm)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "wav" | "ogg" | "mp3" | "flac"));
            if !is_audio {
                skipped.push(format!("{file_name} (not an audio sample)"));
                continue;
            }
            if song_audio.as_deref().is_some_and(|song| norm.eq_ignore_ascii_case(song)) {
                skipped.push(format!("{file_name} (song audio)"));
                continue;
            }
            if let Err(err) = dawsu_osu_format::check_map_path(&norm) {
                skipped.push(format!("{file_name} ({})", crate::refusals::file_name(&err)));
                continue;
            }

            let doc = self.doc_session.document.as_ref().expect("open map was just validated");
            let hits = doc.composer.hitsounds();
            let matched_lanes: Vec<_> = doc
                .composer
                .lanes
                .iter()
                .filter(|id| {
                    hits.lane(id).is_some_and(|lane| {
                        matches!(&lane.source, dawsu_hitsounding::LaneSource::File(name)
                    if name.replace('\\', "/").eq_ignore_ascii_case(&norm))
                    })
                })
                // Unused files can have a hidden lane without any editor hits to delete.
                .filter(|id| !hits.is_lane_hidden(id) || hits.moments().iter().any(|m| m.has_hit(id)))
                .cloned()
                .collect();
            if matched_lanes.iter().any(|id| doc.composer.deletable(id).is_err()) {
                skipped.push(format!("{file_name} (lane cannot be removed)"));
                continue;
            }
            let pending_copy = doc.pending.get(&norm).cloned();
            match crate::safe_child(&folder, &norm) {
                Ok(canonical) => {
                    if !canonical.starts_with(&folder) {
                        skipped.push(format!("{file_name} (outside mapset folder)"));
                        continue;
                    }
                    if !canonical.is_file() {
                        skipped.push(format!("{file_name} (not a file)"));
                        continue;
                    }
                    if song_canonical.as_ref() == Some(&canonical) {
                        skipped.push(format!("{file_name} (song audio)"));
                        continue;
                    }
                    let bytes = match std::fs::read(&canonical) {
                        Ok(bytes) => bytes,
                        Err(err) => {
                            skipped.push(format!("{file_name} ({err})"));
                            continue;
                        }
                    };
                    let sha256 = dawsu_foundation::digest::sha256_hex(&bytes);
                    let backup = match crate::pending::keep_removed(&self.shell.data_root, &file_name, &sha256, &bytes) {
                        Ok(path) => path,
                        Err(err) => {
                            skipped.push(format!("{file_name} (backup failed: {err})"));
                            continue;
                        }
                    };
                    if pending_copy.as_ref().is_some_and(|file| file.sha256 != sha256) {
                        skipped.push(format!("{file_name} (another file now occupies this name)"));
                        continue;
                    }
                    if let Err(err) = std::fs::remove_file(&canonical) {
                        skipped.push(format!("{file_name} ({err})"));
                        continue;
                    }
                    if !matched_lanes.is_empty() {
                        disk_undo.push(DeletedSample {
                            target: canonical.clone(),
                            backup: crate::pending::PendingFile { name: norm.clone(), sha256, path: backup, overwrite: false, recovered_before: None },
                            was_ledgered: false,
                            direct: None,
                            data: self.shell.data_root.clone(),
                        });
                    }
                    if self.playback.sample_file.as_ref().is_some_and(|(p, _, _)| p == &canonical) {
                        self.playback.sample_file = None;
                    }
                }
                Err(err) => {
                    let Some(pending_file) = pending_copy else {
                        skipped.push(format!("{file_name} ({err})"));
                        continue;
                    };
                    let bytes = match std::fs::read(&pending_file.path) {
                        Ok(bytes) => bytes,
                        Err(err) => {
                            skipped.push(format!("{file_name} ({err})"));
                            continue;
                        }
                    };
                    let sha256 = dawsu_foundation::digest::sha256_hex(&bytes);
                    if let Err(err) = crate::pending::keep_removed(&self.shell.data_root, &file_name, &sha256, &bytes) {
                        skipped.push(format!("{file_name} (backup failed: {err})"));
                        continue;
                    }
                }
            }

            let doc = self.doc_session.document.as_mut().expect("open map was just validated");
            doc.files.retain(|f| !f.replace('\\', "/").eq_ignore_ascii_case(&norm));
            if matched_lanes.is_empty() {
                doc.pending.release(&norm);
                if let Some(parsed) = dawsu_hitsounding::rules::read_sample_file_name(&norm) {
                    self.playback.samples.remove(&parsed);
                }
                self.playback.samples.retain(|id, _| !matches!(id, SampleIdentity::File(n) if n.replace('\\', "/").eq_ignore_ascii_case(&norm)));
            } else {
                // Keep decoded clips for Undo. Disk files have a separate archive,
                // while unpublished samples still need their staged bytes.
                lanes_to_remove.extend(matched_lanes);
            }

            deleted += 1;
            deleted_names.push(norm);
        }

        drop(removed_lock);

        for deleted in &mut disk_undo {
            let matches = |name: &str, hash: &str| name.eq_ignore_ascii_case(&deleted.backup.name) && hash == deleted.backup.sha256;
            deleted.was_ledgered = ownership.entries.iter().any(|e| matches(&e.name, &e.sha256));
            deleted.direct = ownership.manifest.owned_samples.iter().find(|(n, h)| matches(n, h)).map(|(n, _)| n.clone());
        }
        ownership.forget(&deleted_names);
        let persisted = ownership.save(&self.shell.data_root, &folder);

        if !lanes_to_remove.is_empty() {
            let slot = self.active_lane_slot();
            let doc = self.doc_session.document.as_mut().expect("open map was just validated");
            doc.composer.history.begin("Delete mapset samples");
            for lane in &lanes_to_remove {
                let _ = doc.composer.delete_lanes(std::slice::from_ref(lane));
            }
            if doc.composer.history.is_transaction_open() {
                doc.composer.history.commit();
                let first = doc.composer.history.evicted();
                let key = first + doc.composer.history.position() as u64;
                doc.deleted_samples.retain(|&k, _| k > first && k < key);
                if !disk_undo.is_empty() {
                    doc.deleted_samples.insert(key, disk_undo);
                }
            }
            self.restore_active_lane(slot);
        }

        if deleted == 0 {
            return Err(format!("No samples were deleted. Skipped: {}.", skipped.join(", ")));
        }

        self.sync_audio();
        let mut status = format!("Deleted {deleted} sample(s) from mapset (backed up to removed-samples).");
        if !skipped.is_empty() {
            status.push_str(&format!(" Skipped: {}.", skipped.join(", ")));
        }
        self.shell.status = status.clone();
        self.bump_view_revision();
        persisted?;
        Ok(status)
    }
}

impl crate::Document {
    // Restore only the files deleted by the steps we are crossing. Redo removes
    // lanes only: deleting a file again requires an explicit delete action.
    pub(crate) fn restore_deleted_samples_before_undo(&mut self, to: usize) -> Result<(), String> {
        let history = &self.composer.history;
        if self.deleted_samples.is_empty() || to >= history.position() {
            return Ok(());
        }
        let steps = history.steps();
        for index in (to..history.position()).rev() {
            if steps[index] != "Delete mapset samples" {
                continue;
            }
            let Some(files) = self.deleted_samples.get(&(history.evicted() + index as u64 + 1)) else { continue };
            let Some(first) = files.first() else { continue };
            let data = &first.data;
            let folder = self.path.parent().ok_or("Missing mapset folder")?.canonicalize().map_err(|e| e.to_string())?;
            let _guard = try_mapset(data, &folder)?;
            let mut ownership = Ownership::try_read(data, &folder)?;
            for DeletedSample { target, backup, was_ledgered, direct, .. } in files {
                let name = &backup.name;

                let parent = target.parent().ok_or("Missing sample folder")?;
                if !target.starts_with(&folder)
                    || parent.canonicalize().ok().as_deref() != Some(parent)
                    || self.pending.get(name).is_some_and(|p| p.sha256 != backup.sha256)
                {
                    return Err(format!("Cannot safely restore {name}: its location or contents changed."));
                }
                if ownership.entries.iter().any(|e| e.name.eq_ignore_ascii_case(name) && e.sha256 != backup.sha256)
                    || ownership.manifest.owned_samples.iter().any(|(n, h)| n.eq_ignore_ascii_case(name) && h != &backup.sha256)
                {
                    return Err(format!("Undo stopped because ownership changed for {name}."));
                }
                match std::fs::symlink_metadata(target) {
                    Ok(meta) if meta.is_file() && std::fs::read(target).is_ok_and(|bytes| dawsu_foundation::digest::sha256_hex(&bytes) == backup.sha256) => {}
                    Ok(_) => return Err(format!("Undo stopped because another file occupies {name}.")),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                        let bytes = std::fs::read(&backup.path).map_err(|e| format!("Restoring {name}: {e}"))?;
                        if dawsu_foundation::digest::sha256_hex(&bytes) != backup.sha256 {
                            return Err(format!("Damaged backup for {name}."));
                        }
                        dawsu_foundation::safe_write::create(target, &bytes).map_err(|e| format!("Restoring {name}: {e}"))?;
                    }
                    Err(err) => return Err(format!("Checking {name}: {err}")),
                }
                if *was_ledgered && !ownership.entries.iter().any(|e| e.name.eq_ignore_ascii_case(name)) {
                    ownership.entries.push(crate::pending::PendingSample { name: name.clone(), sha256: backup.sha256.clone() });
                }
                if let Some(key) = direct {
                    ownership.manifest.owned_samples.insert(key.clone(), backup.sha256.clone());
                }
                self.pending.release_matching(name, &backup.sha256);
                if !self.files.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                    self.files.push(name.clone());
                }
            }
            ownership.save(data, &folder)?;
            self.files.sort();
        }
        Ok(())
    }
}
