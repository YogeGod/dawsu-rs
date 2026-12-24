//! Open, poll, save and recovery for `Application`, split by responsibility:
//! - `session`: recovery copies, autosave, close, session settings and preferences.
//! - `midi_and_instruments`: MIDI/mania import, live MIDI and tap capture, VST3/SoundFont, keysounds.
//! - `open`: open, reload, revert and job cancel.
//! - `poll`: the per-frame poll of background jobs and audition bursts.
//! - `save`: output problems, the Save review, Save, Generate, Copy hitsounds and Apply output.
//! - `save_done`: what follows a finished Save job.
//! - `keep_edits`: "Keep my edits" after osu! saved the map.
//! - `hs_diff`: creating a Hitsounds difficulty.
//! - `cut_off`: the question about a write that was cut off.
//! - `folder_watch`: mapset sample folder and `.osu` watch, sample registration.
//! - `moved`: a map that was renamed or moved, and an open one whose file is gone.
//! - `load`: the open worker that reads a difficulty and restores its project.

pub(crate) mod cut_off;
mod folder_watch;
mod follow;
mod hs_diff;
mod keep_edits;
pub(crate) use keep_edits::{KeepEdits, LostSliders, Merged};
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

pub use load::problem_description;
#[cfg(test)]
pub(crate) use load::restore_project_hits;
pub(crate) use load::{left_out_problem, load, project_hits, recorded_pending};
pub use moved::MovedAnswer;
