use super::{DIFFICULTY_CHANGED, Document, PrepareSaveInput, SaveReport, prepare_save, read_before_save};
use crate::{gain_recovery, mixes, pending, project, roll_back, sound_sets, unwritten};
use dawsu_foundation::safe_write::BackupPolicy;
use dawsu_hitsounding::Hitsounds;
use dawsu_osu_format::{OsuFile, SaveOutcome};
use std::path::{Path, PathBuf};

pub fn save_document(document: &Document, backups: PathBuf) -> Result<SaveReport, String> {
    save_document_with_cleanup(document, backups, false)
}

pub fn save_document_with_cleanup(document: &Document, backups: PathBuf, clean_redundant_greenlines: bool) -> Result<SaveReport, String> {
    prepare_save(
        PrepareSaveInput {
            file: crate::volume_line::compile_base_for_save(document),
            hits: document.composer.hitsounds(),
            written: &document.written,
            expected: document.file.original_bytes().to_vec(),
            path: &document.path,
            backups,
            hs: document.hs_mode,
            owned: &document.owned_hs_circles,
            defaults: Path::new(""),
            pending: &document.output_pending(),
            project: None,
            review: false,
            clean_redundant_greenlines,
            silent_hitnormals: document.silent_hitnormals.clone(),
            beat_divisor_override: None,
        },
        &|| false,
        &mut Vec::new(),
        &mut |_, _| {},
    )?
    .apply(None, &|| false)
}

/// The status line's words for project records a failed write after the `.osu` write could not keep.
pub(crate) fn unfinished_record(recovery: bool, left_out: bool, links: bool) -> String {
    if recovery && !left_out && !links {
        return "Gain recovery could not be finalized.".into();
    }
    let parts: Vec<&str> = [(recovery, "gain recovery"), (left_out, "left-out moments"), (links, "saved hit links")]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect();
    let named = match parts.as_slice() {
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => "the project record".to_string(),
    };
    let mut chars = named.chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
    format!("{first}{} could not be recorded.", chars.as_str())
}

/// What a Save wrote into the `.osu`, for the next Save to fall back on. Outside HS mode loose hits
/// are kept in the project, never as circles, so a group that was never a circle can't come back
/// as one.
pub(crate) fn last_written(compiled: &Hitsounds, hs: bool) -> Hitsounds {
    let mut written = compiled.clone();
    if !hs {
        let loose: Vec<_> = written
            .moments()
            .iter()
            .enumerate()
            .filter(|(_, m)| m.place() == dawsu_hitsounding::Place::NoObject)
            .map(|(index, _)| dawsu_hitsounding::MomentId(index))
            .collect();
        for id in loose {
            written.reset_moment(id);
        }
    }
    written
}

pub(crate) fn sample_digest(path: &Path) -> Result<String, String> {
    std::fs::read(path)
        .map(|bytes| dawsu_foundation::digest::sha256_hex(&bytes))
        .map_err(|error| format!("Reading {}: {error}", dawsu_foundation::display_path(path)))
}

