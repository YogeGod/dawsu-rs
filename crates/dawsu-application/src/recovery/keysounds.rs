//! The unsaved keysounds in a recovery copy.

use super::*;
use dawsu_keysounding::KeysoundProject;
use std::time::UNIX_EPOCH;

/// The keysounds as a recovery copy stores them. Older builds ignore this part.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedKeysounds {
    /// The text of a `.dawsuks` file.
    project: String,
    /// The SHA-256 of the difficulty's keysound file that the session started from.
    saved: Option<String>,
    /// The copy holds nothing else.
    #[serde(skip)]
    alone: bool,
}

impl SavedKeysounds {
    /// `None` when the text can't be read.
    pub(crate) fn project(&self) -> Option<KeysoundProject> {
        KeysoundProject::from_json(&self.project).ok()
    }

    pub(crate) fn saved(&self) -> Option<&str> {
        self.saved.as_deref()
    }

    pub(crate) fn is_alone(&self) -> bool {
        self.alone
    }
}

impl RecoveryCopy {
    /// Unsaved keysounds and nothing else that is unsaved, by the rule that makes a copy
    /// (`Application::has_unsaved_edits`). Such a copy needs nothing from the map: the difficulty
    /// opens as usual, also when osu! saved it since. Kept sample files do not count, because the
    /// session brings them back.
    pub(crate) fn only_keysounds(&self) -> bool {
        let data = &self.checkpoint;
        data.keysounds.is_some() && !data.working.dirty && data.replacements.is_empty() && data.skin_returns.is_empty()
    }

    /// Such a copy also opens after a save in osu!, but not when another difficulty has the name now.
    pub(crate) fn check_name(&self, data_root: &Path, document: &Document) -> Result<(), String> {
        let made = UNIX_EPOCH + Duration::from_millis(self.offer.created_ms);
        let is_as_it_was = document.last_synced_sha256 == self.checkpoint.digest;
        if !is_as_it_was && crate::project_file::moved::is_another_since(data_root, &document.path, &document.file, made) {
            return Err(HAS_MOVED.into());
        }
        Ok(())
    }

    pub(crate) fn unsaved_keysounds(&self) -> Option<SavedKeysounds> {
        let keysounds = self.checkpoint.keysounds.clone()?;
        Some(SavedKeysounds { alone: self.only_keysounds(), ..keysounds })
    }
}

/// Unsaved keysounds on the way to the thread that writes the copy.
pub(crate) struct UnsavedKeysounds {
    project: KeysoundProject,
    saved_bytes: Option<Vec<u8>>,
}

impl UnsavedKeysounds {
    pub(crate) fn of(app: &crate::Application) -> Option<Self> {
        let keysound = &app.keysound;
        app.has_dirty_keysounds().then(|| Self { project: keysound.keysounds.clone(), saved_bytes: keysound.keysound_history.saved_bytes.clone() })
    }

    pub(super) fn into_saved(self) -> Result<SavedKeysounds, String> {
        let project = self.project.to_json().map_err(|error| error.to_string())?;
        Ok(SavedKeysounds { project, saved: self.saved_bytes.as_deref().map(sha256_hex), alone: false })
    }
}
