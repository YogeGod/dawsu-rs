//! Other tracks in the place of the open ones, in one Undo step: those of an opened keysound file,
//! or the unsaved ones of a recovery copy.

use super::persistence::{default_dawsuks_path, unload_instruments};
use crate::Application;
use dawsu_keysounding::{KeysoundDocument, KeysoundProject};

pub(super) const DAMAGED: &str = "The keysounds saved here before could not be read. Save replaces them and keeps the old file in the backups folder.";

pub(super) struct Replaced {
    /// False when these were the open tracks already.
    pub(super) changed: bool,
    /// The difficulty's own keysound file is damaged. The next Save replaces it.
    pub(super) damaged_file: bool,
}

/// Puts `document` in the place of the open keysounds, as unsaved work. The plug-ins start again
/// with the sounds of the new tracks: one that went on would keep the sound of the track before.
/// The caller reads the plug-ins' sounds first, for Undo.
pub(super) fn replace_document(app: &mut Application, document: KeysoundDocument) -> Replaced {
    if document == app.keysound.keysounds.document {
        return Replaced { changed: false, damaged_file: false };
    }
    let damaged_file = save_over_damaged_file(app);
    let before = std::mem::replace(&mut app.keysound.keysounds.document, document);
    app.keysound.keysound_history.record_replace(before);
    app.keysound.keysound_history.active_track_id = app.keysound.keysounds.document.tracks.first().map(|t| t.id);
    restart_instruments(app);
    Replaced { changed: true, damaged_file }
}

/// Undo or Redo. A step that replaced all tracks also starts the plug-ins again.
pub(super) fn step(app: &mut Application, undo: bool) -> bool {
    let whole = app.keysound.keysound_history.next_is_whole(undo);
    if whole {
        app.remember_vst3_instruments();
    }
    let (history, document) = (&mut app.keysound.keysound_history, &mut app.keysound.keysounds.document);
    let done = if undo { history.undo(document) } else { history.redo(document) };
    if done && whole {
        restart_instruments(app);
    }
    done
}

fn restart_instruments(app: &mut Application) {
    unload_instruments(app);
    app.spawn_keysound_vst3_restore();
}

/// A damaged file in the difficulty's own place was not loaded, and Save would refuse to write over
/// it. From now on it may, with a backup. A file that can be read is of another window and stays.
fn save_over_damaged_file(app: &mut Application) -> bool {
    if app.keysound.keysound_history.project_path.is_some() {
        return false;
    }
    let Some(own) = default_dawsuks_path(app) else { return false };
    let Ok(bytes) = std::fs::read(&own) else { return false };
    if std::str::from_utf8(&bytes).is_ok_and(|text| KeysoundProject::from_json(text).is_ok()) {
        return false;
    }
    app.keysound.keysound_history.project_path = Some(own);
    app.keysound.keysound_history.saved_bytes = Some(bytes);
    true
}
