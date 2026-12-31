use dawsu_hitsounding::{Hitsounds, Place, ProblemKind, SaveProblem};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct OutputProblem {
    pub target: PathBuf,
    pub timeline: PathBuf,
    /// Not finite for a warning about a whole file.
    pub time: f64,
    pub message: String,
    /// What the mapper can do about it.
    pub next_step: &'static str,
}

/// What to do about a hit that Save or Export cannot write as drawn.
fn next_step(kind: &ProblemKind) -> &'static str {
    match kind {
        ProblemKind::NoObject => "Move the hit onto an object, or delete it.",
        ProblemKind::NeedsSampleMix(layers) if layers.is_empty() => "Add a hit here, or leave it if the old sound is fine.",
        ProblemKind::NeedsSampleMix(_) => "Use fewer different sounds here, then save again.",
        ProblemKind::NeedsGreenLine => "Give this hit the volume and sample set of the one before it, then save again.",
        ProblemKind::LookupWindowTaken => "Give both the same volume and sample set, or move the close green line in osu!.",
        ProblemKind::LineRefused => "Undo the change on this object, then save again.",
        ProblemKind::BodyVolumeNeedsHead => "Give the slider and its start the same volume, then save again.",
        ProblemKind::SliderSoundOnHit(_) => "Remove the slider sound from this hit, then save again.",
        ProblemKind::SoundUnavailable(_) => "Put the file back, or choose another sample for its lane.",
    }
}

impl OutputProblem {
    pub(super) fn new(problem: &SaveProblem, target: &Path, timeline: &Path) -> Self {
        Self {
            target: target.into(),
            timeline: timeline.into(),
            time: problem.time.ms(),
            message: super::problem_description(&problem.kind, problem.time.ms()),
            next_step: next_step(&problem.kind),
        }
    }

    pub(super) fn with_message(mut self, message: &str) -> Self {
        self.message = message.into();
        self
    }
}

/// The times of hits with no object (v3's "orphaned"): moments that hold at least one hit and sit
/// on no object, once per moment. osu! never plays them. Outside HS mode Save keeps them in the
/// project; a difficulty with no project can't keep them, so each also stays a Save problem
/// (NoObject). In HS mode Save makes them circles, so none is orphaned.
pub fn orphaned_hit_times(hits: &Hitsounds, hs_mode: bool) -> Vec<f64> {
    if hs_mode {
        return Vec::new();
    }
    hits.moments().iter().filter(|moment| moment.place() == Place::NoObject && moment.hits().next().is_some()).map(|moment| moment.time().ms()).collect()
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/problems.rs"]
mod tests;

/// Where F8 / Shift+F8 (and the status bar's Next problem) last stopped in `output_problems()`.
#[derive(Default)]
pub(crate) struct ProblemCursor {
    /// The index shown last, in the problem set below.
    shown: Option<usize>,
    /// The problem set `shown` points into; another set starts over.
    set: ProblemSet,
}

/// The state of the difficulty, and what was wrong with it: another edit or reason is another set.
#[derive(Default, PartialEq)]
struct ProblemSet {
    revision: Option<(u64, u64, bool)>,
    problems: Vec<(PathBuf, u64, String)>,
}

impl super::Application {
    fn problem_set(&self, problems: &[OutputProblem]) -> ProblemSet {
        ProblemSet {
            revision: self.document().map(|d| (self.document_generation(), d.composer.history.version(), d.hs_mode)),
            problems: problems.iter().map(|p| (p.target.clone(), p.time.to_bits(), p.message.clone())).collect(),
        }
    }

    /// The problem Next problem stopped at, its index and how many there are. None once the
    /// difficulty or its problems changed.
    pub fn shown_problem(&self) -> Option<(usize, usize, OutputProblem)> {
        let index = self.save_export.problem_cursor.shown?;
        let problems = self.output_problems();
        if self.problem_set(&problems) != self.save_export.problem_cursor.set {
            return None;
        }
        Some((index, problems.len(), problems.get(index)?.clone()))
    }

    /// Shows the problem at `index` and goes to its time, when it has one.
    pub fn show_problem(&mut self, index: usize) {
        let problems = self.output_problems();
        let Some(problem) = problems.get(index) else { return };
        self.save_export.problem_cursor = ProblemCursor { shown: Some(index), set: self.problem_set(&problems) };
        if problem.time.is_finite() {
            self.seek(problem.time.max(0.0));
        }
        self.bump_view_revision();
    }

    /// Next problem starts over after this.
    pub fn close_problem(&mut self) {
        self.save_export.problem_cursor = ProblemCursor::default();
        self.bump_view_revision();
    }

    /// Goes to the next (`step` 1) or previous (`step` -1) output problem, wrapping.
    fn step_problem(&mut self, step: isize) {
        let len = self.output_problems().len() as isize;
        if len == 0 {
            self.save_export.problem_cursor = ProblemCursor::default();
            self.set_status("No problems to step through.");
            return;
        }
        let index = match self.shown_problem() {
            Some((i, ..)) => (i as isize + step).rem_euclid(len),
            None if step < 0 => len - 1,
            None => 0,
        };
        self.show_problem(index as usize);
    }
}

pub(super) fn bind_commands(registry: &mut dawsu_editor::commands::CommandRegistry<super::Application>) {
    use dawsu_editor::commands::{CommandDefinition, areas};
    use dawsu_editor::keys::{Key, KeyCombination as K, Mods};
    registry.bind(
        &CommandDefinition::new("nextProblem", "Go to the next problem").keys(&[K::plain(Key::F8)]),
        areas::HS_MAP_OUTPUT,
        |app| {
            app.step_problem(1);
            Ok(())
        },
        Some(|app| !app.jobs.busy),
    );
    registry.bind(
        &CommandDefinition::new("previousProblem", "Go to the previous problem").keys(&[K::new(Key::F8, Mods::SHIFT)]),
        areas::HS_MAP_OUTPUT,
        |app| {
            app.step_problem(-1);
            Ok(())
        },
        Some(|app| !app.jobs.busy),
    );
}
