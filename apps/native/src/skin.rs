//! The map preview's skin (MAP.md W5-1, Tauri `lib/previewSkin.js` and the skin half of
//! `PreviewCanvas.svelte`): Argon (dawsu's own look, here the preview's plain shapes), osu!lazer's
//! Classic, or an osu! skin folder; its hit circle tinted by the combo colour, its overlay, its
//! number sprites and its approach circle. The pick is kept in the data folder, where Tauri keeps
//! it in localStorage (`dawsu.previewSkin`).

use dawsu_application::skin_textures::{RawSkinTextures, SkinEntry};
use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle};
use std::sync::mpsc;

fn pick_file() -> std::path::PathBuf {
    dawsu_application::data_folder().join("preview-skin.txt")
}

/// `readPreviewSkin`: the kept pick, Argon when there is none.
pub fn read_pick() -> String {
    pick_of(std::fs::read_to_string(pick_file()).ok())
}

/// The pick a kept text stands for: Argon when there is none or it is empty.
fn pick_of(text: Option<String>) -> String {
    text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "argon".into())
}

/// `writePreviewSkin`: a failed write only loses the pick on the next start.
fn write_pick(id: &str) {
    let _ = dawsu_foundation::safe_write::write_new(&pick_file(), id.as_bytes());
}

/// A sprite and its size in pixels.
struct Sprite {
    texture: TextureHandle,
    size: egui::Vec2,
}

/// The decoded sprites and the skin.ini hints the preview draws with: images on the worker
/// that read the skin, textures once the UI thread has uploaded them.
struct Textures<S = Sprite> {
    hitcircle: Option<S>,
    overlay: Option<S>,
    slider_end_circle: Option<S>,
    slider_end_overlay: Option<S>,
    approach: Option<S>,
    reverse_arrow: Option<S>,
    digits: Vec<Option<S>>,
    digit_hd: bool,
    overlap: f32,
    overlay_above_number: bool,
    combo_colours: Vec<String>,
    slider_border: Option<Color32>,
    slider_track: Option<Color32>,
}

/// What the skin worker answers: the decoded images, none for Argon, or why it failed.
type Loaded = Result<Option<Textures<egui::ColorImage>>, String>;

/// A PNG decoded to an image (on the worker, never in the frame).
fn image(png: Option<&[u8]>) -> Option<egui::ColorImage> {
    let icon = eframe::icon_data::from_png_bytes(png?).ok()?;
    Some(egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba))
}

fn sprite(ctx: &egui::Context, name: &str, image: Option<egui::ColorImage>) -> Option<Sprite> {
    let image = image?;
    let size = egui::vec2(image.size[0] as f32, image.size[1] as f32);
    Some(Sprite { texture: ctx.load_texture(name, image, egui::TextureOptions::LINEAR), size })
}

fn decode(raw: &RawSkinTextures) -> Textures<egui::ColorImage> {
    Textures {
        hitcircle: image(raw.hitcircle.as_deref()),
        overlay: image(raw.overlay.as_deref()),
        slider_end_circle: image(raw.slider_end_circle.as_deref()),
        slider_end_overlay: image(raw.slider_end_overlay.as_deref()),
        approach: image(raw.approach_circle.as_deref()),
        reverse_arrow: image(raw.reverse_arrow.as_deref()),
        digits: raw.digits.iter().map(|d| image(d.as_deref())).collect(),
        digit_hd: raw.digit_hd,
        overlap: raw.overlap as f32,
        overlay_above_number: raw.overlay_above_number,
        combo_colours: raw.combo_colours.clone(),
        slider_border: raw.slider_border.as_deref().and_then(|hex| Color32::from_hex(hex).ok()),
        slider_track: raw.slider_track.as_deref().and_then(|hex| Color32::from_hex(hex).ok()),
    }
}

/// Uploads the worker's images as textures (the only skin step left on the UI thread).
fn upload(ctx: &egui::Context, images: Textures<egui::ColorImage>) -> Textures {
    Textures {
        hitcircle: sprite(ctx, "skin-hitcircle", images.hitcircle),
        overlay: sprite(ctx, "skin-overlay", images.overlay),
        slider_end_circle: sprite(ctx, "skin-slider-end", images.slider_end_circle),
        slider_end_overlay: sprite(ctx, "skin-slider-end-overlay", images.slider_end_overlay),
        approach: sprite(ctx, "skin-approach", images.approach),
        reverse_arrow: sprite(ctx, "skin-reverse-arrow", images.reverse_arrow),
        digits: images.digits.into_iter().enumerate().map(|(i, d)| sprite(ctx, &format!("skin-digit-{i}"), d)).collect(),
        digit_hd: images.digit_hd,
        overlap: images.overlap,
        overlay_above_number: images.overlay_above_number,
        combo_colours: images.combo_colours,
        slider_border: images.slider_border,
        slider_track: images.slider_track,
    }
}

