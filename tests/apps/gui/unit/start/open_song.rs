use super::*;

#[test]
fn unsaved_copies_go_on_in_a_second_line_and_the_rest_is_counted() {
    let widths = [200.0; 6];
    let (places, hidden) = in_two_lines(&widths, 390.0, 20.0, [1004.0; 2]);
    assert_eq!(places, [(390.0, 0), (598.0, 0), (20.0, 1), (228.0, 1), (436.0, 1), (644.0, 1)]);
    assert_eq!(hidden, 0);
    let (places, hidden) = in_two_lines(&widths, 390.0, 20.0, [600.0; 2]);
    assert_eq!((places, hidden), (vec![(390.0, 0), (20.0, 1), (228.0, 1)], 3));
    let (places, hidden) = in_two_lines(&widths, 390.0, 20.0, [600.0, 400.0]);
    assert_eq!((places, hidden), (vec![(390.0, 0), (20.0, 1)], 4), "room for the count at the end of the second line");
    assert_eq!(in_two_lines(&[], 390.0, 20.0, [600.0; 2]), (vec![], 0));
}

#[test]
fn copies_of_one_difficulty_say_how_old_they_are() {
    let copy = |difficulty: &str, created_ms: u64| RecoveryOffer {
        id: format!("copy-{created_ms}"),
        mapset: "Song".into(),
        difficulty: difficulty.into(),
        created_ms,
        source: "C:/Songs/A/map.osu".into(),
    };
    let now = 10_000_000;
    assert_eq!(copy_names(&[copy("Hard", now)], now), [("Restore [Hard]".to_string(), "Discard".to_string())]);
    let names = copy_names(&[copy("Hard", now - 120_000), copy("Easy", now), copy("Hard", now - 7_200_000)], now);
    let restore: Vec<&str> = names.iter().map(|(restore, _)| restore.as_str()).collect();
    assert_eq!(restore, ["Restore [Hard], 2 minutes ago", "Restore [Easy]", "Restore [Hard], 2 hours ago"]);
    assert_eq!(names[2].1, "Discard [Hard], 2 hours ago");
}
