//! "Mute empty slider ends" for the open difficulty, by the rule Export also uses
//! (`dawsu_hitsounding::slider_end_mute`).

use crate::Application;
use dawsu_hitsounding::slider_end_mute::{apply_slider_end_mutes, default_open_diff_mute_options, find_unmuted_empty_slider_ends};

impl Application {
    /// Counts how many unmuted empty slider tails (`>= 0.5` beats, no non-hitnormal additions,
    /// not already at 5% volume) the open difficulty has. Returns `0` when no difficulty is open
    /// or when viewing a `[Hitsounds]` difficulty (`hs_mode == true`).
    pub fn count_unmuted_empty_slider_ends(&self) -> usize {
        let Some(doc) = self.doc_session.document.as_ref() else {
            return 0;
        };
        if doc.hs_mode {
            return 0;
        }
        let opts = default_open_diff_mute_options();
        find_unmuted_empty_slider_ends(doc.composer.hitsounds(), &doc.file, &opts).len()
    }

    /// Mutes all unmuted empty slider ends in the open difficulty to 5% volume as a single Undo
    /// transaction (`"Mute empty slider ends"`).
    ///
    /// Strictly idempotent: when `0` candidates remain (or on a `[Hitsounds]` difficulty), makes
    /// no edit, creates no Undo entry, and does not dirty the document.
    pub fn mute_empty_slider_ends(&mut self) -> Result<usize, String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before muting slider ends.".into());
        }
        let Some(doc) = self.doc_session.document.as_mut() else {
            return Err("Open a difficulty first.".into());
        };
        if doc.hs_mode {
            self.shell.status = "No unmuted empty slider ends found".into();
            return Ok(0);
        }
        let opts = default_open_diff_mute_options();
        let candidates = find_unmuted_empty_slider_ends(doc.composer.hitsounds(), &doc.file, &opts);
        if candidates.is_empty() {
            self.shell.status = "No unmuted empty slider ends found".into();
            return Ok(0);
        }
        let mut changed = 0usize;
        doc.composer.apply("Mute empty slider ends", |hits| {
            changed = apply_slider_end_mutes(hits, &candidates);
        });
        if changed == 0 {
            self.shell.status = "No unmuted empty slider ends found".into();
            return Ok(0);
        }
        let noun = if changed == 1 { "empty slider end" } else { "empty slider ends" };
        self.shell.status = format!("Muted {changed} {noun} (5% volume)");
        self.refresh_recovery_edit();
        self.sync_audio();
        self.bump_view_revision();
        Ok(changed)
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/slider_end_mute_action.rs"]
mod tests;
