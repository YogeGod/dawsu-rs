//! Serialize a checkpoint off the UI thread, including replacement file digests.
use super::*;
use dawsu_foundation::safe_write;

#[derive(Serialize)]
struct CheckpointDataRef<'a> {
    source: &'a PathBuf,
    digest: &'a str,
    files: &'a [String],
    last_save: Option<&'a LastSave>,
    working: Working,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pending: &'a [crate::pending::PendingSample],
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    replacements: std::collections::BTreeMap<String, Option<String>>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    skin_returns: &'a [crate::pending::PendingSample],
    #[serde(skip_serializing_if = "Option::is_none")]
    keysounds: Option<SavedKeysounds>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    lane_moves: &'a [LaneMove],
    /// The copy that the session went on from: its work is in this one, too. Only `archive_line`
    /// reads it, and older builds ignore it.
    #[serde(skip_serializing_if = "Option::is_none")]
    goes_on_from: Option<&'a str>,
}

impl Checkpoint {
    pub(crate) fn write(&self, root: &Path) -> Result<RecoveryOffer, String> {
        self.write_with(root, None, None, || Ok(()))
    }

    /// As [`Self::write`], with the unsaved keysounds and the restored copy that the session went on
    /// from. `before_create` runs right before the file is created and can stop it.
    pub(crate) fn write_with(
        &self,
        root: &Path,
        keysounds: Option<UnsavedKeysounds>,
        goes_on_from: Option<&str>,
        before_create: impl FnOnce() -> Result<(), String>,
    ) -> Result<RecoveryOffer, String> {
        let created_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|error| error.to_string())?.as_millis() as u64;
        let id = format!(
            "{} - {} - {created_ms}-{}-{}.json",
            filename_part(&self.mapset),
            filename_part(&self.difficulty),
            std::process::id(),
            NEXT_COPY.fetch_add(1, Ordering::Relaxed)
        );
        let checkpoint = CheckpointDataRef {
            source: &self.source,
            digest: &self.digest,
            files: &self.files,
            last_save: self.last_save.as_deref(),
            working: self.working.to_working(),
            pending: &self.pending,
            skin_returns: &self.skin_returns,
            replacements: self
                .replacements
                .iter()
                .map(|file| {
                    let name = &file.name;
                    let folder = self.source.parent().ok_or("Missing mapset folder")?;
                    let prior = match &file.recovered_before {
                        Some(expected) => expected.clone(),
                        None => crate::pending::slot_digest(folder, name)?,
                    };
                    Ok::<_, String>((name.clone(), prior))
                })
                .collect::<Result<_, _>>()?,
            keysounds: keysounds.map(UnsavedKeysounds::into_saved).transpose()?,
            lane_moves: &self.lane_moves,
            goes_on_from,
        };
        let offer = RecoveryOffer { id, mapset: self.mapset.clone(), difficulty: self.difficulty.clone(), created_ms, source: self.source.clone() };
        let legacy = self.lane_moves.is_empty() && self.skin_returns.is_empty();
        let version = if needs_v3(&checkpoint.working, checkpoint.last_save) {
            CHOKE_VERSION
        } else if legacy {
            VERSION
        } else {
            LANE_MOVES_VERSION
        };
        let record = Record { version, offer, checkpoint };
        let directory = root.join("recovery");
        fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let bytes = serde_json::to_vec(&record).map_err(|error| error.to_string())?;
        before_create()?;
        safe_write::create(&directory.join(&record.offer.id), &bytes).map_err(|error| error.to_string())?;
        Ok(record.offer)
    }
}
