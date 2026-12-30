//! Step through parts: the strip above the Song row for one selected slider, the ring on the part
//! that is on, and the keys that then change only that part.

use super::{SELECTED_OUTLINE, reveal_ms};
use crate::theme;
use crate::timeline::{Action, Song, View};
use dawsu_application::Application;
use dawsu_editor::keys::{Key, KeyChord, Mods};
use dawsu_foundation::Hitsound;
use eframe::egui::{self, Pos2, Rect, RichText, Stroke, vec2};

const STRIP_H: f32 = 28.0;
const START_W: f32 = 140.0;
const STRIP_W: f32 = 636.0;

/// What the strip or a click on the Song row asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ask {
    /// Go to this part. The first one starts the stepping.
    Go(usize),
    Toggle(Hitsound),
    Done,
}

/// The place in `song.points` of the part that is on. The points of a slider stand in the order of
/// its parts, so this also finds one of two parts at the same time.
pub fn lit_point(app: &Application, song: &Song) -> Option<usize> {
    let (object, node) = app.slider_part_node()?;
    song.slider_points.get(&object)?.get(node).copied()
}

/// Start at the clicked node. A body click or keyboard selection starts at the head.
fn first_part(view: &View, object: usize) -> usize {
    view.clicked_slider_part.filter(|&(o, _)| o == object && super::has_point_selection(view, o)).map_or(0, |(_, node)| node)
}

/// Keep the track on the timeline scale so each part lines up with its hits and volume bars.
pub fn paint_track(app: &Application, view: &View, song: &Song, row: Rect, lanes: Rect, painter: &egui::Painter, objects: &egui::Painter) {
    let Some((object, on)) = app.slider_part_node() else { return };
    let Some(points) = song.slider_points.get(&object) else { return };
    let Some(lit) = lit_point(app, song) else { return };
    let p = theme::palette();
    let x = |at: usize| row.left() + view.x_of(song.points[at].1);
    let center = |at| Pos2::new(x(at), row.center().y);
    let start = center(points[0]);
    let end = center(points[points.len() - 1]);
    let radius = (row.height() * 0.19).clamp(5.0, 15.0);
    let fill = |ink: egui::Color32, alpha| egui::Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), alpha);
    let active = center(lit);
    let lane_painter = painter.with_clip_rect(lanes);
    let band = Rect::from_center_size(Pos2::new(active.x, lanes.center().y), vec2(radius * 3.2, lanes.height()));
    lane_painter.rect_filled(band, 0.0, fill(p.clap, 24));
    for edge in [band.left(), band.right()] {
        lane_painter.vline(edge, lanes.y_range(), Stroke::new(1.0, fill(p.clap, 90)));
    }
    objects.line_segment([start, end], Stroke::new(9.0, p.teal));
    objects.line_segment([start, end], Stroke::new(7.0, p.panel.lerp_to_gamma(p.teal, 0.24)));
    let labels = row.height() >= 66.0;
    let mut previous = f32::NEG_INFINITY;
    // Paint the active node last even when two nodes occupy the same pixel.
    for node in (0..points.len()).filter(|&node| node != on).chain(std::iter::once(on)) {
        let c = center(points[node]);
        let selected = node == on;
        if c.x < row.left() - 44.0 || c.x > row.right() + 44.0 || !selected && (c.x - active.x).abs() < radius * 2.4 {
            continue;
        }
        if !selected && c.x - previous < radius * 2.2 {
            continue;
        }
        let Some(part) = app.slider_part_at(node) else { continue };
        let ink = if selected { p.clap } else { p.teal };
        if selected {
            objects.circle_filled(c, radius + 6.0, p.panel);
            objects.circle_stroke(c, radius + 4.0, Stroke::new(2.0, SELECTED_OUTLINE));
        }
        objects.circle(c, radius, p.panel.lerp_to_gamma(ink, 0.30), Stroke::new(2.0, ink));
        if node == 0 {
            objects.text(c, egui::Align2::CENTER_CENTER, "1", theme::semibold(radius), p.text);
        } else if node == part.last {
            objects.circle_filled(c, radius * 0.42, p.text);
        } else {
            // A turning arrow, without depending on a particular Unicode glyph.
            let r = radius * 0.42;
            let path: Vec<_> = (0..=16).map(|i| c + egui::Vec2::angled(0.35 - i as f32 * 0.23) * r).collect();
            let tip = path[16];
            objects.add(egui::Shape::line(path, Stroke::new(1.8, p.text)));
            objects.line_segment([tip + vec2(-0.45, -0.5) * r, tip], Stroke::new(1.8, p.text));
            objects.line_segment([tip, tip + vec2(0.6, -0.3) * r], Stroke::new(1.8, p.text));
        }
        if labels && (selected || c.x - previous > 96.0 && (c.x - active.x).abs() > 96.0) {
            let name = if node == 0 || node == part.last { part.name() } else { format!("Repeat {node}") };
            let label = format!("{name}  {}%", part.volume);
            let top = Pos2::new(c.x, row.top() + 10.0);
            let galley = objects.layout_no_wrap(label, theme::semibold(11.5), if selected { SELECTED_OUTLINE } else { p.text });
            let badge = Rect::from_center_size(top, galley.size() + vec2(10.0, 3.0));
            objects.rect_filled(badge, theme::RADIUS_SMALL, p.canvas);
            objects.galley(badge.center() - galley.size() * 0.5, galley, p.text);
            let mut sounds = Vec::new();
            if part.whistle {
                sounds.push("Whistle");
            }
            if part.finish {
                sounds.push("Finish");
            }
            if part.clap {
                sounds.push("Clap");
            }
            if !sounds.is_empty() {
                let text = if sounds.len() == 1 { sounds[0].to_owned() } else { sounds.iter().filter_map(|s| s.chars().next()).collect::<String>() };
                let badge = Rect::from_center_size(Pos2::new(c.x, row.bottom() - 11.0), vec2(66.0, 18.0));
                objects.rect_filled(badge, theme::RADIUS_SMALL, p.canvas);
                objects.text(badge.center(), egui::Align2::CENTER_CENTER, text, theme::semibold(11.5), ink);
            }
        }
        previous = c.x;
    }
}

