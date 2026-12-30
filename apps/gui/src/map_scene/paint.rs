//! Draws the parts of a mapset's picture: the background with the title, and a difficulty's name
//! with its rating. The lanes are `overview_screen::rows`. Nothing here takes a click.

use super::background::{Picture, cover};
use crate::theme::{self, Palette};
use dawsu_application::mapset_overview::Tier;
use eframe::egui::{self, Align2, Color32, Direction, FontId, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

/// The distance from the window's edge to the title, the badges and the row buttons.
pub(crate) const INSET: f32 = 20.0;
/// The star rating's badge.
const BADGE: egui::Vec2 = vec2(44.0, 18.0);
/// The tier color at a row's left edge.
const EDGE_W: f32 = 4.0;
/// A row at least this high has room for the second line.
const TWO_LINES_H: f32 = 38.0;
/// How far under an unfolded row's top its name sits.
const OPEN_NAME_Y: f32 = 27.0;

/// The song, as the title shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Song {
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) creator: String,
    /// "174 BPM" or "120-180 BPM"; empty when unknown.
    pub(crate) bpm: String,
    pub(crate) length: Length,
}

/// How long a song is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Length {
    pub(crate) ms: f64,
    /// From osu!'s song list or the last object. The sound file is not read, or can't be.
    pub(crate) guessed: bool,
}

impl Length {
    /// "2:18", "~2:20" for a guess, nothing when unknown.
    pub(crate) fn text(self) -> String {
        match self {
            Length { ms, .. } if ms <= 0.0 => String::new(),
            Length { ms, guessed: true } => format!("~{}", minutes(ms)),
            Length { ms, .. } => minutes(ms),
        }
    }
}

/// Why a difficulty has no star rating. `listed`: osu!'s song list has this difficulty.
pub(crate) fn no_stars(listed: bool) -> &'static str {
    if listed {
        "No star rating is available for this difficulty in osu!'s song list."
    } else {
        "No star rating is available. Check the Songs folder in Preferences and open this mapset in osu! so it appears in the song list."
    }
}

/// "3:42".
pub(crate) fn minutes(ms: f64) -> String {
    let s = (ms.max(0.0) / 1000.0).floor() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The background behind the title: the picture cut to `rect`, dark at the left under the text and
/// fading into the screen at the bottom. Without a picture it is a plain dark band.
pub(crate) fn picture(painter: &Painter, rect: Rect, picture: &Picture, p: &Palette) {
    painter.rect_filled(rect, 0.0, p.chrome);
    if let Some((texture, size)) = picture.texture {
        painter.image(texture, rect, cover(size, rect.size()), Color32::WHITE.gamma_multiply(picture.shown));
    }
    let dark = |alpha: f32| p.canvas.gamma_multiply(alpha);
    // The title and the buttons stay readable on any picture.
    let text = Rect::from_min_size(rect.min, vec2(rect.width() * 0.32, rect.height()));
    painter.rect_filled(text, 0.0, dark(0.84));
    let fade = Rect::from_min_max(text.right_top(), pos2(rect.left() + rect.width() * 0.72, rect.bottom()));
    painter.add(Shape::gradient_rect(fade, Direction::LeftToRight, [dark(0.84), Color32::TRANSPARENT]));
    let foot = Rect::from_min_max(pos2(rect.left(), rect.bottom() - rect.height() * 0.45), rect.max);
    painter.add(Shape::gradient_rect(foot, Direction::TopDown, [Color32::TRANSPARENT, p.canvas]));
}

fn one_line(painter: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(16.0));
    painter.layout_job(job)
}

