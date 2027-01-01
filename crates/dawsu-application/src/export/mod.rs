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
pub use dawsu_export::{CopySwitches, ExportChoices, ExportOptions, ExportWriteMode, OwnChoices, PreviewOrigin};
pub(crate) use on_save::{OnSave, SavedMap};
pub use slot::{ExportPreview, ExportStatus};
pub(crate) use slot::{PendingManifestCommit, Slot};
pub(crate) use then::Then;

/// The names of the difficulties that are off: `now`, in the order they had. One that is not in the
/// mapset stays on the list, so looking at it changes nothing.
fn kept_names(before: &[String], now: Vec<String>, targets: &[std::path::PathBuf]) -> Vec<String> {
    let is_here = |name: &String| targets.iter().any(|path| path.file_name().is_some_and(|file| *file == **name));
    let mut names: Vec<String> = before.iter().filter(|name| now.contains(name) || !is_here(name)).cloned().collect();
    names.extend(now.into_iter().filter(|name| !before.contains(name)));
    names
}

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
