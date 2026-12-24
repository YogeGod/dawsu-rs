//! Reads and writes `.osu` files so that every unedited line stays byte-identical (ADR 0028).
//! The file is held as its original lines; typed fields are read the way lazer reads them,
//! and every write goes through foundation's safe write (ADR 0038).

mod error;
mod file;
mod folder;
mod memo;
pub mod number;
mod osz;
mod project_archive;
mod records;

pub use error::Error;
pub use file::{
    ChangeSummary, LineEnding, LineSnapshot, LineView, OsuFile, Read, ReadWarning, Refusal, RoundTripReport, SaveOutcome, SetOutcome, StoryboardSample,
    round_trip_check,
};
pub use folder::{FolderIndex, PathRefusal, check_map_path, find_case_insensitive, list_folder, path_on_disk};
pub use osz::{OszChanges, OszExport, OszImport, OszLimits, export_osz, export_osz_with, import_osz};
pub use project_archive::{ArchiveError, ArchiveRefusal, ArchiveWriter, ProjectArchive, mapset_files};
pub use records::{HitObject, HitSample, ObjectKind, SliderFields, TimingPoint};

/// A line of a file, stable across inserts and removals of other lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LineId(pub(crate) u64);
