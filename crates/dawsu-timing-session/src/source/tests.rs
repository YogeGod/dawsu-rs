use super::*;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct Temp(PathBuf);
impl Temp {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "timing-曲-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub(super) fn put(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, data).unwrap();
        path
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
const MP3: &[u8] = include_bytes!("../../../../tests/fixtures/audio-oracle/xing-tagged.mp3");
const OGG: &[u8] = include_bytes!("../../../../tests/fixtures/audio-oracle/vorbis.ogg");
const MAP: &str = include_str!("../../../../tests/fixtures/oracle-cases/before-first-line.osu");

#[test]
fn legacy_red_lines_explain_unsupported_tempo_and_keep_valid_offsets() {
    let dir = Temp::new();
    dir.put("audio.mp3", MP3);
    let v3 = include_str!("../../../../tests/fixtures/save-pack/synthetic/v3-short-fields.osu");
    let v7 = include_str!("../../../../tests/fixtures/save-pack/synthetic/v7-old-hitsample.osu");
    for (map, time) in [(v3, "1024 ms"), (v7, "2000 ms")] {
        let path = dir.put("old.osu", map).canonicalize().unwrap();
        let error = maps::open(&path, &|| false).err().unwrap();
        for expected in ["red line", time, "30–600 BPM", "Open the song directly", "from scratch"] {
            assert!(error.contains(expected), "{error}");
        }
    }
    let path = dir.put("old.osu", v3.replace("1000,-100", "1000,400")).canonicalize().unwrap();
    assert_eq!(maps::open(&path, &|| false).unwrap().lines, [Line::new(24., 500., 4), Line::new(1024., 400., 4)]);
}

fn open(path: &Path) -> Source {
    load(path, &|| false).unwrap()
}

#[test]
fn old_map_shift_and_siblings_are_independent_of_song_open() {
    let dir = Temp::new();
    let song = dir.put("音.mp3", MP3);
    let map = MAP.replace("audio.mp3", "音.mp3");
    let main = dir.put("a.osu", map.replace("v14", "v4").replace("1345,375", "1321,375"));
    dir.put("b.osu", &map);
    dir.put("c.osu", map.replace("1345,375", "1346,375"));
    dir.put("d.osu", MAP);
    dir.put("audio.mp3", OGG);
    let s = open(&main);
    assert_eq!((s.difficulties, s.different), (3, 1));
    assert_eq!(s.map_lines, [Line::new(1345., 375., 4)]);
    assert_eq!(s.title, "before-first-line");
    assert_eq!(open(&dir.0).map_key, s.map_key);
    assert_ne!(s.map_key, "song");
    assert_eq!(s.map_hash, dawsu_foundation::digest::sha256_hex(&fs::read(&main).unwrap()));
    assert_ne!(s.map_hash, open(&dir.0.join("b.osu")).map_hash);
    let audio = open(&song);
    assert_eq!(audio.map_key, "song");
    assert!(audio.map_hash.is_empty());
    assert_eq!(audio.audio_hash, s.audio_hash);
    assert_eq!(audio.difficulties, 0);
    assert_eq!(fs::read(song).unwrap(), MP3);
    assert_eq!(fs::read_to_string(main).unwrap(), map.replace("v14", "v4").replace("1345,375", "1321,375"));
}
#[test]
fn map_cannot_escape_and_bad_audio_fails() {
    let dir = Temp::new();
    dir.put("audio.mp3", MP3);
    let nested = dir.0.join("nested");
    fs::create_dir(&nested).unwrap();
    for name in ["../audio.mp3", r"..\audio.mp3", "C:audio.mp3", "missing.mp3", "/audio.mp3"] {
        let path = nested.join("a.osu");
        fs::write(&path, MAP.replace("audio.mp3", name)).unwrap();
        assert!(load(&path, &|| false).is_err());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.0.join("audio.mp3"), nested.join("link.mp3")).unwrap();
        fs::write(nested.join("a.osu"), MAP.replace("audio.mp3", "link.mp3")).unwrap();
        assert!(load(&nested, &|| false).is_err());
    }
    assert!(load(&dir.put("bad.mp3", b"bad"), &|| false).is_err());
    assert_eq!(load(&dir.0, &|| true).err().unwrap(), dawsu_timing::CANCELLED);
    let polls = std::cell::Cell::new(0);
    assert_eq!(
        hash(&dir.0.join("audio.mp3"), &|| {
            polls.set(polls.get() + 1);
            polls.get() > 1
        })
        .unwrap_err(),
        dawsu_timing::CANCELLED
    );
}
#[test]
fn text_rounds_each_shifted_time_once_and_preserves_hidden_and_decimal() {
    let mut line = Line::new(978.49, 333.3333333333333, 7);
    line.omit_first_bar = true;
    let lines = to_sound(&[line, Line::new(1978.51, 500., 4)], 22.);
    assert_eq!(lines[0].time_ms, 1000.49);
    assert_eq!(timing_text(&lines, 22.).unwrap(), "978,333.3333333333333,7,1,0,100,1,8\r\n1979,500,4,1,0,100,1,0\r\n");
    assert!(timing_text(&[], 0.).is_err());
    assert!(timing_text(&lines, f64::NAN).is_err());
    assert!(timing_text(&[line, line], 0.).is_err());
    for bad in [Line::new(0., 0., 4), Line::new(f64::INFINITY, 500., 4), Line::new(0., 500., 0), Line::new(0., f64::NAN, 4)] {
        assert!(timing_text(&[bad], 0.).is_err());
    }
}
#[test]
fn export_has_exactly_the_song_and_a_readable_empty_map() {
    for (ext, bytes) in [("mp3", MP3), ("ogg", OGG)] {
        let dir = Temp::new();
        let out = Temp::new();
        dir.put("secret.txt", "private");
        let path = dir.put(&format!("作者 - 曲.{ext}"), bytes);
        let s = open(&path);
        assert_eq!((&*s.artist, &*s.title), ("作者", "曲"));
        let target = out.0.join("new.osz");
        let save = |name: &Path, artist: &str| export_new(&s, &[Line::new(1000., 500., 4)], 22., artist, "曲", name);
        for bad in ["", "  ", "A\r\nCreator:bad", "a\0b"] {
            assert!(save(&target, bad).is_err());
        }
        assert!(save(&dir.0.join("x.osz"), "作者").is_err());
        assert!(save(&out.0.join("bad.zip"), "作者").is_err());
        assert!(save(&out.0.join("missing/../escape.osz"), "作者").is_err());
        save(&target, "作者").unwrap();
        let archive = fs::read(&target).unwrap();
        assert!(save(&target, "Another").is_err());
        assert_eq!(fs::read(&target).unwrap(), archive);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).unwrap();
        assert_eq!(zip.len(), 2);
        let name = zip.file_names().map(Result::unwrap).find(|n| n.ends_with(".osu")).unwrap().into_owned();
        let mut raw = Vec::new();
        zip.by_name(&name).unwrap().read_to_end(&mut raw).unwrap();
        assert_eq!(raw, new_map_bytes(&format!("audio.{ext}"), &[Line::new(1000., 500., 4)], 22., "作者", "曲").unwrap());
        let read = dawsu_osu_format::OsuFile::read(raw);
        assert!(read.warnings.is_empty());
        let f = read.file;
        assert_eq!(f.format_version(), Some(14));
        assert_eq!(f.value("Metadata", "Artist").as_deref(), Some("作者"));
        assert_eq!(f.timing_points()[0].time(), 978.);
        assert!(f.hit_objects().is_empty());
        let mut song = Vec::new();
        zip.by_name(&f.general("AudioFilename").unwrap()).unwrap().read_to_end(&mut song).unwrap();
        assert_eq!(song, bytes);
        let mut changed = bytes.to_vec();
        changed.push(1);
        fs::write(path, changed).unwrap();
        assert!(save(&out.0.join("later.osz"), "作者").is_err());
        assert_eq!(fs::read_dir(&out.0).unwrap().count(), 1);
    }
}

