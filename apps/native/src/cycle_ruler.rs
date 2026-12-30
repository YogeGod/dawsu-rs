//! The ruler (P2-03, FEAT-01): its ticks and bar numbers, and the cycle strip across its top.
//!
//! The strip shows the L and R locators as flags and the range between them: in the scheme's
//! `cycle` colour while it loops (L before R), `reverse` while it skips (R before L), and only
//! outlined while cycle is off. On the strip, a drag sets the range (right-to-left gives a skip
//! range), a drag from a flag moves that locator, a click inside the range turns cycle on or off,
//! and a click outside it moves the playhead. Everything commits on release, as one action; the
//! locator maths is `dawsu_application::presentation::RulerGesture`.

use crate::theme::Palette;
use crate::timeline::{Action, View};
use dawsu_application::Application;
use dawsu_application::presentation::RulerGesture;
use eframe::egui::{self, Align2, Color32, Painter, Pos2, Rect, Shape, Stroke};

pub(crate) mod kiai;

/// Height of the cycle strip at the ruler's top; the rest of the ruler is the playhead band.
pub const CYCLE_BAND_H: f32 = 12.0;
/// How near a flag (in px) a press must land to grab it rather than draw a new range.
const FLAG_GRAB_PX: f32 = 6.0;
/// Pointer travel (in px) below which a press and release count as a click.
const CLICK_SLOP_PX: f32 = 4.0;

/// A press on the cycle strip, held until release.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CycleDrag {
    /// `Left` or `Right` for a flag, otherwise `Draw`.
    kind: RulerGesture,
    press_x: f32,
    /// The raw time under the press.
    press_ms: f64,
    /// The press landed inside the range or on a flag (a click there toggles cycle).
    inside: bool,
    moved: bool,
}

/// The ruler's ticks and bar numbers under the cycle strip (moved from `timeline.rs`).
pub fn paint_ruler(painter: &Painter, ruler_band: Rect, spec: &crate::grid::Spec, view: &View, kiai: &[(f64, f64)], p: &Palette, stable: bool) {
    if !ruler_band.is_positive() {
        return;
    }
    let ruler_painter = painter.with_clip_rect(ruler_band);
    let time_left = ruler_band.left();
    let bottom = ruler_band.bottom();
    let scale = painter.pixels_per_point();
    let marks = crate::grid::marks(spec, view.start_ms, view.ms_of(ruler_band.width()), view.ms_per_px.recip(), true);
    let labels = kiai::paint_ruler(&ruler_painter, ruler_band, view, kiai, &marks, p);
    for mark in marks {
        let x = crate::grid::line_center(time_left + mark.x, scale);
        let (colour, from) = match mark.kind {
            crate::grid::Kind::Sub(d) => (p.muted.gamma_multiply(0.62), bottom - crate::grid::snap_tick_height(d)),
            crate::grid::Kind::Beat => (p.ruler_bar, bottom - 12.0),
            crate::grid::Kind::LongSnap => {
                // At a distant zoom an off-bar step can sit directly below a bar number.
                ruler_painter.vline(x, (bottom - 10.)..=bottom, Stroke::new(1. + 2. / scale, p.ruler_bar));
                continue;
            }
            // A dense ruler can have an unnumbered bar directly under a Kiai name.
            crate::grid::Kind::Bar if mark.label.is_none() && labels.iter().any(|span| span.contains(x)) => (p.ruler_bar, bottom - 13.),
            // Bar lines start under the cycle strip so the range reads cleanly above them.
            crate::grid::Kind::Bar | crate::grid::Kind::EditorBar => (p.ruler_bar, ruler_band.top() + CYCLE_BAND_H),
        };
        if stable {
            let d = if let crate::grid::Kind::Sub(d) = mark.kind { d } else { 1 };
            crate::grid::paint_stable_tick(&ruler_painter, x, from, bottom, d);
        } else {
            ruler_painter.vline(x, from..=bottom, Stroke::new(1.0, colour));
        }
        if let Some(number) = mark.label {
            ruler_painter.text(
                Pos2::new(time_left + mark.x + 5.0, ruler_band.top() + 13.0),
                Align2::LEFT_TOP,
                number.to_string(),
                crate::theme::semibold(13.0),
                p.ruler_bar,
            );
        }
    }
}

