//! What one Export did, for its message.

use super::{HitCounts, WritePlan};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exported {
    /// The difficulties whose file changes.
    pub written: usize,
    /// The difficulties that already are as planned. They are not written and get no backup.
    pub unchanged: usize,
    pub skipped: usize,
    /// The hits of all planned difficulties together.
    pub hits: HitCounts,
    /// The files with only a default sound that were left out.
    pub default_sounds: usize,
}

/// "1 difficulty", "2 difficulties".
pub(crate) fn difficulties(count: usize) -> String {
    format!("{count} {}", if count == 1 { "difficulty" } else { "difficulties" })
}

impl Exported {
    pub(crate) fn of(plan: &WritePlan, default_sounds: usize) -> Self {
        let unchanged = plan.files.iter().filter(|planned| planned.expected.as_deref() == Some(planned.file.to_bytes().as_slice())).count();
        let mut hits = HitCounts::default();
        for (_, counts) in plan.hit_counts() {
            hits.written += counts.written;
            hits.left_out += counts.left_out;
            hits.replaced += counts.replaced;
            hits.no_object += counts.no_object;
            hits.others_left_out += counts.others_left_out;
        }
        Self { written: plan.files.len() - unchanged, unchanged, skipped: plan.skipped.len(), hits, default_sounds }
    }

    /// "exported to 2 difficulties".
    pub(crate) fn action(&self) -> String {
        format!("exported to {}", difficulties(self.written))
    }

    /// The sentences after what was written, one for each thing worth knowing.
    pub(crate) fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.unchanged > 0 {
            notes.push(format!("{} already up to date.", difficulties(self.unchanged)));
        }
        if self.hits.left_out > 0 {
            let keep = if self.hits.left_out == 1 { "keeps" } else { "keep" };
            notes.push(format!(
                "{} of {} hits. {} {keep} the sound the map had.",
                self.hits.written,
                self.hits.written + self.hits.left_out,
                self.hits.left_out
            ));
        }
        if self.hits.others_left_out > 0 {
            let keep = if self.hits.others_left_out == 1 { "other object keeps its sound" } else { "other objects keep their sound" };
            notes.push(format!("{} {keep}.", self.hits.others_left_out));
        }
        if self.skipped > 0 {
            notes.push(format!("{} skipped, see Export.", difficulties(self.skipped)));
        }
        if self.default_sounds > 0 {
            let sounds = if self.default_sounds == 1 { "default sound" } else { "default sounds" };
            notes.push(format!("{} {sounds} left out.", self.default_sounds));
        }
        notes
    }
}
