//! Reads and writes `.osu` files so that every unedited line stays byte-identical (ADR 0028).
//! The file is held as its original lines; typed fields are read the way lazer reads them,
//! and every write goes through foundation's safe write (ADR 0038).

mod error;
mod file;
mod folder;
mod memo;
pub mod number;
mod osz;
#[cfg_attr(not(test), expect(dead_code, reason = "reading and writing maps use it from step 2 of the pamuso plan on"))]
mod pamuso;
mod project_archive;
mod records;

pub use error::Error;
pub use file::{ChangeSummary, LineEnding, LineSnapshot, LineView, OsuFile, Read, ReadWarning, Refusal, SaveOutcome, SetOutcome, StoryboardSample};
pub use folder::{FolderIndex, PathRefusal, check_map_path, find_case_insensitive, list_folder, path_on_disk};
pub use osz::{OszChanges, OszExport, OszImport, OszLimits, export_osz, export_osz_with, import_osz};
pub use project_archive::{ArchiveError, ArchiveRefusal, ArchiveWriter, ProjectArchive, mapset_files};
pub use records::{HitObject, HitSample, ObjectKind, SliderFields, TimingPoint};

/// A line of a file, stable across inserts and removals of other lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LineId(pub(crate) u64);
