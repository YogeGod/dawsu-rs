//! The transport bar (MAP.md W1-2): go to the first or last object, cycle, stop, play, the time
//! readout (click it to type a time), and the bar.beat position, tempo and meter at the playhead.
//! Its text functions are ports of `ui/src/lib/transport.js`.

use dawsu_application::{Application, presentation::musical_position_text};
use eframe::egui::{self, RichText};

/// The Playhead group (Tauri `PlayheadGroup`): Follow keeps the playhead in view, Centre keeps it
/// in the middle while following (this window only, as Tauri keeps it), Return goes back to the
/// playback start on stop. All wait without a map or while a job runs; Centre also waits for Follow.
pub fn playhead_group(ui: &mut egui::Ui, app: &mut Application, centre: &mut bool) {
    let ready = app.document().is_some() && !app.is_busy();
    let follow = crate::menus::toggle(app, "follow").unwrap_or(false);
    let returns = crate::menus::toggle(app, "returnOnStop").unwrap_or(false);
    ui.label("Playhead");
    if ui.add_enabled(ready, egui::Button::selectable(follow, "Follow")).on_hover_text("Scroll the timeline to keep the playhead visible").clicked() {
        crate::menus::set_toggle(app, "follow", !follow);
    }
    if ui.add_enabled(ready && follow, egui::Button::selectable(*centre, "Centre")).on_hover_text("Keep the playhead in the middle while following").clicked() {
        *centre = !*centre;
    }
    if ui.add_enabled(ready, egui::Button::selectable(returns, "Return")).on_hover_text("Return to the playback start when stopping").clicked() {
        crate::menus::set_toggle(app, "returnOnStop", !returns);
    }
}

/// The playhead time as the Tauri readout writes it: `01:46.052` (`clock` in transport.js).
pub fn clock(ms: f64) -> String {
    let whole = ms.max(0.0).floor() as u64;
    format!("{:02}:{:02}.{:03}", whole / 60000, whole / 1000 % 60, whole % 1000)
}

/// A time typed into the readout, in ms (`parseTime` in transport.js): `01:54.385` (the readout),
/// `01:54:385 (1,2) -` (osu!'s timestamp, read up to the first space), `1:54`, or plain seconds
/// (`114.5`). `None` when unreadable. Kept as the JS reads it: the part after `.` or `:` is padded
/// to three digits either way (`2:20:7` is 2:20.700), and more than 59 seconds is refused.
pub fn parse_time(text: &str) -> Option<f64> {
    let head = text.trim().split(char::is_whitespace).next().unwrap_or("");
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some((minutes, rest)) = head.split_once(':') {
        let (seconds, millis) = match rest.find(['.', ':']) {
            Some(at) => (&rest[..at], Some(&rest[at + 1..])),
            None => (rest, None),
        };
        let ok_millis = millis.is_none_or(|m| digits(m) && m.len() <= 3);
        if !digits(minutes) || !digits(seconds) || seconds.len() > 2 || !ok_millis {
            return None;
        }
        let seconds: f64 = seconds.parse().ok()?;
        if seconds > 59.0 {
            return None;
        }
        let millis = millis.map_or(0.0, |m| format!("{m:0<3}").parse().unwrap_or(0.0));
        return Some(minutes.parse::<f64>().ok()? * 60000.0 + seconds * 1000.0 + millis);
    }
    let (whole, fraction) = head.split_once('.').map_or((head, None), |(w, f)| (w, Some(f)));
    if !digits(whole) || fraction.is_some_and(|f| !digits(f)) {
        return None;
    }
    // JS `Math.round` rounds halves up; the value is never negative here, where Rust's `round` agrees.
    Some((head.parse::<f64>().ok()? * 1000.0).round())
}

/// The transport's drawn icons (the Tauri bar's glyphs, drawn rather than taken from a font).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    First,
    Last,
    Cycle,
    Stop,
    Play,
    Pause,
}

/// A 28 x 24 button with `kind` drawn in it; lit when `on` (cycle on, playing).
fn icon(ui: &mut egui::Ui, kind: Icon, on: bool) -> egui::Response {
    use egui::{Pos2, Shape, Stroke, pos2, vec2};
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 24.0), egui::Sense::click());
    let p = &crate::theme::palette();
    let fill = if on { p.selected } else if response.hovered() { p.hover } else { p.control };
    let ink = if on { p.accent } else if ui.is_enabled() { p.text } else { p.disabled };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, fill);
    let c = rect.center();
    let tri = |dir: f32, at: Pos2| Shape::convex_polygon(vec![pos2(at.x - 4.0 * dir, at.y - 5.0), pos2(at.x + 4.0 * dir, at.y), pos2(at.x - 4.0 * dir, at.y + 5.0)], ink, Stroke::NONE);
    match kind {
        Icon::Play => {
            painter.add(Shape::convex_polygon(vec![pos2(c.x - 4.0, c.y - 6.0), pos2(c.x + 6.0, c.y), pos2(c.x - 4.0, c.y + 6.0)], ink, Stroke::NONE));
        }
        Icon::Pause => {
            for dx in [-3.0, 3.0] {
                painter.rect_filled(egui::Rect::from_center_size(pos2(c.x + dx, c.y), vec2(3.0, 11.0)), 1.0, ink);
            }
        }
        Icon::Stop => {
            painter.rect_filled(egui::Rect::from_center_size(c, vec2(10.0, 10.0)), 1.5, ink);
        }
        Icon::First => {
            painter.rect_filled(egui::Rect::from_center_size(pos2(c.x - 5.0, c.y), vec2(2.0, 10.0)), 0.0, ink);
            painter.add(tri(-1.0, pos2(c.x + 1.0, c.y)));
        }
        Icon::Last => {
            painter.add(tri(1.0, pos2(c.x - 1.0, c.y)));
            painter.rect_filled(egui::Rect::from_center_size(pos2(c.x + 5.0, c.y), vec2(2.0, 10.0)), 0.0, ink);
        }
        Icon::Cycle => {
            // Two arrows chasing round a loop.
            let r = 5.5;
            painter.circle_stroke(c, r, Stroke::new(1.6, ink));
            painter.add(Shape::convex_polygon(vec![pos2(c.x + r - 3.0, c.y - 1.0), pos2(c.x + r + 3.0, c.y - 1.0), pos2(c.x + r, c.y + 3.0)], ink, Stroke::NONE));
            painter.add(Shape::convex_polygon(vec![pos2(c.x - r - 3.0, c.y + 1.0), pos2(c.x - r + 3.0, c.y + 1.0), pos2(c.x - r, c.y - 3.0)], ink, Stroke::NONE));
        }
    }
    response
}

