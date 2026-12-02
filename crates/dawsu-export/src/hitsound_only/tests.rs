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
}

impl ExportFixture {
    fn new() -> Self {
        let scratch = Scratch::new("hitsound-only");
        fs::create_dir_all(scratch.path("mapset/music")).unwrap();
        fs::write(scratch.path("mapset").join(SONG), b"fake-mp3").unwrap();
        Self {
            scratch,
            difficulties: [(
                DIFFICULTY.into(),
                format!(
                    "osu file format v14\r\n\r\n[General]\r\nAudioFilename: {SONG}\r\nMode: 0\r\n",
                )
                .into_bytes(),
            )],
            samples: [(SAMPLE.into(), b"RIFF".to_vec())],
        }
    }

    fn mapset(&self) -> PathBuf {
        self.scratch.path("mapset")
    }

    fn destination(&self) -> PathBuf {
        self.scratch.path("export")
    }

    fn export(&self, cancelled: &dyn Fn() -> bool) -> Result<HitsoundOnlyExportResult, String> {
        write_hitsound_only_directory(
            &self.mapset(),
            &self.destination(),
            &self.difficulties,
            &self.samples,
            cancelled,
        )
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
    assert_eq!(
        fs::metadata(song).unwrap().modified().unwrap(),
        song_modified
    );
    assert_eq!(
        fs::read(fixture.destination().join(DIFFICULTY)).unwrap(),
        fixture.difficulties[0].1
    );
    assert_eq!(
        fs::read(fixture.destination().join(SAMPLE)).unwrap(),
        fixture.samples[0].1
    );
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
        assert!(
            error.contains(Path::new(name).file_name().unwrap().to_str().unwrap()),
            "{error}"
        );
        for path in [DIFFICULTY, SAMPLE, SONG] {
            if path == name {
                assert_eq!(fs::read(destination.join(path)).unwrap(), b"user file");
            } else {
                assert!(
                    !destination.join(path).exists(),
                    "unexpected write to {path}"
                );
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
    assert!(
        error.contains("write") && error.contains("song.mp3"),
        "{error}"
    );
    assert_eq!(
        fs::read(destination.join(DIFFICULTY)).unwrap(),
        fixture.difficulties[0].1
    );
    assert_eq!(
        fs::read(destination.join(SAMPLE)).unwrap(),
        fixture.samples[0].1
    );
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
        let error = write_hitsound_only_directory(
            &mapset,
            destination,
            &fixture.difficulties,
            &fixture.samples,
            &|| false,
        )
        .unwrap_err();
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
