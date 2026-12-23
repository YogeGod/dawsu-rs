//! What the Sample Editor has open.

use dawsu_foundation::SampleIdentity;
use std::path::PathBuf;

/// Origin of the sample currently loaded in the Sample Editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SampleEditTarget {
    Lane {
        map_path: PathBuf,
        doc_generation: u64,
        lane: SampleIdentity,
        label: String,
        can_replace: bool,
    },
    StandaloneFile {
        path: PathBuf,
        label: String,
    },
    /// A sound of the hitsound pack maker, which shows the editor inside its own window.
    KitSound {
        label: String,
    },
}

impl SampleEditTarget {
    pub fn label(&self) -> &str {
        match self {
            SampleEditTarget::Lane { label, .. } | SampleEditTarget::StandaloneFile { label, .. } | SampleEditTarget::KitSound { label } => label,
        }
    }

    /// A save gives the open map its next generation, and the lane being edited stays the same lane.
    pub(crate) fn on_save_generation_bump(&mut self, prev_gen: u64, next_gen: u64) {
        if let Self::Lane { doc_generation, .. } = self
            && *doc_generation == prev_gen
        {
            *doc_generation = next_gen;
        }
    }

    pub fn can_replace_lane(&self) -> bool {
        matches!(self, SampleEditTarget::Lane { can_replace: true, .. })
    }
}
