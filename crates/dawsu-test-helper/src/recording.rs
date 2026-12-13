//! Recording a bug (plan 3.5, S4): the owner drags a box, presses Record, and the app takes a
//! picture of the whole window every [`SHOT_EVERY_MS`] for [`RECORD_MS`] (at most
//! [`MAX_FRAMES`]). The app's worker hands each picture to a [`Recorder`], which crops it to the
//! box at once, drops the full picture and keeps only the PNG of the box.
//!
//! The recorder has no clock of its own: the worker passes the milliseconds since the recording
//! started, so tests can drive it with a fake clock. There is no always-on buffer (owner decision
//! Q-A): nothing is recorded before Record.

use crate::protocol::Rect;
use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use serde::{Deserialize, Serialize};

/// Time between two pictures (4 per second).
pub const SHOT_EVERY_MS: u64 = 250;
/// How long one recording asks for pictures.
pub const RECORD_MS: u64 = 5_000;
/// Most pictures in one recording.
pub const MAX_FRAMES: u32 = 20;
/// A recording that has not ended after this long ends with what it has: the window was hidden
/// or minimised, so no pictures came (measured on the worker's clock, which runs on when the
/// app's frames stop).
pub const HIDDEN_TIMEOUT_MS: u64 = 7_000;
/// Most bytes of PNG pictures one recording keeps.
pub const FRAME_BYTES_CAP: usize = 64 * 1024 * 1024;
/// The largest window, in physical pixels, that may record (owner answer to the S0 question:
/// above it one picture costs more than a frame).
pub const MAX_WINDOW_PIXELS: [u32; 2] = [1920, 1080];
/// The GIF is downscaled to this width only when the box is wider.
pub const GIF_MAX_WIDTH: u32 = 960;
/// What the panel says when the window is too large to record.
pub const TOO_LARGE: &str = "This window is larger than 1920x1080 pixels: make the window smaller to record.";

/// True when a window of `size_points` at `pixels_per_point` is larger than
/// [`MAX_WINDOW_PIXELS`] in either direction (physical pixels, rounded).
pub fn window_too_large(size_points: [f32; 2], pixels_per_point: f32) -> bool {
    let w = (size_points[0] * pixels_per_point).round();
    let h = (size_points[1] * pixels_per_point).round();
    !(w.is_finite() && h.is_finite()) || w > MAX_WINDOW_PIXELS[0] as f32 || h > MAX_WINDOW_PIXELS[1] as f32
}

/// A box in pixels of one picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelBox {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The box `rect` (points) in the pixels of a `frame_size` picture taken at `pixels_per_point`,
/// clamped to the picture (the window may have been resized). `None` when nothing is left.
pub fn pixel_box(rect: Rect, pixels_per_point: f32, frame_size: [u32; 2]) -> Option<PixelBox> {
    if !(pixels_per_point.is_finite() && pixels_per_point > 0.0) {
        return None;
    }
    let px = |v: f32, max: u32| -> u32 {
        let v = (v * pixels_per_point).round();
        if v.is_nan() { 0 } else { v.clamp(0.0, max as f32) as u32 }
    };
    let (x0, x1) = (px(rect.min[0], frame_size[0]), px(rect.max[0], frame_size[0]));
    let (y0, y1) = (px(rect.min[1], frame_size[1]), px(rect.max[1], frame_size[1]));
    (x1 > x0 && y1 > y0).then_some(PixelBox { x: x0, y: y0, width: x1 - x0, height: y1 - y0 })
}

/// The `area` of an RGBA picture `frame_size` wide and high, row by row, fully opaque (a
/// screenshot's alpha carries no meaning). `None` when the bytes do not match the size or the
/// area is outside the picture.
pub fn crop_rgba(rgba: &[u8], frame_size: [u32; 2], area: PixelBox) -> Option<Vec<u8>> {
    let [fw, fh] = frame_size.map(|v| v as usize);
    let (x, y, w, h) = (area.x as usize, area.y as usize, area.width as usize, area.height as usize);
    if rgba.len() != fw.checked_mul(fh)?.checked_mul(4)? || x + w > fw || y + h > fh || w == 0 || h == 0 {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        let start = (row * fw + x) * 4;
        out.extend_from_slice(&rgba[start..start + w * 4]);
    }
    for alpha in out.iter_mut().skip(3).step_by(4) {
        *alpha = 255;
    }
    Some(out)
}

/// PNG of an RGBA picture: fast compression with adaptive filters (S0: `Default` compression
/// took up to 266 ms per large frame; no filter is no faster and 8-25x larger on UI pictures).
pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, image::ImageError> {
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive).write_image(rgba, width, height, image::ExtendedColorType::Rgba8)?;
    Ok(png)
}

