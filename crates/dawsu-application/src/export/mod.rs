//! The Export window's preview, kept apart from main's job, error, problem list and review.

mod actions;
pub(crate) mod behind;
mod check;
mod cycle;
mod hitsound_only;
pub(crate) mod last_export;
mod on_save;
mod osz;
pub(crate) mod published;
mod slot;
mod then;
pub(crate) mod transaction;
mod unsaved_source;
pub(crate) mod volume_curves;

#[allow(unused_imports)]
pub use dawsu_export::SingleSampleFormat;
pub use dawsu_export::{ExportChoices, ExportOptions, ExportWriteMode, OwnChoices, PreviewOrigin};
pub(crate) use on_save::{OnSave, SavedMap};
pub use slot::{ExportPreview, ExportStatus};
pub(crate) use slot::{PendingManifestCommit, Slot};
pub(crate) use then::Then;

#[cfg(test)]
use crate::{Application, OutputProblem, export_manifest, output};
#[cfg(test)]
use dawsu_hitsounding::copy::CopyOptions;
#[cfg(test)]
use dawsu_hitsounding::tick_render::TickPolicy;
#[cfg(test)]
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::{Arc, mpsc};

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/export/tests/mod.rs"]
mod tests;
