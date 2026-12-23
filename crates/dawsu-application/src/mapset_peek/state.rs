//! How far a mapset's hitsounds are, from its difficulty rows. The one rule for the song list's
//! labels and its tabs.

use crate::desktop_services::is_hs_version_name;
use crate::mapset_overview::{DiffSummary, RowStatus};
use std::path::PathBuf;

/// This many playable moments after the last hitsound still count as done: a map often ends on a
/// few plain hits.
const PLAIN_ENDING: usize = 8;
/// A playable moment this close after the last hitsound is the same moment (Copy hitsounds'
/// default leniency).
const SAME_MOMENT_MS: f64 = 5.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapState {
    /// Not every difficulty has been read yet.
    #[default]
    Checking,
    /// No osu!standard or osu!catch difficulty could be read, or the only hitsounds may be in a
    /// difficulty that could not be read (a mania hitsound difficulty, a broken or locked file).
    Unknown,
    NoHitsounds,
    Unfinished,
    Done,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapProgress {
    pub state: MapState,
    /// The difficulty the answer comes from: the hitsound difficulty, else the one with the most
    /// hitsounds. `None` when there are no hitsounds.
    pub from: Option<PathBuf>,
    pub last_hitsound_ms: Option<f64>,
    /// Playable moments after the last hitsound.
    pub moments_left: usize,
}

fn named_hitsounds(row: &DiffSummary) -> bool {
    // `DiffSummary::is_hs` also holds for every row without hits, so ask for the name alone.
    is_hs_version_name(&row.version, true)
}

/// The mapset's hitsound difficulty: by name among the rows that could be read and have hits, the
/// one with the most hits first.
pub fn hitsound_difficulty(rows: &[DiffSummary]) -> Option<&DiffSummary> {
    best(rows, |row| if named_hitsounds(row) { row.hits.len() } else { 0 })
}

/// The readable row with the highest score above 0; ties go to more hits, then the first path.
fn best(rows: &[DiffSummary], score: impl Fn(&DiffSummary) -> usize) -> Option<&DiffSummary> {
    let ready = rows.iter().filter(|row| row.status == RowStatus::Ready && score(row) > 0);
    ready.max_by(|a, b| score(a).cmp(&score(b)).then_with(|| a.hits.len().cmp(&b.hits.len())).then_with(|| b.path.cmp(&a.path)))
}

/// The answer for a mapset whose difficulties have all been read (never `Checking`).
///
/// "Playable moments" are those of the readable difficulty with the most of them, the hitsound
/// difficulty left out. Star ratings are not used, so the answer is the same without osu!.db.
pub fn map_progress(rows: &[DiffSummary]) -> MapProgress {
    let Some(from) = hitsound_difficulty(rows).or_else(|| best(rows, |row| row.sounds.hitsounds)) else {
        let hidden = rows.iter().any(|row| row.status != RowStatus::Ready && named_hitsounds(row));
        let readable = rows.iter().any(|row| row.status == RowStatus::Ready);
        let state = if hidden || !readable { MapState::Unknown } else { MapState::NoHitsounds };
        return MapProgress { state, ..MapProgress::default() };
    };
    let playable = best(rows, |row| if named_hitsounds(row) { 0 } else { row.hits.len() }).unwrap_or(from);
    let last = from.sounds.last_hitsound_ms;
    let moments_left = playable.hits.iter().filter(|hit| last.is_none_or(|last| hit.0 > last + SAME_MOMENT_MS)).count();
    MapProgress {
        state: if moments_left >= PLAIN_ENDING { MapState::Unfinished } else { MapState::Done },
        from: Some(from.path.clone()),
        last_hitsound_ms: last,
        moments_left,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapset_overview::{DiffSounds, OverviewHit, RowSource, is_hs_row};

    /// A readable difficulty with `moments` hits, one each second from 1000 ms, hitsounded up to
    /// and including moment number `hitsounded`.
    fn diff(version: &str, moments: usize, hitsounded: usize) -> DiffSummary {
        DiffSummary {
            path: PathBuf::from(format!("{version}.osu")),
            version: version.into(),
            creator: "m".into(),
            mode: 0,
            status: RowStatus::Ready,
            is_hs: is_hs_row(version, moments),
            hits: (1..=moments).map(|i| OverviewHit(i as f64 * 1000.0, 70, 1)).collect(),
            sounds: DiffSounds { hitsounds: hitsounded, last_hitsound_ms: (hitsounded > 0).then_some(hitsounded as f64 * 1000.0), ..DiffSounds::default() },
            stamp: None,
            revision: 0,
            source: RowSource::Disk,
            stale: false,
        }
    }

    fn other(version: &str, mode: i32) -> DiffSummary {
        DiffSummary { mode, status: RowStatus::UnsupportedMode { mode }, ..diff(version, 0, 0) }
    }

    fn broken(version: &str) -> DiffSummary {
        DiffSummary { status: RowStatus::Unreadable { msg: "bad".into() }, ..diff(version, 0, 0) }
    }

    #[test]
    fn states() {
        use MapState::*;
        let cases: Vec<(&str, Vec<DiffSummary>, MapState)> = vec![
            ("nothing hitsounded", vec![diff("Hard", 100, 0), diff("Easy", 30, 0)], NoHitsounds),
            ("hitsounded to the end", vec![diff("Hard", 100, 100), diff("Easy", 30, 30)], Done),
            ("seven plain moments at the end", vec![diff("Hard", 100, 93)], Done),
            ("eight plain moments at the end", vec![diff("Hard", 100, 92)], Unfinished),
            ("only a guest difficulty has hitsounds", vec![diff("Insane", 200, 0), diff("Guest's Normal", 60, 60)], Unfinished),
            ("a guest difficulty as long as the hardest", vec![diff("Insane", 100, 0), diff("Guest's Hard", 99, 99)], Done),
            ("hitsound difficulty done, not copied yet", vec![diff("Hard", 100, 0), diff("Hitsounds", 100, 99)], Done),
            ("hitsound difficulty half way", vec![diff("Hard", 100, 0), diff("Hitsounds", 50, 50)], Unfinished),
            ("an empty hitsound difficulty", vec![diff("Hard", 100, 0), diff("Hitsounds", 0, 0)], NoHitsounds),
            ("an empty hitsound difficulty next to a done one", vec![diff("Hard", 100, 100), diff("Hitsounds", 0, 0)], Done),
            ("two hitsound difficulties, the fuller one counts", vec![diff("Hard", 100, 0), diff("HS", 10, 10), diff("Hitsounds", 100, 100)], Done),
            ("a hitsound difficulty with plain hits only", vec![diff("Hard", 100, 0), diff("Hitsounds", 100, 0)], Unfinished),
            ("a hitsound difficulty alone", vec![diff("Hitsounds", 100, 100)], Done),
            ("mania hitsound difficulty", vec![diff("Hard", 100, 0), other("Hitsounds", 3)], Unknown),
            ("mania hitsound difficulty, copied already", vec![diff("Hard", 100, 100), other("Hitsounds", 3)], Done),
            ("a taiko difficulty is no hitsound difficulty", vec![diff("Hard", 100, 0), other("Oni", 1)], NoHitsounds),
            ("only taiko", vec![other("Oni", 1), other("Muzukashii", 1)], Unknown),
            ("a broken file next to a good one", vec![diff("Hard", 100, 100), broken("Easy")], Done),
            ("only broken files", vec![broken("Hard")], Unknown),
            ("a broken hitsound difficulty next to a plain one", vec![diff("Hard", 100, 0), broken("Hitsounds")], Unknown),
            ("a broken hitsound difficulty next to a done one", vec![diff("Hard", 100, 100), broken("Hitsounds")], Done),
            ("no difficulty at all", vec![], Unknown),
        ];
        for (what, rows, state) in cases {
            assert_eq!(map_progress(&rows).state, state, "{what}");
        }
        assert_eq!(MapProgress::default().state, Checking, "nothing read yet");
    }

    #[test]
    fn progress_names_its_difficulty_and_what_is_left() {
        let progress = map_progress(&[diff("Hard", 100, 0), diff("Hitsounds", 50, 40)]);
        assert_eq!(progress.from, Some(PathBuf::from("Hitsounds.osu")));
        assert_eq!((progress.last_hitsound_ms, progress.moments_left), (Some(40_000.0), 60));
        // Without hitsounds there is nothing to point at.
        assert_eq!(map_progress(&[diff("Hard", 100, 0)]).from, None);
    }

    #[test]
    fn the_answer_does_not_depend_on_the_row_order() {
        let mut rows = vec![diff("B hs", 50, 50), diff("A hs", 50, 10), diff("Hard", 100, 0), diff("Extra", 100, 3)];
        let expected = map_progress(&rows);
        assert_eq!(expected.from, Some(PathBuf::from("A hs.osu")), "equal hits: the first path");
        rows.reverse();
        assert_eq!(map_progress(&rows), expected);
        rows.swap(0, 2);
        assert_eq!(map_progress(&rows), expected);
    }

    #[test]
    fn a_moment_beside_the_last_hitsound_is_the_same_moment() {
        // The hitsound difficulty sits 2 ms before the playable one, as after a timing nudge.
        let mut hs = diff("Hitsounds", 100, 92);
        hs.sounds.last_hitsound_ms = Some(92_998.0);
        assert_eq!(map_progress(&[diff("Hard", 100, 0), hs]).moments_left, 7);
    }
}