#[test]
fn frame_limits_allow_one_extra_frame_for_overflow_detection() {
    assert_eq!(frame_limit(48000, 2), Ok(86_400_001));
    assert_eq!(frame_limit(192000, 2), Ok(100_663_297));
    assert!(frame_limit(44100, 3).is_err());
    assert!(frame_limit(0, 1).is_err());
    assert!(frame_limit(384000, 2).is_err());
}

#[test]
fn wav_opens_but_cannot_be_packed_and_long_header_is_refused() {
    let dir = Temp::new();
    let out = Temp::new();
    let mut wav = b"RIFF\x24\x01\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\0\x01\0\0".to_vec();
    wav.resize(300, 0);
    let source = open(&dir.put("test.wav", &wav));
    assert_eq!(source.clip.samples.len(), 128);
    let result = export_new(&source, &[Line::new(0., 500., 4)], 0., "Artist", "Title", &out.0.join("test.osz"));
    assert!(result.unwrap_err().contains("MP3"));
    wav[40..44].copy_from_slice(&(8000u32 * 2 * 2400).to_le_bytes());
    assert_eq!(load(&dir.put("long.wav", wav), &|| false).err().unwrap(), LONG);
}

#[test]
fn empty_and_invalid_timing_are_distinct() {
    let dir = Temp::new();
    dir.put("audio.mp3", MP3);
    let path = dir.put("empty.osu", MAP.replace("1345,375,4,1,0,60,1,0", ""));
    assert!(open(&path).map_lines.is_empty());
    for bad in ["oops", "NaN", "-500", "0"] {
        let path = dir.put("bad.osu", MAP.replace("1345,375", &format!("1345,{bad}")));
        assert!(load(&path, &|| false).is_err());
    }
}

#[test]
fn shared_map_writer_takes_one_safe_filename_and_preserves_timing() {
    let mut line = Line::new(1000.25, 333.3333333333333, 7);
    line.omit_first_bar = true;
    let write = |name: &str| new_map_bytes(name, &[line], 22., "作者", "曲");
    for bad in [
        "",
        ".",
        "..",
        "../escape.mp3",
        r"sub\song.ogg",
        "C:evil.mp3",
        "evil\r\nMode: 3.mp3",
        "a\0b.mp3",
        " song.mp3",
        "song.mp3 ",
        "NUL.mp3",
        "COM1.wav",
        "a*.mp3",
    ] {
        assert!(write(bad).is_err(), "{bad:?}");
    }
    let raw = write("音 楽.OGG").unwrap();
    let parsed = dawsu_osu_format::OsuFile::read(raw);
    assert!(parsed.warnings.is_empty());
    assert_eq!(parsed.file.general("AudioFilename").as_deref(), Some("音 楽.OGG"));
    let points = parsed.file.timing_points();
    assert_eq!(points.len(), 1);
    assert_eq!(points[0].time(), 978.);
    assert_eq!(points[0].beat_length(), line.beat_ms);
    assert_eq!(points[0].meter(), Some(7));
    assert_eq!(points[0].effects(), Some(8));
    assert!(parsed.file.hit_objects().is_empty());
}
