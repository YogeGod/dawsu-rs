//! Opening, saving and recovery for `Application`, with the per-frame poll of background jobs, the
//! mapset folder watch, and MIDI and instrument loading.

pub(crate) mod carried_hits;
pub(crate) mod cut_off;
mod export_lanes;
mod folder_watch;
mod follow;
mod hs_diff;
mod keep_edits;
mod kit_samples;
pub(crate) use keep_edits::{KeepEdits, LostSliders, Merged};
mod last_save;
pub(crate) use last_save::{CheckedSave, LastSaves};
mod load;
mod midi_and_instruments;
mod moved;
mod open;
pub(crate) mod osz_export;
mod poll;
mod save;
pub(crate) use save::loose_rows;
mod save_done;
mod session;
pub(crate) mod switch;

pub use load::problem_description;
#[cfg(test)]
pub(crate) use load::restore_project_hits;
pub(crate) use load::{left_out_problem, load, project_hits, recorded_pending};
pub use moved::MovedAnswer;
