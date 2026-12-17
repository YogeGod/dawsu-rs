use super::*;

impl Document {
    /// Lightweight per-difficulty coverage counts computed in Rust.
    /// When an export Fallback sound is configured, gameplay objects with no explicit
    /// hitsounds count as `fallback_covered` (and are included in `matched`, not `empty`).
    pub fn coverage_summary(&self) -> CoverageSummary {
        let fallback_active = self.export_choices.as_ref().and_then(|c| c.fallback_sound).is_some();
        let mut matched = 0usize;
        let mut empty = 0usize;
        let mut fallback_covered = 0usize;
        let mut orphaned = 0usize;
        for moment in self.composer.hitsounds().moments() {
            let on_object = moment.place() != dawsu_hitsounding::Place::NoObject;
            let hit_count = moment.hits().count();
            if on_object {
                if hit_count > 0 {
                    matched += 1;
                } else if fallback_active {
                    matched += 1;
                    fallback_covered += 1;
                } else {
                    empty += 1;
                }
            } else if hit_count > 0 {
                orphaned += 1;
            }
        }
        CoverageSummary { matched, empty, fallback_covered, orphaned, total_objects: matched + empty, fallback_active }
    }
}
