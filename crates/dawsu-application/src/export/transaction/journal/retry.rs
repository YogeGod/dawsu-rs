//! Only retry a Save with unchanged map bytes. Rebuild paths from the
//! current plan, including already-published samples in this mapset.
use super::*;

pub(in crate::export::transaction) struct Retry {
    marker: PathBuf,
    journal_hash: String,
    files: BTreeMap<PathBuf, (Option<String>, Option<String>)>,
    ledger: Option<pending::Ledger>,
}

impl Retry {
    fn digest(&self, journal_hash: &str) -> Result<String, String> {
        Ok(sha256_hex(&serde_json::to_vec(&(journal_hash, &self.files)).map_err(err)?))
    }

    // A missed checkpoint leaves the journal locked. Never treat an unknown
    // file on disk as the expected contents of a sample or project.
    pub(in crate::export::transaction) fn checkpoint(&self, project: Option<&Project>, published: bool) {
        let _ = self.write_checkpoint(project, published);
    }

    fn write_checkpoint(&self, project: Option<&Project>, published: bool) -> Result<(), String> {
        let mut files = self.files.clone();
        if published {
            for (path, (current, planned)) in &mut files {
                if is_output(path, planned) {
                    current.clone_from(planned);
                }
            }
            if let Some(ledger) = &self.ledger {
                ledger.scoped(|path| {
                    let digest = optional(path)?.as_deref().map(sha256_hex);
                    files.get_mut(path).ok_or("Missing ledger")?.0 = digest;
                    Ok(())
                })?;
            }
        }
        if let Some(project) = project {
            let hash = optional(project.path())?.as_deref().map(sha256_hex);
            project.check_current()?;
            files.get_mut(project.path()).ok_or("Missing project")?.0 = hash;
        }
        let digest = sha256_hex(&serde_json::to_vec(&(&self.journal_hash, files)).map_err(err)?);
        safe_write::write_new(&self.marker.with_extension("retry"), digest.as_bytes()).map_err(err)
    }
}

impl Journal {
    pub(in crate::export::transaction) fn arm_save(&mut self, plan: &crate::PreparedSave, interrupted: Option<&[u8]>) -> Result<Option<Retry>, String> {
        let marker = self.markers[0].clone();
        let blocked = || original_snapshot::interrupted(plan.path.parent().unwrap_or(&plan.path));
        if plan.map_changed || (interrupted.is_none() && plan.recovery_revision.is_none()) {
            if interrupted.is_some() {
                return Err(blocked());
            }
            self.arm()?;
            return Ok(None);
        }
        let bytes = serde_json::to_vec(&self.entries).map_err(err)?;
        let mut files: BTreeMap<_, _> = self.entries.iter().map(|e| (e.path.clone(), (e.before.clone(), e.planned.clone()))).collect();
        for mix in plan.mix_files.staged.iter().chain(&plan.pending_writes).filter(|m| m.is_reused()) {
            let hash = mix.digest();
            if optional(&mix.path)?.as_deref().map(sha256_hex).as_ref() != Some(&hash) {
                return Err(blocked());
            }
            files.insert(mix.path.clone(), (Some(hash.clone()), Some(hash)));
        }
        // A cold open following the final project write has no pending
        // samples. Only admit an omitted output if its exact bytes landed.
        if let Some(old) = interrupted {
            #[derive(serde::Deserialize)]
            struct Output {
                path: PathBuf,
                planned: Option<String>,
            }
            let folder = plan.path.parent().ok_or_else(blocked)?;
            for item in serde_json::from_slice::<Vec<Output>>(old).map_err(|_| blocked())? {
                let Some(hash) = item.planned else { continue };
                if files.contains_key(&item.path) {
                    continue;
                }
                let name = item.path.file_name().and_then(|n| n.to_str()).ok_or_else(blocked)?;
                if item.path != folder.join(name) || crate::pending::slot_digest(folder, name)?.as_ref() != Some(&hash) {
                    return Err(blocked());
                }
                files.insert(item.path, (Some(hash.clone()), Some(hash)));
            }
        }
        let retry = Retry { marker: marker.clone(), journal_hash: sha256_hex(&bytes), files, ledger: plan.ledger.clone() };
        if let Some(old) = interrupted {
            let receipt = optional(&marker.with_extension("retry"))?;
            if receipt.as_deref() != Some(retry.digest(&sha256_hex(old))?.as_bytes()) {
                return Err(blocked());
            }
            // Keep the old marker and its binary backups. The marker is never
            // absent between the interrupted transaction and its replacement.
            let policy = safe_write::BackupPolicy::new(marker.parent().unwrap().join("retry-backups"), 10);
            if !matches!(safe_write::replace(&marker, old, &bytes, &policy).map_err(err)?, safe_write::WriteOutcome::Saved { .. }) {
                return Err(blocked());
            }
            self.armed = true;
        } else {
            self.arm()?;
        }
        let digest = retry.digest(&retry.journal_hash)?;
        let _ = safe_write::write_new(&marker.with_extension("retry"), digest.as_bytes());
        Ok(Some(retry))
    }
}

#[test]
fn published_skin_return_records_a_vacant_slot_and_keeps_private_records() {
    let scratch = dawsu_test_support::Scratch::new("slot-return-retry");
    let marker = scratch.path("map.journal");
    let slot = scratch.path("drum-hitnormal9.wav");
    let record = scratch.path("created.json");
    let files = BTreeMap::from([(slot.clone(), (Some("prior audio".into()), None)), (record, (Some("prior record".into()), None))]);
    let mut retry = Retry { marker: marker.clone(), journal_hash: "journal".into(), files, ledger: None };
    retry.write_checkpoint(None, true).unwrap();
    retry.files.get_mut(&slot).unwrap().0 = None;
    assert_eq!(fs::read_to_string(marker.with_extension("retry")).unwrap(), retry.digest(&retry.journal_hash).unwrap());
}
