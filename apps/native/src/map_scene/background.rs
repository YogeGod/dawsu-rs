//! The open mapset's background picture, read and shrunk by a worker. One picture at a time.

use eframe::egui::{self, Color32, TextureHandle, TextureId, Vec2, vec2};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// The picture is shrunk to this width: enough for the widest window it fills.
const MAX_WIDTH: u32 = 1920;
/// And to this height. A graphics card takes no texture over 8192 pixels.
const MAX_HEIGHT: u32 = 4096;
/// Larger files are left out (the largest ranked backgrounds are a few MB).
const MAX_BYTES: u64 = 32 * 1024 * 1024;
/// How long the picture takes to fade in, in seconds.
const FADE_S: f32 = 0.25;
/// How often to look while the worker reads.
const POLL: std::time::Duration = std::time::Duration::from_millis(40);

struct Decoded {
    image: egui::ColorImage,
    tint: Option<Color32>,
}

#[derive(Default)]
pub(crate) struct Background {
    /// The `.osu` file the picture was asked for.
    of: Option<PathBuf>,
    job: Option<mpsc::Receiver<Option<Decoded>>>,
    texture: Option<TextureHandle>,
    tint: Option<Color32>,
}

impl std::fmt::Debug for Background {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Background").field("of", &self.of).field("reading", &self.job.is_some()).field("tint", &self.tint).finish()
    }
}

/// What to draw this frame.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Picture {
    pub(crate) texture: Option<(TextureId, Vec2)>,
    pub(crate) tint: Option<Color32>,
    /// 0 to 1 while it fades in.
    pub(crate) shown: f32,
}

impl Background {
    /// The background of the mapset `osu` is in. The first call for a mapset starts the worker;
    /// difficulties of one folder share the picture. `None` lets go of it.
    pub(crate) fn show(&mut self, ctx: &egui::Context, osu: Option<&Path>, still: bool) -> Picture {
        if self.of.as_deref().and_then(Path::parent) != osu.and_then(Path::parent) {
            *self = Self::default();
            if let Some(osu) = osu {
                self.read(osu);
            }
        }
        if let Some(job) = &self.job {
            match job.try_recv() {
                Ok(decoded) => {
                    self.job = None;
                    self.tint = decoded.as_ref().and_then(|d| d.tint);
                    self.texture = decoded.map(|d| ctx.load_texture("mapset-background", d.image, egui::TextureOptions::LINEAR));
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(POLL),
                Err(mpsc::TryRecvError::Disconnected) => self.job = None,
            }
        }
        // One id for each mapset, so every picture fades in from nothing.
        let id = egui::Id::unique(("mapset-background-shown", self.of.as_deref().and_then(Path::parent)));
        let shown = ctx.animate_bool_with_time(id, self.texture.is_some(), if still { 0.0 } else { FADE_S });
        let texture = self.texture.as_ref().map(|t| (t.id(), t.size_vec2()));
        Picture { texture, tint: self.tint, shown }
    }
}

impl Background {
    /// Starts the worker on the picture of `osu`. What is there shows until it answers.
    pub(crate) fn read(&mut self, osu: &Path) {
        let (send, receive) = mpsc::channel();
        let osu = osu.to_path_buf();
        self.of = Some(osu.clone());
        std::thread::spawn(move || send.send(decode(&osu)));
        self.job = Some(receive);
    }

    /// The picture itself, to keep it when this lets go of it.
    pub(crate) fn texture(&self) -> Option<TextureHandle> {
        self.texture.clone()
    }

    /// The picture as `show` last had it, without asking for another one.
    pub(crate) fn last(&self) -> Picture {
        let texture = self.texture.as_ref().map(|t| (t.id(), t.size_vec2()));
        Picture { texture, tint: self.tint, shown: if texture.is_some() { 1.0 } else { 0.0 } }
    }
}

fn decode(osu: &Path) -> Option<Decoded> {
    let path = dawsu_application::view::resolve_mapset_background_path(osu)?;
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_BYTES {
        return None;
    }
    Some(shrunk(image::load_from_memory(&std::fs::read(&path).ok()?).ok()?))
}

fn shrunk(mut picture: image::DynamicImage) -> Decoded {
    if picture.width() > MAX_WIDTH || picture.height() > MAX_HEIGHT {
        picture = picture.thumbnail(MAX_WIDTH, MAX_HEIGHT);
    }
    let rgba = picture.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Decoded { tint: super::hue::of_picture(&rgba), image: egui::ColorImage::from_rgba_unmultiplied(size, &rgba) }
}

/// The part of a picture of `size` that fills an area of `area`, as texture coordinates: nothing
/// is stretched, and what does not fit is cut from both sides, a little more from the bottom.
pub(crate) fn cover(size: Vec2, area: Vec2) -> egui::Rect {
    if size.x <= 0.0 || size.y <= 0.0 || area.x <= 0.0 || area.y <= 0.0 {
        return egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1.0, 1.0));
    }
    let scale = (area.x / size.x).max(area.y / size.y);
    let part = area / (size * scale);
    egui::Rect::from_min_size(egui::pos2((1.0 - part.x) * 0.5, (1.0 - part.y) * 0.4), part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fills_the_area_without_stretching() {
        for (size, area) in [(vec2(1920.0, 1080.0), vec2(1600.0, 172.0)), (vec2(500.0, 900.0), vec2(1024.0, 118.0)), (vec2(4000.0, 300.0), vec2(800.0, 200.0))]
        {
            let uv = cover(size, area);
            let shown = uv.size() * size;
            assert!((shown.x / shown.y - area.x / area.y).abs() < 1e-3, "{size:?} in {area:?}: {uv:?}");
            assert!(uv.min.x >= 0.0 && uv.min.y >= 0.0 && uv.max.x <= 1.0001 && uv.max.y <= 1.0001);
            assert!((uv.width() - 1.0).abs() < 1e-4 || (uv.height() - 1.0).abs() < 1e-4, "one side is whole");
        }
        assert_eq!(cover(Vec2::ZERO, vec2(10.0, 10.0)).size(), vec2(1.0, 1.0));
    }

    #[test]
    fn a_very_tall_or_wide_picture_fits_a_texture() {
        for (w, h) in [(300, 9000), (9000, 300), (1920, 1080), (20, 4000)] {
            let [width, height] = shrunk(image::DynamicImage::new_rgb8(w, h)).image.size;
            assert!(width <= MAX_WIDTH as usize && height <= MAX_HEIGHT as usize && width > 0 && height > 0, "{w}x{h} became {width}x{height}");
            assert!(w > MAX_WIDTH || h > MAX_HEIGHT || (width, height) == (w as usize, h as usize), "a picture that fits stays as it is");
        }
    }

    #[test]
    fn a_missing_picture_is_no_picture() {
        assert!(decode(Path::new("no such folder/map.osu")).is_none());
    }
}
