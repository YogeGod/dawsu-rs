//! Song sections for the Mapset overview's Song row (P3-04 S4, OD8-A): the song is cut at
//! bookmarks and at kiai starts and ends. A double-click on a section sets the Cycle region
//! to it through the ruler's Draw path. Read-only: nothing here edits a map or places hits.

use super::kiai_intervals;
use crate::Application;
use crate::presentation::{MIN_CYCLE_MS, RulerGesture};

/// What a song section starts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionKind {
    /// The part before the first marker.
    Lead,
    /// A plain section after a marker: a bookmark, or the end of a kiai section.
    Bookmark,
    /// A section inside a kiai interval.
    Kiai,
}

/// One section of the song, in song milliseconds (`start < end`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub start: f64,
    pub end: f64,
    pub kind: SectionKind,
}

/// Cuts `[0, duration_ms]` at every bookmark and every kiai start and end.
///
/// Markers are clamped to the song. A marker closer than `MIN_CYCLE_MS` to the boundary before
/// it merges into that boundary; 0 and `duration_ms` always stay, so a marker just before the
/// end merges into the end. No section is shorter than a valid cycle. With no marker left
/// inside the song the result is empty, so the Song row keeps its plain click.
pub fn section_regions(bookmarks_ms: &[f64], kiai: &[(f64, f64)], duration_ms: f64) -> Vec<Section> {
    if !duration_ms.is_finite() || duration_ms <= 0.0 {
        return Vec::new();
    }
    let clamp = |ms: f64| ms.clamp(0.0, duration_ms);
    let mut markers: Vec<f64> =
        bookmarks_ms.iter().copied().chain(kiai.iter().flat_map(|&(start, end)| [start, end])).filter(|ms| ms.is_finite()).map(clamp).collect();
    markers.sort_by(f64::total_cmp);
    let mut bounds = vec![0.0];
    for ms in markers {
        if ms - bounds[bounds.len() - 1] >= MIN_CYCLE_MS && duration_ms - ms >= MIN_CYCLE_MS {
            bounds.push(ms);
        }
    }
    if bounds.len() < 2 {
        return Vec::new();
    }
    bounds.push(duration_ms);
    let in_kiai = |ms: f64| kiai.iter().any(|&(start, end)| clamp(start) <= ms && ms < clamp(end));
    bounds
        .windows(2)
        .map(|w| {
            let (start, end) = (w[0], w[1]);
            let kind = if in_kiai((start + end) / 2.0) {
                SectionKind::Kiai
            } else if start == 0.0 && !bookmarks_ms.iter().any(|&b| clamp(b) < MIN_CYCLE_MS) {
                SectionKind::Lead
            } else {
                SectionKind::Bookmark
            };
            Section { start, end, kind }
        })
        .collect()
}

impl Application {
    /// The open document's song sections: its bookmarks, its kiai intervals (from the in-memory
    /// timing points, the same source as the overview's Song row) and `duration_ms()`.
    pub fn overview_sections(&self) -> Vec<Section> {
        let Some(d) = &self.doc_session.document else {
            return Vec::new();
        };
        let duration = self.duration_ms();
        let bookmarks: Vec<f64> = d.bookmarks().iter().map(|mark| mark.time.ms()).collect();
        section_regions(&bookmarks, &kiai_intervals(&d.file.timing_points(), duration), duration)
    }

    /// Sets the Cycle region to `start..end` with the cycle on, through the ruler's Draw path
    /// (no snap, clamped to the song). Session state only: never a `.osu` edit.
    ///
    /// `RulerGesture::Draw` does the guarding (busy, no document, non-finite, too short). This
    /// only checks that it set the locators and picks the reason when it did not.
    pub fn set_cycle_to_section(&mut self, start: f64, end: f64) -> Result<(), String> {
        let revision = self.editor_view.view_revision;
        RulerGesture::Draw.apply(self, start, end, true);
        let expected = (self.snap_playhead_ms(start, true), self.snap_playhead_ms(end, true));
        if self.editor_view.view_revision != revision && self.editor_view.cycle && (self.editor_view.locator_left, self.editor_view.locator_right) == expected {
            return Ok(());
        }
        Err(if self.is_busy() {
            "Cannot set the cycle while dawsu is busy.".to_owned()
        } else if self.doc_session.document.is_none() {
            "Open a map before setting the cycle.".to_owned()
        } else if !start.is_finite() || !end.is_finite() {
            "The section has no valid start or end.".to_owned()
        } else {
            format!("The section is too short for a cycle (under {MIN_CYCLE_MS} ms).")
        })
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/mapset_overview/sections.rs"]
mod tests;
