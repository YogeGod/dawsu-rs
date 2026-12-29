//! What a write would change (Responsibility 6).

use super::{Origin, OsuFile};
use crate::{LineId, records};

/// What a write would change (Responsibility 6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeSummary {
    pub hit_objects_changed: usize,
    pub hit_objects_added: usize,
    pub hit_objects_removed: usize,
    pub green_lines_added: usize,
    pub green_lines_edited: usize,
    pub green_lines_removed: usize,
    pub red_lines_changed: usize,
    pub other_lines_changed: usize,
    /// Every changed line: (section, before, after); `None` for an added or removed line.
    pub lines: Vec<(String, Option<String>, Option<String>)>,
}

impl ChangeSummary {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

impl OsuFile {
    pub fn change_summary(&self) -> ChangeSummary {
        let mut s = ChangeSummary::default();
        let sections = self.sections();
        let is_red = |text: &str| records::parse_timing_point(LineId(0), text).map(|t| t.uninherited()).unwrap_or(false);
        for (line, section) in self.lines.iter().zip(sections) {
            let section = section.unwrap_or_default();
            let after = String::from_utf8_lossy(&line.content).into_owned();
            match line.origin {
                Origin::Inserted => {
                    match section.as_str() {
                        "HitObjects" => s.hit_objects_added += 1,
                        "TimingPoints" if is_red(&after) => s.red_lines_changed += 1,
                        "TimingPoints" => s.green_lines_added += 1,
                        _ => s.other_lines_changed += 1,
                    }
                    s.lines.push((section, None, Some(after)));
                }
                Origin::Original if line.content != line.original => {
                    let before = String::from_utf8_lossy(&line.original).into_owned();
                    match section.as_str() {
                        "HitObjects" => s.hit_objects_changed += 1,
                        "TimingPoints" if is_red(&before) || is_red(&after) => s.red_lines_changed += 1,
                        "TimingPoints" => s.green_lines_edited += 1,
                        _ => s.other_lines_changed += 1,
                    }
                    s.lines.push((section, Some(before), Some(after)));
                }
                Origin::Original => {}
            }
        }
        for (section, original) in &self.removed {
            let before = String::from_utf8_lossy(original).into_owned();
            match section.as_str() {
                "HitObjects" => s.hit_objects_removed += 1,
                "TimingPoints" if is_red(&before) => s.red_lines_changed += 1,
                "TimingPoints" => s.green_lines_removed += 1,
                _ => s.other_lines_changed += 1,
            }
            s.lines.push((section.clone(), Some(before), None));
        }
        s
    }
}
