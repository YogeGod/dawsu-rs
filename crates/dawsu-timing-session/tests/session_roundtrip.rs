mod common;

use common::{open, save};
use dawsu_osu_format::OsuFile;
use dawsu_timing_session::{DEFAULT_SHIFT_MS, Edit, Scope};
use std::{
    fs,
    io::Read,
    time::{SystemTime, UNIX_EPOCH},
};

const SONG: &[u8] = include_bytes!("../../../tests/fixtures/audio-oracle/xing-tagged.mp3");
const MAP: &str = "osu file format v14

[General]
AudioFilename: 星.mp3
Mode: 0

[Metadata]
Title:星
Artist:作者
Creator:test
Version:原
BeatmapID:123

[Difficulty]
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,1,0,100,1,0
100,-50,4,2,7,41,0,1

[HitObjects]
64,192,200,1,0,0:0:0:0:
100,100,350,2,0,L|300:100,1,200
";

fn read(bytes: Vec<u8>) -> OsuFile {
    let parsed = OsuFile::read(bytes);
    assert!(parsed.warnings.is_empty());
    parsed.file
}

#[test]
fn unicode_map_edit_copy_archive_recovery_and_bare_song() {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("timing-曲-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let folder = root.join("曲");
    fs::create_dir(&folder).unwrap();
    let song = folder.join("星.mp3");
    let map = folder.join("原.osu");
    let copy = folder.join("新.osu");
    let profile = root.join("profile");
    fs::write(&song, SONG).unwrap();
    fs::write(&map, MAP).unwrap();
    let mut session = open(&profile, &map).unwrap();
    assert_eq!(session.song.as_ref().unwrap().sheet.lines[0].time_ms, DEFAULT_SHIFT_MS);
    session.edit(Edit::Shift { delta_ms: 14 });
    assert_eq!(session.error, None);
    let snapshot = session.song.as_ref().unwrap().sheet.clone();
    assert_eq!(snapshot.lines[0].time_ms, DEFAULT_SHIFT_MS + 14.);
    assert!(open(&profile, &map).is_err_and(|reason| reason.contains("already open")));
    save(&mut session, &copy).unwrap();
    let bytes = fs::read(&copy).unwrap();
    let file = read(bytes.clone());
    assert_eq!(file.general("AudioFilename").as_deref(), Some("星.mp3"));
    assert_eq!(file.value("Metadata", "BeatmapID").as_deref(), Some("0"));
    let points = file.timing_points();
    assert_eq!(points.len(), 2);
    assert!(points[0].uninherited());
    assert_eq!((points[0].time(), points[0].beat_length()), (14., 500.));
    let green = &points[1];
    assert!(!green.uninherited());
    assert_eq!((green.time(), green.beat_length()), (100., -50.));
    assert_eq!((green.sample_set(), green.sample_index(), green.volume(), green.effects()), (Some(2), Some(7), Some(41), Some(1)));
    assert_eq!(file.hit_objects().len(), 2);
    assert!(std::str::from_utf8(&bytes).unwrap().ends_with(MAP.split_once("[HitObjects]").unwrap().1));

    let archive = root.join("星.osz");
    session.export(archive.clone(), "作者".into(), "星".into());
    session.flush().unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&archive).unwrap()).unwrap();
    assert_eq!(zip.len(), 2);
    let mut inner = Vec::new();
    zip.by_name("Timing.osu").unwrap().read_to_end(&mut inner).unwrap();
    let timing = read(inner);
    assert_eq!(timing.timing_points()[0].time(), 14.);
    assert!(timing.hit_objects().is_empty());
    let mut audio = Vec::new();
    zip.by_name(&timing.general("AudioFilename").unwrap()).unwrap().read_to_end(&mut audio).unwrap();
    assert_eq!(audio, SONG);
    drop(zip);
    assert!(save(&mut session, &map).is_err());
    session.error = None;
    session.edit(Edit::Shift { delta_ms: 1 });
    assert!(save(&mut session, &copy).is_err());
    assert_eq!(fs::read(&copy).unwrap(), bytes);
    session.undo();
    assert_eq!(session.song.as_ref().unwrap().sheet, snapshot);
    drop(session);

    let fresh = open(&root.join("fresh"), &copy).unwrap();
    assert_eq!(fresh.song.as_ref().unwrap().sheet, snapshot);
    drop(fresh);
    let restored = open(&profile, &map).unwrap();
    assert_eq!(restored.song.as_ref().unwrap().source.map_lines[0].time_ms, 0.);
    assert_eq!(restored.song.as_ref().unwrap().sheet, snapshot);
    drop(restored);

    let mut bare = open(&root.join("bare"), &song).unwrap();
    assert!(bare.song.as_ref().unwrap().source.map_path.is_none());
    bare.edit(Edit::Tempo { at_ms: 100. + DEFAULT_SHIFT_MS, bpm: 120., scope: Scope::Song });
    let target = folder.join("空.osu");
    save(&mut bare, &target).unwrap();
    let empty = read(fs::read(target).unwrap());
    assert_eq!(empty.general("AudioFilename").as_deref(), Some("星.mp3"));
    assert_eq!(empty.timing_points()[0].time(), 100.);
    assert!(empty.hit_objects().is_empty());
    drop(bare);
    assert_eq!(fs::read(&map).unwrap(), MAP.as_bytes());
    assert_eq!(fs::read(&song).unwrap(), SONG);
    fs::remove_dir_all(root).unwrap();
}
