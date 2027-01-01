//! Sample drops (P2-04 S6, seam 1): several files dropped at once are one undo step, a file that
//! fails does not cost the others, and flac / mp3 from outside the map become WAV lanes.
use super::*;

const MAP: &[u8] = b"osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,2,1,75,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:75:\r\n";
const WAV: &[u8] = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";

fn fixture(name: &str) -> (Scratch, Application, PathBuf) {
    let scratch = Scratch::new(name);
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("map.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, path);
    let map = app.document().unwrap().path.clone();
    (scratch, app, map)
}

fn file_lanes(app: &Application) -> Vec<String> {
    let hits = app.document().unwrap().composer.hitsounds();
    hits.lanes()
        .iter()
        .filter(|l| !hits.is_lane_hidden(&l.identity))
        .filter_map(|l| match &l.identity {
            SampleIdentity::File(name) => Some(name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn several_dropped_files_are_one_undo_step_and_a_broken_one_costs_only_itself() {
    for broken in [false, true] {
        let (scratch, mut app, map) = fixture("drop-multi");
        let (good, bad, also) = (scratch.path("good.wav"), scratch.path("broken.wav"), scratch.path("also.wav"));
        std::fs::write(&good, WAV).unwrap();
        std::fs::write(&bad, b"not audio").unwrap();
        std::fs::write(&also, WAV).unwrap();
        let files = if broken { vec![good, bad, also] } else { vec![good, also] };
        app.drop_samples(&map, None, &files).unwrap();
        assert_eq!(file_lanes(&app).len(), 2, "broken: {broken}, {:?}", file_lanes(&app));
        assert_eq!(app.status().contains("broken.wav"), broken, "the failed file is named: {}", app.status());
        assert!(app.document().unwrap().composer.history.can_undo(), "history is not left open");
        app.command("undo");
        assert!(file_lanes(&app).is_empty(), "one undo removes both: {:?}", file_lanes(&app));
        assert!(app.document().unwrap().composer.history.can_redo());
    }

    // flac and mp3 from outside the map become WAV lanes.
    {
        let (scratch, mut app, map) = fixture("drop-convert");
        // A WAV body under other extensions decodes the same; only the staged name matters here.
        let (flac, mp3) = (scratch.path("crash.flac"), scratch.path("ride.mp3"));
        std::fs::write(&flac, WAV).unwrap();
        std::fs::write(&mp3, WAV).unwrap();
        let _ = app.drop_samples(&map, None, &[flac, mp3]);
        let lanes = file_lanes(&app);
        assert_eq!(lanes.len(), 2, "both files became lanes: {lanes:?} ({})", app.status());
        assert!(lanes.iter().all(|name| name.ends_with(".wav")), "both staged as WAV: {lanes:?}");
    }
}
