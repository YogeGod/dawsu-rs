use super::*;
use dawsu_test_support::Scratch;
use std::cell::Cell;

const DIFFICULTY: &str = "Map [Hard].osu";
const SAMPLE: &str = "drum-hitclap2.wav";
const SONG: &str = "music/song.mp3";

struct ExportFixture {
    scratch: Scratch,
    difficulties: [(String, Vec<u8>); 1],
    samples: [(String, Vec<u8>); 1],
    /// Files of the mapset that come along.
    kept: Vec<String>,
}

impl ExportFixture {
    fn new() -> Self {
        let scratch = Scratch::new("hitsound-only");
        fs::create_dir_all(scratch.path("mapset/music")).unwrap();
        fs::write(scratch.path("mapset").join(SONG), b"fake-mp3").unwrap();
        Self {
            scratch,
            difficulties: [(DIFFICULTY.into(), format!("osu file format v14\r\n\r\n[General]\r\nAudioFilename: {SONG}\r\nMode: 0\r\n",).into_bytes())],
            samples: [(SAMPLE.into(), b"RIFF".to_vec())],
            kept: Vec::new(),
        }
    }

    fn mapset(&self) -> PathBuf {
        self.scratch.path("mapset")
    }

    fn destination(&self) -> PathBuf {
        self.scratch.path("export")
    }

    fn export(&self, cancelled: &dyn Fn() -> bool) -> Result<HitsoundOnlyExportResult, String> {
        write_hitsound_only_directory(&self.mapset(), &self.destination(), &self.difficulties, &self.samples, &self.kept, cancelled)
    }
}

#[test]
fn copies_all_files_to_an_isolated_folder_and_reuses_identical_destinations() {
    let fixture = ExportFixture::new();
    let first = fixture.export(&|| false).unwrap();
    let song = fixture.destination().join(SONG);
    let song_modified = fs::metadata(&song).unwrap().modified().unwrap();
    let second = fixture.export(&|| false).unwrap();
    assert_eq!(first, second);
    assert_eq!(second.copied_song.as_deref(), Some(SONG));
    assert_eq!(fs::read(&song).unwrap(), b"fake-mp3");
    assert_eq!(fs::metadata(song).unwrap().modified().unwrap(), song_modified);
    assert_eq!(fs::read(fixture.destination().join(DIFFICULTY)).unwrap(), fixture.difficulties[0].1);
    assert_eq!(fs::read(fixture.destination().join(SAMPLE)).unwrap(), fixture.samples[0].1);
    assert!(fixture.mapset().join(SONG).is_file());
    assert!(!fixture.mapset().join(DIFFICULTY).exists());
    assert!(!fixture.mapset().join(SAMPLE).exists());
}

#[test]
fn every_conflicting_file_is_reported_before_any_output_is_written() {
    for name in [DIFFICULTY, SAMPLE, SONG] {
        let fixture = ExportFixture::new();
        let destination = fixture.destination();
        fs::create_dir_all(destination.join("music")).unwrap();
        fs::write(destination.join(name), b"user file").unwrap();
        let error = fixture.export(&|| false).unwrap_err();
        assert!(error.contains("conflicts with"), "{error}");
        assert!(error.contains(Path::new(name).file_name().unwrap().to_str().unwrap()), "{error}");
        for path in [DIFFICULTY, SAMPLE, SONG] {
            if path == name {
                assert_eq!(fs::read(destination.join(path)).unwrap(), b"user file");
            } else {
                assert!(!destination.join(path).exists(), "unexpected write to {path}");
            }
        }
    }
}

#[test]
fn a_failed_later_write_keeps_completed_files_for_retry() {
    let fixture = ExportFixture::new();
    let destination = fixture.destination();
    let source_song = fixture.mapset().join(SONG);
    let removed = Cell::new(false);
    let error = fixture
        .export(&|| {
            if destination.join(SAMPLE).is_file() && !removed.replace(true) {
                // Fail the song copy after the difficulty and sample have been published.
                fs::remove_file(&source_song).unwrap();
            }
            false
        })
        .unwrap_err();
    assert!(error.contains("write") && error.contains("song.mp3"), "{error}");
    assert_eq!(fs::read(destination.join(DIFFICULTY)).unwrap(), fixture.difficulties[0].1);
    assert_eq!(fs::read(destination.join(SAMPLE)).unwrap(), fixture.samples[0].1);
    assert_eq!(fs::read_dir(destination.join("music")).unwrap().count(), 0);

    fs::write(source_song, b"fake-mp3").unwrap();
    fixture.export(&|| false).unwrap();
    assert_eq!(fs::read(destination.join(SONG)).unwrap(), b"fake-mp3");
}

#[test]
fn refuses_the_mapset_or_a_new_folder_inside_it() {
    let fixture = ExportFixture::new();
    let mapset = fixture.mapset();
    let nested = mapset.join("new").join("export");
    for destination in [&mapset, &nested] {
        let error = write_hitsound_only_directory(&mapset, destination, &fixture.difficulties, &fixture.samples, &[], &|| false).unwrap_err();
        assert!(error.contains("outside the mapset"), "{error}");
    }
    assert!(!mapset.join("new").exists());
    assert!(!mapset.join(DIFFICULTY).exists());
}

