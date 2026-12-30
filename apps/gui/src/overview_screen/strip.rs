//! The whole song in one thin strip, shown while the Overview is zoomed in: the main difficulty's
//! hits, and a frame around the part the rows show. Drag the frame to move along the song, drag
//! its ends to show more or less, or click beside it to jump there.

use super::view::{self, View};
use crate::theme::Palette;
use eframe::egui::{self, Mesh, Rect, Sense, Stroke, pos2, vec2};

/// How near (px) the pointer must be to take one of the frame's ends.
const END_PX: f32 = 6.0;
/// The frame is never drawn narrower than this.
const MIN_W: f32 = 14.0;
/// The strip's screen-reader name.
pub(crate) const LABEL: &str = "Whole song";

/// What a drag on the strip moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drag {
    /// The frame, held this far (a share of the song) from its start.
    Frame(f64),
    /// One of its ends; the other end stays at this share of the song.
    Start(f64),
    End(f64),
}

/// What a press at `x` on a strip from `left`, `width` wide, takes hold of.
fn grab(x: f32, left: f32, width: f32, view: &View) -> Drag {
    let at = |share: f64| left + (share * f64::from(width)) as f32;
    let (start, end) = (view.scroll, view.scroll + view.span());
    let share = f64::from((x - left) / width);
    let (to_start, to_end) = ((x - at(start)).abs(), (x - at(end)).abs());
    if to_start <= END_PX && to_start <= to_end {
        Drag::Start(end)
    } else if to_end <= END_PX {
        Drag::End(start)
    } else if share > start && share < end {
        Drag::Frame(share - start)
    } else {
        Drag::Frame(view.span() / 2.0)
    }
}

/// The view after the drag moved to `share` of the song.
fn moved(drag: Drag, share: f64, view: View) -> View {
    let share = share.clamp(0.0, 1.0);
    let ends = |a: f64, b: f64| {
        let shortest = 1.0 / f64::from(view::MAX_ZOOM);
        let mut out = View::default();
        out.set_zoom((1.0 / (b - a).max(shortest)) as f32);
        out
    };
    match drag {
        Drag::Frame(hold) => View { scroll: (share - hold).clamp(0.0, 1.0 - view.span()), ..view },
        Drag::Start(end) => {
            let out = ends(share, end);
            View { scroll: (end - out.span()).max(0.0), ..out }
        }
        Drag::End(start) => {
            let out = ends(start, share);
            View { scroll: start.min(1.0 - out.span()), ..out }
        }
    }
}

