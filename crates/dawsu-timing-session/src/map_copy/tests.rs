use super::*;
use std::path::PathBuf;

const SONG: &[u8] = include_bytes!("../../../../tests/fixtures/audio-oracle/xing-tagged.mp3");
const TAIL: &str = "[HitObjects]\r\n64,192,720,1,0,0:0:0:0:";
const EVENTS: &str = "[Events]\nSample,150,0,\"短.wav\",50\r\n";
const RED: &str = "0,500.000,4,1,0,99,1,0 // original\r\n";
const GREEN: &str = "100,-50.00,4,2,7,41,0,1 // green\n";

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!("曲-{}-{}-{}", std::process::id(), stamp(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("音.mp3"), SONG).unwrap();
        Self(path)
    }
    fn map(&self, version: u32, timing: &str) -> Source {
        let path = self.0.join("元.osu");
        fs::write(&path, format!("\u{feff}osu file format v{version}\r\n[General]\nAudioFilename: 音.mp3\nSampleSet: Drum\n[Metadata]\nArtist:菊\nVersion:Hard\nBeatmapID:456\nBeatmapSetID:123\n{EVENTS}[TimingPoints]\n{timing}{TAIL}")).unwrap();
        crate::source::load(&path, &|| false).unwrap()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn line(time_ms: f64) -> Line {
    Line { time_ms, beat_ms: 333.3333333333333, meter: 3, omit_first_bar: true }
}
fn save(s: &Source, target: &Path) -> Result<(), String> {
    save_as_osu(s, &[line(0.)], 0., "誠", "曲", target)
}

#[test]
fn copy_preserves_unedited_bytes_and_restores_sv_and_red_state() {
    let dir = Folder::new();
    let source = dir.map(14, &format!("{RED}{GREEN}600,450,4,3,2,66,1,0 // reset\r\n"));
    let original = fs::read(source.map_path.as_ref().unwrap()).unwrap();
    let target = dir.0.join("新.osu");
    save_as_osu(&source, &[source.map_lines[0], line(250.)], 0., "ignored", "ignored", &target).unwrap();
    let bytes = fs::read(&target).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(text.starts_with("\u{feff}osu file format v14\r\n"));
    assert!(text.contains(EVENTS) && text.ends_with(TAIL));
    assert!(text.contains(&format!("{RED}{GREEN}")));
    assert!(text.contains("// reset\r\n"));
    let read = OsuFile::read(bytes);
    assert!(read.warnings.is_empty());
    let file = read.file;
    assert_eq!(file.value("Metadata", "Artist").as_deref(), Some("菊"));
    assert_ne!(file.value("Metadata", "Version").as_deref(), Some("Hard"));
    assert_eq!(file.value("Metadata", "BeatmapID").as_deref(), Some("0"));
    assert_eq!(file.value("Metadata", "BeatmapSetID").as_deref(), Some("123"));
    let p = file.timing_points();
    assert_eq!(p.len(), 5);
    assert_eq!((p[2].time(), p[2].beat_length(), p[2].effects()), (250., line(0.).beat_ms, Some(9)));
    assert_eq!((p[3].time(), p[3].beat_length(), p[3].volume(), p[3].sample_index()), (250., -50., Some(41), Some(7)));
    assert_eq!((p[4].time(), p[4].beat_length(), p[4].volume(), p[4].effects()), (600., -100., Some(66), Some(0)));
    assert_eq!(fs::read(source.map_path.unwrap()).unwrap(), original);
}

#[test]
fn legacy_offset_short_red_and_same_time_green() {
    let dir = Folder::new();
    let s = dir.map(4, &format!("0,500\n{GREEN}"));
    let target = dir.0.join("out.osu");
    save_as_osu(&s, &[line(46.), line(146.)], 22., "", "", &target).unwrap();
    let points = OsuFile::read(fs::read(target).unwrap()).file.timing_points();
    assert_eq!(points.len(), 3);
    assert_eq!((points[0].time(), points[0].sample_set()), (0., Some(3)));
    assert_eq!(points[1].time(), 100.);
    assert!(!points[2].uninherited());
}

#[test]
fn only_one_concurrent_writer_can_create_a_bare_song_copy() {
    let dir = Folder::new();
    let s = crate::source::load(&dir.0.join("音.mp3"), &|| false).unwrap();
    let target = dir.0.join("新.osu");
    std::thread::scope(|scope| {
        let first = scope.spawn(|| save(&s, &target));
        let other = save(&s, &target);
        assert_ne!(first.join().unwrap().is_ok(), other.is_ok());
    });
    let file = OsuFile::read(fs::read(&target).unwrap()).file;
    assert_eq!(file.general("AudioFilename").as_deref(), Some("音.mp3"));
    assert_eq!(file.timing_points().len(), 1);
    assert!(file.hit_objects().is_empty());
}

#[test]
fn refuses_aliases_devices_changed_inputs_and_ambiguous_points() {
    let dir = Folder::new();
    let s = dir.map(14, RED);
    let path = s.map_path.as_ref().unwrap();
    let original = fs::read(path).unwrap();
    assert!(save(&s, path).is_err());
    let other = Folder::new();
    assert!(save(&s, &other.0.join("copy.osu")).is_err());
    for name in ["NUL.osu", "COM¹.test.osu", "copy:stream.osu", "曲.osz", "../bad.osu", "bad?.osu"] {
        assert!(save(&s, &dir.0.join(name)).is_err());
    }
    assert_eq!(fs::read(path).unwrap(), original);
    let target = dir.0.join("copy.osu");
    fs::write(path, b"changed").unwrap();
    assert!(save(&s, &target).is_err());
    let duplicate = dir.map(14, &format!("{RED}{GREEN}{GREEN}"));
    assert!(save(&duplicate, &target).is_err());
    let s = dir.map(14, RED);
    fs::write(&s.audio_path, b"changed").unwrap();
    assert!(save(&s, &target).is_err());
    assert!(!target.exists());
}

#[test]
fn first_red_moves_by_whole_bars_only_when_a_note_or_green_needs_it() {
    let dir = Folder::new();
    for (n, timing, expected) in [(0, RED, 250.), (1, "0,500,4,1,0,99,1,1\n", -1750.), (2, "0,500\n", -1000.)] {
        let s = dir.map(14, timing);
        let target = dir.0.join(format!("shift-{n}.osu"));
        let start = if n == 2 { 1000. } else { 250. };
        save_as_osu(&s, &[Line::new(start, 500., 4)], 0., "", "", &target).unwrap();
        let p = OsuFile::read(fs::read(target).unwrap()).file.timing_points();
        assert_eq!(p[0].time(), expected);
        if n == 1 {
            assert_eq!(p[0].effects(), Some(0));
            assert_eq!((p[1].time(), p[1].uninherited(), p[1].effects()), (0., false, Some(1)));
        }
    }
}

#[test]
fn unchanged_fractional_red_and_no_timing_points() {
    let dir = Folder::new();
    let red = "1.375,500.000,4,2,0,50,1,0 // fraction\n";
    let s = dir.map(14, red);
    let target = dir.0.join("fraction.osu");
    save_as_osu(&s, &s.map_lines, 0., "", "", &target).unwrap();
    assert!(fs::read_to_string(target).unwrap().contains(red));
    let empty = dir.map(14, "");
    save(&empty, &dir.0.join("empty.osu")).unwrap();
}

#[test]
fn names_follow_picker_and_skip_existing_versions() {
    let dir = Folder::new();
    let s = dir.map(14, RED);
    for (name, version) in [("元 [Timing].osu", "Hard (Timing)"), ("元 [Timing 3].osu", "Hard (Timing 3)"), ("custom.osu", "Hard (Timing 2)")] {
        let path = dir.0.join(name);
        save(&s, &path).unwrap();
        assert_eq!(OsuFile::read(fs::read(path).unwrap()).file.value("Metadata", "Version").as_deref(), Some(version));
    }
    let path = s.map_path.unwrap();
    fs::write(&path, fs::read_to_string(&path).unwrap().replace("Version:Hard", "Version:../bad")).unwrap();
    let unsafe_name = crate::source::load(&path, &|| false).unwrap();
    let target = dir.0.join("fallback.osu");
    save(&unsafe_name, &target).unwrap();
    assert_eq!(OsuFile::read(fs::read(target).unwrap()).file.value("Metadata", "Version").as_deref(), Some("Timing"));
}

#[test]
fn shifted_red_keeps_nan_sv_kiai_and_extra_fields() {
    let dir = Folder::new();
    let nan = "200,NaN,4,3,7,30,0,1,追加,42 // ticks off\r\n";
    let red = "500,500,4,1,0,99,1,0,extra,,42 // red\n";
    let s = dir.map(14, &format!("{RED}{GREEN}{nan}{red}"));
    let target = dir.0.join("新.osu");
    save_as_osu(&s, &[line(250.), line(300.), line(500.)], 0., "", "", &target).unwrap();
    let text = fs::read_to_string(target).unwrap();
    assert!(text.starts_with('\u{feff}') && text.contains("Artist:菊") && text.ends_with(TAIL));
    assert!(text.contains(&format!("{GREEN}{nan}")));
    assert!(text.contains(",extra,,42 // red\n"));
    let points = OsuFile::read(text.into_bytes()).file.timing_points();
    assert_eq!(points[0].time(), -750.);
    for t in [200., 300.] {
        assert!(points.iter().any(|p| p.time() == t && !p.uninherited() && p.beat_length().is_nan() && p.effects() == Some(1)));
    }
}

#[test]
fn moving_red_with_unknown_fields_refuses_instead_of_dropping_data() {
    let dir = Folder::new();
    let s = dir.map(14, "100,500,4,1,0,99,1,0,opaque\n");
    let target = dir.0.join("new.osu");
    assert!(save(&s, &target).unwrap_err().contains("extra fields"));
    assert!(!target.exists());
}

#[test]
fn edit_between_preparation_and_publication_blocks_copy() {
    let dir = Folder::new();
    let source = dir.map(14, RED);
    let path = source.map_path.as_ref().unwrap();
    let prepared = read(read_map(path, &source.map_hash).unwrap()).unwrap();
    let target = dir.0.join("new.osu");
    std::thread::scope(|scope| {
        scope.spawn(|| fs::write(path, b"external edit").unwrap());
    });
    assert_eq!(publish(&source, path.parent().unwrap(), &target, &prepared).unwrap_err(), CHANGED);
    assert!(!target.exists());
    assert_eq!(fs::read(path).unwrap(), b"external edit");
}

#[test]
fn bare_song_gets_plain_version() {
    let dir = Folder::new();
    let s = crate::source::load(&dir.0.join("音.mp3"), &|| false).unwrap();
    let target = dir.0.join("音 [Timing].osu");
    save(&s, &target).unwrap();
    assert_eq!(OsuFile::read(fs::read(target).unwrap()).file.value("Metadata", "Version").as_deref(), Some("Timing"));
}

#[test]
fn preview_counts_slider_starts_at_shifted_boundary_only() {
    let dir = Folder::new();
    let original = dir.map(4, &format!("{RED}{GREEN}600,400,4,1,0,99,1,0\n"));
    let path = original.map_path.unwrap();
    let mut text = fs::read_to_string(&path).unwrap();
    for time in [585, 586, 599, 600] {
        text.push_str(&format!("\n64,192,{time},2,0,B|100:200|120:220,3,200"));
    }
    fs::write(&path, &text).unwrap();
    let source = crate::source::load(&path, &|| false).unwrap();
    let impact = preview_copy(&source, &source.map_lines, 14.).unwrap();
    assert_eq!((impact.total_sliders, impact.changed_sliders), (4, 2));
    assert_eq!((impact.lines[0].time_ms, impact.lines[1].time_ms), (10., 610.));
    assert!(!impact.extended);
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
    fs::write(&path, b"changed").unwrap();
    assert_eq!(preview_copy(&source, &source.map_lines, 14.).unwrap_err(), CHANGED);
}

#[test]
fn preview_reports_whole_bar_extension_and_bare_rounding() {
    let dir = Folder::new();
    let source = dir.map(4, "0,500\n");
    let impact = preview_copy(&source, &[Line::new(1024., 500., 4)], 0.).unwrap();
    assert!(impact.extended);
    assert_eq!(impact.lines[0].time_ms, -976.);
    let song = crate::source::load(&source.audio_path, &|| false).unwrap();
    let impact = preview_copy(&song, &[line(1024.5)], 14.).unwrap();
    assert_eq!(impact.lines[0].time_ms, 1011.);
    assert_eq!((impact.total_sliders, impact.changed_sliders, impact.extended), (0, 0, false));
    assert!(preview_copy(&song, &[line(0.)], f64::NAN).is_err());
}

#[test]
fn empty_timing_uses_lazer_fallback_but_short_rows_use_general() {
    for (row, bank, volume) in [("", 1, 100), ("0,500\n", 3, 37)] {
        let dir = Folder::new();
        let path = dir.map(14, row).map_path.unwrap();
        fs::write(&path, fs::read_to_string(&path).unwrap().replace("SampleSet: Drum", "SampleSet: Drum\nSampleVolume: 37")).unwrap();
        let source = crate::source::load(&path, &|| false).unwrap();
        let target = dir.0.join("copy.osu");
        save(&source, &target).unwrap();
        let bytes = fs::read(target).unwrap();
        assert!(bytes.ends_with(TAIL.as_bytes()));
        let points = read(bytes).unwrap().timing_points();
        assert_eq!(points.len(), 1);
        assert_eq!((points[0].sample_set(), points[0].sample_index(), points[0].volume()), (Some(bank), Some(0), Some(volume)));
    }
}

#[test]
fn preview_refuses_the_same_unsupported_rows_as_save() {
    for rows in ["100,500,4,1,0,99,1,0,opaque\n".to_owned(), format!("{RED}{GREEN}{GREEN}")] {
        let dir = Folder::new();
        let source = dir.map(14, &rows);
        let target = dir.0.join("copy.osu");
        assert_eq!(preview_copy(&source, &[line(0.)], 0.).unwrap_err(), save(&source, &target).unwrap_err());
        assert!(!target.exists());
    }
}

#[test]
fn extended_leader_rounds_once_and_covers_the_first_transition() {
    for (start, transition, expected) in [(250., 0., -1083.), (250.6, 0., -1083.), (1333.1, -0.1, -1.)] {
        let dir = Folder::new();
        let path = dir.map(14, &format!("{transition},500,4,1,0,100,1,1\n")).map_path.unwrap();
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str("\n64,192,721,2,0,B|100:200|120:220,3,200");
        fs::write(&path, text).unwrap();
        let source = crate::source::load(&path, &|| false).unwrap();
        let same_tempo = preview_copy(&source, &[Line::new(250., 500., 4)], 0.).unwrap();
        assert!(same_tempo.extended);
        assert_eq!((same_tempo.total_sliders, same_tempo.changed_sliders), (1, 0));
        let lines = [Line::new(start, 60000. / 180., 4)];
        let impact = preview_copy(&source, &lines, 0.).unwrap();
        assert!(impact.extended);
        assert_eq!(impact.lines[0].time_ms, expected);
        assert_eq!((impact.total_sliders, impact.changed_sliders), (1, 1));
        let target = dir.0.join("copy.osu");
        save_as_osu(&source, &lines, 0., "", "", &target).unwrap();
        let copy = crate::source::load(&target, &|| false).unwrap();
        assert_eq!(copy.map_lines[0].time_ms, expected);
        assert_eq!(copy.map_lines[0].beat_ms, lines[0].beat_ms);
    }
}
