use crate::app_save_io::{CheckedSave, LastSaves};
use crate::{Application, JobResult, OutputProblem, PreparedSave, mix_notes, project};
use std::path::PathBuf;

pub(crate) struct SaveJob {
    pub(crate) document_generation: u64,
    pub(crate) keysound: Option<(PathBuf, u64)>,
    pub(crate) version: u64,
    pub(crate) path: PathBuf,
    pub(crate) then_export: ThenExport,
    pub(crate) hs_mode: bool,
    pub(crate) settings: Option<Box<project::SessionSettings>>,
    pub(crate) project: Option<Box<project::Project>>,
    pub(crate) diagnostics: Vec<OutputProblem>,
    pub(crate) checked_save: Option<CheckedSave>,
}

/// Whether the other difficulties may follow this Save (`export::OnSave`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ThenExport {
    /// Live Sync saves by itself, and that never exports.
    pub(crate) by_hand: bool,
    /// The Save after an Export. The other difficulties are written already.
    pub(crate) after_export: bool,
    /// This Save stopped the export of the Save before it, whose message never came: whether that
    /// Save wrote the difficulty.
    pub(crate) dropped: Option<bool>,
}

pub(crate) struct PendingSave {
    pub(crate) last_saves: LastSaves,
    pub(crate) data_root: PathBuf,
    pub(crate) document_generation: u64,
    pub(crate) keysound: Option<(PathBuf, u64)>,
    pub(crate) version: u64,
    pub(crate) then_export: ThenExport,
    pub(crate) hs: bool,
    pub(crate) plan: PreparedSave,
    pub(crate) project: Option<project::Project>,
    pub(crate) settings: Option<project::SessionSettings>,
    /// The look at the mapset that a refused Save brings up to date, when new samples wait.
    pub(crate) others: Option<crate::pending::Others>,
}

impl PendingSave {
    pub(crate) fn finish(mut self, cancel: &dyn Fn() -> bool) -> JobResult {
        let path = self.plan.path.clone();
        let diagnostics = mix_notes::problems(&self.plan.mix_files.staged, &self.plan.verify_expected, &path);
        let noted = mix_notes::noted_files(&self.plan.mix_files.staged);
        let result = path.parent().ok_or_else(|| "Missing mapset folder".to_string()).and_then(|folder| {
            if crate::practice::is_practice_mapset_path(folder) {
                let root = crate::practice::practice_project_root_for(folder).ok_or("Missing practice session")?;
                let _guard = crate::original_snapshot::lock(&root, folder)?;
                return self.plan.apply(self.project.as_mut(), cancel);
            }
            crate::export::transaction::save(&self.data_root, self.plan, &mut self.project, cancel)
        });
        if let Some(others) = self.others.as_ref().filter(|_| result.is_err()) {
            others.look();
        }
        let checked_save = result.as_ref().ok().and_then(|report| self.last_saves.after_write(&path, self.hs, report, noted, &diagnostics, cancel));
        JobResult::Save {
            job: SaveJob {
                document_generation: self.document_generation,
                keysound: self.keysound,
                version: self.version,
                path,
                then_export: self.then_export,
                hs_mode: self.hs,
                project: self.project.map(Box::new),
                settings: self.settings.map(Box::new),
                diagnostics,
                checked_save,
            },
            result: result.map(Box::new),
        }
    }
}

/// Last confirmed write, independent of status changes while opening another difficulty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BeatmapSaveOutcome {
    Clean(String),
    Warning(String),
}

#[derive(Default)]
pub(crate) struct SaveEvents {
    beatmap_revision: u64,
    outcome: Option<BeatmapSaveOutcome>,
    output_revision: u64,
}

impl Application {
    pub fn beatmap_save_revision(&self) -> u64 {
        self.save_export.saves.beatmap_revision
    }
    pub fn beatmap_save_outcome(&self) -> Option<&BeatmapSaveOutcome> {
        self.save_export.saves.outcome.as_ref()
    }

    /// Keysound projects, WAVs and volume curves never request a beatmap reload.
    pub fn output_save_revision(&self) -> u64 {
        self.save_export.saves.output_revision
    }

    pub(crate) fn record_output_save(&mut self, status: String) {
        self.shell.status = status;
        self.save_export.saves.output_revision = self.save_export.saves.output_revision.wrapping_add(1);
        self.bump_view_revision();
    }

    pub(crate) fn record_beatmap_save(&mut self, outcome: BeatmapSaveOutcome) {
        // The map in osu! did not change, so there is nothing to reload there. The project's own
        // message comes once its file is written.
        if self.doc_session.project_file.is_some() {
            return;
        }
        self.save_export.saves.beatmap_revision = self.save_export.saves.beatmap_revision.wrapping_add(1);
        self.save_export.saves.outcome = Some(outcome);
        self.bump_view_revision();
    }
}
