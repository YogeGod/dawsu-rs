//! The words a mapper reads when Open, New difficulty, Generate, Copy, Import or a write is
//! refused. All of them live here, so no message shows a Rust variant name. Every caller handles
//! the outcome that went through before it asks for words, so those arms are unreachable.

use dawsu_editor::tempo::SnapSpacingError;
use dawsu_hitsounding::Decompiled;
use dawsu_hitsounding::copy::{CopyOutcome, TargetOutcome};
use dawsu_hitsounding::generate::{GenerateOutcome, NewDiff};
use dawsu_osu_format::{OszExport, OszImport, PathRefusal, Refusal, SaveOutcome};

fn mode_name(mode: i32) -> String {
    match mode {
        0 => "an osu!standard".into(),
        1 => "an osu!taiko".into(),
        2 => "an osu!catch".into(),
        3 => "an osu!mania".into(),
        other => format!("a mode {other}"),
    }
}

pub(crate) fn open(outcome: &Decompiled) -> String {
    match outcome {
        Decompiled::Done(_) => unreachable!("a read difficulty is not a refusal"),
        Decompiled::UnsupportedMode { mode } => format!("This is {} difficulty. dawsu! edits osu!standard and osu!catch difficulties only.", mode_name(*mode)),
        Decompiled::Cancelled => "Opening the difficulty was cancelled.".into(),
    }
}

pub(crate) fn new_difficulty(outcome: &NewDiff) -> String {
    match outcome {
        NewDiff::Planned { .. } => unreachable!("a planned difficulty is not a refusal"),
        NewDiff::BlankName => "Type a name for the new difficulty.".into(),
        NewDiff::VersionTaken => "A difficulty with that name already exists in this mapset. Choose another name.".into(),
        NewDiff::NameTaken => "A difficulty file with that name is already in the mapset folder. Choose another name.".into(),
    }
}

pub(crate) fn generate(outcome: &GenerateOutcome) -> String {
    match outcome {
        GenerateOutcome::Planned { .. } => unreachable!("a planned Generate is not a refusal"),
        GenerateOutcome::NameTaken => "This mapset already has a [Hitsounds] difficulty that dawsu! did not make, so Generate will not overwrite it. Rename or delete that difficulty in osu!, then generate again.".into(),
        GenerateOutcome::VersionTaken => "A difficulty in this mapset is already called \"Hitsounds\". Rename it, then generate again.".into(),
        GenerateOutcome::Cancelled => "Generate was cancelled.".into(),
    }
}

/// Why Generate writes nothing.
pub(crate) enum GenerateRefusal {
    /// The [Hitsounds] that is there stays. `row` is what Export says beside the new difficulty.
    Stays {
        row: &'static str,
        message: String,
    },
    Failed(String),
}

pub(crate) const NOT_MADE_HERE: &str = "[Hitsounds] was not made from this difficulty, so it stays";
pub(crate) const CHANGED_SINCE: &str = "[Hitsounds] was changed since dawsu! made it, so it stays";
const NAME_TAKEN: &str = "another file is called [Hitsounds] already, so it stays";

impl GenerateRefusal {
    pub(crate) fn of(outcome: &GenerateOutcome) -> Self {
        let message = generate(outcome);
        match outcome {
            GenerateOutcome::NameTaken => Self::Stays { row: NOT_MADE_HERE, message },
            GenerateOutcome::VersionTaken => Self::Stays { row: NAME_TAKEN, message },
            _ => Self::Failed(message),
        }
    }
}

impl From<String> for GenerateRefusal {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl From<&str> for GenerateRefusal {
    fn from(error: &str) -> Self {
        Self::Failed(error.into())
    }
}

impl From<GenerateRefusal> for String {
    fn from(refusal: GenerateRefusal) -> Self {
        match refusal {
            GenerateRefusal::Stays { message, .. } | GenerateRefusal::Failed(message) => message,
        }
    }
}

pub(crate) fn copy(outcome: &CopyOutcome) -> String {
    match outcome {
        CopyOutcome::Targets(_) => unreachable!("planned Copy targets are not a refusal"),
        CopyOutcome::InvalidOptions(why) => format!("Check the Copy settings: {why}"),
        CopyOutcome::Cancelled => "Copy was cancelled.".into(),
    }
}

/// Follows the target's file name and a colon.
pub(crate) fn copy_target(outcome: &TargetOutcome) -> String {
    match outcome {
        TargetOutcome::Planned(_) => unreachable!("a planned Copy target is not a refusal"),
        TargetOutcome::UnsupportedMode { mode } => {
            format!("this is {} difficulty, and Copy writes to osu!standard and osu!catch difficulties only", mode_name(*mode))
        }
        TargetOutcome::Refused(why) => why.clone(),
    }
}

/// Why Export skips a difficulty, said after its name.
pub(crate) fn skipped_target(outcome: &TargetOutcome) -> String {
    match outcome {
        TargetOutcome::UnsupportedMode { mode } => format!("{} difficulty, not supported", mode_name(*mode).trim_start_matches("an ").trim_start_matches("a ")),
        other => copy_target(other),
    }
}

pub(crate) fn import(outcome: &OszImport) -> String {
    match outcome {
        OszImport::Imported { .. } => unreachable!("an imported .osz is not a refusal"),
        OszImport::NotAnArchive(why) => format!("This .osz file could not be unpacked: {why}"),
        OszImport::TooLarge => "This .osz file is too large to import.".into(),
        OszImport::TooManyEntries => "This .osz file holds too many files to import.".into(),
        OszImport::UnsafeName(name) => {
            format!("This .osz file holds a file name that could leave the mapset folder: {name}")
        }
        OszImport::Cancelled => "Import was cancelled.".into(),
    }
}

pub(crate) fn export_osz(outcome: &OszExport) -> String {
    match outcome {
        OszExport::Exported => unreachable!("an exported .osz is not a refusal"),
        OszExport::TargetInsideFolder => "Choose a folder outside the mapset folder.".into(),
        OszExport::Cancelled => "Export .osz was cancelled.".into(),
    }
}

/// Follows the written file's path and a colon.
pub(crate) fn write(outcome: &SaveOutcome) -> String {
    match outcome {
        SaveOutcome::Saved { .. } | SaveOutcome::NothingToSave => unreachable!("a finished write is not a refusal"),
        SaveOutcome::ChangedOnDisk => "the file changed on disk after the review, so it was not written. Review again.".into(),
    }
}

/// Why one line of a difficulty could not be changed.
pub(crate) fn line(refusal: &Refusal) -> String {
    match refusal {
        Refusal::NotUtf8 => "the line is not plain UTF-8 text, so dawsu! leaves it as it is",
        Refusal::NotFound => "the line is no longer in the difficulty",
        Refusal::RedLine => "the line is a red line, which dawsu! never removes",
        Refusal::WrongKind => "the line is not the kind this change needs",
        Refusal::CannotFill => "a value before it is missing and cannot be filled in",
        Refusal::LineBreak => "the text holds a line break",
    }
    .into()
}

pub(crate) fn file_name(refusal: &PathRefusal) -> String {
    format!("\"{}\" is not a safe file name: {}", refusal.path, refusal.reason)
}

pub(crate) fn snap(beats: u32, divisions: u32, error: SnapSpacingError) -> String {
    match error {
        SnapSpacingError::Zero => format!("Snap {beats}/{divisions} is not available. Both numbers must be 1 or more."),
        SnapSpacingError::LongAndFraction => {
            format!("Snap {beats}/{divisions} is not available. Use a fraction of a beat, like 1/4, or whole beats, like 2/1.")
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/refusals.rs"]
mod tests;