/// What the readout is doing: showing the time, or holding the text being typed.
#[derive(Default)]
pub struct Transport {
    typing: Option<String>,
}

pub fn show(ui: &mut egui::Ui, app: &mut Application, state: &mut Transport) {
    let has_map = app.document().is_some();
    ui.add_enabled_ui(has_map, |ui| {
        ui.horizontal(|ui| {
            if icon(ui, Icon::First, false).on_hover_text("First object or hit (Z); twice: song start").clicked() {
                app.command("first");
            }
            if icon(ui, Icon::Last, false).on_hover_text("Last object or hit (V); twice: song end").clicked() {
                app.command("last");
            }
            let cycle = app.cycle_enabled();
            if icon(ui, Icon::Cycle, cycle).on_hover_text("Cycle between the locators").clicked() {
                app.set_cycle(!cycle);
            }
            if icon(ui, Icon::Stop, false).on_hover_text("Stop; when stopped, go to start").clicked() {
                app.command("stop");
            }
            let playing = app.is_playing();
            let play = icon(ui, if playing { Icon::Pause } else { Icon::Play }, playing).on_hover_text("Play or pause (Space)");
            if play.clicked() {
                app.command("play");
            }
            ui.separator();

            // The time readout: click to type a time, Enter goes there, Esc keeps the playhead.
            let position = app.position_ms();
            match &mut state.typing {
                None => {
                    let label = egui::Button::new(RichText::new(clock(position)).monospace().size(18.0)).frame(false);
                    if ui.add(label).on_hover_text("Go to time: click and type 01:54.385, 1:54 or 114.5").clicked() {
                        state.typing = Some(clock(position));
                    }
                }
                Some(text) => {
                    let edit = ui.add(egui::TextEdit::singleline(text).desired_width(110.0).font(egui::TextStyle::Monospace));
                    edit.request_focus();
                    let (enter, escape) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                    if enter {
                        if let Some(ms) = parse_time(text) {
                            app.seek(ms);
                        }
                        state.typing = None;
                    } else if escape || edit.lost_focus() {
                        state.typing = None;
                    }
                }
            }

            // "bar.beat.tick · 130.0 BPM · 4/4 · snap", split as the Tauri readout splits it.
            let text = musical_position_text(app, position).unwrap_or_default();
            let mut fields = text.split(" · ");
            let (bar_beat, tempo, meter) = (fields.next().unwrap_or("–"), fields.next().unwrap_or("–"), fields.next().unwrap_or("–"));
            ui.separator();
            ui.label(RichText::new(bar_beat).monospace());
            ui.label(RichText::new(tempo).monospace());
            ui.label(RichText::new(meter).monospace());
        });
    });
}

/// True while the readout holds typed text, so Space types a space instead of playing.
pub fn typing(state: &Transport) -> bool {
    state.typing.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from the original: `clock` in ui/src/lib/transport.js, run with Node (2026-11-29).
    #[test]
    fn clock_matches_the_js() {
        for (ms, text) in CLOCK_CASES {
            assert_eq!(clock(ms), text, "{ms} ms");
        }
    }

    /// Recorded from the original: `parseTime` in ui/src/lib/transport.js, run with Node (2026-11-29).
    #[test]
    fn parse_time_matches_the_js() {
        for (text, ms) in PARSE_CASES {
            assert_eq!(parse_time(text), ms, "{text:?}");
        }
    }

    const CLOCK_CASES: [(f64, &str); 15] = [(0.0, "00:00.000"), (1.0, "00:00.001"), (999.0, "00:00.999"), (1000.0, "00:01.000"), (59999.0, "00:59.999"), (60000.0, "01:00.000"), (61234.5, "01:01.234"), (140120.0, "02:20.120"), (177274.9, "02:57.274"), (333000.0, "05:33.000"), (3599999.0, "59:59.999"), (3600000.0, "60:00.000"), (-5.0, "00:00.000"), (0.4, "00:00.000"), (0.6, "00:00.000")];
    const PARSE_CASES: [(&str, Option<f64>); 20] = [("01:54.385", Some(114385.0)), ("01:54:385 (1,2) -", Some(114385.0)), ("1:54", Some(114000.0)), ("114.5", Some(114500.0)), ("0", Some(0.0)), ("00:00.000", Some(0.0)), ("2:20.12", Some(140120.0)), ("2:20.1", Some(140100.0)), ("2:20:7", Some(140700.0)), ("1:60", None), ("1:59", Some(119000.0)), ("abc", None), ("", None), ("  02:21.067  ", Some(141067.0)), ("12", Some(12000.0)), ("1.0005", Some(1001.0)), ("10:5", Some(605000.0)), ("1:2:3:4", None), ("-1", None), ("05:24:324 -", Some(324324.0))];
}