/// The title, and under it artist, mapper, BPM and length. Returns the bottom of the text.
pub(crate) fn song_title(painter: &Painter, rect: Rect, song: &Song, p: &Palette) -> f32 {
    let low = rect.height() < 140.0;
    let (size, top) = if low { (22.0, 10.0) } else { (32.0, 18.0) };
    let (left, width) = (rect.left() + INSET, rect.width() * 0.62);
    let title = one_line(painter, &song.title, theme::semibold(size), p.text, width);
    let mut y = rect.top() + top;
    let title_h = title.size().y;
    painter.galley(pos2(left, y), title, p.text);
    y += title_h + 1.0;
    let mapper = if song.creator.is_empty() { String::new() } else { format!("mapped by {}", song.creator) };
    let length = song.length.text();
    let mut x = left;
    let mut bottom = y;
    for (text, mono) in [(&song.artist, false), (&mapper, false), (&song.bpm, true), (&length, true)] {
        if text.is_empty() || x >= left + width - 24.0 {
            continue;
        }
        let font = if mono { FontId::monospace(13.0) } else { FontId::proportional(14.0) };
        let galley = one_line(painter, text, font, p.secondary, left + width - x);
        let at = pos2(x, y + if mono { 1.0 } else { 0.0 });
        x += galley.size().x + 16.0;
        bottom = bottom.max(at.y + galley.size().y);
        painter.galley(at, galley, p.secondary);
    }
    bottom
}

/// What a difficulty row says beside its lanes.
#[derive(Clone, Debug)]
pub(crate) struct Names<'a> {
    pub(crate) name: &'a str,
    pub(crate) detail: &'a str,
    /// Rounded (`rounded_stars`).
    pub(crate) stars: Option<f64>,
    pub(crate) tier: Tier,
    /// The main difficulty: a gold diamond in place of the rating.
    pub(crate) main: bool,
    /// The words at the right, with their color: "6 differences", "Up to 2:30".
    pub(crate) note: Option<(String, Color32)>,
    /// One name for each lane row, shown while the row is unfolded.
    pub(crate) lanes: &'a [String],
    pub(crate) open: f32,
}

/// Where a row's clickable things go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Places {
    /// The centre of the Listen button.
    pub(crate) listen: Pos2,
    /// The words at the right (empty when there are none).
    pub(crate) note: Rect,
    /// The left edge of the lane names.
    pub(crate) lanes_left: f32,
    /// The star rating; `None` for the main difficulty.
    pub(crate) badge: Option<Rect>,
    /// The bottom of the name and the line under it.
    pub(crate) names_bottom: f32,
}

/// The rim and edge color of a difficulty.
pub(crate) fn edge_color(tier: Tier, main: bool, p: &Palette) -> Color32 {
    match tier {
        _ if main => p.warning,
        Tier::ExpertPlus => crate::overview_screen::rows::EXPERT_PLUS_RIM,
        tier => crate::overview_screen::rows::tier_colors(tier).0,
    }
}

pub(crate) fn diamond(painter: &Painter, at: Pos2, r: f32, fill: Color32, stroke: Stroke) {
    let points = vec![at + vec2(0.0, -r), at + vec2(r, 0.0), at + vec2(0.0, r), at + vec2(-r, 0.0)];
    painter.add(egui::epaint::PathShape::convex_polygon(points, fill, stroke));
}

