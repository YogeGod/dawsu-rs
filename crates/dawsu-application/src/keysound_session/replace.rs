//! Other tracks in the place of the open ones, in one Undo step: those of an opened keysound file,
//! or the unsaved ones of a recovery copy.

use super::persistence::{default_dawsuks_path, unload_instrument, unload_instruments};
use crate::Application;
use crate::recovery::SavedKeysounds;
use dawsu_foundation::digest::sha256_hex;
use dawsu_keysounding::KeysoundDocument;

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

/// Brings back the unsaved keysounds of a recovery copy, over the saved ones that were just loaded.
/// Returns false when the copy has to stay on the start screen: it could not be read and holds
/// nothing else.
pub(crate) fn restore_unsaved_keysounds(app: &mut Application, saved: &SavedKeysounds) -> bool {
    let project = match saved.project() {
        Ok(project) => project,
        Err(error) if error.is_newer() => {
            app.shell.warnings.push("The keysounds in this recovery copy were saved by a newer dawsu!. Update dawsu! to open them. The copy is kept.".into());
            return false;
        }
        Err(_) => {
            app.shell.warnings.push("The keysounds in this recovery copy could not be read. The copy is kept.".into());
            return !saved.is_alone();
        }
    };
    let on_disk = app.keysound.keysound_history.saved_bytes.as_deref().map(sha256_hex);
    let replaced = replace_document(app, project.document);
    if replaced.damaged_file {
        app.shell.warnings.push(DAMAGED.into());
    } else if replaced.changed && on_disk.is_some() && on_disk.as_deref() != saved.saved() {
        let newer = "These keysounds were saved again after this copy was made. Press Ctrl+Z in Keysounds to see the saved ones.";
        app.shell.warnings.push(newer.into());
    }
    true
}

/// Undo or Redo. The plug-ins that the step changes start again, with the sounds that it brings back.
pub(super) fn step(app: &mut Application, undo: bool) -> bool {
    if undo && app.stop_picked_vst3() {
        return false;
    }
    let whole = app.keysound.keysound_history.next_is_whole(undo);
    let changed = app.keysound.keysound_history.next_plug_ins(undo, &app.keysound.keysounds.document);
    if whole || !changed.is_empty() {
        app.remember_vst3_instruments();
    }
    let (history, document) = (&mut app.keysound.keysound_history, &mut app.keysound.keysounds.document);
    // What is picked inside a plug-in is no step. One that runs has it, and for one that still loads its track has it.
    let loading = document.tracks.iter().filter(|t| !whole && !changed.contains(&t.id) && !history.track_instances.contains_key(&t.id));
    let sounds: Vec<_> = loading.map(|t| (t.id, t.instrument.vst3_state_b64.clone())).collect();
    let done = if undo { history.undo(document) } else { history.redo(document) };
    for (id, sound) in sounds {
        if let Some(track) = document.tracks.iter_mut().find(|t| t.id == id && t.instrument.vst3_state_b64 != sound) {
            track.instrument.vst3_state_b64 = sound;
            history.has_other_sound();
        }
    }
    if done && whole {
        restart_instruments(app);
    } else if done && !changed.is_empty() {
        changed.into_iter().for_each(|track| unload_instrument(app, track));
        app.spawn_keysound_vst3_restore();
    } else if done {
        // A step from before a scan only names the plug-in that the scan found.
        app.find_keysound_plugins();
    }
    done
}

fn restart_instruments(app: &mut Application) {
    unload_instruments(app);
    app.spawn_keysound_vst3_restore();
}

/// A damaged file in the difficulty's own place was not loaded, and Save would refuse to write over
/// it. From now on it may, with a backup. A file that can be read is of another window and stays.
pub(super) fn save_over_damaged_file(app: &mut Application) -> bool {
    if app.keysound.keysound_history.project_path.is_some() {
        return false;
    }
    let Some(own) = default_dawsuks_path(app) else { return false };
    let Ok(bytes) = std::fs::read(&own) else { return false };
    if !matches!(super::guard::parse(&bytes), Err(super::guard::Unreadable::Damaged(_))) {
        return false;
    }
    app.keysound.keysound_history.project_path = Some(own);
    app.keysound.keysound_history.saved_bytes = Some(bytes);
    true
}
