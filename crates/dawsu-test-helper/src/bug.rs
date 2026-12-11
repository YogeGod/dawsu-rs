//! Bug folders (`bugs\<utc-ms>\`, plan 3.5, S4). One folder per saved recording:
//! `frame_000.png ...` (the box, full resolution), `clip.gif` (the box, at most
//! [`GIF_MAX_WIDTH`] wide), `note.md`, `state.json` and `meta.json`. Every file is written with
//! `safe_write::create`, which never replaces a file; the folder itself is made with
//! `create_dir`, so an existing folder is never written into.
//!
//! Privacy (owner decision Q-C): a bug folder holds the open map's *path* only. Nothing here
//! reads, copies or names a map's files or its audio.

use crate::protocol::{Element, Rect};
use crate::recording::{ClipFrame, EndReason, GIF_MAX_WIDTH, PixelBox, Recorder, SHOT_EVERY_MS, pixel_box};
use dawsu_foundation::safe_write;
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The `state.json` schema version.
pub const STATE_VERSION: u32 = 1;
/// The GIF encoder's speed (1 best .. 30 fastest; S0: 20 frames at 960 px in about 450 ms).
const GIF_SPEED: i32 = 30;
/// Said in `note.md` when the recording ended because no pictures came.
pub const HIDDEN_NOTE: &str = "The window was hidden during the recording, so it ended after 7 seconds with the pictures it had.";

/// The app's state when Record was pressed (`state.json`). The map is named by its path only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppState {
    pub version: u32,
    pub app_version: String,
    pub build: String,
    pub session: String,
    pub os: String,
    pub window_points: [f32; 2],
    pub window_pixels: [u32; 2],
    pub pixels_per_point: f32,
    pub zoom: f32,
    /// `Start`, `Overview` or `Editor`.
    pub screen: String,
    /// `Hitsounds`, `Drums` or `Keysounds`.
    pub mode: String,
    /// The open map's path (`display_path`), never its contents.
    pub map_path: Option<String>,
    pub unsaved_changes: bool,
    pub playing: bool,
    pub playhead_ms: f64,
    pub selection_count: usize,
    pub colour_scheme: String,
    pub last_pick: Option<Element>,
}

/// One picture in `meta.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameMeta {
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub pixels_per_point: f32,
    pub at_ms: u64,
    pub clamped: bool,
}

/// `meta.json`: how the recording went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BugMeta {
    pub fps: u32,
    pub frame_count: u32,
    /// Pictures the app could not hand to the worker in time (its channel was full).
    pub dropped: u32,
    /// Pictures the box was wholly outside of (the window shrank) or that could not be read.
    pub unusable: u32,
    pub end_reason: Option<EndReason>,
    pub box_points: Rect,
    /// The box in pixels of the first picture.
    pub box_pixels: Option<PixelBox>,
    pub window_points: [f32; 2],
    pub window_pixels: [u32; 2],
    pub frames: Vec<FrameMeta>,
    /// The GIF's size, when there were pictures.
    pub gif: Option<[u32; 2]>,
}

/// Why a bug folder could not be written.
#[derive(Debug)]
pub enum BugError {
    Io(String),
    Image(String),
}

impl fmt::Display for BugError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BugError::Io(e) => write!(f, "the bug folder could not be written: {e}"),
            BugError::Image(e) => write!(f, "the GIF could not be made: {e}"),
        }
    }
}

impl std::error::Error for BugError {}

impl From<dawsu_foundation::Error> for BugError {
    fn from(e: dawsu_foundation::Error) -> BugError {
        BugError::Io(e.to_string())
    }
}

/// A saved bug: its id (the folder name) and folder.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedBug {
    pub id: String,
    pub dir: PathBuf,
}

/// Makes a new folder `bugs_root\<utc-ms>` (13 digits) from `now_ms`, one millisecond later
/// while the name is taken; an existing folder is never reused.
fn new_bug_dir(bugs_root: &Path, now_ms: u64) -> Result<SavedBug, BugError> {
    std::fs::create_dir_all(bugs_root).map_err(|e| BugError::Io(e.to_string()))?;
    for ms in now_ms..now_ms + 1000 {
        let id = format!("{ms:013}");
        let dir = bugs_root.join(&id);
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(SavedBug { id, dir }),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(BugError::Io(e.to_string())),
        }
    }
    Err(BugError::Io("no free bug folder name".into()))
}

