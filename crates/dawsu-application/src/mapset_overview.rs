//! Mapset overview domain (P3-02): one summary row per difficulty of the open mapset, plus the
//! pure helpers that order the rows, pick a star-rating tier and find kiai sections.
//! Read-only: nothing here edits a map. The worker job and the `Application` accessor build on
//! these types in a later slice.

use crate::desktop_services::is_hs_version_name;
use dawsu_osu_format::TimingPoint;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

/// Whether a difficulty's row could be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowStatus {
    Ready,
    /// A taiko, catch or mania difficulty (`dawsu-hitsounding` reads osu!standard only).
    UnsupportedMode { mode: i32 },
    Unreadable { msg: String },
}

/// Where a row's hits came from: the file on disk, or the open document in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowSource {
    Disk,
    Memory,
}

/// One difficulty row of the overview.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffSummary {
    pub path: PathBuf,
    pub version: String,
    pub creator: String,
    pub mode: i32,
    pub status: RowStatus,
    pub is_hs: bool,
    /// `(time ms, volume 0-100)` per hit.
    pub hits: Vec<(f64, u8)>,
    /// `(len, mtime)` of the file when the row was read (as `sample_watch::file_stamp`).
    pub stamp: Option<(u64, SystemTime)>,
    /// Rises on every rebuild of this row.
    pub revision: u64,
    pub source: RowSource,
    /// The last read failed; the row still shows the previous good read.
    pub stale: bool,
}

/// The open difficulty's song-wide markers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SongLane {
    pub red_lines: Vec<f64>,
    pub kiai: Vec<(f64, f64)>,
}

/// Every difficulty row of one mapset folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapsetOverview {
    pub folder: PathBuf,
    pub overview_generation: u64,
    pub revision: u64,
    pub rows: Vec<DiffSummary>,
    pub song: SongLane,
    /// Star rating per `.osu` path from osu!.db (`None`: unrated). Survives refreshes.
    pub stars: HashMap<PathBuf, Option<f64>>,
}

/// Star-rating colour tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Easy,
    Normal,
    Hard,
    Insane,
    Expert,
    ExpertPlus,
    Unrated,
}

/// The star rating rounded to 2 decimals: the value the badge shows (format it with `{:.2}`).
/// `None` for no rating, zero, a negative or a non-finite value.
pub fn rounded_stars(stars: Option<f64>) -> Option<f64> {
    let s = stars.filter(|s| s.is_finite() && *s > 0.0)?;
    Some((s * 100.0).round() / 100.0)
}

/// The tier of the badge value: Easy < 2.00, Normal < 2.70, Hard < 4.00, Insane < 5.30,
/// Expert < 6.50, Expert+ from 6.50, Unrated without a rating.
pub fn sr_tier(stars: Option<f64>) -> Tier {
    let Some(s) = rounded_stars(stars) else {
        return Tier::Unrated;
    };
    // Compare whole hundredths so 2.70 is never 2.6999999.
    let hundredths = (s * 100.0).round() as i64;
    match hundredths {
        ..200 => Tier::Easy,
        200..270 => Tier::Normal,
        270..400 => Tier::Hard,
        400..530 => Tier::Insane,
        530..650 => Tier::Expert,
        _ => Tier::ExpertPlus,
    }
}

/// Whether a difficulty is the mapset's `[Hitsounds]` difficulty: the value for
/// `DiffSummary::is_hs`, from the app-wide rule `is_hs_version_name`.
pub fn is_hs_row(version: &str, hit_count: usize) -> bool {
    is_hs_version_name(version, hit_count > 0)
}

/// Sorts rows: the `[Hitsounds]` difficulty (`is_hs`) first, then rated rows by star rating (highest
/// first), then unrated rows by hit count (highest first), then rows that could not be read.
/// Ties go by version name, then path.
pub fn order_rows(rows: &mut [DiffSummary], stars: &HashMap<PathBuf, Option<f64>>) {
    let star = |row: &DiffSummary| rounded_stars(stars.get(&row.path).copied().flatten());
    let group = |row: &DiffSummary| -> u8 {
        if row.status != RowStatus::Ready {
            3
        } else if row.is_hs {
            0
        } else if star(row).is_some() {
            1
        } else {
            2
        }
    };
    rows.sort_by(|a, b| {
        let (ga, gb) = (group(a), group(b));
        ga.cmp(&gb)
            .then_with(|| match ga {
                1 => star(b).unwrap_or(0.0).total_cmp(&star(a).unwrap_or(0.0)),
                2 => b.hits.len().cmp(&a.hits.len()),
                _ => Ordering::Equal,
            })
            .then_with(|| a.version.cmp(&b.version))
            .then_with(|| a.path.cmp(&b.path))
    });
}

