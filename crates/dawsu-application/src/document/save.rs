use super::{DIFFICULTY_CHANGED, Document, PrepareSaveInput, SaveReport, prepare_save};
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
            pending: &document.pending,
            project: None,
            review: false,
            clean_redundant_greenlines,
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
    let parts: Vec<&str> = [(recovery, "gain recovery"), (left_out, "left-out moments"), (links, "sound set links")]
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
    pub(crate) mix_files: mixes::MixFiles,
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
    /// The project record of the left-out parts, when the project needs a new one.
    pub(crate) unwritten: Option<unwritten::Record>,
    /// The project record of the sound set links, when the project needs a new one.
    pub(crate) sound_sets: Option<sound_sets::LinkRecord>,
    /// HS groups left out before they ever became a circle; the project keeps them as loose hits.
    pub(crate) loose: Vec<roll_back::MomentState>,
    /// The pending files the written difficulty plays, published with the mixes.
    pub(crate) pending_writes: Vec<mixes::StagedMix>,
    /// The pending files the drawn hits play that this Save leaves out of the mapset.
    pub(crate) pending_kept: Vec<pending::PendingSample>,
    /// Where the files this Save creates are recorded.
    pub(crate) ledger: Option<pending::Ledger>,
    /// Expected hitsound state for read-back verification right before writing to disk.
    pub(crate) verify_expected: Hitsounds,
    /// Folder listing (including staged mixes and pending files) for read-back verification.
    pub(crate) verify_folder_files: Vec<String>,
}

impl PreparedSave {
    pub(crate) fn check_current(&self, project: Option<&project::Project>, cancel: &dyn Fn() -> bool) -> Result<(), String> {
        if std::fs::read(&self.path).map_err(|error| error.to_string())? != self.expected {
            return Err(DIFFICULTY_CHANGED.into());
        }
        if let Some(project) = project {
            project.check_current()?;
        }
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

    pub(crate) fn apply(mut self, mut project: Option<&mut project::Project>, cancel: &dyn Fn() -> bool) -> Result<SaveReport, String> {
        self.check_current(project.as_deref(), cancel)?;
        let needs_recovery_write = self.recovery_revision.is_some();
        // Gain recovery and the left-out parts are staged in one project write before the `.osu`
        // write and promoted in one write after it. With the map bytes unchanged there is nothing
        // to wait for, so the left-out record is written as current straight away.
        let promote_unwritten = self.unwritten.is_some() && self.map_changed;
        let promote_links = self.sound_sets.is_some() && self.map_changed;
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
                settings.gain_recovery.get_or_insert_with(Default::default).stage(&self.expected, revision);
            }
            if let Some(record) = self.unwritten {
                let unwritten = settings.unwritten.get_or_insert_with(Default::default);
                if self.map_changed {
                    unwritten.stage(&self.expected, record);
                } else {
                    unwritten.set_current(record);
                }
            }
            if let Some(record) = self.sound_sets {
                let links = settings.sound_sets.get_or_insert_with(Default::default);
                if self.map_changed {
                    links.stage(&self.expected, record);
                } else {
                    links.set_current(record);
                }
            }
            project.save(settings)?;
        }

        // One all-or-nothing write: the mixes, then the pending files the difficulty plays.
        let published_mixes: Vec<String> = self.mix_files.staged.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
        let published_pending: Vec<String> = self.pending_writes.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
        let mut writes = std::mem::take(&mut self.mix_files.staged);
        writes.append(&mut self.pending_writes);
        let publication = mixes::publish(&writes, self.ledger.as_ref(), cancel)?;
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
        match self.out.save_over_expected(&self.path, &self.expected, &BackupPolicy::new(self.backups, 20)) {
            Ok(outcome @ (SaveOutcome::Saved { .. } | SaveOutcome::NothingToSave)) => {
                publication.keep();
                let bytes = self.out.to_bytes();
                let gain_recovery_warning = if needs_recovery_write || promote_unwritten || promote_links {
                    let project = project.expect("a staged record has a project");
                    let mut settings = project.settings.clone();
                    if needs_recovery_write {
                        settings.gain_recovery.as_mut().expect("recovery was staged").promote(&bytes);
                    }
                    if promote_unwritten {
                        settings.unwritten.as_mut().expect("the left-out parts were staged").promote(&bytes);
                    }
                    if promote_links {
                        settings.sound_sets.as_mut().expect("the sound set links were staged").promote(&bytes);
                    }
                    project.save(settings).err()
                } else {
                    None
                };
                let unfinished_record = unfinished_record(needs_recovery_write, promote_unwritten, promote_links);
                Ok(SaveReport {
                    wrote_beatmap: matches!(outcome, SaveOutcome::Saved { .. }),
                    // Read back keeping line ids: the composer's objects name lines of this file, and a
                    // fresh read would renumber every line below an inserted green line.
                    file: self.out.as_written(),
                    problems: Vec::new(),
                    cleaned_greenlines: self.cleaned_greenlines,
                    added_greenlines: self.added_greenlines,
                    written: self.written,
                    drawn: self.drawn,
                    mixed: self.mixed,
                    left_out: self.left_out,
                    hs_circle_ownership: self.ownership,
                    gain_recovery_warning,
                    unfinished_record,
                    published_mixes,
                    published_pending,
                    pending_kept: self.pending_kept.iter().map(|file| file.name.clone()).collect(),
                })
            }
            Ok(SaveOutcome::ChangedOnDisk) => Err(publication.failed(DIFFICULTY_CHANGED.into())),
            Ok(SaveOutcome::AlreadyExists) => Err(publication.failed("The target already exists".into())),
            Err(error) => Err(publication.failed(error.to_string())),
        }
    }
}
