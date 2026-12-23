//! A closed song in the list: its picture, title and difficulties, and its hits on a strip as long
//! as the song. Diamonds are hitsounds, dots are objects after the last one.

use super::song::Facts;
use crate::map_scene::background::cover;
use crate::map_scene::paint::minutes;
use crate::overview_screen::marks::Look;
use crate::overview_screen::rows::{self, tier_colors};
use crate::overview_screen::view::View;
use crate::theme::{self, Palette};
use dawsu_application::mapset_overview::{DiffSummary, RowStatus, Tier};
use dawsu_application::mapset_peek::{MapState, MapsetPeek};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, TextureId, Vec2, pos2, vec2};

/// The picture at the left.
const THUMB: Vec2 = vec2(58.0, 34.0);
/// Every strip has this scale, so a longer strip is a longer song. A song longer than this fills
/// the window.
const FULL_MS: f64 = 6.0 * 60_000.0;
/// The room for the length after a full strip.
const LENGTH_W: f32 = 50.0;
/// The most difficulty bars.
const MAX_BARS: usize = 12;
const INSET: f32 = 16.0;

/// What a click on the row asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Click {
    /// Unfold it.
    Unfold,
    /// Unfold it and play its song.
    Listen,
    /// Open the mapset (a double-click), or the project.
    Open,
    /// Find the moved mapset or project.
    Locate,
}

pub(super) struct Row<'a> {
    pub(super) facts: &'a Facts,
    /// Under "Recent". A song can stand there and in the Songs folder on the same screen.
    pub(super) recent: bool,
    pub(super) peek: Option<&'a MapsetPeek>,
    pub(super) thumb: Option<(TextureId, [usize; 2])>,
    /// "Unsaved copy from …" in place of the artist.
    pub(super) unsaved: Option<String>,
    pub(super) place: Place,
    pub(super) busy: bool,
    pub(super) names_w: f32,
}

/// Whether the mapset is where it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Here,
    /// A project file: one click opens it.
    Project,
    /// Not known yet.
    Checking,
    /// A recent map that is gone from its folder.
    Moved,
    /// A mapset of the Songs folder without a difficulty.
    Gone,
}

/// The difficulty a closed row shows: the one with the hitsounds, else the one with the most hits.
fn shown(peek: &MapsetPeek) -> Option<&DiffSummary> {
    let from = peek.progress.from.as_ref().and_then(|path| peek.rows.iter().find(|row| &row.path == path));
    from.or_else(|| peek.rows.iter().filter(|row| row.status == RowStatus::Ready).max_by_key(|row| row.hits.len()))
}

pub(super) fn show(ui: &egui::Ui, tex: &mut rows::State, rect: Rect, row: &Row<'_>, p: &Palette) -> Option<Click> {
    let facts = row.facts;
    let id = egui::Id::unique(("song", row.recent, &facts.folder));
    let here = row.place == Place::Here;
    let clickable = (here || row.place == Place::Project) && !row.busy;
    let response = ui.interact(rect, id, if clickable { Sense::CLICK } else { Sense::hover() });
    let kind = if facts.is_project() { "Project" } else { "Song" };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, clickable, format!("{kind}: {}", facts.title)));
    let painter = ui.painter_at(rect);
    let y = rect.center().y;
    if response.hovered() && clickable {
        painter.rect_filled(rect, 0.0, p.text.gamma_multiply(0.04));
    }
    let thumb = Rect::from_min_size(pos2(rect.left() + INSET, y - THUMB.y * 0.5), THUMB);
    painter.rect_filled(thumb, theme::RADIUS_SMALL, p.control);
    if let Some((texture, [w, h])) = row.thumb {
        let uv = cover(vec2(w as f32, h as f32), THUMB);
        egui::Image::from_texture((texture, THUMB)).uv(uv).corner_radius(CornerRadius::same(theme::RADIUS_SMALL)).paint_at(ui, thumb);
    }
    if facts.is_project() {
        crate::chrome::draw(ui, "Package", thumb.center(), 16.0, p.muted);
    }
    // The right side of the names: Listen, and a bar for each difficulty.
    let names_right = rect.left() + row.names_w;
    let mut click = None;
    let mut right = names_right - 22.0;
    if here {
        if listen(ui, id.with("listen"), pos2(right, y), facts, row.busy, p) {
            click = Some(Click::Listen);
        }
        right = bars(&painter, pos2(right - 22.0, y), &facts.bars(row.peek), p) - 12.0;
    }
    let left = thumb.right() + 11.0;
    let line = |text: &str, font: FontId, color: Color32, y: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(16.0));
        let galley = painter.layout_job(job);
        painter.galley(pos2(left, y - galley.size().y * 0.5), galley, color);
    };
    let dim = if here || row.place == Place::Project { 1.0 } else { 0.6 };
    line(&facts.title, theme::semibold(14.0), p.text.gamma_multiply(dim), y - 8.0);
    match &row.unsaved {
        Some(text) => line(text, FontId::proportional(12.0), crate::schemes::text_on(p.warning, p.canvas), y + 9.0),
        None if row.place == Place::Moved && facts.is_project() => line("This project moved or was deleted", FontId::proportional(12.0), p.muted, y + 9.0),
        None if row.place == Place::Moved => line("This map moved or was deleted", FontId::proportional(12.0), p.muted, y + 9.0),
        None if row.place == Place::Gone => line("Not in the Songs folder anymore", FontId::proportional(12.0), p.muted, y + 9.0),
        None => line(&facts.byline(row.peek), FontId::proportional(12.0), p.muted, y + 9.0),
    }
    let lane = Rect::from_min_max(pos2(names_right, rect.top() + 5.0), pos2(rect.right(), rect.bottom() - 5.0));
    if row.place == Place::Moved {
        let locate = crate::overview_screen::button::Button { enabled: !row.busy, height: 26.0, ..crate::overview_screen::button::Button::new(LOCATE) };
        let at = pos2(names_right, y - 13.0);
        let tip = if facts.is_project() { "This project moved: find the file" } else { "This map moved: find its new folder" };
        if locate.show(ui, id.with("locate"), at, p).on_hover_text(tip).clicked() {
            click = Some(Click::Locate);
        }
        return click;
    }
    if here {
        strip(ui, &painter, tex, lane, facts, row.peek, p);
    }
    if row.place == Place::Project {
        return response.on_hover_text(dawsu_foundation::display_path(&facts.folder)).clicked().then_some(Click::Open);
    }
    if click.is_none() {
        if response.double_clicked() && crate::map_scene::first_click::both_now(ui) {
            click = Some(Click::Open);
        } else if response.clicked() {
            click = Some(Click::Unfold);
        }
    }
    click
}

