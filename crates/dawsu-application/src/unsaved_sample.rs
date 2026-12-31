//! A sound the open map plays that its folder does not hold yet, or not in this version: a pending
//! file. Media lists, previews, shows and assigns it like a file of the folder.
//!
//! [`Application::unsaved_sample`] gives it as a path, so it can wait in the same queue as picked
//! files. That path is the kept copy (named after its content) with the sound's own name behind it:
//! nothing is ever at it. `add_lane_from_file` and `replace_lane_sample` look it up again when its
//! turn comes and refuse it when the name stands for another sound by then.

use crate::Application;
use crate::lane_edit::{StagedSample, stage_sample_bytes};
use crate::pending::PendingFile;
use dawsu_audio::AudioClip;
use dawsu_foundation::{SampleIdentity, digest::sha256_hex};
use dawsu_hitsounding::LaneSource;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) struct UnsavedSample {
    file: PendingFile,
    pub(crate) lane: SampleIdentity,
    clip: Arc<AudioClip>,
}

impl UnsavedSample {
    /// The bytes the lane plays, checked, with the clip it already has: no decode.
    pub(crate) fn staged(self) -> Result<StagedSample, String> {
        let Self { file, clip, .. } = self;
        let bytes = std::fs::read(&file.path).map_err(|e| format!("The kept copy of {} could not be read: {e}", file.name))?;
        if sha256_hex(&bytes) != file.sha256 {
            return Err(format!("The kept copy of {} changed.", file.name));
        }
        let ext = file.path.extension().and_then(|e| e.to_str()).unwrap_or("wav").to_owned();
        // As for a picked file: no new `.mp3` hitsounds.
        if ext == "mp3" { stage_sample_bytes(&ext, bytes) } else { Ok(StagedSample { ext, bytes, clip }) }
    }
}

impl Application {
    fn find_unsaved(&self, name: &str) -> Option<UnsavedSample> {
        let document = self.document()?;
        let file = document.pending.get(name)?;
        let plays = |source: &LaneSource| matches!(source, LaneSource::File(sample) if sample.eq_ignore_ascii_case(&file.name));
        let lane = document.composer.hitsounds().lanes().iter().find(|lane| plays(&lane.source))?.identity.clone();
        Some(UnsavedSample { file: file.clone(), clip: self.lane_clip(&lane)?, lane })
    }

    /// The path that stands for the unsaved sound `name` of a lane (see the module's text). `None`
    /// when the map folder's own file is what the lane plays.
    pub fn unsaved_sample(&self, name: &str) -> Option<PathBuf> {
        let UnsavedSample { file, .. } = self.find_unsaved(name)?;
        Some(file.path.join(&file.name))
    }

    /// The unsaved sound `source` stands for; `None` for the path of a real file.
    pub(crate) fn unsaved_from(&self, source: &Path) -> Result<Option<UnsavedSample>, String> {
        let kept = source.parent().filter(|kept| kept.parent() == Some(self.data_root().join("pending-samples").as_path()));
        let (Some(kept), Some(name)) = (kept, source.file_name().and_then(|name| name.to_str())) else { return Ok(None) };
        match self.find_unsaved(name).filter(|unsaved| unsaved.file.path == kept) {
            Some(unsaved) => Ok(Some(unsaved)),
            None => Err(format!("{name} changed. Select it again.")),
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/unsaved_sample.rs"]
mod tests;
