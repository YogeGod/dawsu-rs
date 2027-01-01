//! What one Export did, for its message.

use super::{HitCounts, WritePlan};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exported {
    /// The difficulties whose file changes.
    pub written: usize,
    /// The difficulties that already are as planned. They are not written and get no backup.
    pub unchanged: usize,
    pub skipped: usize,
    /// The names of the difficulties left out because the mapper has to choose first.
    pub unknown: Vec<String>,
    /// Copy hitsounds is off, so an Export does not make them known.
    pub no_hitsounds: bool,
    /// The mapper's own changes that stay in the difficulties.
    pub kept: usize,
    /// The new objects that lost a sound of their own to a hit of the open difficulty.
    pub gave_way: usize,
    /// The hits of all planned difficulties together, without the next number.
    pub hits: HitCounts,
    /// The hits the new hitsound difficulty has no circle for. It has no older sound to keep.
    pub not_in_base: usize,
    /// The files with only a default sound that were left out.
    pub default_sounds: usize,
    /// Volume curves that were not written, and why.
    pub volume_notes: Vec<String>,
}

/// "1 difficulty", "2 difficulties".
pub(crate) fn difficulties(count: usize) -> String {
    format!("{count} {}", if count == 1 { "difficulty" } else { "difficulties" })
}

impl Exported {
    pub(crate) fn of(plan: &WritePlan, default_sounds: usize) -> Self {
        let unchanged = plan.files.iter().filter(|planned| planned.expected.as_deref() == Some(planned.file.to_bytes().as_slice())).count();
        let (mut hits, mut not_in_base) = (HitCounts::default(), 0);
        for (path, counts) in plan.hit_counts() {
            hits.written += counts.written;
            let left_out = if plan.generated_file() == Some(path.as_path()) { &mut not_in_base } else { &mut hits.left_out };
            *left_out += counts.left_out;
            hits.replaced += counts.replaced;
            hits.kept += counts.kept;
            hits.no_object += counts.no_object;
            hits.others_left_out += counts.others_left_out;
        }
        Self {
            written: plan.files.len() - unchanged,
            unchanged,
            skipped: plan.skipped.iter().filter(|skipped| !skipped.unknown).count(),
            unknown: plan.skipped.iter().filter(|skipped| skipped.unknown).map(|skipped| skipped.name.clone()).collect(),
            no_hitsounds: false,
            kept: plan.own.iter().map(|own| own.kept.len()).sum(),
            gave_way: plan.own.iter().map(|own| own.gave_way.len()).sum(),
            hits,
            not_in_base,
            default_sounds,
            volume_notes: plan.volume_notes.clone(),
        }
    }

    /// "exported to 2 difficulties".
    pub(crate) fn action(&self) -> String {
        format!("exported to {}", difficulties(self.written))
    }

    /// "Exported to 2 difficulties. 34 of 36 hits. 2 keep the sound the map had."
    pub(crate) fn message(&self) -> String {
        let done = if self.written == 0 { "Nothing new to export.".into() } else { format!("Exported to {}.", difficulties(self.written)) };
        std::iter::once(done).chain(self.notes()).collect::<Vec<_>>().join(" ")
    }

    /// The sentences after what was written, one for each thing worth knowing.
    pub(crate) fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.unchanged > 0 {
            notes.push(format!("{} already up to date.", difficulties(self.unchanged)));
        }
        let left_out = self.hits.left_out + self.not_in_base;
        if left_out > 0 {
            notes.push(format!("{} of {} hits.", self.hits.written, self.hits.written + left_out));
        }
        if self.kept > 0 {
            notes.push(format!("{} of yours kept.", if self.kept == 1 { "1 change".into() } else { format!("{} changes", self.kept) }));
        }
        if self.gave_way > 0 {
            let objects = if self.gave_way == 1 { "new object" } else { "new objects" };
            notes.push(format!("{} {objects} took the sound of the open difficulty.", self.gave_way));
        }
        if self.hits.left_out > 0 {
            let keep = if self.hits.left_out == 1 { "keeps" } else { "keep" };
            notes.push(format!("{} {keep} the sound the map had.", self.hits.left_out));
        }
        if self.not_in_base > 0 {
            notes.push(format!("{} {} not in [Hitsounds].", self.not_in_base, if self.not_in_base == 1 { "is" } else { "are" }));
        }
        if self.hits.others_left_out > 0 {
            let keep = if self.hits.others_left_out == 1 { "other object keeps its sound" } else { "other objects keep their sound" };
            notes.push(format!("{} {keep}.", self.hits.others_left_out));
        }
        if self.skipped > 0 {
            notes.push(format!("{} skipped, see Export.", difficulties(self.skipped)));
        }
        if !self.unknown.is_empty() {
            let has = if self.unknown.len() == 1 { "has hitsounds of its own" } else { "have hitsounds of their own" };
            let advice = match (self.no_hitsounds, self.unknown.len()) {
                (false, _) => ". Open Export once to choose what stays.",
                (true, 1) => " and was left out. To change its volumes, use Export.",
                (true, _) => " and were left out. To change their volumes, use Export.",
            };
            notes.push(format!("{} {has}{advice}", self.unknown.join(" and ")));
        }
        if self.default_sounds > 0 {
            let sounds = if self.default_sounds == 1 { "default sound" } else { "default sounds" };
            notes.push(format!("{} {sounds} left out.", self.default_sounds));
        }
        notes.extend(self.volume_notes.iter().cloned());
        notes
    }
}
