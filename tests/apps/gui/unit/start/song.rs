use super::*;
use dawsu_application::mapset_overview::{DiffSounds, OverviewHit, RowSource};
use dawsu_application::mapset_peek::map_progress;
use std::sync::Arc;

fn row(version: &str, status: RowStatus, hits: usize) -> DiffSummary {
    DiffSummary {
        path: PathBuf::from(format!("C:/Songs/Set/{version}.osu")),
        version: version.into(),
        creator: "Kettlefish".into(),
        mode: 0,
        status,
        is_hs: version == "Hitsounds",
        hits: (0..hits).map(|i| OverviewHit(i as f64 * 1000.0, 70, 1)).collect(),
        sounds: DiffSounds::default(),
        stamp: None,
        revision: 0,
        source: RowSource::Disk,
        stale: false,
    }
}

fn peek(rows: Vec<DiffSummary>) -> MapsetPeek {
    MapsetPeek { folder: PathBuf::from("C:/Songs/Set"), progress: map_progress(&rows), rows: Arc::new(rows), revision: 1 }
}

/// As the index can spell it: other capitals, and on Windows other slashes.
fn known(version: &str, mode: u8, stars: f64) -> Known {
    let folder = if cfg!(windows) { "c:\\songs\\set\\" } else { "c:/songs/set/" };
    Known { path: PathBuf::from(format!("{folder}{version}.OSU")), version: version.into(), mode, stars }
}

fn facts(difficulties: Vec<Known>) -> Facts {
    Facts { title: "Song".into(), artist: "Artist".into(), difficulties, ..Facts::default() }
}

fn opens(facts: &Facts, peek: Option<&MapsetPeek>) -> Option<String> {
    to_open(facts, peek).map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
}

#[test]
fn a_song_opens_and_plays_its_hitsound_difficulty_else_the_hardest() {
    let rated = facts(vec![known("Hard", 0, 3.5), known("Insane", 0, 4.8), known("Broken", 0, 7.0), known("Oni", 1, 9.0)]);
    let broken = || row("Broken", RowStatus::Unreadable { msg: "bad".into() }, 0);
    let oni = || row("Oni", RowStatus::UnsupportedMode { mode: 1 }, 0);
    let plain = peek(vec![row("Hard", RowStatus::Ready, 300), row("Insane", RowStatus::Ready, 200), broken(), oni()]);
    assert_eq!(opens(&rated, Some(&plain)).as_deref(), Some("Insane"));
    assert_eq!(opens(&facts(vec![]), Some(&plain)).as_deref(), Some("Hard"), "without stars: the most hits");
    let done = peek(vec![row("Insane", RowStatus::Ready, 200), row("Hitsounds", RowStatus::Ready, 50)]);
    assert_eq!(opens(&rated, Some(&done)).as_deref(), Some("Hitsounds"));
    let empty = peek(vec![row("Insane", RowStatus::Ready, 200), row("Hitsounds", RowStatus::Ready, 0)]);
    assert_eq!(opens(&rated, Some(&empty)).as_deref(), Some("Hitsounds"), "one without hits yet is where you go on");
    assert_eq!(opens(&rated, Some(&peek(vec![broken(), oni()]))), None);
    // Before the folder is read: what the index says.
    assert_eq!(opens(&rated, None).as_deref(), Some("Broken"));
    assert_eq!(opens(&facts(vec![known("Oni", 1, 5.0)]), None), None);
    assert_eq!(opens(&facts(vec![known("Insane", 0, 4.8), known("My HS", 0, 0.0)]), None).as_deref(), Some("My HS"));
    // The sound comes from the difficulty that opens.
    let read = peek(vec![row("Easy", RowStatus::Unreadable { msg: "bad".into() }, 0), row("Hard", RowStatus::Ready, 9), row("Insane", RowStatus::Ready, 9)]);
    let from = |to_open: Option<&str>| {
        let path = source(Some(&read), to_open.map(Path::new));
        path.map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
    };
    assert_eq!(from(Some("c:/songs/set/INSANE.osu")).as_deref(), Some("Insane"));
    assert_eq!(from(Some("C:/Songs/Set/Gone.osu")).as_deref(), Some("Hard"), "that one is gone: the first that can be read");
    assert_eq!(source(None, None), None);
    assert!(is_gone(Some(&peek(vec![]))) && !is_gone(Some(&read)) && !is_gone(None));
    // The stars find their difficulty whatever the spelling.
    let rows = [row("Hard", RowStatus::Ready, 3), row("Easy", RowStatus::Ready, 3)];
    let stars = facts(vec![known("Hard", 0, 3.5), known("Easy", 0, 0.0)]).stars(&rows);
    assert_eq!((stars[&rows[0].path], stars[&rows[1].path]), (Some(3.5), None));
    // The main difficulty heads the rows.
    {
        let rows = [row("Hard", RowStatus::Ready, 300), row("Insane", RowStatus::Ready, 200), row("HS", RowStatus::Ready, 90)];
        let stars = facts(vec![known("Hard", 0, 3.5), known("Insane", 0, 4.8)]).stars(&rows);
        let names: Vec<String> = ordered(&rows, &stars).into_iter().map(|r| r.version).collect();
        assert_eq!(names, ["HS", "Insane", "Hard"]);
    }
}

#[test]
fn a_song_shows_its_mapper_and_is_named_by_its_file() {
    // The first mapper there is.
    {
        let broken = DiffSummary { creator: String::new(), ..row("Broken", RowStatus::Unreadable { msg: "bad".into() }, 0) };
        let (facts, peek) = (facts(vec![]), peek(vec![broken, row("Hard", RowStatus::Ready, 3)]));
        let picture = Default::default();
        let song = crate::start::open_song::Open {
            facts: &facts,
            peek: Some(&peek),
            picture: &picture,
            sound: Default::default(),
            wave: None,
            recovery: &[],
            to_open: None,
            busy: false,
            names_w: 0.0,
        };
        assert_eq!(crate::start::open_song::title(&song).creator, "Kettlefish");
    }
    // A song outside the library is named by its file.
    let facts = Facts::from_path(Path::new("D:/Maps/Set/Mizuiro - Paper Lanterns (Kettlefish) [Hard].osu"));
    assert_eq!((facts.artist.as_str(), facts.title.as_str()), ("Mizuiro", "Paper Lanterns"));
    assert_eq!(facts.byline(None), "Mizuiro");
    assert_eq!(facts.byline(Some(&peek(vec![row("Hard", RowStatus::Ready, 3)]))), "Mizuiro · Kettlefish");
    assert_eq!(facts.length(Some(&peek(vec![row("Hard", RowStatus::Ready, 4)]))), Some(5000.0));
    assert_eq!(Facts::from_path(Path::new("D:/x/plain.osu")).title, "plain");
}
