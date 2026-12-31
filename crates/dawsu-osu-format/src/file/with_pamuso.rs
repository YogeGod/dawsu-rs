//! Where a file meets pamuso. The rule which lines are pamuso's is in `crate::pamuso`.

use super::{OsuFile, ReadWarning};
use crate::{LineId, pamuso, records};

/// The lines of one section as [`OsuFile::records_in`] gives them.
type Lines = [(usize, LineId, String)];

fn with_ids(lines: &Lines) -> Vec<(LineId, &str)> {
    lines.iter().map(|(_, id, text)| (*id, text.as_str())).collect()
}

impl OsuFile {
    /// Reads every note and timing line and keeps them until the next edit. Returns the lines nobody could read.
    pub(super) fn read_records(&mut self) -> Vec<ReadWarning> {
        let (timing_lines, note_lines) = (self.records_in("TimingPoints"), self.records_in("HitObjects"));
        let (timing_points, hit_objects) = pamuso::read(&self.original, &with_ids(&timing_lines), &with_ids(&note_lines));
        let mut warnings = Vec::new();
        let timing_points = rest("TimingPoints", &timing_lines, timing_points, records::parse_timing_point, &mut warnings);
        let hit_objects = rest("HitObjects", &note_lines, hit_objects, records::parse_hit_object, &mut warnings);
        warnings.sort_by_key(|warning| warning.line_number);
        self.memo.keep(timing_points, hit_objects);
        warnings
    }

    /// The bytes for a map on the disk or in an `.osz`: pamuso's text for each note and timing line it
    /// holds, the line itself for the rest. Always the bytes of [`OsuFile::to_bytes`].
    pub fn bytes_to_write(&self) -> Vec<u8> {
        let (timing_lines, note_lines) = (self.records_in("TimingPoints"), self.records_in("HitObjects"));
        let (timing_points, hit_objects) = pamuso::write(&self.to_bytes(), &with_ids(&timing_lines), &with_ids(&note_lines));
        let mut written = vec![Vec::new(); self.lines.len()];
        for ((i, _, _), text) in timing_lines.iter().zip(timing_points).chain(note_lines.iter().zip(hit_objects)) {
            written[*i] = text.unwrap_or_default();
        }
        self.join(&written)
    }
}

/// The values of `lines`: those pamuso holds, and the own reader's for the others.
fn rest<T>(section: &str, lines: &Lines, held: Vec<Option<T>>, parse: fn(LineId, &str) -> Result<T, String>, warnings: &mut Vec<ReadWarning>) -> Vec<T> {
    let mut values = Vec::with_capacity(lines.len());
    for ((i, id, text), held) in lines.iter().zip(held) {
        if let Some(value) = held {
            #[cfg(test)]
            pamuso::TAKEN_OVER.set(pamuso::TAKEN_OVER.get() + 1);
            values.push(value);
            continue;
        }
        match parse(*id, text) {
            Ok(value) => values.push(value),
            Err(reason) => warnings.push(ReadWarning { line_number: i + 1, section: section.to_string(), reason }),
        }
    }
    values
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-osu-format/unit/file/with_pamuso/tests.rs"]
mod tests;