/// The keys while stepping. True when the key was for the part; Undo and the rest go on as always.
pub(super) fn key(app: &mut Application, view: &mut View, width_px: f32, chord: KeyChord) -> bool {
    if app.slider_part_node().is_none() {
        return false;
    }
    match (chord.key, chord.mods) {
        (key @ (Key::Left | Key::Right), Mods::NONE) => {
            if let Some(ms) = app.step_slider_part(if key == Key::Left { -1 } else { 1 }) {
                show_part(app, view, width_px, ms);
            }
        }
        // It would add a neighbour to the selection.
        (Key::Left | Key::Right, Mods::SHIFT) => {}
        (Key::W, Mods::NONE) => run(app, view, width_px, Ask::Toggle(Hitsound::Whistle)),
        (Key::E, Mods::NONE) => run(app, view, width_px, Ask::Toggle(Hitsound::Finish)),
        (Key::R, Mods::NONE) => run(app, view, width_px, Ask::Toggle(Hitsound::Clap)),
        (Key::Escape, Mods::NONE) => app.end_slider_parts(),
        _ => return false,
    }
    true
}

/// Whether the stepping needs this key before a tool shortcut on the same key gets it.
pub fn owns_key(app: &Application, key: egui::Key, modifiers: egui::Modifiers) -> bool {
    matches!(key, egui::Key::W | egui::Key::E | egui::Key::R) && modifiers.is_none() && app.slider_part_node().is_some()
}

pub fn run(app: &mut Application, view: &mut View, width_px: f32, ask: Ask) {
    match ask {
        Ask::Go(node) => {
            if let Some(ms) = app.go_to_slider_part(node) {
                show_part(app, view, width_px, ms);
            }
        }
        Ask::Toggle(sound) => {
            app.toggle_song_objects_addition(sound);
        }
        Ask::Done => app.end_slider_parts(),
    }
}

fn show_part(app: &mut Application, view: &mut View, width_px: f32, ms: f64) {
    view.selected_song_points.clear();
    reveal_ms(view, ms, width_px);
    if app.live_sync_osu_scroll_active() {
        app.seek_timeline(ms);
    }
}