/// The locators to draw: the committed ones, or the drag's preview while one is held.
pub(crate) fn shown_locators(app: &Application, view: &View, pointer_x: Option<f32>, bypass: bool) -> (f64, f64, bool) {
    let (left, right, on) = (app.locator_left(), app.locator_right(), app.cycle_enabled());
    let (Some(drag), Some(x)) = (view.cycle_drag, pointer_x) else {
        return (left, right, on);
    };
    if !drag.moved {
        return (left, right, on);
    }
    let at = app.snap_playhead_ms(view.ms_of(x), bypass);
    // Show what the release will commit (`RulerGesture::apply`): in a loop a flag stops at the
    // other one, and a range under the minimum is dropped, so the committed locators stay.
    let looping = left <= right;
    let preview = match drag.kind {
        RulerGesture::Left => (if looping { at.min(right) } else { at }, right, on),
        RulerGesture::Right => (left, if looping { at.max(left) } else { at }, on),
        _ => (app.snap_playhead_ms(drag.press_ms, bypass), at, true),
    };
    if (preview.0 - preview.1).abs() < dawsu_application::presentation::MIN_CYCLE_MS {
        return (left, right, on);
    }
    preview
}

/// While cycle is on (including a live drag preview), paints the faint cycle/reverse tint over `area`.
pub fn paint_cycle_tint(ui: &egui::Ui, painter: &Painter, area: Rect, app: &Application, view: &View, time_left: f32, p: &Palette) {
    let (pointer_x, bypass) = ui.input(|i| (i.pointer.interact_pos().map(|pos| pos.x - time_left), i.modifiers.ctrl || i.modifiers.command));
    let (left, right, on) = shown_locators(app, view, pointer_x, bypass);
    if on {
        let (xa, xb) = (time_left + view.x_of(left.min(right)), time_left + view.x_of(left.max(right)));
        paint_cycle_tint_range(painter, area, xa, xb, left <= right, p);
    }
}

fn paint_cycle_tint_range(painter: &Painter, area: Rect, xa: f32, xb: f32, forward: bool, p: &Palette) {
    if !area.is_positive() {
        return;
    }
    let vis_a = xa.clamp(area.left() - 2.0, area.right() + 2.0);
    let vis_b = xb.clamp(area.left() - 2.0, area.right() + 2.0);
    if vis_b <= area.left() || vis_a >= area.right() {
        return;
    }
    let tint = if forward { p.cycle_tint } else { p.reverse.gamma_multiply(f32::from(p.cycle_tint.a()) / 255.0) };
    painter.with_clip_rect(area).rect_filled(Rect::from_x_y_ranges(vis_a..=vis_b, area.y_range()), 0.0, tint);
}

pub(crate) fn paint_song_locators(ui: &egui::Ui, painter: &Painter, area: Rect, app: &Application, view: &View, time_left: f32, p: &Palette) {
    if !area.is_positive() {
        return;
    }
    let (pointer, bypass) = ui.input(|i| (i.pointer.interact_pos().map(|pos| pos.x - time_left), i.modifiers.ctrl || i.modifiers.command));
    let (left, right, on) = shown_locators(app, view, pointer, bypass);
    if !on {
        return;
    }
    let ink = if left <= right { loop_ink(p) } else { p.reverse };
    let painter = painter.with_clip_rect(area);
    for ms in [left, right] {
        let x = locator_column(time_left + view.x_of(ms)) + 0.5;
        if x >= time_left && x <= area.right() {
            painter.vline(x, area.y_range(), Stroke::new(1.3, ink));
        }
    }
}
pub(crate) fn loop_ink(p: &Palette) -> Color32 {
    if p.cycle == crate::theme::DARK.cycle { Color32::from_rgb(244, 196, 87) } else { p.cycle }
}

