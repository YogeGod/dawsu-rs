//! The open difficulty after an Export into its mapset. Export writes the other difficulties from the
//! edits on screen. When the Save after it (`then`) did not go through, its message offers that again.

use crate::Application;
use std::path::PathBuf;

/// The state of the open difficulty that a write was made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ExportedFrom {
    pub(super) write_id: u64,
    source: PathBuf,
    /// The open it belongs to: opening the same file again is another one.
    open: u64,
    generation: u64,
    version: u64,
    hs_mode: bool,
}

/// What a finished Export left unsaved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsavedSource {
    pub write_id: u64,
    pub source: PathBuf,
    /// Saving it also runs "Also export to my difficulties".
    pub also_exports: bool,
    /// Another job runs, so Save has to wait.
    pub busy: bool,
}

impl Application {
    pub(super) fn exported_from(&self, write_id: u64) -> Option<ExportedFrom> {
        let document = self.document()?;
        Some(ExportedFrom {
            write_id,
            source: document.path.clone(),
            open: self.sound_set_prompt_open(),
            generation: self.document_generation(),
            version: document.composer.history.version(),
            hs_mode: document.hs_mode,
        })
    }

    pub(super) fn is_same_open(&self, from: &ExportedFrom) -> bool {
        self.sound_set_prompt_open() == from.open && self.document().is_some_and(|document| document.path == from.source)
    }

    /// The open difficulty, while it still is what the last good Export into its mapset was made from
    /// and is not saved. Nothing while the Save after the Export still goes on. A later edit, Save, open or Export ends it.
    pub fn unsaved_after_export(&self) -> Option<UnsavedSource> {
        let landed = self.save_export.export.landed.as_ref()?;
        if self.save_export.then.is_some() || !self.has_dirty_beatmap() || self.exported_from(landed.write_id).as_ref() != Some(landed) {
            return None;
        }
        Some(UnsavedSource {
            write_id: landed.write_id,
            source: landed.source.clone(),
            // Report the switch. Resolving the current targets reads a receipt from disk and
            // belongs to the Save job, never the per-frame notification.
            also_exports: self.export_on_save(),
            busy: self.is_busy() || self.exports_after_save() || self.is_stroke_open() || self.has_pending_open(),
        })
    }

    /// Saves the difficulty that the write `write_id` came from, as Ctrl+S does. `also_exports` is what
    /// the mapper was told. Everything is checked again here, because the message can be an old one.
    pub fn save_after_export(&mut self, write_id: u64, also_exports: bool) -> Result<(), &'static str> {
        let unsaved = self.unsaved_after_export().filter(|unsaved| unsaved.write_id == write_id);
        let unsaved = unsaved.ok_or("The difficulty changed after that Export. Save it with Ctrl+S.")?;
        if unsaved.busy {
            return Err("Wait for the current job to finish, then save.");
        }
        if unsaved.also_exports != also_exports {
            return Err("What Save does has changed. Check the message and click again.");
        }
        // One Export offers one Save.
        self.save_export.export.landed = None;
        self.save();
        Ok(())
    }
}
