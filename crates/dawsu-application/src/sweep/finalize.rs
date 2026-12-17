//! Commit staged moves only after a matching document supplied its project.
//! No lock is kept across a poll, so recheck ownership and bytes on the worker.
use super::*;
use crate::project::Project;

#[derive(Default)]
pub(super) struct Finished {
    pub files: Vec<pending::PendingFile>,
    pub project: Option<Project>,
    pub error: Option<String>,
}

pub(super) fn finish(data: &Path, outcome: &mut Outcome, project: Option<Project>, missing: Vec<pending::PendingSample>) {
    let mut done = Finished::default();
    let root = &outcome.root;
    let result = (|| -> Result<(), String> {
        let _guard = crate::original_snapshot::lock(data, root)?;
        let _turn = moves_turn();
        let mut ownership = pending::ownership::Ownership::read(data, root).inspect_err(|_| {
            for Moving { file, temp, path } in outcome.to_pending.drain(..) {
                put_back(&temp, &path);
                outcome.pending.release(&file.name);
            }
        })?;
        let listed = if let Some(mut project) = project {
            let mut settings = project.settings.clone();
            if !missing.is_empty() {
                settings.pending_samples.get_or_insert_with(Vec::new).extend(missing);
            }
            match project.save(settings) {
                Ok(()) => {
                    done.project = Some(project);
                    true
                }
                Err(e) => {
                    done.error = Some(format!("The project could not list the new samples its hits play, so they stay in the mapset: {e}"));
                    false
                }
            }
        } else {
            false
        };
        for Moving { file, temp, path } in outcome.to_pending.drain(..) {
            let matches = |n: &str, h: &str| n.eq_ignore_ascii_case(&file.name) && h != file.sha256;
            if listed
                && !ownership.entries.iter().any(|e| matches(&e.name, &e.sha256))
                && !ownership.manifest.owned_samples.iter().any(|(n, h)| matches(n, h))
                && matches!(path.try_exists(), Ok(false))
                && std::fs::read(&temp).is_ok_and(|bytes| sha256_hex(&bytes) == file.sha256)
                && std::fs::remove_file(&temp).is_ok()
            {
                done.files.push(file);
            } else {
                outcome.pending.release(&file.name);
                put_back(&temp, &path);
            }
        }
        if !done.files.is_empty() {
            ownership.forget(&done.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>());
            ownership.save(data, root)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        outcome.problem = Some(format!("Could not finish unused sample cleanup. {e}"));
    }
    outcome.finalized = Some(done);
}