/// The cycle strip and, while cycle is on, a faint band over `lanes`.
#[expect(clippy::too_many_arguments, reason = "plain paint inputs from the timeline frame")]
pub fn paint_cycle_band(ui: &egui::Ui, painter: &Painter, ruler_band: Rect, lanes: Rect, app: &Application, view: &View, time_left: f32, p: &Palette) {
    if !ruler_band.is_positive() {
        return;
    }
    let (pointer_x, bypass) = ui.input(|i| (i.pointer.interact_pos().map(|pos| pos.x - time_left), i.modifiers.ctrl || i.modifiers.command));
    let (left, right, on) = shown_locators(app, view, pointer_x, bypass);
    let strip = Rect::from_min_max(ruler_band.min, Pos2::new(ruler_band.right(), ruler_band.top() + CYCLE_BAND_H));
    let x = |ms: f64| locator_column(time_left + view.x_of(ms));
    let (xa, xb) = (x(left.min(right)), x(left.max(right)));
    let vis_a = xa.clamp(strip.left().floor() - 2.0, strip.right().ceil() + 2.0);
    let vis_b = (xb + 1.0).clamp(strip.left().floor() - 2.0, strip.right().ceil() + 2.0);
    let span = Rect::from_x_y_ranges(vis_a..=vis_b, strip.y_range());
    let strip_painter = painter.with_clip_rect(strip);
    let colour = if !on {
        p.locator
    } else if left <= right {
        loop_ink(p)
    } else {
        p.reverse
    };
    if vis_b > strip.left() && vis_a < strip.right() {
        if on {
            // Only the ink is thinner. The full twelve points still accept a drag.
            strip_painter.rect_filled(span.with_max_y(span.top() + 6.), crate::theme::RADIUS_MARK, colour);
            paint_cycle_tint_range(painter, lanes, xa, xb, left <= right, p);
        } else {
            strip_painter.rect_stroke(span, 0.0, Stroke::new(1.0, colour), egui::StrokeKind::Inside);
        }
    }
    // Flags: L points right into the range, R points left, in the locator colour.
    for (ms, dir) in [(left, 1.0), (right, -1.0)] {
        let fx = x(ms) + 0.5;
        if fx < strip.left() - 8.0 || fx > strip.right() + 8.0 {
            continue;
        }
        if on {
            let y = strip.top() + 1.;
            strip_painter.add(Shape::convex_polygon(vec![Pos2::new(fx - 4., y), Pos2::new(fx + 4., y), Pos2::new(fx, y + 9.)], colour, Stroke::NONE));
            painter.with_clip_rect(ruler_band).vline(fx, y + 5.0..=ruler_band.bottom(), Stroke::new(1.3, colour));
            continue;
        }
        strip_painter.vline(fx, strip.y_range(), Stroke::new(1.5, p.locator));
        let tip = Pos2::new(fx + dir * 6.0, strip.top() + 3.5);
        strip_painter.add(Shape::convex_polygon(vec![Pos2::new(fx, strip.top()), tip, Pos2::new(fx, strip.top() + 7.0)], p.locator, Stroke::NONE));
    }
}

/// The pixel column a locator sits on. The range edges and the flags share it, so while the view
/// scrolls by fractions of a pixel during playback they move together instead of flickering apart.
fn locator_column(x: f32) -> f32 {
    x.floor()
}

fn pointer_on_background(ctx: &egui::Context, pos: Pos2) -> bool {
    ctx.layer_id_at(pos).is_none_or(|l| l.order == egui::Order::Background)
}