/// Finds a moved map.
pub(super) const LOCATE: &str = "Locate…";

fn listen(ui: &egui::Ui, id: egui::Id, at: egui::Pos2, facts: &Facts, busy: bool, p: &Palette) -> bool {
    let rect = Rect::from_center_size(at, vec2(26.0, 26.0));
    let response = ui.interact(rect, id, if busy { Sense::hover() } else { Sense::CLICK });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !busy, format!("Listen: {}", facts.title)));
    if !busy && response.hovered() {
        crate::chrome::squircle_filled(ui.painter(), rect, theme::CONTROL, p.hover);
    }
    crate::chrome::draw(ui, "Volume2", at, 15.0, if busy { p.disabled } else { p.muted });
    response.on_hover_text("Listen from the preview point").clicked()
}

/// One bar for each difficulty in its color, right-aligned at `at`; hollow for a mode dawsu! can't
/// open. Returns the left edge.
fn bars(painter: &egui::Painter, at: egui::Pos2, bars: &[(Tier, bool)], p: &Palette) -> f32 {
    let mut right = at.x;
    let hidden = bars.len().saturating_sub(MAX_BARS);
    // The hardest ones when there are too many.
    for (tier, hollow) in bars[hidden..].iter().rev() {
        let bar = Rect::from_min_max(pos2(right - 5.0, at.y - 8.0), pos2(right, at.y + 8.0));
        let color = if *tier == Tier::ExpertPlus { rows::EXPERT_PLUS_RIM } else { tier_colors(*tier).0 };
        if *hollow {
            painter.rect_stroke(bar, theme::RADIUS_MARK, Stroke::new(1.0, color.gamma_multiply(0.8)), StrokeKind::Inside);
        } else {
            painter.rect_filled(bar, theme::RADIUS_MARK, color);
        }
        right -= 8.0;
    }
    if hidden > 0 {
        let text = painter.text(pos2(right - 2.0, at.y), Align2::RIGHT_CENTER, format!("+{hidden}"), FontId::proportional(11.0), p.muted);
        right = text.left();
    }
    right
}

/// The song as long as it is, brighter as far as it is hitsounded, with the hits on it.
fn strip(ui: &egui::Ui, painter: &egui::Painter, tex: &mut rows::State, lane: Rect, facts: &Facts, peek: Option<&MapsetPeek>, p: &Palette) {
    let Some(length) = facts.length(peek) else { return };
    let room = (lane.width() - LENGTH_W).max(40.0);
    let width = room * (length / FULL_MS).min(1.0) as f32;
    let clip = Rect::from_min_size(lane.min, vec2(width, lane.height()));
    painter.rect_filled(clip, theme::RADIUS_SMALL, p.text.gamma_multiply(0.035));
    let m = View::default().mapping(clip.left(), width, length);
    if let Some(peek) = peek {
        if let Some(last) = peek.progress.last_hitsound_ms.filter(|_| peek.progress.state != MapState::Checking) {
            // Done: the plain ending counts too.
            let to = if peek.progress.state == MapState::Done { length } else { last };
            let part = Rect::from_min_max(clip.min, pos2(m.x_of(to).min(clip.right()), clip.bottom()));
            painter.rect_filled(part, theme::RADIUS_SMALL, p.text.gamma_multiply(0.09));
        }
        if let Some(diff) = shown(peek) {
            let look = Look {
                pixels_per_point: ui.ctx().pixels_per_point(),
                radius: 2.6,
                guide: Color32::TRANSPARENT,
                missing: Color32::TRANSPARENT,
                different: Color32::TRANSPARENT,
                dot: p.muted.gamma_multiply(0.8),
                snap: true,
            };
            let (mesh, _) = tex.mesh(diff, None, clip.shrink2(vec2(0.0, 3.0)), &m, &look, None);
            painter.with_clip_rect(clip.expand2(vec2(3.0, 0.0)).intersect(painter.clip_rect())).add(egui::Shape::mesh(mesh));
        }
    }
    painter.text(pos2(clip.right() + 9.0, clip.center().y), Align2::LEFT_CENTER, minutes(length), FontId::monospace(12.0), p.muted);
}
