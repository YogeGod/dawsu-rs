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
mod tests {
    use crate::tests::wait;
    use crate::{Application, Document};
    use dawsu_foundation::SampleIdentity;
    use dawsu_test_support::Scratch;

    #[test]
    fn save_review_preserves_diagnostics_and_continuation_uses_checked_save() {
        let scratch = Scratch::new("save-problem-review");
        let map = scratch.path("test.osu");
        let original = include_bytes!("../tests/project-fixture.osu");
        std::fs::write(&map, original).unwrap();
        let mut app = Application::headless();
        app.doc_session.document = Some(Document::read(&map).unwrap());
        let d = app.doc_session.document.as_mut().unwrap();
        let path = d.path.clone();
        for time in [250.0, 350.0] {
            d.composer.add(time, SampleIdentity::File("loose.wav".into()), 75, 0.0);
        }

        app.review_save();
        wait(&mut app);
        assert!(app.save_problem_review());
        assert!(app.shell.error.is_none());
        assert_eq!(app.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [250.0, 350.0]);
        assert!(app.output_problems().iter().all(|p| p.target == path && p.timeline == path));
        assert_eq!(std::fs::read(&map).unwrap(), original);

        app.save_with_backups(scratch.path("backups"));
        wait(&mut app);
        assert!(!app.save_problem_review());
        assert!(app.shell.error.as_deref().unwrap().contains("2 hits cannot be written"));
        assert_eq!(app.output_problems().len(), 2);
        assert!(app.is_dirty());
        assert_eq!(std::fs::read(&map).unwrap(), original);
        assert!(!scratch.path("backups").exists());

        // Diagnostics describe the checked edit revision. A subsequent edit
        // must not leave warnings on the old timeline positions.
        app.doc_session.document.as_mut().unwrap().composer.undo();
        assert!(app.output_problems().is_empty());
        assert!(!app.save_problem_review());
    }

    #[test]
    fn orphaned_hits_are_the_times_of_moments_with_hits_and_no_object() {
        let scratch = Scratch::new("orphaned-hits");
        let map = scratch.path("test.osu");
        std::fs::write(&map, include_bytes!("../tests/project-fixture.osu")).unwrap();
        let mut document = Document::read(&map).unwrap();
        assert!(crate::orphaned_hit_times(document.composer.hitsounds(), false).is_empty(), "the circle at 1000 ms has an object");
        for (time, lane) in [(250.0, "loose.wav"), (250.0, "other.wav"), (1000.0, "loose.wav"), (1500.0, "loose.wav")] {
            document.composer.add(time, SampleIdentity::File(lane.into()), 75, 0.0);
        }
        // Two hits at one time are one moment; a hit on the circle is not orphaned.
        assert_eq!(crate::orphaned_hit_times(document.composer.hitsounds(), false), [250.0, 1500.0]);
        assert!(crate::orphaned_hit_times(document.composer.hitsounds(), true).is_empty(), "HS mode makes them circles");
    }

    #[test]
    fn writable_toolbar_review_does_not_save_until_the_mapper_confirms() {
        let scratch = Scratch::new("staged-toolbar-save");
        let map = scratch.path("test.osu");
        let original = include_bytes!("../tests/project-fixture.osu");
        std::fs::write(&map, original).unwrap();
        let mut app = Application::headless();
        app.doc_session.document = Some(Document::read(&map).unwrap());
        app.doc_session.document.as_mut().unwrap().composer.apply("Change volume", |hits| {
            hits.set_volume(dawsu_hitsounding::MomentId(0), 75);
        });
        app.review_save();
        wait(&mut app);
        assert!(app.is_dirty());
        assert_eq!(std::fs::read(&map).unwrap(), original);
    }
}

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