pub(crate) struct PreparedSave {
    pub(crate) path: PathBuf,
    pub(crate) backups: PathBuf,
    pub(crate) expected: Vec<u8>,
    pub(crate) out: OsuFile,
    pub(crate) cleaned_greenlines: usize,
    pub(crate) added_greenlines: usize,
    /// Which hitnormals were to be silent, and how many hits have one.
    pub(crate) silent_hitnormals: crate::SilentHitnormals,
    pub(crate) silent_hits: usize,
    pub(crate) mix_files: mixes::MixFiles,
    pub(crate) source_audio: std::collections::BTreeMap<PathBuf, String>,
    /// The sounds of the layered hits that this Save drops because osu! changed them.
    pub(crate) dropped_audio: std::collections::BTreeMap<PathBuf, String>,
    pub(crate) hidden_outputs: Vec<String>,
    pub(crate) recovery_revision: Option<gain_recovery::Revision>,
    pub(crate) ownership: Option<project::HsCircleOwnership>,
    pub(crate) inputs: Vec<(PathBuf, String)>,
    pub(crate) map_changed: bool,
    /// The parts Save leaves out of the `.osu`.
    pub(crate) left_out: Vec<roll_back::LeftOut>,
    /// The final compile input: what this Save writes, with the loose hits kept in the project.
    pub(crate) written: Hitsounds,
    /// The hits as drawn when this Save was prepared.
    pub(crate) drawn: Hitsounds,
    /// The decompiled post-mix target compiled into `out`, when this Save rendered mixes.
    pub(crate) mixed: Option<Hitsounds>,
    /// Exact pre-mix input for recovery. The editor keeps the source lanes in written.
    pub(crate) projected: Option<Hitsounds>,
    pub(crate) variants: Option<pending::Pending>,
    /// The project record of the left-out parts, when the project needs a new one.
    pub(crate) unwritten: Option<unwritten::Record>,
    /// The project record of the sound set links, when the project needs a new one.
    pub(crate) sound_sets: Option<sound_sets::LinkRecord>,
    /// HS groups left out before they ever became a circle; the project keeps them as loose hits.
    pub(crate) loose: Vec<roll_back::MomentState>,
    /// The pending files the written difficulty plays, published with the mixes.
    pub(crate) pending_writes: Vec<mixes::StagedMix>,
    pub(crate) skin_returns: Vec<pending::PendingSample>,
    /// Those of them that go into the osu! slot of a drum row, in lower case.
    pub(crate) slots: std::collections::BTreeSet<String>,
    /// The pending files the drawn hits play that this Save leaves out of the mapset.
    pub(crate) pending_kept: Vec<pending::PendingSample>,
    pub(crate) active_kit: std::sync::Arc<std::collections::BTreeSet<String>>,
    /// Where the files this Save creates are recorded.
    pub(crate) ledger: Option<pending::Ledger>,
    /// Expected hitsound state for read-back verification right before writing to disk.
    pub(crate) verify_expected: Hitsounds,
    /// Folder listing (including staged mixes and pending files) for read-back verification.
    pub(crate) verify_folder_files: Vec<String>,
}

impl PreparedSave {
    pub(crate) fn check_current(&self, project: Option<&project::Project>, cancel: &dyn Fn() -> bool) -> Result<(), String> {
        if read_before_save(&self.path)? != self.expected {
            return Err(DIFFICULTY_CHANGED.into());
        }
        if let Some(project) = project {
            project.check_current()?;
        }
        let root = self.path.parent().ok_or("Missing mapset folder")?;
        if let Some(variants) = &self.variants {
            crate::choke_bake::check_claims(variants, &self.pending_writes)?;
        }
        pending::shared::check_replacements(root, self.ledger.as_ref(), &[&self.path], None, &self.pending_writes, &self.slots)?;
        pending::shared::check_active_kit(&self.active_kit, &self.mix_files.staged)?;
        pending::shared::check_generated(root, self.ledger.as_ref(), &self.mix_files.staged)?;
        pending::return_to_skin::check(&self.path, self.ledger.as_ref(), &self.skin_returns)?;
        for (path, expected) in &self.inputs {
            if cancel() {
                return Err("Save cancelled before writing".into());
            }
            if sample_digest(path).as_ref() != Ok(expected) {
                return Err(format!("{} changed since the Save review. Review Save again.", dawsu_foundation::display_path(path)));
            }
        }
        if cancel() {
            return Err("Save cancelled before writing".into());
        }
        Ok(())
    }

    pub(crate) fn apply(self, project: Option<&mut project::Project>, cancel: &dyn Fn() -> bool) -> Result<SaveReport, String> {
        self.apply_with_checkpoint(project, cancel, &|_, _| {})
    }