/// The GIF of the pictures: 4 per second, looping, downscaled to [`GIF_MAX_WIDTH`] only when
/// wider. Pictures of another size than the first (the window was resized) are scaled to it.
/// Returns the bytes and the GIF's size.
pub fn make_gif(frames: &[ClipFrame]) -> Result<(Vec<u8>, [u32; 2]), BugError> {
    let first = frames.first().ok_or_else(|| BugError::Image("no pictures".into()))?;
    let size = if first.width > GIF_MAX_WIDTH {
        [GIF_MAX_WIDTH, ((first.height as u64 * GIF_MAX_WIDTH as u64) / first.width as u64).max(1) as u32]
    } else {
        [first.width, first.height]
    };
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new_with_speed(&mut bytes, GIF_SPEED);
        encoder.set_repeat(Repeat::Infinite).map_err(|e| BugError::Image(e.to_string()))?;
        for frame in frames {
            let img = image::load_from_memory_with_format(&frame.png, image::ImageFormat::Png).map_err(|e| BugError::Image(e.to_string()))?.to_rgba8();
            let img: RgbaImage =
                if img.dimensions() == (size[0], size[1]) { img } else { imageops::resize(&img, size[0], size[1], imageops::FilterType::Triangle) };
            let delay = Delay::from_numer_denom_ms(SHOT_EVERY_MS as u32, 1);
            encoder.encode_frame(Frame::from_parts(img, 0, 0, delay)).map_err(|e| BugError::Image(e.to_string()))?;
        }
    }
    Ok((bytes, size))
}

/// The file name of picture `i`.
pub fn frame_file(i: usize) -> String {
    format!("frame_{i:03}.png")
}

/// The text of `note.md`.
fn note_text(id: &str, note: &str, end: Option<EndReason>) -> String {
    let mut text = format!("# Bug {id}\n\n{}\n", note.trim());
    if end == Some(EndReason::Hidden) {
        text.push_str(&format!("\n{HIDDEN_NOTE}\n"));
    }
    text
}

/// Writes the recording `rec` with the owner's `note` and the app `state` into a new folder
/// under `bugs_root` (named from `now_ms`). Writes only pictures, the GIF and three text files.
pub fn write_bug(bugs_root: &Path, now_ms: u64, rec: &Recorder, note: &str, state: &AppState) -> Result<SavedBug, BugError> {
    let gif = if rec.frames().is_empty() { None } else { Some(make_gif(rec.frames())?) };
    let saved = new_bug_dir(bugs_root, now_ms)?;
    let dir = &saved.dir;
    let mut frames = Vec::with_capacity(rec.frames().len());
    for (i, frame) in rec.frames().iter().enumerate() {
        let file = frame_file(i);
        safe_write::create(&dir.join(&file), &frame.png)?;
        frames.push(FrameMeta {
            file,
            width: frame.width,
            height: frame.height,
            pixels_per_point: frame.pixels_per_point,
            at_ms: frame.at_ms,
            clamped: frame.clamped,
        });
    }
    if let Some((bytes, _)) = &gif {
        safe_write::create(&dir.join("clip.gif"), bytes)?;
    }
    let box_pixels = rec.frames().first().and_then(|f| pixel_box(rec.box_points(), f.pixels_per_point, [u32::MAX, u32::MAX]));
    let meta = BugMeta {
        fps: (1000 / SHOT_EVERY_MS) as u32,
        frame_count: rec.frames().len() as u32,
        dropped: rec.dropped(),
        unusable: rec.unusable(),
        end_reason: rec.end(),
        box_points: rec.box_points(),
        box_pixels,
        window_points: state.window_points,
        window_pixels: state.window_pixels,
        frames,
        gif: gif.as_ref().map(|(_, size)| *size),
    };
    safe_write::create(&dir.join("note.md"), note_text(&saved.id, note, rec.end()).as_bytes())?;
    safe_write::create(&dir.join("state.json"), &serde_json::to_vec_pretty(state).expect("state serializes"))?;
    safe_write::create(&dir.join("meta.json"), &serde_json::to_vec_pretty(&meta).expect("meta serializes"))?;
    Ok(saved)
}

#[cfg(test)]
mod tests;