/// Presses, drags and releases on the cycle strip. Holds `view.ruler_scrubbing` while a press is
/// held so the overview, lanes and roll leave the pointer alone, and sends one action on release.
#[expect(clippy::too_many_arguments, reason = "pure hit-test over timeline band bounds")]
pub fn update_cycle_band(
    ui: &egui::Ui,
    app: &Application,
    view: &mut View,
    hovered: bool,
    blocked: bool,
    band: Rect,
    kiai: &[(f64, f64)],
    actions: &mut Vec<Action>,
) {
    let (time_left, main_right, top) = (band.left(), band.right(), band.top());
    let (pos, pressed, released, down, bypass) = ui.input(|i| {
        let ctrl_press = i.events.iter().any(|e| matches!(e, egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed: true, modifiers, .. } if modifiers.ctrl || modifiers.command));
        (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.primary_down(), i.modifiers.ctrl || i.modifiers.command || ctrl_press)
    });
    let id = ui.make_persistent_id(("ruler-menu", app.document_generation()));
    if hovered
        && !blocked
        && view.cycle_drag.is_none()
        && !view.ruler_scrubbing
        && ui.input(|i| i.pointer.secondary_clicked())
        && let Some(p) = pos
        && band.contains(p)
        && pointer_on_background(ui.ctx(), p)
    {
        ui.data_mut(|d| d.insert_temp(id, (p, view.ms_of(p.x - time_left), bypass)));
        egui::Popup::open_id(ui.ctx(), id);
    }
    if egui::Popup::is_id_open(ui.ctx(), id)
        && let Some((point, time, bypass)) = ui.data(|d| d.get_temp::<(Pos2, f64, bool)>(id))
    {
        egui::Popup::new(id, ui.ctx().clone(), point, ui.layer_id()).kind(egui::PopupKind::Menu).open_memory(None).show(|ui| {
            crate::theme::menu(ui);
            if let Some((_, from, to)) = kiai::at(kiai, time)
                && to - from >= dawsu_application::presentation::MIN_CYCLE_MS
                && crate::controls::add_enabled(ui, !app.is_busy(), egui::Button::new("Loop this Kiai")).clicked()
            {
                actions.push(Action::Ruler { gesture: RulerGesture::Draw, from, to, bypass: true });
                ui.close();
            }
            let toggle = if app.cycle_enabled() { "Disable loop" } else { "Enable loop" };
            for (label, gesture) in [
                ("Set left locator", RulerGesture::Left),
                ("Set right locator", RulerGesture::Right),
                (toggle, RulerGesture::Toggle),
                ("Seek here", RulerGesture::Seek),
            ] {
                if ui.button(label).clicked() {
                    if gesture == RulerGesture::Seek {
                        actions.push(Action::Seek(app.snap_playhead_ms(time, bypass)));
                    } else {
                        actions.push(Action::Ruler { gesture, from: time, to: time, bypass });
                    }
                    ui.close();
                }
            }
        });
        return;
    }
    if blocked && view.cycle_drag.is_none() {
        return;
    }
    if pressed
        && hovered
        && let Some(p) = pos
        && p.x >= time_left
        && p.x <= main_right
        && p.y >= top
        && p.y < top + CYCLE_BAND_H
        && pointer_on_background(ui.ctx(), p)
    {
        let rel = p.x - time_left;
        let (xl, xr) = (view.x_of(app.locator_left()), view.x_of(app.locator_right()));
        let (dl, dr) = ((rel - xl).abs(), (rel - xr).abs());
        // The nearer flag within reach is grabbed; R wins a tie, so stacked flags still open a range.
        let kind = if dr <= FLAG_GRAB_PX && dr <= dl {
            RulerGesture::Right
        } else if dl <= FLAG_GRAB_PX {
            RulerGesture::Left
        } else {
            RulerGesture::Draw
        };
        let inside = kind != RulerGesture::Draw || (xl.min(xr)..=xl.max(xr)).contains(&rel);
        view.cycle_drag = Some(CycleDrag { kind, press_x: rel, press_ms: view.ms_of(rel).max(0.0), inside, moved: false });
        view.ruler_scrubbing = true;
    }
    let Some(mut drag) = view.cycle_drag else {
        return;
    };
    let rel = pos.map_or(drag.press_x, |p| (p.x - time_left).clamp(0.0, (main_right - time_left).max(0.0)));
    drag.moved |= (rel - drag.press_x).abs() > CLICK_SLOP_PX;
    view.cycle_drag = Some(drag);
    if !(released || !down) {
        return;
    }
    view.cycle_drag = None;
    view.ruler_scrubbing = false;
    if drag.moved {
        actions.push(Action::Ruler { gesture: drag.kind, from: drag.press_ms, to: view.ms_of(rel).max(0.0), bypass });
    } else if drag.inside {
        actions.push(Action::Ruler { gesture: RulerGesture::Toggle, from: drag.press_ms, to: drag.press_ms, bypass });
    } else {
        actions.push(Action::Seek(app.snap_playhead_ms(drag.press_ms, bypass)));
    }
}