    pub(crate) fn apply_with_checkpoint(
        mut self,
        mut project: Option<&mut project::Project>,
        cancel: &dyn Fn() -> bool,
        checkpoint: &dyn Fn(Option<&project::Project>, bool),
    ) -> Result<SaveReport, String> {
        self.check_current(project.as_deref(), cancel)?;
        let needs_recovery_write = self.recovery_revision.is_some();
        // The same map can encode two different authored states. Keep the
        // related records together until recovery promotion commits the edit.
        let promote_records = self.map_changed || needs_recovery_write;
        let promote_unwritten = self.unwritten.is_some() && promote_records;
        let promote_links = self.sound_sets.is_some() && promote_records;
        // The pending files this Save leaves out are listed before the `.osu` is written, so a
        // crash in between can't lose them. The list after the write is exact again.
        let list_pending = !self.pending_kept.is_empty() && project.is_some();
        let staged = needs_recovery_write || self.unwritten.is_some() || self.sound_sets.is_some() || list_pending;
        if staged {
            let project = project.as_mut().expect("a project record needs a project");
            let mut settings = project.settings.clone();
            if list_pending {
                let listed = settings.pending_samples.get_or_insert_with(Vec::new);
                for file in &self.pending_kept {
                    if !listed.contains(file) {
                        listed.push(file.clone());
                    }
                }
            }
            if let Some(revision) = self.recovery_revision {
                // The version with every hit is kept for good when this Save drops some that osu! changed.
                if revision.split() || settings.gain_recovery.as_ref().is_some_and(|r| r.has_collisions() || r.leaves_hits_behind()) {
                    project.keep_source_pair(&self.expected, &self.dropped_audio, None)?;
                }
                // On interruption the new map may already select the staged
                // revision before the UI writes the remaining session settings.
                if !self.hidden_outputs.is_empty() {
                    settings.hidden_lanes.get_or_insert_with(Default::default).extend(self.hidden_outputs);
                }
                let record = settings.gain_recovery.get_or_insert_with(Default::default);
                record.stage(&self.expected, revision);
                record.staged_rules = (&settings.choke_rules != self.written.choke_rules()).then(|| project::choke::Staged(self.written.choke_rules().clone()));
            }
            if let Some(record) = self.unwritten {
                let unwritten = settings.unwritten.get_or_insert_with(Default::default);
                if promote_unwritten {
                    unwritten.stage(&self.expected, record);
                } else {
                    unwritten.set_current(record);
                }
            }
            if let Some(record) = self.sound_sets {
                let links = settings.sound_sets.get_or_insert_with(Default::default);
                if promote_links {
                    links.stage(&self.expected, record);
                } else {
                    links.set_current(record);
                }
            }
            #[cfg(test)]
            crate::tests::interrupt_save("before-stage");
            project.save(settings)?;
            checkpoint(Some(project), false);
            #[cfg(test)]
            crate::tests::interrupt_save("after-stage");
        }

        // One all-or-nothing write: the mixes, then the pending files the difficulty plays.
        let mut published_mixes: Vec<String> = self.mix_files.staged.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
        let published_pending: Vec<String> = self.pending_writes.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
        if let Some(variants) = &self.variants {
            published_mixes.extend(published_pending.iter().filter(|n| variants.variants.contains(&n.to_ascii_lowercase())).cloned());
        }
        let mut writes = std::mem::take(&mut self.mix_files.staged);
        writes.append(&mut self.pending_writes);
        #[cfg(test)]
        crate::tests::interrupt_save("before-samples");
        let publication = mixes::publish(&writes, self.ledger.as_ref(), cancel)?;
        let returned = pending::return_to_skin::archive(&self.path, self.ledger.as_ref(), &self.skin_returns)?;
        checkpoint(project.as_deref(), true);
        #[cfg(test)]
        crate::tests::interrupt_save("after-samples");
        if staged && let Err(error) = project.as_ref().expect("a staged record has a project").check_current() {
            return Err(publication.failed(error));
        }
        if cancel() {
            return Err(publication.failed("Save cancelled before writing".into()));
        }
        let out_bytes = self.out.to_bytes();
        if let Err(mismatch) = dawsu_hitsounding::verify_compiled_osu(&out_bytes, &self.verify_expected, &self.verify_folder_files) {
            return Err(publication.failed(mismatch.to_string()));
        }
        // A byte-identical map cannot distinguish old and new project-only edits.
        // Archive the same promoted records we commit after publishing the map.
        let promoted = if needs_recovery_write || promote_unwritten || promote_links {
            let project = project.as_ref().expect("a staged record has a project");
            let mut settings = project.settings.clone();
            if needs_recovery_write {
                // An unchanged resave after a restart must still recognize
                // the circles that carry these editable source voices.
                settings.hs_circle_ownership = self.ownership.clone();
                let recovery = settings.gain_recovery.as_mut().expect("recovery was staged");
                recovery.promote(&out_bytes);
                settings.choke_rules = self.written.choke_rules().clone();
                if recovery.split_for(&out_bytes) {
                    settings.hs_mode = Some(true);
                    settings.unanchored = Some(crate::app_save_io::loose_rows(&self.loose));
                }
            }
            if promote_unwritten {
                settings.unwritten.as_mut().expect("the left-out parts were staged").promote(&out_bytes);
            }
            if promote_links {
                settings.sound_sets.as_mut().expect("the saved hit links were staged").promote(&out_bytes);
            }
            if needs_recovery_write
                && settings.gain_recovery.as_ref().is_some_and(|r| r.split_for(&out_bytes))
                && let Err(error) = project.keep_source_pair(&out_bytes, &self.source_audio, Some(&settings))
            {
                return Err(publication.failed(error));
            }
            Some(settings)
        } else {
            None
        };
        match self.out.save_over_expected(&self.path, &self.expected, &BackupPolicy::new(self.backups, 20)) {
            Ok(outcome @ (SaveOutcome::Saved { .. } | SaveOutcome::NothingToSave)) => {
                let gain_recovery_warning = if let Some(settings) = promoted {
                    let project = project.expect("a staged record has a project");
                    #[cfg(test)]
                    crate::tests::interrupt_save("before-commit");
                    match project.save(settings) {
                        // No changed map on disk to commit this revision. Roll back
                        // sample writes and keep the unsaved recovery copy for retry.
                        Err(error) if !self.map_changed => return Err(publication.failed(format!("Could not save edited hits. Retry Save. {error}"))),
                        Ok(()) => {
                            checkpoint(Some(project), true);
                            None
                        }
                        Err(error) => Some(error),
                    }
                } else {
                    None
                };
                #[cfg(test)]
                crate::tests::interrupt_save("after-commit");
                publication.keep();
                returned.keep();
                let unfinished_record = unfinished_record(needs_recovery_write, promote_unwritten, promote_links);
                Ok(SaveReport {
                    wrote_beatmap: matches!(outcome, SaveOutcome::Saved { .. }),
                    // Read back keeping line ids: the composer's objects name lines of this file, and a
                    // fresh read would renumber every line below an inserted green line.
                    file: self.out.as_written(),
                    problems: Vec::new(),
                    cleaned_greenlines: self.cleaned_greenlines,
                    added_greenlines: self.added_greenlines,
                    silent_hitnormals: self.silent_hitnormals,
                    silent_hits: self.silent_hits,
                    written: self.written,
                    drawn: self.drawn,
                    mixed: self.mixed,
                    projected: self.projected,
                    left_out: self.left_out,
                    hs_circle_ownership: self.ownership,
                    gain_recovery_warning,
                    unfinished_record,
                    published_mixes,
                    published_pending,
                    skin_returns: self.skin_returns,
                    pending_kept: self.pending_kept.iter().map(|file| file.name.clone()).collect(),
                })
            }
            Ok(SaveOutcome::ChangedOnDisk) => Err(publication.failed(DIFFICULTY_CHANGED.into())),
            Err(error) => Err(publication.failed(error.to_string())),
        }
    }
}