/// One picture as the app took it: the whole window, RGBA.
#[derive(Debug, Clone, Copy)]
pub struct RawFrame<'a> {
    pub rgba: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub pixels_per_point: f32,
}

/// One kept picture: the PNG of the box.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipFrame {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub pixels_per_point: f32,
    /// Milliseconds after the recording started.
    pub at_ms: u64,
    /// The box was cut by the picture's edge (the window was resized smaller).
    pub clamped: bool,
}

/// Why a recording ended (written to `meta.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// All pictures the app asked for came (5 s or 20 pictures).
    Done,
    /// The owner stopped it early.
    Stopped,
    /// The PNG pictures reached [`FRAME_BYTES_CAP`].
    SizeCap,
    /// No end after [`HIDDEN_TIMEOUT_MS`]: the window was hidden or minimised.
    Hidden,
}

/// One recording on the worker: crops and encodes each picture as it comes and decides when the
/// recording ends.
#[derive(Debug)]
pub struct Recorder {
    box_points: Rect,
    frames: Vec<ClipFrame>,
    bytes: usize,
    dropped: u32,
    unusable: u32,
    /// Pictures the app asked for, once it stopped asking; `stopped`: the owner stopped it.
    asked: Option<(u32, bool)>,
    end: Option<EndReason>,
}

impl Recorder {
    /// A recording of the box `box_points` (points).
    pub fn new(box_points: Rect) -> Recorder {
        Recorder { box_points, frames: Vec::new(), bytes: 0, dropped: 0, unusable: 0, asked: None, end: None }
    }

    /// Crops `frame` to the box, encodes it and keeps the PNG. Ignored once the recording ended.
    pub fn push(&mut self, frame: RawFrame<'_>, at_ms: u64) {
        if self.end.is_some() {
            return;
        }
        if self.frames.len() as u32 >= MAX_FRAMES {
            self.end = Some(EndReason::Done);
            return;
        }
        let size = [frame.width, frame.height];
        let wanted = pixel_box(self.box_points, frame.pixels_per_point, [u32::MAX, u32::MAX]);
        let Some(area) = pixel_box(self.box_points, frame.pixels_per_point, size) else {
            self.unusable += 1;
            return;
        };
        let Some(png) = crop_rgba(frame.rgba, size, area).and_then(|rgba| encode_png(&rgba, area.width, area.height).ok()) else {
            self.unusable += 1;
            return;
        };
        if self.bytes + png.len() > FRAME_BYTES_CAP {
            self.end = Some(EndReason::SizeCap);
            return;
        }
        self.bytes += png.len();
        let clamped = wanted != Some(area);
        self.frames.push(ClipFrame { png, width: area.width, height: area.height, pixels_per_point: frame.pixels_per_point, at_ms, clamped });
    }

    /// Pictures the app could not hand over (its channel was full); a running total.
    pub fn set_dropped(&mut self, dropped: u32) {
        self.dropped = dropped;
    }

    /// The app stopped asking after `asked` pictures; `stopped`: the owner stopped it early.
    pub fn finish_asking(&mut self, asked: u32, stopped: bool) {
        self.asked = Some((asked, stopped));
    }

    /// Ends the recording when every picture asked for has come (kept, dropped or unusable), at
    /// [`MAX_FRAMES`], or after [`HIDDEN_TIMEOUT_MS`]. `elapsed_ms`: since the recording started.
    pub fn tick(&mut self, elapsed_ms: u64) -> Option<EndReason> {
        if self.end.is_none() {
            let accounted = self.frames.len() as u32 + self.dropped + self.unusable;
            if self.frames.len() as u32 >= MAX_FRAMES {
                self.end = Some(EndReason::Done);
            } else if let Some((asked, stopped)) = self.asked
                && accounted >= asked
            {
                self.end = Some(if stopped { EndReason::Stopped } else { EndReason::Done });
            } else if elapsed_ms >= HIDDEN_TIMEOUT_MS {
                self.end = Some(EndReason::Hidden);
            }
        }
        self.end
    }

    pub fn end(&self) -> Option<EndReason> {
        self.end
    }

    pub fn frames(&self) -> &[ClipFrame] {
        &self.frames
    }

    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    pub fn unusable(&self) -> u32 {
        self.unusable
    }

    pub fn box_points(&self) -> Rect {
        self.box_points
    }

    /// Bytes of PNG kept so far.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

#[cfg(test)]
mod tests;
