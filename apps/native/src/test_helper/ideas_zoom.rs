//! An idea's picture shown bigger (handoff item 8: the 160 px thumbnail is too small to judge
//! a mockup). Clicking a thumbnail asks the worker for the picture scaled to fit [`ZOOM_FIT`]; it
//! shows centred over the app on `Order::Debug`, at most 85 % of the window, over a dimmed
//! backdrop that takes every click outside it, so the closing click never reaches the editor.
//! "Close picture", Esc or a click outside put it away. Leaving the tab, closing the panel or a recording put it
//! away too, so it is never in a recorded picture.
//!
//! Drawing only: the worker decodes the file (`IdeaCmd::Picture`). One texture at most, dropped
//! on close.

use super::floral;
use crate::theme::Palette;
use eframe::egui::{self, Align2, ColorImage, Order, RichText, TextureHandle, vec2};
use std::sync::Arc;

pub(crate) const ZOOM_PREFIX: &str = "Show bigger: ";
pub(crate) const ZOOM_CLOSE_LABEL: &str = "Close picture";
/// The largest picture the worker decodes for the bigger view.
pub(crate) const ZOOM_FIT: [u32; 2] = [1600, 1000];
/// Share of the window the picture may cover.
const SCREEN_SHARE: f32 = 0.85;
/// A small box picture is drawn at most this much larger than its pixels.
const MAX_UPSCALE: f32 = 2.0;

pub(crate) fn area_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-idea-zoom")
}

/// The dimmed layer under the picture, over the whole window. It takes the clicks outside the
/// picture, so they never reach the editor.
pub(crate) fn backdrop_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-idea-zoom-backdrop")
}

/// The picture shown bigger, if any.
#[derive(Default)]
pub(crate) struct Zoom {
    open: Option<Open>,
}

struct Open {
    /// The idea id: a late picture for another idea is dropped.
    key: String,
    title: String,
    picture: Picture,
    /// The pass of the opening click: that click is not "a click outside".
    fresh: bool,
}

enum Picture {
    Waiting,
    Decoded(Arc<ColorImage>),
    Texture(TextureHandle),
    Failed,
}

impl Zoom {
    /// Opens the view for idea `key`; the caller asks the worker for its picture.
    pub(crate) fn open(&mut self, key: String, title: String) {
        self.open = Some(Open { key, title, picture: Picture::Waiting, fresh: true });
    }

    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(crate) fn close(&mut self) {
        self.open = None;
    }

    /// The worker's picture for `key` (`None`: it could not be read).
    pub(crate) fn arrived(&mut self, key: &str, image: Option<Arc<ColorImage>>) {
        if let Some(open) = self.open.as_mut().filter(|o| o.key == key) {
            open.picture = image.map_or(Picture::Failed, Picture::Decoded);
        }
    }

    #[cfg(test)]
    pub(crate) fn has_picture(&self) -> bool {
        self.open.as_ref().is_some_and(|o| matches!(o.picture, Picture::Decoded(_) | Picture::Texture(_)))
    }

    /// Draws the view over everything; closes it on "Close picture", Esc or a click outside.
    pub(crate) fn show(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some(open) = self.open.as_mut() else { return };
        if let Picture::Decoded(image) = &open.picture {
            let image = (**image).clone();
            open.picture = Picture::Texture(ctx.load_texture("dawsu-test-helper-idea-zoom", image, egui::TextureOptions::LINEAR));
        }
        let screen = ctx.content_rect();
        let room = screen.size() * SCREEN_SHARE;
        let mut close = false;
        let backdrop = egui::Area::new(backdrop_id()).order(Order::Debug).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter().rect_filled(rect, 0.0, egui::Color32::from_black_alpha(96));
            response
        });
        let shown = egui::Area::new(area_id()).order(Order::Debug).pivot(Align2::CENTER_CENTER).fixed_pos(screen.center()).show(ctx, |ui| {
            floral::paper(ui).show(ui, |ui| {
                ui.set_max_width(room.x);
                ui.horizontal(|ui| {
                    close = ui.button(ZOOM_CLOSE_LABEL).clicked();
                    ui.add(egui::Label::new(RichText::new(&open.title).strong()).truncate());
                });
                match &open.picture {
                    Picture::Waiting => {
                        ui.label(RichText::new("Loading the picture...").color(palette.muted));
                        ctx.request_repaint();
                    }
                    Picture::Failed => {
                        ui.label(RichText::new("The picture could not be read.").color(palette.warning));
                    }
                    Picture::Texture(texture) => {
                        // Leave room for the title row inside the window share.
                        let fit = room - vec2(0.0, 40.0);
                        let size = texture.size_vec2();
                        let scale = (fit.x / size.x).min(fit.y / size.y).min(MAX_UPSCALE);
                        ui.image((texture.id(), size * scale));
                    }
                    Picture::Decoded(_) => {}
                }
            });
        });
        // A click on the backdrop lifts it; the picture always stays above it.
        ctx.move_to_top(shown.response.layer_id);
        let outside = !open.fresh && backdrop.inner.clicked();
        open.fresh = false;
        if close || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = None;
        }
    }
}