/// The picked skin and its sprites (none for Argon, or a skin that failed to load).
#[derive(Default)]
pub struct Skin {
    id: Option<String>,
    /// The pick the sprites below were loaded for.
    loaded_for: Option<String>,
    textures: Option<Textures>,
    entries: Option<Vec<SkinEntry>>,
    error: String,
    /// The skin being read and decoded on a worker, for `loaded_for` ('Loading skin…').
    loading: Option<mpsc::Receiver<Loaded>>,
    /// The skin folder scan running on a worker.
    listing: Option<mpsc::Receiver<Vec<SkinEntry>>>,
}

/// A worker's answer, once there is one (a worker that died answers `Err`).
fn answer<T>(rx: &Option<mpsc::Receiver<T>>) -> Option<Result<T, mpsc::TryRecvError>> {
    rx.as_ref().map(|rx| rx.try_recv()).filter(|r| !matches!(r, Err(mpsc::TryRecvError::Empty)))
}

fn tint(colour: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

impl Skin {
    #[cfg(test)]
    pub(crate) fn argon_for_tests() -> Self {
        Self { id: Some("argon".into()), ..Self::default() }
    }

    /// The Skin picker: the built-in skins and the osu! skin folders found, or one browsed for.
    /// Returns the newly selected skin ID when the user changes it.
    pub fn picker(&mut self, ui: &mut egui::Ui, app: &dawsu_application::Application) -> Option<String> {
        let id = self.id.clone().unwrap_or_else(read_pick);
        let songs = app.preferences().songs_folder.clone();
        if let Some(listed) = answer(&self.listing) {
            self.listing = None;
            self.entries = Some(listed.unwrap_or_default());
        }
        if self.entries.is_none() && self.listing.is_none() {
            let ((tx, rx), ctx) = (mpsc::channel(), ui.ctx().clone());
            std::thread::spawn(move || {
                let _ = tx.send(dawsu_application::skin_textures::list_available_skin_entries((!songs.as_os_str().is_empty()).then_some(songs.as_path())));
                ctx.request_repaint();
            });
            self.listing = Some(rx);
        }
        let entries = self.entries.as_deref().unwrap_or_default();
        let name = entries.iter().find(|e| e.id == id).map_or_else(
            // Until the list is in, a built-in pick is not yet a "Custom skin".
            || match id.strip_prefix("dir:").and_then(|d| std::path::Path::new(d).file_name()) {
                Some(folder) => folder.to_string_lossy().into_owned(),
                None if self.listing.is_some() => "Finding skins…".into(),
                None => "Custom skin".into(),
            },
            |e| e.name.clone(),
        );
        let mut picked = None;
        // Tauri's skin row: 'Skin' with Browse… at the right, then the list across the panel.
        let p = crate::theme::palette();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Skin").size(12.0).color(p.secondary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Browse…").on_hover_text("Pick any osu! skin folder").clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                {
                    picked = Some(format!("dir:{}", folder.display()));
                }
            });
        });
        // A width from the panel, the long name cut; the list never widens the panel.
        egui::ComboBox::from_id_salt("preview-skin").selected_text(name).width(ui.available_width() - 8.0).truncate().show_ui(ui, |ui| {
            let query = if entries.len() > 6 { crate::list_filter::chip(ui, "preview-skin-filter", "Type to filter skins…") } else { String::new() };
            let matches = crate::list_filter::filter_indices(entries, &query, |e| e.name.clone());
            if matches.is_empty() {
                crate::list_filter::empty_notice(ui, &query);
            }
            for idx in matches {
                let entry = &entries[idx];
                if ui.selectable_label(entry.id == id, &entry.name).clicked() {
                    picked = Some(entry.id.clone());
                }
            }
        });
        let changed = picked.clone();
        if let Some(next) = picked {
            write_pick(&next);
            self.id = Some(next);
        }
        // Starts (or picks up) the load here too, so the line below shows with no hit object drawn.
        self.ready(ui.ctx());
        if self.loading.is_some() {
            ui.label(egui::RichText::new("Loading skin…").small().color(p.secondary));
        }
        if !self.error.is_empty() {
            ui.label(egui::RichText::new(&self.error).small().color(crate::theme::palette().warning));
        }
        changed
    }

    /// The picked skin's sprites: read and decoded on a worker once per pick, none until then.
    /// The worker's answer is taken before a new pick starts one, so a pick never loads in the
    /// frame that made it, and a new pick drops the answer for the old one.
    fn ready(&mut self, ctx: &egui::Context) -> Option<&Textures> {
        if let Some(loaded) = answer(&self.loading) {
            self.loading = None;
            match loaded {
                Ok(Ok(images)) => self.textures = images.map(|images| upload(ctx, images)),
                Ok(Err(error)) => self.error = error,
                Err(_) => self.error = "The skin could not be loaded. Pick another skin, or use Browse… to choose its folder.".into(),
            }
        }
        let id = read_pick_cached(&mut self.id);
        if self.loaded_for.as_deref() != Some(id.as_str()) {
            self.loaded_for = Some(id.clone());
            self.textures = None;
            self.error.clear();
            self.loading = None;
            if matches!(id.as_str(), "argon" | "") {
                // Argon has no sprites to read: nothing to load, and no 'Loading skin…' line.
                return None;
            }
            let (tx, rx) = mpsc::channel::<Loaded>();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(dawsu_application::skin_textures::load_skin_by_id_raw(&id).map(|raw| raw.as_ref().map(decode)));
                ctx.request_repaint();
            });
            self.loading = Some(rx);
        }
        self.textures.as_ref()
    }

    /// The skin's combo colour for an object, when the skin has its own (`skinComboColour`).
    pub fn combo_colour(&mut self, ctx: &egui::Context, colour: usize) -> Option<String> {
        let colours = &self.ready(ctx)?.combo_colours;
        (!colours.is_empty()).then(|| colours[colour % colours.len()].clone())
    }

    /// A circle or a slider head drawn from the skin, or false when the skin has no sprites (Argon).
    pub fn piece(&mut self, painter: &egui::Painter, centre: Pos2, radius: f32, colour: Color32, alpha: f32, combo: u32) -> bool {
        let Some(textures) = self.ready(painter.ctx()) else { return false };
        if textures.hitcircle.is_none() && textures.overlay.is_none() {
            return false;
        }
        let square = Rect::from_center_size(centre, egui::vec2(radius * 2.0, radius * 2.0));
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        if let Some(base) = &textures.hitcircle {
            painter.image(base.texture.id(), square, uv, tint(colour, alpha));
        }
        let overlay = |painter: &egui::Painter| {
            if let Some(over) = &textures.overlay {
                painter.image(over.texture.id(), square, uv, tint(Color32::WHITE, alpha));
            }
        };
        if !textures.overlay_above_number {
            overlay(painter);
        }
        // The number: @2x sprites at half size, in osu!'s 128-unit circle, centred (`drawSkinDigits`).
        let unit = radius / 64.0;
        let digits: Vec<&Sprite> = combo.to_string().chars().filter_map(|c| textures.digits.get(c.to_digit(10)? as usize)?.as_ref()).collect();
        if combo > 0 && digits.len() == combo.to_string().len() {
            let scale = if textures.digit_hd { 0.5 } else { 1.0 };
            let total: f32 = digits.iter().map(|d| d.size.x * scale).sum::<f32>() - textures.overlap * (digits.len() as f32 - 1.0);
            let mut x = -total / 2.0;
            for digit in digits {
                let (w, h) = (digit.size.x * scale, digit.size.y * scale);
                let rect = Rect::from_min_size(centre + egui::vec2(x, -h / 2.0) * unit, egui::vec2(w, h) * unit);
                painter.image(digit.texture.id(), rect, uv, tint(Color32::WHITE, alpha));
                x += w - textures.overlap;
            }
        } else if combo > 0 {
            painter.text(centre, egui::Align2::CENTER_CENTER, combo.to_string(), egui::FontId::proportional(radius * 0.7), tint(Color32::WHITE, alpha));
        }
        if textures.overlay_above_number {
            overlay(painter);
        }
        true
    }

    /// The approach circle from the skin, or false without one.
    pub fn approach(&mut self, painter: &egui::Painter, centre: Pos2, radius: f32, colour: Color32, alpha: f32) -> bool {
        let Some(sprite) = self.ready(painter.ctx()).and_then(|t| t.approach.as_ref()) else { return false };
        let rect = Rect::from_center_size(centre, egui::vec2(radius * 2.0, radius * 2.0));
        painter.image(sprite.texture.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), tint(colour, alpha));
        true
    }

    /// The skin's `SliderBorder` colour, when set in `skin.ini`.
    pub fn slider_border(&mut self, ctx: &egui::Context) -> Option<Color32> {
        self.ready(ctx)?.slider_border
    }

    /// The skin's `SliderTrackOverride` colour, when set in `skin.ini`.
    pub fn slider_track(&mut self, ctx: &egui::Context) -> Option<Color32> {
        self.ready(ctx)?.slider_track
    }

    /// Draws the skin's `sliderendcircle` + `sliderendcircleoverlay` at the slider tail, or false if absent.
    pub fn slider_end(&mut self, painter: &egui::Painter, centre: Pos2, radius: f32, colour: Color32, alpha: f32) -> bool {
        let Some(textures) = self.ready(painter.ctx()) else { return false };
        if textures.slider_end_circle.is_none() && textures.slider_end_overlay.is_none() {
            return false;
        }
        let square = Rect::from_center_size(centre, egui::vec2(radius * 2.0, radius * 2.0));
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        if let Some(base) = &textures.slider_end_circle {
            painter.image(base.texture.id(), square, uv, tint(colour, alpha));
        }
        if let Some(over) = &textures.slider_end_overlay {
            painter.image(over.texture.id(), square, uv, tint(Color32::WHITE, alpha));
        }
        true
    }

    /// Draws the skin's `reversearrow` rotated to `angle` (radians), or false if absent.
    pub fn reverse_arrow(&mut self, painter: &egui::Painter, tip: Pos2, radius: f32, angle: f32, alpha: f32) -> bool {
        let Some(sprite) = self.ready(painter.ctx()).and_then(|t| t.reverse_arrow.as_ref()) else { return false };
        let side = radius * 1.45;
        let max_dim = sprite.size.x.max(sprite.size.y).max(1.0);
        let size = sprite.size * (side / max_dim);
        let mesh = crate::preview::slider_render::rotated_sprite_mesh(sprite.texture.id(), tip, size, angle, tint(Color32::WHITE, alpha));
        painter.add(egui::Shape::mesh(mesh));
        true
    }
}

