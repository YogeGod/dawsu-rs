//! Plain-English notes on what mastering did to the mix files a write makes, or could not fix
//! (owner Q2, Q10, Q12, 2026-12-10). They only warn: a write never fails on them.

use crate::OutputProblem;
use crate::mixes::StagedMix;
use dawsu_export::rc_master::MixNotes;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, rules::read_sample_file_name};
use std::collections::HashMap;
use std::path::Path;

/// A smaller loss of level is not worth a line.
pub(crate) const QUIETER_DB: f32 = 0.1;

pub(crate) fn file_name(mix: &StagedMix) -> String {
    mix.path.file_name().map_or_else(|| mix.path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// The notes of the file `name`; the trim is listed only when `with_trim` (it is a fix, not a problem).
pub(crate) fn note_lines(notes: &MixNotes, name: &str, with_trim: bool) -> Vec<String> {
    let mut lines = Vec::new();
    if with_trim && notes.trimmed_ms >= 0.05 {
        lines.push(format!("{name}: trimmed {:.1} ms of silence from its start (the sounds inside it moved earlier together).", notes.trimmed_ms));
    }
    if let Some(ms) = notes.late_impact_ms {
        lines
            .push(format!("{name}: its loudest part still starts {ms:.1} ms in, later than the 5 ms osu! ranking asks for. Trim the start of the late sound."));
    }
    if notes.quiet {
        lines.push(format!("{name}: very quiet (peak under 1%). It is kept; check that it is not meant to be silent."));
    }
    if notes.quieter_db >= QUIETER_DB {
        lines.push(format!("{name}: turned down {:.1} dB so it does not clip; this hit plays that much quieter than drawn.", notes.quieter_db));
    }
    lines
}

/// Export's lines for each newly made mix.
pub(crate) fn lines(mixes: &[StagedMix]) -> Vec<String> {
    mixes.iter().filter(|mix| !mix.is_reused()).flat_map(|mix| note_lines(mix.notes(), &file_name(mix), true)).collect()
}

/// The files `problems` has a warning for.
pub(crate) fn noted_files(mixes: &[StagedMix]) -> Vec<(String, String)> {
    mixes.iter().filter(|mix| !mix.is_reused() && !note_lines(mix.notes(), "", false).is_empty()).map(|mix| (file_name(mix), mix.digest())).collect()
}

/// By time, those without one last. At one time they stay in the order they came.
fn sort_by_time(problems: &mut [OutputProblem]) {
    problems.sort_by(|a, b| a.time.is_nan().cmp(&b.time.is_nan()).then(a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal)));
}

/// Look at the actual destinations of a write. A slider head can inherit the mix from a green
/// line long before a circle names it, and two unrelated sounds can share a bank number.
pub(crate) fn visit_uses(hits: &Hitsounds, mut visit: impl FnMut(&SampleIdentity, f64)) {
    for moment in hits.moments() {
        for sound in moment.hits() {
            visit(sound, moment.time().ms());
        }
    }
    for body in hits.bodies() {
        visit(body.slide(), body.start().ms());
        if body.whistle() {
            visit(&body.whistle_lane(), body.start().ms());
        }
        for (time, sound, _) in body.tick_events() {
            visit(sound, time.ms());
        }
    }
}

/// Save's warnings, each at the first use of that exact sound in the verified output.
pub(crate) fn problems(mixes: &[StagedMix], expected: &Hitsounds, path: &Path) -> Vec<OutputProblem> {
    let mut notes = Vec::new();
    for mix in mixes.iter().filter(|mix| !mix.is_reused()) {
        let name = file_name(mix);
        let lines = note_lines(mix.notes(), &name, false);
        if !lines.is_empty() {
            notes.push((read_sample_file_name(&name).unwrap_or(SampleIdentity::File(name)), lines));
        }
    }
    if notes.is_empty() {
        return Vec::new();
    }
    let mut first: HashMap<_, _> = notes.iter().map(|(sound, _)| (sound, f64::NAN)).collect();
    visit_uses(expected, |sound, time| {
        if let Some(at) = first.get_mut(sound) {
            *at = at.min(time);
        }
    });
    let mut problems = Vec::new();
    for (sound, lines) in &notes {
        let time = first[sound];
        let next_step = "Listen to this hit. If it is not right, change one of its sounds and save again.";
        let warning = |message| OutputProblem { target: path.into(), timeline: path.into(), time, message, next_step };
        problems.extend(lines.iter().cloned().map(warning));
    }
    sort_by_time(&mut problems);
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn warnings_go_by_time_with_untimed_ones_last_and_equal_times_in_order() {
        let times = [f64::NAN, 3000.0, 1000.0, -f64::NAN, 1000.0, -20.0];
        let mut problems: Vec<_> = (times.iter().enumerate())
            .map(|(i, &time)| OutputProblem { target: PathBuf::new(), timeline: PathBuf::new(), time, message: i.to_string(), next_step: "" })
            .collect();
        sort_by_time(&mut problems);
        let order: Vec<_> = problems.iter().map(|p| p.message.as_str()).collect();
        assert_eq!(order, ["5", "2", "4", "1", "0", "3"]);
    }
}
