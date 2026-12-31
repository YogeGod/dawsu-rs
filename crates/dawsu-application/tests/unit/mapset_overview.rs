use super::*;
use dawsu_osu_format::OsuFile;

fn points(lines: &[&str]) -> Vec<TimingPoint> {
    let text = format!("osu file format v14\n\n[TimingPoints]\n{}\n", lines.join("\n"));
    OsuFile::read(text.into_bytes()).file.timing_points()
}

#[test]
fn kiai_intervals_open_and_close_across_green_lines() {
    let tps = points(&["0,500,4,2,0,60,1,0", "1000,500,4,2,0,60,1,1", "3000,-100,4,2,0,60,0,0", "5000,-100,4,2,0,60,0,1"]);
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
        hits: (0..hits).map(|i| OverviewHit(i as f64 * 100.0, 70, 1)).collect(),
        sounds: DiffSounds::default(),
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
    let stars: HashMap<PathBuf, Option<f64>> =
        [("Insane.osu", Some(5.0)), ("Another Insane.osu", Some(5.001)), ("Hard.osu", Some(3.2)), ("Easy.osu", None), ("Hitsounds.osu", Some(9.0))]
            .into_iter()
            .map(|(p, s)| (PathBuf::from(p), s))
            .collect();
    order_rows(&mut rows, &stars);
    let order: Vec<&str> = rows.iter().map(|r| r.version.as_str()).collect();
    assert_eq!(order, ["Hitsounds", "Another Insane", "Insane", "Hard", "Normal", "Easy", "Broken", "Taiko"]);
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