/// The names column of one row: `rect` is the column beside the row's lanes, without its volume
/// curve.
pub(crate) fn names(painter: &Painter, rect: Rect, n: &Names<'_>, p: &Palette) -> Places {
    let open = n.open.clamp(0.0, 1.0);
    painter.rect_filled(rect, 0.0, p.panel.lerp_to_gamma(p.control, open));
    let edge = Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(EDGE_W, rect.height() - 2.0));
    painter.rect_filled(edge, theme::RADIUS_MARK, edge_color(n.tier, n.main, p));
    // Folded: in the middle. Unfolded: at the top, beside the first lanes.
    let y = egui::lerp(rect.center().y..=rect.top() + OPEN_NAME_Y, open);
    // The second line grows in when a row gets high enough on its way from the list to the Overview.
    let second = ((rect.height() - TWO_LINES_H) / 6.0 + 1.0).clamp(0.0, 1.0);
    // The lane names push the words and the Listen button to the left.
    let widest = n.lanes.iter().map(|lane| painter.layout_no_wrap(lane.clone(), FontId::proportional(12.0), p.secondary).size().x).fold(0.0f32, f32::max);
    let lanes_w = if n.lanes.is_empty() { 0.0 } else { widest.min(rect.width() * 0.3) + 20.0 };
    let listen = pos2(rect.right() - 20.0 - lanes_w * open, y);
    let mut free = listen.x - 16.0;
    let note = n.note.as_ref().map_or(Rect::from_min_size(pos2(free, y), egui::Vec2::ZERO), |(text, color)| {
        let galley = one_line(painter, text, FontId::proportional(12.0), *color, rect.width() * 0.4);
        let at = Align2::RIGHT_CENTER.anchor_size(pos2(free, y), galley.size());
        painter.galley(at.min, galley, *color);
        at
    });
    free = note.left() - 10.0;
    let mut badge_at = None;
    let name_x = if n.main {
        diamond(painter, pos2(rect.left() + INSET + 6.0, y - 8.0 * second), 5.5, p.warning, Stroke::NONE);
        rect.left() + INSET + 20.0
    } else {
        let badge = Rect::from_center_size(pos2(rect.left() + INSET + BADGE.x * 0.5, y), BADGE);
        let (fill, ink) = crate::overview_screen::rows::tier_colors(n.tier);
        painter.rect_filled(badge, theme::RADIUS_SMALL, fill);
        let text = n.stars.map_or_else(|| "–".to_string(), |s| format!("{s:.2}★"));
        painter.text(badge.center(), Align2::CENTER_CENTER, text, theme::semibold(11.0), ink);
        badge_at = Some(badge);
        badge.right() + 10.0
    };
    let width = free - name_x;
    let name = one_line(painter, n.name, theme::semibold(14.0), p.text, width);
    let name_y = y - 8.0 * second;
    painter.galley(pos2(name_x, name_y - name.size().y * 0.5), name, p.text);
    if second > 0.0 && !n.detail.is_empty() {
        let ink = crate::schemes::text_on(p.muted, p.control).gamma_multiply(second);
        let detail = one_line(painter, n.detail, FontId::proportional(12.0), ink, width);
        painter.galley(pos2(name_x, y + 9.0 - detail.size().y * 0.5), detail, ink);
    }
    Places { listen, note, lanes_left: rect.right() - lanes_w, badge: badge_at, names_bottom: y + 17.0 }
}

/// The lane names at the right of an unfolded row, each beside its lane (`centre(i)`). Hidden
/// when the lanes are too close together to read them.
pub(crate) fn lane_names(painter: &Painter, right: f32, lanes: &[String], lane_h: f32, width: f32, centre: impl Fn(usize) -> f32, color: Color32) {
    if lane_h < 13.0 {
        return;
    }
    for (i, name) in lanes.iter().enumerate() {
        let galley = one_line(painter, name, FontId::proportional(12.0), color, width);
        painter.galley(pos2(right - 12.0 - galley.size().x, centre(i) - galley.size().y * 0.5), galley, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guessed_length_is_marked_and_both_round_the_same_way() {
        let text = |ms, guessed| Length { ms, guessed }.text();
        assert_eq!((text(138_900.0, false), text(140_100.0, true)), ("2:18".into(), "~2:20".into()));
        assert_eq!((text(138_900.0, true), text(0.0, true)), ("~2:18".into(), String::new()));
    }

    #[test]
    fn length_in_minutes() {
        assert_eq!([0.0, 59_999.0, 222_400.0, -5.0].map(minutes), ["0:00", "0:59", "3:42", "0:00"]);
    }

    fn draw(rect: Rect, open: f32, main: bool) -> Places {
        let mut places = None;
        let lanes = ["Soft whistle".to_string(), "Drum clap 3".to_string()];
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let n = Names {
                name: "Collab Extra with a very long difficulty name that never ends",
                detail: "1204 moments · someone",
                stars: Some(5.42),
                tier: Tier::Expert,
                main,
                note: Some(("107 missing".into(), Color32::RED)),
                lanes: &lanes,
                open,
            };
            places = Some(names(ui.painter(), rect, &n, &theme::DARK));
        });
        out.textures_delta.clear();
        places.unwrap()
    }

    #[test]
    fn the_right_side_moves_left_for_the_lane_names() {
        let rect = Rect::from_min_size(pos2(0.0, 100.0), vec2(340.0, 150.0));
        for main in [false, true] {
            let (folded, open) = (draw(rect, 0.0, main), draw(rect, 1.0, main));
            assert!(folded.listen.x > open.listen.x && open.listen.x < open.lanes_left);
            assert_eq!(folded.listen.y, rect.center().y);
            assert_eq!(open.listen.y, rect.top() + OPEN_NAME_Y);
            for places in [folded, open] {
                assert!(places.note.right() < places.listen.x - 8.0 && places.note.left() > rect.left() + 100.0);
            }
        }
    }
}
