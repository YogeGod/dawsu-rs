use crate::{project, roll_back};
use dawsu_hitsounding::{Hitsounds, SaveProblem};
use dawsu_osu_format::OsuFile;

pub struct SaveReport {
    pub(crate) wrote_beatmap: bool,
    pub file: OsuFile,
    pub problems: Vec<SaveProblem>,
    pub cleaned_greenlines: usize,
    /// Green lines this Save added beyond the ones the difficulty had (each change and its restore line).
    pub added_greenlines: usize,
    /// Which hitnormals were to be silent in this Save.
    pub(crate) silent_hitnormals: crate::SilentHitnormals,
    /// The hits written with a silent hitnormal.
    pub silent_hits: usize,
    pub(crate) written: Hitsounds,
    pub(crate) drawn: Hitsounds,
    pub(crate) mixed: Option<Hitsounds>,
    /// Exact pre-mix input for recovery. The editor keeps the source lanes in written.
    pub(crate) projected: Option<Hitsounds>,
    pub(crate) left_out: Vec<roll_back::LeftOut>,
    pub(crate) hs_circle_ownership: Option<project::HsCircleOwnership>,
    pub(crate) gain_recovery_warning: Option<String>,
    /// What the failed project write after the `.osu` write held, for the status line.
    pub(crate) unfinished_record: String,
    /// The sample mix files this Save wrote or reused in the mapset.
    pub(crate) published_mixes: Vec<String>,
    /// The pending files this Save wrote into the mapset.
    pub(crate) published_pending: Vec<String>,
    pub(crate) skin_returns: Vec<crate::pending::PendingSample>,
    /// The pending files the project keeps because the drawn hits play them.
    pub(crate) pending_kept: Vec<String>,
}