#[test]
fn a_planned_filename_collision_stops_before_creating_the_destination() {
    let mut fixture = ExportFixture::new();
    fixture.samples[0].0 = DIFFICULTY.to_ascii_lowercase();
    let error = fixture.export(&|| false).unwrap_err();
    assert!(error.contains(&fixture.samples[0].0), "{error}");
    assert!(!fixture.destination().exists());
}

#[test]
fn kept_files_come_along_and_a_second_run_accepts_them() {
    let mut fixture = ExportFixture::new();
    fs::create_dir_all(fixture.mapset().join("sb")).unwrap();
    for (name, bytes) in [("Drum-HitClap5.WAV", "clap"), ("sb/boom.ogg", "boom"), ("story.osb", "[Events]"), ("unused.wav", "no")] {
        fs::write(fixture.mapset().join(name), bytes).unwrap();
    }
    fixture.kept = ["Drum-HitClap5.WAV", "sb/boom.ogg", "story.osb"].map(str::to_owned).to_vec();
    let first = fixture.export(&|| false).unwrap();
    assert_eq!(first.sample_files, [SAMPLE, "Drum-HitClap5.WAV", "sb/boom.ogg"]);
    assert_eq!(first.storyboard_files, ["story.osb"], "a storyboard is no sample");
    for name in &fixture.kept {
        assert_eq!(fs::read(fixture.destination().join(name)).unwrap(), fs::read(fixture.mapset().join(name)).unwrap(), "{name}");
    }
    assert!(!fixture.destination().join("unused.wav").exists());
    assert_eq!(fixture.export(&|| false).unwrap(), first);
}

#[test]
fn another_file_under_a_kept_name_stops_the_export_before_it_writes() {
    let mut fixture = ExportFixture::new();
    fs::write(fixture.mapset().join("clap.wav"), b"clap").unwrap();
    fixture.kept = vec!["clap.wav".into()];
    fs::create_dir_all(fixture.destination()).unwrap();
    fs::write(fixture.destination().join("clap.wav"), b"user file").unwrap();
    let error = fixture.export(&|| false).unwrap_err();
    assert!(error.contains("conflicts with clap.wav"), "{error}");
    assert_eq!(fs::read(fixture.destination().join("clap.wav")).unwrap(), b"user file");
    assert!(!fixture.destination().join(DIFFICULTY).exists());
}

#[test]
fn a_kept_file_that_is_gone_is_named() {
    let mut fixture = ExportFixture::new();
    fixture.kept = vec!["sb/gone.wav".into()];
    let error = fixture.export(&|| false).unwrap_err();
    assert_eq!(error, "sb/gone.wav is not in the mapset folder any more.");
    assert!(!fixture.destination().exists());
}

#[test]
fn each_difficulty_gets_its_own_song() {
    let fixture = ExportFixture::new();
    fs::write(fixture.mapset().join("slow.mp3"), b"slow").unwrap();
    let difficulty = |song: &str| format!("osu file format v14\r\n\r\n[General]\r\nAudioFilename: {song}\r\nMode: 0\r\n").into_bytes();
    let difficulties = [("a.osu".to_owned(), difficulty(SONG)), ("b.osu".to_owned(), difficulty("slow.mp3")), ("c.osu".to_owned(), difficulty("Slow.mp3"))];
    let done = write_hitsound_only_directory(&fixture.mapset(), &fixture.destination(), &difficulties, &[], &[], &|| false).unwrap();
    assert_eq!(done.copied_song.as_deref(), Some(SONG));
    assert_eq!(fs::read(fixture.destination().join(SONG)).unwrap(), b"fake-mp3");
    assert_eq!(fs::read(fixture.destination().join("slow.mp3")).unwrap(), b"slow");
}

#[test]
fn a_song_in_other_capitals_comes_along_too() {
    let mut fixture = ExportFixture::new();
    fixture.difficulties[0].1 = b"osu file format v14\r\n\r\n[General]\r\nAudioFilename: Music/SONG.mp3\r\nMode: 0\r\n".to_vec();
    let done = fixture.export(&|| false).unwrap();
    assert_eq!(done.copied_song.as_deref(), Some("Music/SONG.mp3"));
    assert_eq!(fs::read(fixture.destination().join("Music/SONG.mp3")).unwrap(), b"fake-mp3");
}

#[cfg(unix)]
#[test]
fn refuses_links_in_the_destination_that_point_into_the_mapset() {
    let fixture = ExportFixture::new();
    let destination = fixture.destination();
    fs::create_dir_all(&destination).unwrap();
    std::os::unix::fs::symlink(fixture.mapset().join("music"), destination.join("music")).unwrap();
    let error = fixture.export(&|| false).unwrap_err();
    assert!(error.contains("song.mp3"), "{error}");
    assert_eq!(fs::read(fixture.mapset().join(SONG)).unwrap(), b"fake-mp3");
    assert!(!destination.join(DIFFICULTY).exists());
}