/// The strip above the slider, over the lower half of the ruler, so it covers no object and no hit.
pub fn show(ui: &mut egui::Ui, app: &Application, song_row: Rect, view: &View, song: &Song, actions: &mut Vec<Action>) {
    let part = app.slider_part();
    if part.is_none() && !app.can_step_slider_parts() {
        return;
    }
    let Some(&object) = app.selected_song_objects().first() else { return };
    let Some(points) = song.slider_points.get(&object).filter(|points| points.len() >= 2) else { return };
    let (start, end) = (song.points[points[0]].1, song.points[points[points.len() - 1]].1);
    let (left, right) = (song_row.left() + view.x_of(start), song_row.left() + view.x_of(end));
    if part.is_none() && (right < song_row.left() || left > song_row.right()) {
        return;
    }
    let width = if part.is_some() { STRIP_W } else { START_W }.min((song_row.width() - 8.0).max(0.0));
    let anchor = if part.is_some() { (left + right - width) * 0.5 } else { left };
    let x = anchor.clamp(song_row.left() + 4.0, (song_row.right() - width - 4.0).max(song_row.left() + 4.0));
    let at = Rect::from_min_size(Pos2::new(x, song_row.top() - STRIP_H - 1.0), vec2(width, STRIP_H));
    let p = theme::palette();
    // The gaps between the buttons are the strip's too: a press there does not move the playhead.
    ui.interact(at, ui.scope_id().with("slider-parts"), egui::Sense::click_and_drag());
    ui.painter().rect(at, theme::RADIUS_SMALL, p.chrome, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("slider-parts-strip").max_rect(at.shrink2(vec2(3.0, 2.0))).layout(layout));
    ui.shrink_clip_rect(at);
    ui.spacing_mut().item_spacing.x = 4.0;
    let free = !app.is_busy() && !app.is_stroke_open();
    let mut ask = |response: egui::Response, ask: Ask| {
        if response.clicked() {
            // The arrows and W, E and R are for the part, not for the button that was pressed.
            response.surrender_focus();
            actions.push(Action::SliderPart(ask));
        }
    };
    let height = STRIP_H - 4.0;
    let Some(part) = part else {
        let tip = "Go through the head, each repeat and the tail with ← and →. W, E and R then change only that part.";
        let button = egui::Button::new(RichText::new("Step through parts").size(12.0)).min_size(vec2(START_W - 6.0, height));
        ask(crate::controls::add_enabled(&mut ui, free, button).on_hover_text(tip), Ask::Go(first_part(view, object)));
        return;
    };
    let arrow = |ui: &mut egui::Ui, icon: &str, name: &str, on: bool| {
        let response = crate::controls::enabled_ui(ui, on, |ui| {
            crate::chrome::icon_button(ui, icon, vec2(height, height), 14.0, egui::Color32::TRANSPARENT, p.selected, false, p.text)
        })
        .inner;
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, name));
        response
    };
    ask(arrow(&mut ui, "ChevronLeft", "Previous part", free && part.node > 0).on_hover_text("Previous part (←)"), Ask::Go(part.node.saturating_sub(1)));
    let compact = width < 550.0;
    let caption = if width < 355.0 { format!("{}/{}", part.node + 1, part.last + 1) } else { part.name() };
    let name = RichText::new(caption).size(12.5).family(theme::semi_family()).color(p.text);
    ui.add_sized(vec2(if width < 355.0 { 44.0 } else { 96.0 }, height), egui::Label::new(name).truncate().selectable(false)).on_hover_text(format!(
        "{} · {} · {}%",
        part.name(),
        crate::transport::clock(part.time_ms),
        part.volume
    ));
    ask(arrow(&mut ui, "ChevronRight", "Next part", free && part.node < part.last).on_hover_text("Next part (→)"), Ask::Go(part.node + 1));
    if width >= 630.0 {
        ui.add_sized(
            vec2(80.0, height),
            egui::Label::new(RichText::new(crate::transport::clock(part.time_ms)).monospace().size(12.0).color(p.secondary)).selectable(false),
        );
    }
    if width >= 360.0 {
        let volume = RichText::new(format!("{}%", part.volume)).size(12.0).color(p.teal);
        ui.add_sized(vec2(36.0, height), egui::Label::new(volume).selectable(false)).on_hover_text("The volume of this part");
    }
    let sounds = [("Whistle · W", Hitsound::Whistle, part.whistle), ("Finish · E", Hitsound::Finish, part.finish), ("Clap · R", Hitsound::Clap, part.clap)];
    for (label, sound, on) in sounds.into_iter().filter(|_| width >= 270.0) {
        let caption = if compact { label.split_whitespace().next_back().unwrap_or(label) } else { label };
        let button = egui::Button::new(RichText::new(caption).size(12.0)).min_size(vec2(if compact { 29.0 } else { 92.0 }, height));
        let response = crate::controls::add_enabled(&mut ui, free, crate::controls::lit(button, on));
        if on && !compact {
            let at = response.rect.left_center() + vec2(7.0, 0.0);
            ui.painter().circle_filled(at, 2.5, p.accent_mark());
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, free, on, label));
        ask(response.on_hover_text(format!("{label} on this part")), Ask::Toggle(sound));
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ask(
            ui.add(egui::Button::new(RichText::new("Done").size(12.0)).min_size(vec2(44.0, height)))
                .on_hover_text("The keys are for the whole slider again (Esc)"),
            Ask::Done,
        );
    });
}
