//! What the Export window says about each new sound file: which hit plays it, what mastering did to
//! it and what is left for the mapper. The worker finds the hits, so drawing only reads them.

use super::WritePlan;
use crate::sample_checks::{SampleHealthIssue, SampleHealthReport, peak_words};
use crate::{mix_notes, mixes};
use dawsu_export::rc_master::MixNotes;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::rules::read_sample_file_name;
use std::collections::HashMap;

/// The first hit that plays a new sound file, over every difficulty of the write.
#[derive(Clone, Debug, PartialEq)]
pub struct FirstUse {
    pub difficulty: String,
    /// Milliseconds in the song.
    pub time: f64,
    /// How many other hits play the file.
    pub others: usize,
}

/// One new sound file that has something to say.
#[derive(Clone, Debug)]
pub struct SampleNote {
    pub file_name: String,
    /// Whether the name is made from the contents of the file, so it tells a mapper nothing.
    pub name_is_digits: bool,
    /// `None` when no hit of the planned difficulties plays the file by itself.
    pub first_use: Option<FirstUse>,
    issues: Vec<SampleHealthIssue>,
    notes: MixNotes,
}

impl SampleNote {
    /// The warnings of this file, with `subject` as its name. What Export did to the level and the
    /// peak that is left are one warning.
    pub fn lines(&self, subject: &str) -> Vec<String> {
        let turned_down = (self.notes.quieter_db >= mix_notes::QUIETER_DB).then(|| format!("dawsu! already turned it down {:.1} dB", self.notes.quieter_db));
        let mut lines = Vec::new();
        let mut peak_said = false;
        for issue in &self.issues {
            let &SampleHealthIssue::TruePeakHot { true_peak_dbtp } = issue else {
                lines.push(issue.plain_english(subject));
                continue;
            };
            let peak = peak_words(true_peak_dbtp);
            let what = match &turned_down {
                Some(done) => format!("{subject}: {done}, so it plays that much quieter than drawn. It still peaks {peak}"),
                None => format!("{subject} peaks {peak}"),
            };
            lines.push(format!("{what} and may clip during playback. Listen to it. If it crackles, lower its volume."));
            peak_said = true;
        }
        lines.extend(mix_notes::note_lines(&MixNotes { quieter_db: 0.0, ..self.notes.clone() }, subject, true));
        if let Some(done) = turned_down.filter(|_| !peak_said) {
            lines.push(format!("{subject}: {done} to prevent clipping, so it plays that much quieter than drawn. Check that it is still loud enough."));
        }
        lines
    }

    /// Whether only something Export already did is left to say.
    fn only_adjusted(&self) -> bool {
        self.issues.is_empty() && self.notes.late_impact_ms.is_none() && !self.notes.quiet
    }
}

impl WritePlan {
    /// The new sound files with something to say, those with a problem that is left first.
    pub fn sample_notes(&self) -> &[SampleNote] {
        &self.sample_notes
    }

    pub(super) fn note_samples(&mut self, mut reports: HashMap<usize, SampleHealthReport>) {
        let mut notes: Vec<(SampleIdentity, SampleNote)> = Vec::new();
        for (index, mix) in self.mixes.iter().enumerate().filter(|(_, mix)| !mix.is_reused()) {
            let file_name = mix_notes::file_name(mix);
            let issues = reports.remove(&index).map(|report| report.issues).unwrap_or_default();
            let note = SampleNote {
                name_is_digits: mix.index.is_none() && file_name.starts_with(mixes::PREFIX),
                first_use: None,
                issues,
                notes: mix.notes().clone(),
                file_name,
            };
            if !note.lines("").is_empty() {
                let played = read_sample_file_name(&note.file_name).unwrap_or_else(|| SampleIdentity::File(note.file_name.clone()));
                notes.push((played, note));
            }
        }
        let uses = self.first_uses(notes.iter().map(|(played, _)| played));
        self.sample_notes = notes.iter().map(|(played, note)| SampleNote { first_use: uses.get(played).cloned(), ..note.clone() }).collect();
        self.sample_notes.sort_by_key(SampleNote::only_adjusted);
    }

