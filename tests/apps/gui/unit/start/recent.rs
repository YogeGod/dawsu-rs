use super::*;

fn row(path: &str, missing: bool) -> Row {
    Row { path: path.into(), missing, checking: false }
}

fn offer(source: &str, created_ms: u64) -> RecoveryOffer {
    RecoveryOffer { id: format!("copy-{created_ms}"), mapset: "Song".into(), difficulty: "Hard".into(), created_ms, source: source.into() }
}

#[test]
fn one_song_for_each_mapset_and_unsaved_copies_first() {
    // The same folder with other capitals, and on Windows with other slashes.
    let easy = if cfg!(windows) { "c:\\songs\\a\\A - One (Me) [Easy].osu" } else { "c:/songs/a/A - One (Me) [Easy].osu" };
    let rows = [
        row("C:/Songs/A/A - One (Me) [Hard].osu", true),
        row(easy, false),
        row("C:/Songs/B/B - Two (Me) [Hard].osu", false),
        row("C:/Songs/C/C - Three (Me) [Hard].osu", true),
    ];
    let offers = [offer("C:/Songs/C/C - Three (Me) [Hard].osu", 5), offer("C:/Songs/C/C - Three (Me) [Easy].osu", 9)];
    let songs = songs(&rows, &offers, None);
    let shown: Vec<_> = songs.iter().map(|s| (s.facts.title.as_str(), s.missing, s.unsaved, s.is_open())).collect();
    assert_eq!(shown, [("Three", true, Some(9), true), ("One", false, None, true), ("Two", false, None, true)]);
    assert_eq!(songs[1].map, PathBuf::from(easy), "the recent map that is still there");
}

#[test]
fn only_the_last_mapsets_show_but_every_unsaved_copy_does() {
    let folder = Some(Path::new("c:\\songs\\"));
    let mut rows: Vec<Row> = (0..12).map(|i| row(&format!("C:/Songs/{i}/map.osu"), false)).collect();
    assert_eq!(songs(&rows, &[], folder).len(), MAX);
    let offers: Vec<_> = (4..12).map(|i| offer(&format!("C:/Songs/{i}/map.osu"), i)).collect();
    assert_eq!(songs(&rows, &offers, folder).iter().filter(|s| s.unsaved.is_some()).count(), 8);
    // What the Songs folder does not have shows nowhere else: imported mapsets and projects.
    rows.extend((0..7).map(|i| row(&format!("D:/Imports/{i}/map.osu"), false)));
    rows.extend((0..7).map(|i| row(&format!("C:/Songs/{i}.dawsuhs"), false)));
    assert_eq!(songs(&rows, &[], folder).len(), MAX + 14);
}

#[test]
fn every_project_is_a_row_that_opens_and_does_not_unfold() {
    let rows = [row("D:/Work/One.dawsuhs", false), row("D:/Work/A - Song (Me) [Hard].osu", false), row("D:/Work/Two.DAWSUHS", true)];
    let songs = songs(&rows, &[], None);
    let shown: Vec<_> = songs.iter().map(|s| (s.facts.title.as_str(), s.facts.is_project(), s.is_open())).collect();
    assert_eq!(shown, [("One", true, false), ("Song", false, true), ("Two", true, false)]);
    assert_eq!(songs[0].facts.folder, songs[0].map, "two projects in one folder stay apart");
    assert_eq!(songs[0].facts.byline(None), "dawsu! project");
}

#[test]
fn times_read_as_words() {
    let ago = |minutes: u64| ago(1_000_000, 1_000_000 + minutes * 60_000);
    assert_eq!(
        [ago(0), ago(1), ago(59), ago(60), ago(150), ago(1440), ago(9000)].join(", "),
        "just now, 1 minute ago, 59 minutes ago, 1 hour ago, 2 hours ago, 1 day ago, 6 days ago"
    );
    assert_eq!(super::ago(500, 100), "just now", "a clock set back");
}