/// Draws the strip in `rect` (`names_w` is the names column) and moves `view`. The song is its
/// hits, with their volume, and its length in ms. Returns whether the view moved.
pub(crate) fn show(ui: &egui::Ui, rect: Rect, names_w: f32, song: (&[(f64, u8)], f64), view: &mut View, drag: &mut Option<Drag>, p: &Palette) -> bool {
    let (hits, duration) = song;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.canvas);
    let area = Rect::from_min_max(pos2(rect.left() + names_w, rect.top() + 1.0), rect.max - vec2(0.0, 1.0));
    painter.text(pos2(rect.left() + 20.0, rect.center().y), egui::Align2::LEFT_CENTER, LABEL, egui::FontId::proportional(12.0), p.muted);
    if !(duration > 0.0 && duration.is_finite()) || area.width() <= MIN_W {
        return false;
    }
    let response = ui.interact(area, egui::Id::unique("overview-strip"), Sense::CLICK | Sense::DRAG);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, LABEL));
    let before = *view;
    let share = |x: f32| f64::from((x - area.left()) / area.width());
    if drag.is_none() && (response.is_pointer_button_down_on() || response.clicked()) {
        // A quick click can start and end within one frame.
        let press = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
        *drag = press.map(|press| grab(press.x, area.left(), area.width(), view));
    }
    if let (Some(drag), Some(at)) = (*drag, response.interact_pointer_pos()) {
        *view = moved(drag, share(at.x), *view);
    }
    if !response.is_pointer_button_down_on() {
        *drag = None;
    }
    // The hits, one bar for each 2 px: as high and as bright as the loudest there.
    let columns = (area.width() / 2.0).ceil() as usize;
    let mut loudest = vec![0u8; columns];
    for &(ms, volume) in hits {
        let i = (ms / duration * columns as f64) as usize;
        if let Some(loud) = loudest.get_mut(i) {
            *loud = (*loud).max(volume);
        }
    }
    let frame = {
        let left = area.left() + (view.scroll * f64::from(area.width())) as f32;
        let width = ((view.span() * f64::from(area.width())) as f32).max(MIN_W);
        Rect::from_min_size(pos2(left.min(area.right() - width), area.top()), vec2(width, area.height()))
    };
    let mut bars = Mesh::default();
    for (i, &volume) in loudest.iter().enumerate().filter(|(_, v)| **v > 0) {
        let x = area.left() + i as f32 * 2.0;
        let h = (area.height() - 6.0) * (0.25 + 0.75 * f32::from(volume) / 100.0);
        let inside = x >= frame.left() && x <= frame.right();
        let color = crate::timeline::overview_colour(i32::from(volume)).gamma_multiply(if inside { 1.0 } else { 0.4 });
        bars.add_colored_rect(Rect::from_min_max(pos2(x, area.bottom() - 3.0 - h), pos2(x + 1.0, area.bottom() - 3.0)), color);
    }
    painter.add(egui::Shape::mesh(bars));
    painter.rect(frame, crate::theme::RADIUS_SMALL, p.text.gamma_multiply(0.06), Stroke::new(1.5, p.text), egui::StrokeKind::Inside);
    for x in [frame.left() + 4.0, frame.right() - 4.0] {
        painter.vline(x, frame.center().y - 4.0..=frame.center().y + 4.0, Stroke::new(1.5, p.text));
    }
    let pointer = response.hover_pos().map(|at| grab(at.x, area.left(), area.width(), view));
    match drag.or(pointer) {
        Some(Drag::Start(_) | Drag::End(_)) => ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal),
        Some(Drag::Frame(_)) if drag.is_some() => ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing),
        Some(Drag::Frame(_)) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
        None => {}
    }
    response.on_hover_text("Drag to move along the song, drag an end to zoom");
    *view != before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(zoom: f32, scroll: f64) -> View {
        View { zoom, scroll }
    }

    #[test]
    fn a_press_takes_an_end_the_frame_or_jumps() {
        // 4x from a quarter of the song: 250 px to 500 px on a 1000 px strip.
        let v = view(4.0, 0.25);
        assert_eq!(grab(252.0, 0.0, 1000.0, &v), Drag::Start(0.5));
        assert_eq!(grab(498.0, 0.0, 1000.0, &v), Drag::End(0.25));
        let inside = grab(300.0, 0.0, 1000.0, &v);
        assert!(matches!(inside, Drag::Frame(hold) if (hold - 0.05).abs() < 1e-6), "{inside:?}");
        assert_eq!(grab(900.0, 0.0, 1000.0, &v), Drag::Frame(0.125), "beside the frame: it jumps, held in the middle");
    }

    #[test]
    fn dragging_moves_or_resizes_within_the_song() {
        let v = view(4.0, 0.25);
        let near = |a: View, zoom: f32, scroll: f64| assert!((a.zoom - zoom).abs() < 1e-3 && (a.scroll - scroll).abs() < 1e-6, "{a:?}");
        near(moved(Drag::Frame(0.1), 0.6, v), 4.0, 0.5);
        near(moved(Drag::Frame(0.1), 2.0, v), 4.0, 0.75);
        near(moved(Drag::Start(0.5), 0.0, v), 2.0, 0.0);
        near(moved(Drag::End(0.25), 1.0, v), 1.0 / 0.75, 0.25);
        // An end dragged past the other one stops at 8x.
        near(moved(Drag::Start(0.5), 0.9, v), 8.0, 0.375);
        near(moved(Drag::End(0.25), 0.1, v), 8.0, 0.25);
    }
}