/// Kiai sections `(start, end)` in ms from the timing lines in file order, closed at `song_end_ms`.
///
/// Kiai is effects flag value 1 (`osu.Game/Beatmaps/Legacy/LegacyEffectFlags.cs:12`) on red
/// and green lines alike. Equal times follow pinned lazer's decoder
/// (`osu.Game/Beatmaps/Formats/LegacyBeatmapDecoder.cs:516-597`, ppy/osu 131fe72):
/// - adjacent lines at one time form one pending group; `addControlPoint` puts red lines at the
///   front and green lines at the back, and `flushPendingPoints` keeps the last of each type, so
///   the last green line wins if the group has one, otherwise the first red line wins;
/// - a later, non-adjacent line at the same time replaces the earlier effect point
///   (`ControlPointGroup.Add` removes the existing point of the same type).
///
/// - a new time whose kiai equals the state just before it is skipped
///   (`ControlPointInfo.CheckAlreadyExisting` / `EffectControlPoint.IsRedundant`, default off),
///   which matters only for files whose timing lines are out of time order.
///
/// Only kiai is compared; lazer's taiko/mania scroll speed (not used here) is ignored.
pub fn kiai_intervals(points: &[TimingPoint], song_end_ms: f64) -> Vec<(f64, f64)> {
    // One entry per time, kept sorted: (time, kiai).
    let mut effects: Vec<(f64, bool)> = Vec::new();
    // (time, first red line's kiai, last green line's kiai)
    let mut pending: Option<(f64, Option<bool>, Option<bool>)> = None;
    let flush = |effects: &mut Vec<(f64, bool)>, p: (f64, Option<bool>, Option<bool>)| {
        let Some(kiai) = p.2.or(p.1) else { return };
        // Sorted input appends at the end, so this stays linear overall.
        let at = effects.partition_point(|e| e.0 < p.0);
        if let Some(e) = effects.get_mut(at)
            && e.0 == p.0
        {
            e.1 = kiai;
        } else if at.checked_sub(1).is_some_and(|i| effects[i].1) != kiai {
            effects.insert(at, (p.0, kiai));
        }
    };
    for tp in points {
        let kiai = tp.effects().is_some_and(|e| e & 1 != 0);
        if let Some(p) = pending
            && p.0 != tp.time()
        {
            flush(&mut effects, p);
            pending = None;
        }
        let p = pending.get_or_insert((tp.time(), None, None));
        if tp.uninherited() {
            p.1.get_or_insert(kiai);
        } else {
            p.2 = Some(kiai);
        }
    }
    if let Some(p) = pending {
        flush(&mut effects, p);
    }

    let mut out = Vec::new();
    let mut open: Option<f64> = None;
    for (time, kiai) in effects {
        if time >= song_end_ms {
            break;
        }
        match (open, kiai) {
            (None, true) => open = Some(time),
            (Some(start), false) => {
                out.push((start, time));
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        out.push((start, song_end_ms));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_osu_format::OsuFile;

    fn points(lines: &[&str]) -> Vec<TimingPoint> {
        let text = format!("osu file format v14\n\n[TimingPoints]\n{}\n", lines.join("\n"));
        OsuFile::read(text.into_bytes()).file.timing_points()
    }

    #[test]
    fn kiai_intervals_open_and_close_across_green_lines() {
        let tps = points(&[
            "0,500,4,2,0,60,1,0",
            "1000,500,4,2,0,60,1,1",
            "3000,-100,4,2,0,60,0,0",
            "5000,-100,4,2,0,60,0,1",
        ]);
        assert_eq!(kiai_intervals(&tps, 8000.0), vec![(1000.0, 3000.0), (5000.0, 8000.0)]);
    }

    #[test]
    fn kiai_same_time_red_green_uses_file_order() {
        // Red then green at one time (the usual file order): the green line's flag wins.
        let red_then_green = points(&["1000,500,4,2,0,60,1,0", "1000,-100,4,2,0,60,0,1"]);
        assert_eq!(kiai_intervals(&red_then_green, 4000.0), vec![(1000.0, 4000.0)]);
        // Green then red: lazer still lets the green line win (LegacyBeatmapDecoder
        // addControlPoint / flushPendingPoints), so plain file order does not decide here.
        let green_then_red = points(&["1000,-100,4,2,0,60,0,1", "1000,500,4,2,0,60,1,0"]);
        assert_eq!(kiai_intervals(&green_then_red, 4000.0), vec![(1000.0, 4000.0)]);
        // Two greens: the last one in the file wins.
        let two_greens = points(&["1000,500,4,2,0,60,1,0", "1000,-100,4,2,0,60,0,1", "1000,-100,4,2,0,60,0,0"]);
        assert!(kiai_intervals(&two_greens, 4000.0).is_empty());
        // Two reds and no green: the first red wins.
        let two_reds = points(&["1000,500,4,2,0,60,1,1", "1000,400,4,2,0,60,1,0"]);
        assert_eq!(kiai_intervals(&two_reds, 4000.0), vec![(1000.0, 4000.0)]);
    }

    #[test]
    fn kiai_later_non_adjacent_line_at_same_time_replaces_earlier() {
        let tps = points(&["1000,-100,4,2,0,60,0,1", "2000,-100,4,2,0,60,0,0", "1000,-100,4,2,0,60,0,0"]);
        assert!(kiai_intervals(&tps, 4000.0).is_empty());
    }

    #[test]
    fn kiai_out_of_order_line_repeating_the_state_before_it_is_skipped() {
        // Lazer drops the 1000 "off" line as redundant (nothing before it is on), so the
        // later 500 "on" line runs to the song end.
        let tps = points(&["1000,-100,4,2,0,60,0,0", "500,-100,4,2,0,60,0,1"]);
        assert_eq!(kiai_intervals(&tps, 4000.0), vec![(500.0, 4000.0)]);
    }

    #[test]
    fn kiai_ignores_sections_starting_after_song_end() {
        let tps = points(&["0,500,4,2,0,60,1,0", "9000,-100,4,2,0,60,0,1"]);
        assert!(kiai_intervals(&tps, 8000.0).is_empty());
    }

    fn row(version: &str, status: RowStatus, hits: usize) -> DiffSummary {
        DiffSummary {
            path: PathBuf::from(format!("{version}.osu")),
            version: version.into(),
            creator: "m".into(),
            mode: 0,
            status,
            is_hs: is_hs_row(version, hits),
            hits: (0..hits).map(|i| (i as f64 * 100.0, 70)).collect(),
            stamp: None,
            revision: 0,
            source: RowSource::Disk,
            stale: false,
        }
    }

    #[test]
    fn order_rows_pins_hitsounds_then_sr_desc_then_unrated_by_hits() {
        let mut rows = vec![
            row("Taiko", RowStatus::UnsupportedMode { mode: 1 }, 0),
            row("Easy", RowStatus::Ready, 10),
            row("Broken", RowStatus::Unreadable { msg: "bad".into() }, 0),
            row("Hard", RowStatus::Ready, 300),
            row("Normal", RowStatus::Ready, 20),
            row("Hitsounds", RowStatus::Ready, 5),
            row("Insane", RowStatus::Ready, 200),
            row("Another Insane", RowStatus::Ready, 100),
        ];
        let stars: HashMap<PathBuf, Option<f64>> = [
            ("Insane.osu", Some(5.0)),
            ("Another Insane.osu", Some(5.001)),
            ("Hard.osu", Some(3.2)),
            ("Easy.osu", None),
            ("Hitsounds.osu", Some(9.0)),
        ]
        .into_iter()
        .map(|(p, s)| (PathBuf::from(p), s))
        .collect();
        order_rows(&mut rows, &stars);
        let order: Vec<&str> = rows.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(
            order,
            ["Hitsounds", "Another Insane", "Insane", "Hard", "Normal", "Easy", "Broken", "Taiko"]
        );
    }

    #[test]
    fn sr_tier_boundaries() {
        let cases = [
            (1.99, Tier::Easy),
            (2.00, Tier::Normal),
            (2.69, Tier::Normal),
            (2.70, Tier::Hard),
            (3.99, Tier::Hard),
            (4.00, Tier::Insane),
            (5.29, Tier::Insane),
            (5.30, Tier::Expert),
            (6.49, Tier::Expert),
            (6.50, Tier::ExpertPlus),
            (2.695, Tier::Hard),
        ];
        for (stars, tier) in cases {
            assert_eq!(sr_tier(Some(stars)), tier, "{stars}");
        }
        assert_eq!(sr_tier(None), Tier::Unrated);
        assert_eq!(sr_tier(Some(0.0)), Tier::Unrated);
        // The badge prints the same value the tier uses.
        assert_eq!(format!("{:.2}", rounded_stars(Some(2.695)).unwrap()), "2.70");
    }
}
