//! Song objects keep their circles with or without hover. Dense groups get sparse combo labels.

use super::{Action, Song, View};
use dawsu_application::Application;
use eframe::egui::{self, Pos2, Rect, Stroke};

// A select-all can cover the whole map. Only revisit the selection when it or the document changes.
fn first_hit_ms(ui: &egui::Ui, app: &Application) -> Option<f64> {
    let composer = &app.document()?.composer;
    if composer.selected.is_empty() {
        return None;
    }
    let key = (app.document_generation(), composer.history.version(), composer.selected.version());
    let id = ui.make_persistent_id("song-first-selected-hit");
    if let Some((cached, time)) = ui.data(|d| d.get_temp::<((u64, u64, u64), Option<f64>)>(id))
        && cached == key
    {
        return time;
    }
    let moments = composer.hitsounds().moments();
    let time = composer
        .selected
        .items()
        .iter()
        .filter_map(|hit| {
            let moment = moments.get(hit.moment)?;
            moment.has_hit(&hit.lane).then(|| moment.time().ms())
        })
        .min_by(f64::total_cmp);
    ui.data_mut(|d| d.insert_temp(id, (key, time)));
    time
}

// Heads arrive in time order. Only the last pending label can crowd the first selected hit.
fn queue_combo(labels: &mut Vec<(f32, usize, bool)>, x: f32, object: usize, selected: bool) {
    if labels.last().is_some_and(|&(prev, _, _)| x - prev < 120.) {
        if !selected {
            return;
        }
        labels.pop();
    }
    labels.push((x, object, selected));
}

fn label_center(x: f32, half: f32, selected: bool, left: f32, right: f32, guides: &[f32]) -> Option<f32> {
    let clear = |cx: f32| cx - half >= left && cx + half <= right && guides.iter().all(|g| (cx - g).abs() > half + 2.);
    // The loop boundary often coincides with the first selected hit. Tuck its tag beside the line.
    if clear(x) {
        return Some(x);
    }
    if !selected {
        return None;
    }
    guides
        .iter()
        .copied()
        .chain([left, right])
        .flat_map(|g| [g - half - 4., g + half + 4.])
        .filter(|&cx| (cx - x).abs() <= 2. * half + 8. && clear(cx))
        .min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs()))
}

fn paint_combos(painter: &egui::Painter, row: Rect, app: &Application, view: &View, song: &Song, labels: &[(f32, usize, bool)]) {
    let p = crate::theme::palette();
    let x_of = |ms| row.left() + view.x_of(ms);
    let mut guides = [f32::INFINITY; 4];
    guides[0] = x_of(app.visual_position_ms());
    if app.cycle_enabled() {
        guides[1] = x_of(app.locator_left());
        guides[2] = x_of(app.locator_right());
    }
    if app.transport_playing() && app.preferences().return_on_stop {
        guides[3] = x_of(app.return_position_ms());
    }
    // Leave the top-right gain buttons clear whenever timeline_paint::wave_gain_strip fits.
    let right = row.right() - if row.width() >= 248. { 86. } else { 3. };
    let mut left = row.left() + 3.;
    for &(x, object, selected) in labels {
        let tint = song.colours.get(object).copied().unwrap_or(p.text).lerp_to_gamma(p.text, if selected { 0.8 } else { 0.65 });
        let (bg, ink) = if selected { (tint, p.canvas) } else { (p.canvas, tint) };
        let galley = painter.layout_no_wrap(song.combos[object].to_string(), egui::FontId::monospace(11.5), ink);
        let size = egui::vec2(galley.size().x + 8., galley.size().y.max(16.));
        let Some(cx) = label_center(x, size.x * 0.5, selected, left, right, &guides) else { continue };
        let tag = Rect::from_center_size(Pos2::new(cx, row.top() + 21.), size);
        painter.rect_filled(tag, crate::theme::RADIUS_MARK, bg);
        painter.galley(tag.center() - galley.size() * 0.5, galley, ink);
        left = tag.right() + 6.;
    }
}

