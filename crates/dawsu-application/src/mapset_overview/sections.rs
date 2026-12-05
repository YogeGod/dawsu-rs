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
pub fn section_regions(
    bookmarks_ms: &[f64],
    kiai: &[(f64, f64)],
    duration_ms: f64,
) -> Vec<Section> {
    if !duration_ms.is_finite() || duration_ms <= 0.0 {
        return Vec::new();
    }
    let clamp = |ms: f64| ms.clamp(0.0, duration_ms);
    let mut markers: Vec<f64> = bookmarks_ms
        .iter()
        .copied()
        .chain(kiai.iter().flat_map(|&(start, end)| [start, end]))
        .filter(|ms| ms.is_finite())
        .map(clamp)
        .collect();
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
    let in_kiai = |ms: f64| {
        kiai.iter()
            .any(|&(start, end)| clamp(start) <= ms && ms < clamp(end))
    };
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
        let Some(d) = &self.document else {
            return Vec::new();
        };
        let duration = self.duration_ms();
        let bookmarks: Vec<f64> = d.bookmarks().iter().map(|mark| mark.time.ms()).collect();
        section_regions(
            &bookmarks,
            &kiai_intervals(&d.file.timing_points(), duration),
            duration,
        )
    }

    /// Sets the Cycle region to `start..end` with the cycle on, through the ruler's Draw path
    /// (no snap, clamped to the song). Session state only: never a `.osu` edit.
    ///
    /// `RulerGesture::Draw` does the guarding (busy, no document, non-finite, too short). This
    /// only checks that it set the locators and picks the reason when it did not.
    pub fn set_cycle_to_section(&mut self, start: f64, end: f64) -> Result<(), String> {
        let revision = self.view_revision;
        RulerGesture::Draw.apply(self, start, end, true);
        let expected = (
            self.snap_playhead_ms(start, true),
            self.snap_playhead_ms(end, true),
        );
        if self.view_revision != revision
            && self.cycle
            && (self.locator_left, self.locator_right) == expected
        {
            return Ok(());
        }
        Err(if self.is_busy() {
            "Cannot set the cycle while dawsu is busy.".to_owned()
        } else if self.document.is_none() {
            "Open a map before setting the cycle.".to_owned()
        } else if !start.is_finite() || !end.is_finite() {
            "The section has no valid start or end.".to_owned()
        } else {
            format!("The section is too short for a cycle (under {MIN_CYCLE_MS} ms).")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OpenSource, Preferences};
    use dawsu_audio::AudioClip;
    use dawsu_test_support::Scratch;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    fn kinds(sections: &[Section]) -> Vec<(f64, f64, SectionKind)> {
        sections.iter().map(|s| (s.start, s.end, s.kind)).collect()
    }

    #[test]
    fn no_markers_gives_no_sections() {
        assert!(section_regions(&[], &[], 60_000.0).is_empty());
        // Markers that all fall into the song's ends leave nothing to cut.
        assert!(section_regions(&[0.0, 60_005.0], &[], 60_000.0).is_empty());
        // No song length, no sections.
        assert!(section_regions(&[1000.0], &[], f64::NAN).is_empty());
        assert!(section_regions(&[1000.0], &[], 0.0).is_empty());
    }

    #[test]
    fn bookmarks_split_song_into_sections_from_zero_to_duration() {
        use SectionKind::*;
        let sections = section_regions(&[20_000.0, 5_000.0], &[], 30_000.0);
        assert_eq!(
            kinds(&sections),
            vec![
                (0.0, 5_000.0, Lead),
                (5_000.0, 20_000.0, Bookmark),
                (20_000.0, 30_000.0, Bookmark)
            ]
        );
        // A bookmark at zero gives no Lead.
        let sections = section_regions(&[0.0, 10_000.0], &[], 30_000.0);
        assert_eq!(
            kinds(&sections),
            vec![(0.0, 10_000.0, Bookmark), (10_000.0, 30_000.0, Bookmark)]
        );
        // Non-finite markers are ignored.
        let sections = section_regions(&[f64::NAN, 10_000.0, f64::INFINITY], &[], 30_000.0);
        assert_eq!(
            kinds(&sections),
            vec![(0.0, 10_000.0, Lead), (10_000.0, 30_000.0, Bookmark)]
        );
    }

    #[test]
    fn kiai_start_and_end_are_boundaries_and_mark_kiai_sections() {
        use SectionKind::*;
        let sections = section_regions(&[2_000.0], &[(4_000.0, 8_000.0)], 12_000.0);
        assert_eq!(
            kinds(&sections),
            vec![
                (0.0, 2_000.0, Lead),
                (2_000.0, 4_000.0, Bookmark),
                (4_000.0, 8_000.0, Kiai),
                (8_000.0, 12_000.0, Bookmark),
            ]
        );
        // A bookmark inside a kiai interval splits it into two kiai sections.
        let sections = section_regions(&[6_000.0], &[(4_000.0, 8_000.0)], 12_000.0);
        assert_eq!(
            kinds(&sections),
            vec![
                (0.0, 4_000.0, Lead),
                (4_000.0, 6_000.0, Kiai),
                (6_000.0, 8_000.0, Kiai),
                (8_000.0, 12_000.0, Bookmark)
            ]
        );
        // Kiai from the first beat: no Lead.
        let sections = section_regions(&[], &[(0.0, 3_000.0)], 5_000.0);
        assert_eq!(
            kinds(&sections),
            vec![(0.0, 3_000.0, Kiai), (3_000.0, 5_000.0, Bookmark)]
        );
    }

    #[test]
    fn boundaries_closer_than_min_cycle_merge() {
        use SectionKind::*;
        let close = MIN_CYCLE_MS / 2.0;
        // Kiai starting just after a bookmark merges into the bookmark.
        let sections = section_regions(&[1_000.0], &[(1_000.0 + close, 3_000.0)], 5_000.0);
        assert_eq!(
            kinds(&sections),
            vec![
                (0.0, 1_000.0, Lead),
                (1_000.0, 3_000.0, Kiai),
                (3_000.0, 5_000.0, Bookmark)
            ]
        );
        // Markers just after zero merge into zero; markers just before the end merge into the end.
        let sections = section_regions(&[close, 2_000.0, 5_000.0 - close], &[], 5_000.0);
        assert_eq!(
            kinds(&sections),
            vec![(0.0, 2_000.0, Bookmark), (2_000.0, 5_000.0, Bookmark)]
        );
        // Exactly MIN_CYCLE_MS apart stays split.
        let sections = section_regions(&[1_000.0, 1_000.0 + MIN_CYCLE_MS], &[], 5_000.0);
        assert_eq!(sections.len(), 3);
        // No section is ever shorter than a valid cycle.
        let marks: Vec<f64> = (0..200).map(|i| i as f64 * 3.7).collect();
        let sections = section_regions(&marks, &[(100.0, 104.0)], 1_000.0);
        assert!(
            sections.iter().all(|s| s.end - s.start >= MIN_CYCLE_MS),
            "{sections:?}"
        );
        assert_eq!(sections.first().map(|s| s.start), Some(0.0));
        assert_eq!(sections.last().map(|s| s.end), Some(1_000.0));
        assert!(sections.windows(2).all(|w| w[0].end == w[1].start));
    }

    #[test]
    fn a_kiai_shorter_than_min_cycle_keeps_its_kind_on_the_merged_section() {
        use SectionKind::*;
        let short = MIN_CYCLE_MS / 2.0;
        // A kiai shorter than a cycle gets no section of its own: its end merges into the next
        // boundary, and the merged section's middle lies outside the kiai, so it is a Bookmark.
        let sections = section_regions(&[], &[(2_000.0, 2_000.0 + short)], 5_000.0);
        assert_eq!(
            kinds(&sections),
            vec![(0.0, 2_000.0, Lead), (2_000.0, 5_000.0, Bookmark)]
        );
        // A short kiai right before a bookmark: the kiai end merges away, the bookmark stays.
        let sections =
            section_regions(&[2_000.0 + MIN_CYCLE_MS], &[(2_000.0, 2_000.0 + short)], 5_000.0);
        assert_eq!(
            kinds(&sections),
            vec![
                (0.0, 2_000.0, Lead),
                (2_000.0, 2_000.0 + MIN_CYCLE_MS, Bookmark),
                (2_000.0 + MIN_CYCLE_MS, 5_000.0, Bookmark)
            ]
        );
    }

    #[test]
    fn markers_past_duration_are_clamped_and_dropped() {
        use SectionKind::*;
        // A kiai running past the end is cut at the end; a bookmark past the end is dropped.
        let sections = section_regions(&[9_000.0, 15_000.0], &[(6_000.0, 20_000.0)], 10_000.0);
        assert_eq!(
            kinds(&sections),
            vec![
                (0.0, 6_000.0, Lead),
                (6_000.0, 9_000.0, Kiai),
                (9_000.0, 10_000.0, Kiai)
            ]
        );
        // A kiai starting after the end is dropped.
        let sections = section_regions(&[4_000.0], &[(12_000.0, 14_000.0)], 10_000.0);
        assert_eq!(
            kinds(&sections),
            vec![(0.0, 4_000.0, Lead), (4_000.0, 10_000.0, Bookmark)]
        );
        // A negative bookmark clamps to zero, so the first section starts on it.
        let sections = section_regions(&[-500.0, 4_000.0], &[], 10_000.0);
        assert_eq!(
            kinds(&sections),
            vec![(0.0, 4_000.0, Bookmark), (4_000.0, 10_000.0, Bookmark)]
        );
    }

    // Application-level tests on a copied map in a scratch folder.

    const MAP: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Editor]\nBookmarks:1000,6000\n[Metadata]\nVersion:Hard\nCreator:m\n[TimingPoints]\n0,500,4,1,0,100,1,0\n2000,-100,4,1,0,100,0,1\n4000,-100,4,1,0,100,0,0\n[HitObjects]\n256,192,500,1,0,0:0:0:0:\n256,192,8000,1,0,0:0:0:0:\n";

    fn open_map(name: &str) -> (Scratch, PathBuf, Application) {
        let scratch = Scratch::new(name);
        let folder = scratch.path("Songs/Set");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Artist - Song (m) [Hard].osu");
        std::fs::write(&path, MAP).unwrap();
        let mut app = Application::create(
            Preferences::default(),
            false,
            None,
            None,
            false,
            scratch.path("data"),
        );
        open(&mut app, &path);
        (scratch, path, app)
    }

    fn open(app: &mut Application, path: &Path) {
        app.open_now(OpenSource::Map(path.to_path_buf()));
        for _ in 0..5000 {
            app.poll();
            if !app.busy {
                assert!(app.document().is_some(), "the map did not open");
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("timed out waiting for the open");
    }

    #[test]
    fn sections_follow_duration_change_after_song_decode() {
        use SectionKind::*;
        let (_scratch, _path, mut app) = open_map("sections-duration");
        // Before the song decodes, the length is the last hit + 2000 ms.
        assert_eq!(app.duration_ms(), 10_000.0);
        assert_eq!(
            kinds(&app.overview_sections()),
            vec![
                (0.0, 1_000.0, Lead),
                (1_000.0, 2_000.0, Bookmark),
                (2_000.0, 4_000.0, Kiai),
                (4_000.0, 6_000.0, Bookmark),
                (6_000.0, 10_000.0, Bookmark),
            ]
        );
        app.song = Some(Arc::new(AudioClip {
            samples: vec![0.0; 48_000 * 20],
            channels: 1,
            sample_rate: 48_000,
        }));
        assert_eq!(app.duration_ms(), 20_000.0);
        let sections = app.overview_sections();
        assert_eq!(
            sections.last().map(|s| (s.start, s.end)),
            Some((6_000.0, 20_000.0))
        );
        assert_eq!(sections.len(), 5);
        // A song shorter than the bookmarks drops them.
        app.song = Some(Arc::new(AudioClip {
            samples: vec![0.0; 48_000 * 3],
            channels: 1,
            sample_rate: 48_000,
        }));
        assert_eq!(
            kinds(&app.overview_sections()),
            vec![
                (0.0, 1_000.0, Lead),
                (1_000.0, 2_000.0, Bookmark),
                (2_000.0, 3_000.0, Kiai)
            ]
        );
    }

    #[test]
    fn set_cycle_to_section_sets_locators_and_cycle_on() {
        let (_scratch, _path, mut app) = open_map("sections-cycle");
        app.set_locators(0.0, 500.0, false);
        let section = app.overview_sections()[2];
        assert_eq!(app.set_cycle_to_section(section.start, section.end), Ok(()));
        assert_eq!(
            (app.locator_left(), app.locator_right(), app.cycle_enabled()),
            (2_000.0, 4_000.0, true)
        );
        // A second double-click on the same section is still a success.
        assert_eq!(app.set_cycle_to_section(section.start, section.end), Ok(()));
        // No snap: an off-grid time is kept exactly; past the end clamps to the song length.
        assert_eq!(app.set_cycle_to_section(1_234.5, 99_999.0), Ok(()));
        assert_eq!(
            (app.locator_left(), app.locator_right()),
            (1_234.5, app.duration_ms())
        );
    }

    #[test]
    fn set_cycle_to_section_refuses_when_busy_or_too_short() {
        let (_scratch, _path, mut app) = open_map("sections-refuse");
        app.set_locators(0.0, 500.0, false);
        let before = (app.locator_left(), app.locator_right(), app.cycle_enabled());
        let unchanged =
            |app: &Application| (app.locator_left(), app.locator_right(), app.cycle_enabled());

        app.busy = true;
        let err = app.set_cycle_to_section(2_000.0, 4_000.0).unwrap_err();
        assert!(err.contains("busy"), "{err}");
        assert_eq!(unchanged(&app), before);
        // Busy with the locators already on the span is still refused.
        app.busy = false;
        app.set_locators(2_000.0, 4_000.0, true);
        app.busy = true;
        assert!(app.set_cycle_to_section(2_000.0, 4_000.0).is_err());
        app.busy = false;
        app.set_locators(0.0, 500.0, false);

        let err = app
            .set_cycle_to_section(2_000.0, 2_000.0 + MIN_CYCLE_MS / 2.0)
            .unwrap_err();
        assert!(err.contains("short"), "{err}");
        assert_eq!(unchanged(&app), before);
        // Too short only after clamping to the song length.
        let end = app.duration_ms();
        assert!(app.set_cycle_to_section(end - 1.0, end + 5_000.0).is_err());
        for (start, end) in [(f64::NAN, 4_000.0), (2_000.0, f64::INFINITY), (f64::NEG_INFINITY, 4_000.0)] {
            let err = app.set_cycle_to_section(start, end).unwrap_err();
            assert!(err.contains("valid"), "{start}..{end}: {err}");
            assert_eq!(unchanged(&app), before);
        }
    }

    #[test]
    fn set_cycle_to_section_refuses_with_no_document() {
        let scratch = Scratch::new("sections-no-doc");
        let mut app = Application::create(
            Preferences::default(),
            false,
            None,
            None,
            false,
            scratch.path("data"),
        );
        assert!(app.overview_sections().is_empty());
        let err = app.set_cycle_to_section(0.0, 1_000.0).unwrap_err();
        assert!(err.contains("map"), "{err}");
    }

    #[test]
    fn set_cycle_to_section_never_changes_osu_bytes() {
        let (_scratch, path, mut app) = open_map("sections-bytes");
        let bytes = std::fs::read(&path).unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let sections = app.overview_sections();
        assert_eq!(sections.len(), 5, "the loop below must set real cycles: {sections:?}");
        for section in sections {
            app.set_cycle_to_section(section.start, section.end)
                .unwrap();
            app.poll();
        }
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            modified
        );
        assert!(
            !app.is_dirty(),
            "the cycle is session state, not a map edit"
        );
    }

    #[test]
    fn set_cycle_to_section_bumps_view_revision() {
        let (_scratch, _path, mut app) = open_map("sections-revision");
        let before = app.view_revision;
        app.set_cycle_to_section(2_000.0, 4_000.0).unwrap();
        assert!(app.view_revision > before);
        // A refusal leaves the revision alone.
        let after = app.view_revision;
        app.busy = true;
        assert!(app.set_cycle_to_section(4_000.0, 6_000.0).is_err());
        assert_eq!(app.view_revision, after);
    }
}
