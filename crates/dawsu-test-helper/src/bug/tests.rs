use super::*;
use crate::recording::{RawFrame, Recorder};
use dawsu_test_support::Scratch;
use image::AnimationDecoder;
use image::codecs::gif::GifDecoder;
use std::collections::BTreeSet;
use std::io::Cursor;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { min: [x, y], max: [x + w, y + h] }
}

fn grey(w: u32, h: u32, shade: u8) -> Vec<u8> {
    [shade, shade, shade, 255].repeat((w * h) as usize)
}

/// A recording of `frames` pictures of a `w` x `h` window, box `area`, ended as `end`.
fn recording(area: Rect, w: u32, h: u32, frames: u32) -> Recorder {
    let mut rec = Recorder::new(area);
    for i in 0..frames {
        let rgba = grey(w, h, (i * 10) as u8);
        rec.push(RawFrame { rgba: &rgba, width: w, height: h, pixels_per_point: 1.0 }, u64::from(i) * SHOT_EVERY_MS);
    }
    rec
}

fn state(map: Option<&str>) -> AppState {
    AppState {
        version: STATE_VERSION,
        build: "abc1234".into(),
        window_points: [1600.0, 900.0],
        window_pixels: [1600, 900],
        pixels_per_point: 1.0,
        map_path: map.map(str::to_owned),
        ..AppState::default()
    }
}

fn names(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
}

fn gif_size(bytes: &[u8]) -> (u32, u32, usize) {
    let decoder = GifDecoder::new(Cursor::new(bytes)).unwrap();
    let frames = decoder.into_frames().collect_frames().unwrap();
    let (w, h) = frames[0].buffer().dimensions();
    (w, h, frames.len())
}

#[test]
fn a_bug_folder_holds_frames_gif_note_state_and_meta_and_nothing_else() {
    let scratch = Scratch::new("helper-bug-folder");
    let bugs = scratch.path("bugs");
    let mut rec = recording(rect(100.0, 50.0, 300.0, 200.0), 1600, 900, 4);
    rec.set_dropped(2);
    rec.finish_asking(6, false);
    assert_eq!(rec.tick(1_600), Some(EndReason::Done));
    let saved = write_bug(&bugs, 1_765_430_000_123, &rec, "The ruler flickers when I zoom.\n", &state(Some(r"C:\maps\Song\a.osu"))).unwrap();
    assert_eq!(saved.id, "1765430000123");
    assert_eq!(saved.dir, bugs.join("1765430000123"));
    let want: BTreeSet<String> =
        ["frame_000.png", "frame_001.png", "frame_002.png", "frame_003.png", "clip.gif", "note.md", "state.json", "meta.json"].map(String::from).into();
    assert_eq!(names(&saved.dir), want, "exactly these files, no temp files left");
    let meta: BugMeta = serde_json::from_slice(&std::fs::read(saved.dir.join("meta.json")).unwrap()).unwrap();
    assert_eq!((meta.frame_count, meta.dropped, meta.fps, meta.end_reason), (4, 2, 4, Some(EndReason::Done)));
    assert_eq!(meta.box_pixels, Some(PixelBox { x: 100, y: 50, width: 300, height: 200 }));
    assert_eq!(meta.frames[3].file, "frame_003.png");
    assert_eq!(meta.gif, Some([300, 200]));
    let note = std::fs::read_to_string(saved.dir.join("note.md")).unwrap();
    assert!(note.starts_with("# Bug 1765430000123\n\nThe ruler flickers when I zoom.\n"), "{note}");
    assert!(!note.contains(HIDDEN_NOTE));
    let back: AppState = serde_json::from_slice(&std::fs::read(saved.dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(back.map_path.as_deref(), Some(r"C:\maps\Song\a.osu"), "the map is named by its path");
    assert_eq!(gif_size(&std::fs::read(saved.dir.join("clip.gif")).unwrap()), (300, 200, 4));
}

#[test]
fn an_existing_bug_folder_is_never_written_into() {
    let scratch = Scratch::new("helper-bug-create");
    let bugs = scratch.path("bugs");
    let taken = bugs.join("1765430000123");
    std::fs::create_dir_all(&taken).unwrap();
    std::fs::write(taken.join("note.md"), "the owner's older note").unwrap();
    let rec = recording(rect(0.0, 0.0, 50.0, 50.0), 200, 100, 1);
    let saved = write_bug(&bugs, 1_765_430_000_123, &rec, "new", &state(None)).unwrap();
    assert_eq!(saved.id, "1765430000124", "the next free millisecond");
    assert_eq!(std::fs::read_to_string(taken.join("note.md")).unwrap(), "the owner's older note");
    assert_eq!(names(&taken).len(), 1);
}

#[test]
fn the_gif_is_at_most_960_pixels_wide_and_never_upscaled() {
    let wide = recording(rect(0.0, 0.0, 1200.0, 300.0), 1600, 900, 3);
    let (bytes, size) = make_gif(wide.frames()).unwrap();
    assert_eq!(size, [960, 240]);
    assert_eq!(gif_size(&bytes), (960, 240, 3));
    let narrow = recording(rect(0.0, 0.0, 400.0, 100.0), 1600, 900, 2);
    let (bytes, size) = make_gif(narrow.frames()).unwrap();
    assert_eq!(size, [400, 100]);
    assert_eq!(gif_size(&bytes), (400, 100, 2));
}

#[test]
fn a_hidden_window_is_said_in_the_note_and_a_recording_with_no_pictures_has_no_gif() {
    let scratch = Scratch::new("helper-bug-hidden");
    let mut rec = Recorder::new(rect(0.0, 0.0, 50.0, 50.0));
    assert_eq!(rec.tick(7_000), Some(EndReason::Hidden));
    let saved = write_bug(&scratch.path("bugs"), 1_765_430_000_200, &rec, "", &state(None)).unwrap();
    let note = std::fs::read_to_string(saved.dir.join("note.md")).unwrap();
    assert!(note.contains(HIDDEN_NOTE), "{note}");
    let want: BTreeSet<String> = ["note.md", "state.json", "meta.json"].map(String::from).into();
    assert_eq!(names(&saved.dir), want);
    let meta: BugMeta = serde_json::from_slice(&std::fs::read(saved.dir.join("meta.json")).unwrap()).unwrap();
    assert_eq!((meta.end_reason, meta.gif), (Some(EndReason::Hidden), None));
}

#[test]
fn frames_of_a_resized_window_are_scaled_to_the_first_in_the_gif() {
    let mut rec = Recorder::new(rect(1400.0, 700.0, 400.0, 300.0));
    let big = grey(1920, 1080, 40);
    rec.push(RawFrame { rgba: &big, width: 1920, height: 1080, pixels_per_point: 1.0 }, 0);
    let small = grey(1500, 800, 90);
    rec.push(RawFrame { rgba: &small, width: 1500, height: 800, pixels_per_point: 1.0 }, 250);
    assert_eq!((rec.frames()[1].width, rec.frames()[1].height), (100, 100));
    let (bytes, size) = make_gif(rec.frames()).unwrap();
    assert_eq!(size, [400, 300]);
    assert_eq!(gif_size(&bytes), (400, 300, 2));
}
