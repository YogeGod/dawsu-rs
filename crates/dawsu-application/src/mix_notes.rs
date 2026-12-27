//! Plain-English notes on what mastering did to the mix files a write makes, or could not fix
//! (owner Q2, Q10, Q12, 2026-12-10). They only warn: a write never fails on them.

use crate::OutputProblem;
use crate::mixes::StagedMix;
use dawsu_osu_format::OsuFile;
use std::path::Path;

fn file_name(mix: &StagedMix) -> String {
    mix.path.file_name().map_or_else(|| mix.path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// The notes of one mix; the trim is listed only when `with_trim` (it is a fix, not a problem).
fn note_lines(mix: &StagedMix, with_trim: bool) -> Vec<String> {
    let (notes, name) = (mix.notes(), file_name(mix));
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
    if notes.quieter_db >= 0.1 {
        lines.push(format!("{name}: turned down {:.1} dB so it does not clip; this hit plays that much quieter than drawn.", notes.quieter_db));
    }
    lines
}

/// Export's lines for each newly made mix.
pub(crate) fn lines(mixes: &[StagedMix]) -> Vec<String> {
    mixes.iter().filter(|mix| !mix.is_reused()).flat_map(|mix| note_lines(mix, true)).collect()
}

/// Save's warnings for each newly made mix, each at the first hit or green line that plays it.
pub(crate) fn problems(mixes: &[StagedMix], out: &OsuFile, path: &Path) -> Vec<OutputProblem> {
    let mut problems = Vec::new();
    for mix in mixes.iter().filter(|mix| !mix.is_reused()) {
        let time = first_use(mix, out);
        let next_step = "Listen to this hit. If it is not right, change one of its sounds and save again.";
        let warning = |message| OutputProblem { target: path.into(), timeline: path.into(), time, message, next_step };
        problems.extend(note_lines(mix, false).into_iter().map(warning));
    }
    problems
}

/// Not a number when no hit or green line plays it by itself: then the warning has no time.
fn first_use(mix: &StagedMix, out: &OsuFile) -> f64 {
    let name = file_name(mix);
    let plays =
        |index: i32, filename: Option<&str>| mix.index.is_some_and(|own| index == own as i32) || filename.is_some_and(|f| f.eq_ignore_ascii_case(&name));
    let on_object =
        out.hit_objects().into_iter().find(|object| object.hit_sample().is_some_and(|s| plays(s.index, s.filename.as_deref()))).map(|object| object.time());
    on_object
        .or_else(|| out.timing_points().iter().find(|point| point.sample_index().is_some_and(|index| plays(index, None))).map(|point| point.time()))
        .unwrap_or(f64::NAN)
}
