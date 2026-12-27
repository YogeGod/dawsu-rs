//! What stands on the background picture: the song's title and the mapset's actions.

use super::button::{Button, Style};
use super::{Ask, integrity, volume_header};
use crate::map_scene::background::Picture;
use crate::map_scene::paint::{self, INSET, Song};
use crate::theme::Palette;
use dawsu_application::Application;
use dawsu_application::mapset_peek::{MapProgress, MapState};
use eframe::egui::{self, Rect, pos2, vec2};
use std::path::Path;

/// "174 BPM", or "120-180 BPM" for a song with several tempos; empty without a red line.
pub(super) fn bpm(app: &Application) -> String {
    let beats = app.document().map_or_else(Vec::new, |d| d.composer.tempo.sections().iter().map(|s| s.beat_length_ms).collect());
    let bpms = beats.into_iter().filter(|b| *b > 0.0 && b.is_finite()).map(|b| (60_000.0 / b).round());
    let (min, max) = bpms.fold((f64::INFINITY, 0.0f64), |(min, max), v| (min.min(v), max.max(v)));
    match () {
        _ if max <= 0.0 => String::new(),
        _ if min == max => format!("{max:.0} BPM"),
        _ => format!("{min:.0}-{max:.0} BPM"),
    }
}

/// What the main button opens: the place the hitsounds stop when they are unfinished, else the
/// main difficulty (or the open one) at the playhead.
/// It names the difficulty when that is not the `selected` one, which Open in editor opens.
fn main_action(app: &Application, progress: &MapProgress, playhead: f64, selected: Option<&Path>) -> Option<(String, Ask, &'static str)> {
    let short = |name: &str| if name.chars().count() > 22 { name.chars().take(20).chain(['…']).collect() } else { name.to_owned() };
    if let (MapState::Unfinished, Some(from), Some(last)) = (progress.state, &progress.from, progress.last_hitsound_ms) {
        let other = app.mapset_overview().rows.iter().find(|r| &r.path == from).filter(|_| selected != Some(from.as_path()));
        let name = other.map(|row| format!("[{}] ", short(&row.version))).unwrap_or_default();
        let text = format!("Continue {name}from {}", paint::minutes(last));
        return Some((text, Ask::Open { path: from.clone(), ms: last }, "Opens the difficulty where your last hitsound is"));
    }
    let path = app.mapset_master().path().map(std::path::Path::to_path_buf).or_else(|| app.document().map(|d| d.path.clone()))?;
    let row = app.mapset_overview().rows.iter().find(|r| r.path == path).filter(|r| super::openable(r))?;
    Some((format!("Open [{}]", short(&row.version)), Ask::Open { path, ms: playhead }, "Opens the difficulty in the editor"))
}

/// The action goes to the `selected` difficulty.
fn opens(action: &Ask, selected: Option<&Path>) -> bool {
    selected.is_none_or(|selected| matches!(action, Ask::Open { path, .. } if path == selected))
}

#[expect(clippy::too_many_arguments, reason = "one frame's data for one part of the screen")]
pub(super) fn show(
    ui: &mut egui::Ui,
    app: &Application,
    rect: Rect,
    song: &Song,
    background: &Picture,
    progress: &MapProgress,
    (playhead, stale, selected): (f64, bool, Option<&Path>),
    p: &Palette,
) -> Option<Ask> {
    let painter = ui.painter_at(rect);
    paint::picture(&painter, rect, background, p);
    let bottom = paint::song_title(&painter, rect, song, p);
    let mut ask = None;
    let mut x = rect.left() + INSET;
    let y = bottom + if rect.height() < 140.0 { 8.0 } else { 14.0 };
    let mut place = |ui: &egui::Ui, id: &str, button: Button<'_>, tip: &str| {
        let response = button.show(ui, egui::Id::unique(("overview-action", id)), pos2(x, y), p);
        x = response.rect.right() + 8.0;
        response.on_hover_text(tip).clicked()
    };
    if let Some((text, open, tip)) = main_action(app, progress, playhead, selected)
        && place(ui, "open", Button { style: if opens(&open, selected) { Style::Primary } else { Style::Plain }, ..Button::new(&text) }, tip)
    {
        ask = Some(open);
    }
    let (listen, style) = if app.is_playing() { ("Pause", Style::On) } else { ("Listen", Style::Plain) };
    if place(ui, "listen", Button { icon: Some("Volume2"), style, ..Button::new(listen) }, "Plays the difficulty named at \"Listening to\" (Space)") {
        ask = Some(Ask::Listen);
    }
    if let Some((text, targets, state)) = integrity::copy_button(app, stale) {
        let enabled = state.is_ok();
        let tip = state.unwrap_or_else(|why| why);
        if place(ui, "copy", Button { icon: Some("Copy"), enabled, ..Button::new(&text) }, &tip) {
            ask = Some(Ask::Import(targets));
        }
    }
    let blocked = volume_header::write_blocked(app);
    let tip = blocked.map_or_else(|| volume_header::WRITE_TIP.to_string(), |why| format!("{why}\n{}", volume_header::WRITE_TIP));
    if place(ui, "write", Button { enabled: blocked.is_none(), ..Button::new(volume_header::WRITE) }, &tip) {
        ask = Some(Ask::Volume(volume_header::Ask::Write));
    }
    if let Some((text, ink)) = integrity::notice(app, stale) {
        notice(ui, &painter, rect, x, y, &text, ink, p);
    }
    ask
}

/// A line beside the buttons on a dark plate, so it reads on any picture. A long one is cut off
/// there; the whole text shows on hover.
#[expect(clippy::too_many_arguments, reason = "a text and where it goes")]
fn notice(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, x: f32, y: f32, text: &str, ink: egui::Color32, p: &Palette) {
    let checking = text == integrity::CHECKING;
    let room = rect.right() - INSET - x - 24.0;
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), egui::FontId::proportional(12.0), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((room - 16.0).max(40.0));
    let galley = painter.layout_job(job);
    let spin = if checking { 18.0 } else { 0.0 };
    let plate = Rect::from_min_size(pos2(x + 8.0, y + 2.0), galley.size() + vec2(20.0 + spin, 10.0));
    painter.rect_filled(plate, crate::theme::RADIUS_SMALL, p.canvas.gamma_multiply(0.8));
    if checking {
        egui::Spinner::new().size(12.0).paint_at(ui, Rect::from_center_size(pos2(plate.left() + 14.0, plate.center().y), vec2(12.0, 12.0)));
    }
    let at = pos2(plate.left() + 10.0 + spin, plate.center().y - galley.size().y * 0.5);
    painter.galley(at, galley, ink);
    let response = ui.interact(plate, egui::Id::unique("overview-notice"), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    response.on_hover_text(text);
}