#[expect(clippy::too_many_arguments, reason = "borrowed timeline state and paint geometry")]
pub(super) fn paint(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    app: &Application,
    song: &Song,
    view: &mut View,
    skin: &mut crate::skin::Skin,
    song_row: Rect,
    lanes: Rect,
    time_left: f32,
    wave_controls: bool,
    song_splitter_active: bool,
    actions: &mut Vec<Action>,
) {
    let object_y = song_row.center().y;
    let diameter = crate::timeline_ux::song_object_diameter(song_row.height());
    let obj_scale = diameter / crate::wave::OBJECT_SIZE;
    let ring_w = (2.0 * obj_scale).clamp(1.5, 3.5);
    let reach = diameter / 2.0 + ring_w * 0.5;
    let spin_half = (2.5 * obj_scale).clamp(2.0, 6.0);
    let objects_painter = painter.with_clip_rect(song_row);
    let show_labels = wave_controls && !ui.rect_contains_pointer(song_row);
    let colour_of = |object: usize| song.colours.get(object).copied().unwrap_or(crate::wave::OBJECT_WHITE);
    let reach_ms = f64::from(reach) * view.ms_per_px;
    let (view_lo, view_hi) = (view.start_ms - reach_ms, view.ms_of(song_row.right() - time_left) + reach_ms);
    let spans = crate::song_cull::span_range(|i| song.gameplay_spans[i].1, song.gameplay_spans.len(), song.max_span_ms, view_lo, view_hi);
    for &(kind, start, end, object) in &song.gameplay_spans[spans.clone()] {
        let (left, right) = (time_left + view.x_of(start), time_left + view.x_of(end));
        if right < time_left - reach || left > song_row.right() + reach {
            continue;
        }
        if kind == "slider" {
            if app.slider_part_node().is_some_and(|(active, _)| object == active) {
                continue;
            }
            let track = diameter * 0.66;
            let r = Rect::from_min_max(Pos2::new(left, object_y - track / 2.0), Pos2::new(right, object_y + track / 2.0));
            objects_painter.rect_filled(r, crate::theme::radius_round(r), crate::wave::track_shade(colour_of(object)));
            let inner = r.shrink(ring_w * 0.5);
            objects_painter.rect_stroke(
                inner,
                crate::theme::radius_round(inner),
                Stroke::new(ring_w, egui::Color32::from_white_alpha(217)),
                egui::StrokeKind::Middle,
            );
        } else {
            objects_painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(left.max(time_left), object_y - spin_half),
                    Pos2::new(right.min(song_row.right()).max(left.max(time_left) + 1.0), object_y + spin_half),
                ),
                0.0,
                crate::wave::OBJECT_WHITE,
            );
        }
    }
    crate::slider_popover::paint_song_slider_ticks_and_hit_test(
        ui,
        &objects_painter,
        song_row,
        time_left,
        view,
        song,
        spans.clone(),
        object_y,
        diameter,
        !song_splitter_active && !view.ruler_scrubbing && !view.pressing && !app.is_busy(),
        actions,
    );
    let (doc_gen, pts_len, pts_fp, diam_bits) =
        (app.document_generation(), song.points.len(), crate::wave::points_fingerprint(&song.points), diameter.to_bits());
    if !view.cache.node_radii.as_ref().is_some_and(|(g, l, fp, d, _)| (*g, *l, *fp, *d) == (doc_gen, pts_len, pts_fp, diam_bits)) {
        view.cache.node_radii = Some((doc_gen, pts_len, pts_fp, diam_bits, crate::wave::node_radii(&song.points, diameter)));
    }
    let radii = &view.cache.node_radii.as_ref().expect("populated above").4;
    let digit = (diameter * 0.47).round().max(8.0);
    let shown = crate::song_cull::point_range(|i| song.points[i].1, song.points.len(), view_lo, view_hi);
    let idle = show_labels && view.cycle_drag.is_none() && app.selected_song_objects().is_empty();
    let first = if idle { first_hit_ms(ui, app) } else { None };
    let mut labels = Vec::new();
    let lit_part = app.slider_part_node();
    for (at, &(kind, time, object)) in song.points.iter().enumerate().take(shown.end).skip(shown.start) {
        if lit_part.is_some_and(|(active, _)| object == active) {
            continue;
        }
        let x = time_left + view.x_of(time);
        if x < time_left - reach || x > song_row.right() + reach {
            continue;
        }
        // Later objects draw on top: one under 2 px from the next is hidden by it.
        let next = song.points.get(at + 1).map(|n| (time_left + view.x_of(n.1), radii[at + 1].0));
        if next.is_some_and(|(nx, _)| nx - x < 2.0) {
            continue;
        }
        let (radius, head) = radii[at];
        let number = song.combos.get(object).copied().unwrap_or(0);
        let covered = next.is_some_and(|(nx, nr)| nx - nr < x + digit / 3.0);
        if idle && head && number > 0 && covered && (time_left..=song_row.right()).contains(&x) {
            queue_combo(&mut labels, x, object, first == Some(time));
        }
        let shown_combo = if head && number > 0 && !covered { number } else { 0 };
        if !skin.piece(&objects_painter, Pos2::new(x, object_y), radius, colour_of(object), 1.0, shown_combo) {
            let outline_col = crate::song_objects_ui::circle_outline_color(app, view, kind, object, time);
            objects_painter.circle(Pos2::new(x, object_y), radius, colour_of(object), Stroke::new(ring_w, outline_col));
            if shown_combo > 0 {
                // Laid out once: four offset copies make the dark outline under the white digits.
                let galley = ui.fonts_mut(|f| f.layout_no_wrap(shown_combo.to_string(), crate::theme::semibold(digit), egui::Color32::WHITE));
                let at = Pos2::new(x, object_y) - galley.size() / 2.0;
                let outline = obj_scale.clamp(1.0, 2.0);
                for (dx, dy) in [(-outline, 0.0), (outline, 0.0), (0.0, -outline), (0.0, outline)] {
                    objects_painter.galley_with_override_text_color(at + egui::vec2(dx, dy), galley.clone(), egui::Color32::from_black_alpha(140));
                }
                objects_painter.galley(at, galley, egui::Color32::WHITE);
            }
        }
    }
    if !labels.is_empty() {
        paint_combos(&objects_painter, song_row, app, view, song, &labels);
    }
    crate::song_objects_ui::paint_selected_song_objects(
        painter,
        &objects_painter,
        song_row,
        lanes,
        time_left,
        song_row.right(),
        view,
        app,
        song,
        radii,
        shown,
        spans,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_combos_reserve_space_for_selection_and_clear_guides() {
        let mut labels = Vec::new();
        for (x, number) in [(25., 1), (50., 2), (150., 3), (180., 4), (210., 5), (310., 6)] {
            queue_combo(&mut labels, x, number, number == 4);
        }
        assert_eq!(labels, [(25., 1, false), (180., 4, true), (310., 6, false)]);
        let guides = [180., 193.];
        let center = label_center(180., 18., true, 0., 400., &guides).unwrap();
        assert!(center + 18. < 180.);
        let narrow = label_center(180., 18., true, 150., 400., &guides).unwrap();
        assert!(narrow - 18. > 193.);
        assert_eq!(label_center(180., 18., false, 0., 400., &guides), None);
        assert_eq!(label_center(390., 18., false, 0., 400., &guides), None);
    }
}
