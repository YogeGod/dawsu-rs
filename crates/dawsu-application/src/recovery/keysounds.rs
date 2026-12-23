//! The unsaved keysounds in a recovery copy.

use super::*;
use dawsu_keysounding::KeysoundProject;

/// The keysounds as a recovery copy stores them. Older builds ignore this part.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedKeysounds {
    /// The text of a `.dawsuks` file.
    project: String,
    /// The SHA-256 of the difficulty's keysound file that the session started from.
    saved: Option<String>,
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
        Ok(SavedKeysounds { project, saved: self.saved_bytes.as_deref().map(sha256_hex) })
    }
}