    /// Where the planned difficulties play `sounds`: their hits, and the samples of their storyboards.
    fn first_uses<'a>(&self, sounds: impl Iterator<Item = &'a SampleIdentity>) -> HashMap<SampleIdentity, FirstUse> {
        let wanted: std::collections::HashSet<&SampleIdentity> = sounds.collect();
        let mut uses: HashMap<SampleIdentity, FirstUse> = HashMap::new();
        if wanted.is_empty() {
            return uses;
        }
        for planned in &self.files {
            let difficulty = super::difficulty_label(&planned.file, &planned.path);
            let mut add = |sound: &SampleIdentity, time: f64| match uses.get_mut(sound) {
                Some(first) => {
                    first.others += 1;
                    if time < first.time {
                        (first.time, first.difficulty) = (time, difficulty.clone());
                    }
                }
                None => {
                    uses.insert(sound.clone(), FirstUse { difficulty: difficulty.clone(), time, others: 0 });
                }
            };
            if let Some(hits) = planned.expected_hitsounds() {
                mix_notes::visit_uses(hits, |sound, time| {
                    if wanted.contains(sound) {
                        add(sound, time);
                    }
                });
            }
            for event in planned.file.storyboard_samples() {
                let sound = SampleIdentity::File(event.path);
                if wanted.contains(&sound) {
                    add(&sound, event.time);
                }
            }
        }
        uses
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(peak: Option<f32>, notes: MixNotes) -> SampleNote {
        let issues = peak.map(|true_peak_dbtp| SampleHealthIssue::TruePeakHot { true_peak_dbtp }).into_iter().collect();
        SampleNote { file_name: "a.wav".into(), name_is_digits: false, first_use: None, issues, notes }
    }

    #[test]
    fn a_turned_down_file_that_still_peaks_is_one_warning_with_both_numbers() {
        let both = note(Some(-0.2999), MixNotes { quieter_db: 0.7, ..MixNotes::default() });
        assert_eq!(
            both.lines("a.wav"),
            [
                "a.wav: dawsu! already turned it down 0.7 dB, so it plays that much quieter than drawn. It still peaks just above -0.3 dBTP and may clip during playback. Listen to it. If it crackles, lower its volume."
            ]
        );
        assert!(!both.only_adjusted());
    }

    #[test]
    fn a_peak_alone_and_a_turned_down_file_alone_say_only_that() {
        let peak = note(Some(0.5), MixNotes::default());
        assert_eq!(
            peak.lines("a.wav"),
            ["a.wav peaks at +0.50 dBTP (above -0.3 dBTP) and may clip during playback. Listen to it. If it crackles, lower its volume."]
        );
        let done = note(None, MixNotes { quieter_db: 1.6, ..MixNotes::default() });
        assert_eq!(
            done.lines("a.wav"),
            ["a.wav: dawsu! already turned it down 1.6 dB to prevent clipping, so it plays that much quieter than drawn. Check that it is still loud enough."]
        );
        assert!(done.only_adjusted() && !peak.only_adjusted());
    }

    #[test]
    fn other_problems_stay_beside_the_level() {
        let mut all = note(Some(0.5), MixNotes { trimmed_ms: 3.0, late_impact_ms: Some(9.0), quiet: true, quieter_db: 0.05 });
        all.issues.push(SampleHealthIssue::TooShort { duration_ms: 10.0 });
        let lines = all.lines("a.wav");
        assert_eq!(lines.len(), 5, "{lines:?}");
        assert!(lines.iter().all(|line| line.starts_with("a.wav")) && !lines.iter().any(|line| line.contains("already turned")), "{lines:?}");
        assert!(note(None, MixNotes { quieter_db: 0.05, ..MixNotes::default() }).lines("a.wav").is_empty());
    }
}
