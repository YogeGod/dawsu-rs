use crate::*;
use dawsu_test_support::Scratch;
use std::time::{Duration, Instant};

mod async_song_decode;
mod autosave;
pub(crate) mod cut_off;
mod drum_map_setup;
mod drum_pieces;
mod drum_rebuild;
mod drum_row_colors;
mod drum_velocity;
mod drum_vst_routing;
mod export_unsaved;
mod greenline_cleanup;
mod keysound_recovery;
mod lane_bulk;
mod lane_drop;
mod lane_folders;
mod lane_selection;
mod live_reload_and_paint;
mod mapset_integrity;
mod mix_keep;
mod mix_mastering;
mod overview_playback;
mod pointer_drag;
mod problem_cursor;
mod project_workflow;

// Only armed in the isolated save-interruption child process.
static STOP_SAVE_AT: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub(crate) fn interrupt_save(point: &str) {
    if STOP_SAVE_AT.get().is_some_and(|target| target == point) {
        std::process::exit(73);
    }
}
mod ruler_gesture;
mod samples_and_stems;
mod scene_snapshot_perf;
mod tick_sound_saves;
mod track_event_colors;
mod volume_curve_probe;
mod volume_curves;
mod volume_export;
mod volume_write;

fn open(app: &mut Application, path: PathBuf) {
    app.request_open(path);
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

const SLIDER_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|200:100,1,140\r\n";

/// [`SLIDER_MAP`] with a green line 3 ms after the slider's tail, giving the same values as the red
/// line. It sits inside the 6 ms a green line for the tail would need (ADR 0042 point 4), so Save
/// cannot give the tail an index or volume of its own and leaves such a tail out, in HS mode too.
const LEFT_OUT_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n2505,-100,4,1,0,70,0,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|200:100,1,140\r\n";

/// [`SLIDER_MAP`] with a green line 3 ms after the slider's start, giving the same values as the red
/// line. A slider body volume needs a green line from the start to just after the body's lookup
/// (ADR 0042 point 6); this one sits inside it, so Save leaves the body and its head out.
const LEFT_OUT_HEAD_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n2005,-100,4,1,0,70,0,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|200:100,1,140\r\n";

fn wav(path: &Path, frame: i16) {
    let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
    wav.extend(frame.to_le_bytes());
    std::fs::write(path, wav).unwrap();
}

fn skin(set: SampleSet, sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(0) }
}

fn wait(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Saves like Ctrl+S, confirming the Save hitsounds summary when Save leaves moments out.
fn save_through_summary(app: &mut Application, backups: PathBuf) {
    app.save_with_backups(backups);
    wait(app);
    if app.save_problem_review() {
        app.answer_save_review(true);
        wait(app);
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

/// `text` as osu! saves it after every object and timing line moved by `ms`.
pub(crate) fn moved_in_osu(text: &str, ms: i64) -> String {
    later_part_moved_in_osu(text, i64::MIN, ms)
}

/// The same for what plays at `from` or later. The part before it stays.
pub(crate) fn later_part_moved_in_osu(text: &str, from: i64, ms: i64) -> String {
    let mut section = "";
    let mut out = String::new();
    for line in text.lines() {
        if line.starts_with('[') {
            section = line.trim();
        }
        let at = match section {
            "[TimingPoints]" => 0,
            "[HitObjects]" => 2,
            _ => usize::MAX,
        };
        let mut fields: Vec<_> = line.split(',').map(str::to_owned).collect();
        if let Some(time) = fields.get(at).and_then(|field| field.parse::<i64>().ok()).filter(|time| *time >= from) {
            fields[at] = (time + ms).to_string();
        }
        out.push_str(&fields.join(","));
        out.push_str("\r\n");
    }
    out
}

/// The session file as an older dawsu! writes it: it does not say when the circles it made play.
pub(crate) fn forget_circle_times(session: &Path) {
    let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(session).unwrap()).unwrap();
    let ownership = file.pointer_mut("/settings/hs_circle_ownership").unwrap().as_object_mut().unwrap();
    assert!(ownership.remove("times").is_some(), "the session has no times");
    std::fs::write(session, serde_json::to_vec(&file).unwrap()).unwrap();
}

fn tail_id(hits: &Hitsounds) -> dawsu_hitsounding::MomentId {
    dawsu_hitsounding::MomentId(hits.moments().iter().position(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 1, .. })).unwrap())
}

fn open_left_out_fixture(scratch: &Scratch, project: bool) -> (Application, PathBuf) {
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, LEFT_OUT_MAP).unwrap();
    let mut app = Application::headless();
    if project {
        app.doc_session.project_root = Some(scratch.path("projects"));
    }
    open(&mut app, map.clone());
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw claps", |hits| {
        let tail = tail_id(hits);
        hits.add_hit(tail, skin(SampleSet::Soft, Hitsound::Clap));
        hits.add_hit(tail, skin(SampleSet::Drum, Hitsound::Clap));
        hits.add_hit(dawsu_hitsounding::MomentId(0), skin(SampleSet::Normal, Hitsound::Finish));
    });
    (app, map)
}

fn line(bytes: &[u8], start: &str) -> String {
    String::from_utf8_lossy(bytes).lines().find(|line| line.starts_with(start)).unwrap().to_string()
}

/// The project as it is on disk now.
fn stored(app: &Application) -> project::SessionSettings {
    let path = &app.document().unwrap().path;
    project::Project::load(app.doc_session.project_root.as_ref().unwrap(), None, path).unwrap().settings
}

fn reopen(app: &Application, map: &Path) -> Application {
    let mut reopened = Application::headless();
    reopened.shell.data_root = app.shell.data_root.clone();
    reopened.doc_session.project_root = app.doc_session.project_root.clone();
    open(&mut reopened, map.to_path_buf());
    reopened
}

#[test]
fn a_file_is_found_in_other_capitals_as_osu_finds_it() {
    let scratch = Scratch::new("other-capitals");
    let root = scratch.path("mapset");
    std::fs::create_dir_all(root.join("SB")).unwrap();
    std::fs::write(root.join("Audio.mp3"), b"song").unwrap();
    std::fs::write(root.join("SB/Kick.WAV"), b"kick").unwrap();
    let read = |name: &str| safe_child(&root, name).map(|path| std::fs::read(path).unwrap());
    assert_eq!(read("audio.mp3"), Ok(b"song".to_vec()));
    assert_eq!(read("sb\\kick.wav"), Ok(b"kick".to_vec()));
    assert!(read("gone.mp3").is_err() && read("../mapset/audio.mp3").is_err());
    if cfg!(target_os = "linux") {
        std::fs::write(root.join("audio.mp3"), b"the exact one").unwrap();
        assert_eq!(read("audio.mp3"), Ok(b"the exact one".to_vec()));
    }
}

#[test]
fn asio_audio_output_without_a_driver_is_refused_and_keeps_the_old_engine() {
    let mut app = Application::headless();
    let before = app.shell.preferences.clone();
    for device in [None, Some(String::new()), Some("   ".to_string())] {
        let result = app.set_output_settings(OutputBackend::Asio, device.clone(), None);
        assert_eq!(result, Err("Choose an ASIO driver first.".to_string()), "device {device:?}");
        assert!(app.playback.audio.is_none(), "the old engine stays in place for {device:?}");
        assert_eq!(app.shell.preferences.audio_backend, before.audio_backend);
        assert_eq!(app.shell.preferences.audio_device_id, before.audio_device_id);
    }
}