/// The pick, read from the data folder once until it changes.
fn read_pick_cached(id: &mut Option<String>) -> String {
    id.get_or_insert_with(read_pick).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's preview-skin test: one saved pick, Argon when nothing is saved.
    #[test]
    fn the_pick_is_argon_unless_one_is_kept() {
        assert_eq!(pick_of(None), "argon");
        assert_eq!(pick_of(Some("  ".into())), "argon");
        assert_eq!(pick_of(Some("classic\n".into())), "classic");
        assert_eq!(pick_of(Some("dir:C:/Skins/Mine".into())), "dir:C:/Skins/Mine");
    }

    /// A scratch osu! skin folder: a red combo colour and a 2x2 hit circle.
    fn scratch_skin(scratch: &dawsu_test_support::Scratch) -> String {
        let dir = scratch.path("skin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("skin.ini"), "[General]\nName: Test\n\n[Colours]\nCombo1: 255,0,0\n").unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 255, 255, 255])).save(dir.join("hitcircle.png")).unwrap();
        format!("dir:{}", dir.display())
    }

    fn texts(output: &egui::FullOutput) -> Vec<String> {
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect()
    }

    /// While the skin folders are still being listed, a built-in pick is not shown as
    /// "Custom skin", and Argon (nothing to read) shows no loading line.
    #[test]
    fn the_skin_row_waits_for_the_list_without_calling_argon_custom() {
        let scratch = dawsu_test_support::Scratch::new("native-skin-listing");
        let app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
        let ctx = egui::Context::default();
        let mut skin = Skin { id: Some("argon".into()), ..Skin::default() };
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = skin.picker(ui, &app);
        });
        output.textures_delta.clear();
        let shown = texts(&output);
        assert!(shown.iter().any(|t| t == "Finding skins…"), "{shown:?}");
        assert!(!shown.iter().any(|t| t == "Custom skin" || t == "Loading skin…"), "{shown:?}");
    }

    /// R-UX-UITHREAD-2 (M4): choosing a skin never reads or decodes it in the frame. The frame
    /// shows 'Loading skin…'; a worker loads it and a later frame uses its sprites.
    #[test]
    fn a_picked_skin_loads_on_a_worker_and_says_loading() {
        let scratch = dawsu_test_support::Scratch::new("native-skin-worker");
        let id = scratch_skin(&scratch);
        let app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
        let ctx = egui::Context::default();
        let mut skin = Skin { id: Some(id), ..Skin::default() };
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = skin.picker(ui, &app);
        });
        output.textures_delta.clear();
        assert!(texts(&output).iter().any(|t| t == "Loading skin…"), "no loading line: {:?}", texts(&output));
        assert!(skin.textures.is_none(), "the skin must not load in the frame that picked it");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while skin.ready(&ctx).is_none() {
            assert!(std::time::Instant::now() < deadline, "the worker never delivered the skin (error: {:?})", skin.error);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let textures = skin.ready(&ctx).unwrap();
        assert_eq!(textures.hitcircle.as_ref().map(|s| s.size), Some(egui::vec2(2.0, 2.0)));
        assert_eq!(skin.combo_colour(&ctx, 0).as_deref(), Some("#ff0000"));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = skin.picker(ui, &app);
        });
        output.textures_delta.clear();
        assert!(!texts(&output).iter().any(|t| t == "Loading skin…"));
    }
}
