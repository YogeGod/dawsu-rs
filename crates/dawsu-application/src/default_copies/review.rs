//! Default sound copies in the output review (R-DEFAULT-COPY-COPY-GENERATE): Map > Copy
//! hitsounds and Generate hitsound difficulty hold back the same default copies Export does
//! (`super::hold_back`) and write one only when the mapper chose Write the copy in the review.
//! Leave it out is the default, and leaving a copy out changes no other file.
//!
//! Generate's receipt lists Generate's own mixes as the first `count` of the plan's mixes
//! (`WritePlan::generated`), so holding back and putting back keep that prefix and its count right.

use super::{DefaultCopy, file_name, is_held};
use crate::mixes::StagedMix;
use crate::output::WritePlan;
use crate::{Application, OutputProblem};
use std::collections::BTreeSet;
use std::path::Path;

/// The default copies of the pending output review, the files held back and the mapper's choices.
#[derive(Default)]
pub(crate) struct Review {
    copies: Vec<DefaultCopy>,
    held: Vec<StagedMix>,
    /// How many of the first `held` files are Generate's own mixes.
    generated: usize,
    /// File names chosen Write the copy. Every new review starts at Leave it out.
    write: BTreeSet<String>,
}

/// Takes the default copies out of a Copy hitsounds or Generate plan (Leave it out) and names
/// each once in `problems`, at its first hit, in the review's words.
pub(crate) fn hold_back(plan: &mut WritePlan, timeline: &Path, problems: &mut Vec<OutputProblem>) -> Review {
    let own = plan.generated.as_ref().map_or(0, |(_, count)| plan.mixes[..(*count).min(plan.mixes.len())].iter().filter(|mix| is_held(mix)).count());
    let before = problems.len();
    let (copies, held) = super::hold_back(plan, timeline, problems);
    if let Some((_, count)) = plan.generated.as_mut() {
        *count -= own;
    }
    for problem in &mut problems[before..] {
        if let Some(copy) = copies.iter().find(|copy| problem.message == super::problem_words(copy)) {
            problem.message = problem_words(copy);
        }
    }
    Review { copies, held, generated: own, write: BTreeSet::new() }
}

/// The problem-list line for a default copy of a Copy hitsounds or Generate review.
fn problem_words(copy: &DefaultCopy) -> String {
    format!(
        "Default sound copy {}: holds only the default {}. {} It is written only when you choose Write the copy under Default sound copies in the review.",
        copy.file_name, copy.sound, copy.reason
    )
}

/// Puts the held files the mapper chose to write back into `plan`: Generate's own at the end of
/// Generate's mixes (its receipt lists them), the others at the end. Answers their names.
pub(crate) fn put_back(plan: &mut WritePlan, review: &Review) -> Vec<String> {
    let chosen = |mix: &&StagedMix| review.write.contains(&file_name(mix));
    let (own, other) = review.held.split_at(review.generated.min(review.held.len()));
    let mut names = Vec::new();
    let mut at = plan.generated.as_ref().map_or(plan.mixes.len(), |(_, count)| *count);
    for mix in own.iter().filter(chosen) {
        plan.mixes.insert(at, mix.clone());
        at += 1;
        names.push(file_name(mix));
    }
    if let Some((_, count)) = plan.generated.as_mut() {
        *count = at;
    }
    for mix in other.iter().filter(chosen) {
        plan.mixes.push(mix.clone());
        names.push(file_name(mix));
    }
    names.dedup();
    names
}

impl Application {
    /// The default copies of the pending Copy hitsounds or Generate review and the file names
    /// chosen Write the copy. Empty without a review.
    pub fn output_default_copies(&self) -> (&[DefaultCopy], &BTreeSet<String>) {
        match self.save_export.output_review {
            Some(_) => (&self.save_export.output_copies.copies, &self.save_export.output_copies.write),
            None => (&[], &self.save_export.output_copies.write),
        }
    }

    /// Chooses Write the copy (`write`) or Leave it out for one default copy of the pending
    /// review, by file name, or for all of them (`None`).
    pub fn choose_output_default_copy(&mut self, file_name: Option<&str>, write: bool) {
        if self.save_export.output_review.is_none() {
            return;
        }
        let review = &mut self.save_export.output_copies;
        for copy in review.copies.iter().filter(|copy| file_name.is_none_or(|chosen| chosen == copy.file_name)) {
            if write {
                review.write.insert(copy.file_name.clone());
            } else {
                review.write.remove(&copy.file_name);
            }
        }
        self.bump_view_revision();
    }
}

#[cfg(test)]
mod tests;
