//! The row over the song list: Resume editing, the search box, stars, the sort order, the other
//! filters, and the folders.

use super::filters::{Filters, GROUPS, MODES, SORTS, STARS_MAX, star_value, stars_range_label};
use crate::overview_screen::button::{self, Button, Style};
use crate::theme::{self, Palette};
use dawsu_application::songs_filter::{CollectionSummary, GroupMode};
use eframe::egui::{self, FontId, Popup, PopupCloseBehavior, Rect, RichText, pos2, vec2};

pub(super) const HEIGHT: f32 = 43.0;
const PAD: f32 = 8.0;
const CONTROL_H: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ask {
    Resume,
    Refresh,
    Folders,
}

pub(super) struct Cx<'a> {
    pub(super) busy: bool,
    /// A map is open behind the list.
    pub(super) resume: bool,
    pub(super) collections: &'a [CollectionSummary],
    pub(super) reading: bool,
    /// The names column of the list: the search box ends there.
    pub(super) names_w: f32,
}

pub(super) fn search_id() -> egui::Id {
    egui::Id::unique("song-list-search")
}

/// `held`: the star range while a slider is dragged; the search runs when it is let go.
pub(super) fn show(ui: &mut egui::Ui, rect: Rect, filters: &mut Filters, held: &mut Option<(f64, f64)>, cx: &Cx<'_>, p: &Palette) -> Option<Ask> {
    ui.painter().rect_filled(rect, 0.0, p.chrome);
    let y = rect.center().y - CONTROL_H * 0.5;
    let mut ask = None;
    let mut left = rect.left() + PAD;
    if cx.resume {
        let button = Button { style: Style::Primary, enabled: !cx.busy, height: CONTROL_H, ..Button::new("Resume editing") };
        let response = button.show(ui, egui::Id::unique("resume-editing"), pos2(left, y), p).on_hover_text("Back to the open map");
        if response.clicked() {
            ask = Some(Ask::Resume);
        }
        left = response.rect.right() + PAD;
    }

    // From the right: folders, filters, sort, stars.
    let mut right = rect.right() - PAD;
    let square = |right: &mut f32| {
        let square = Rect::from_min_size(pos2(*right - 32.0, y), vec2(32.0, CONTROL_H));
        *right = square.left() - 6.0;
        square
    };
    let folders = button::icon(ui, square(&mut right), egui::Id::unique("song-list-folders"), "Folder", "Folders…", !cx.busy, p);
    if folders.on_hover_text("Songs folder and hitsound library").clicked() {
        ask = Some(Ask::Folders);
    }
    let at = square(&mut right);
    let more = button::icon(ui, at, egui::Id::unique("song-list-filters"), "ListFilter", "Filters", !cx.busy, p);
    let narrowed = filters.mode.is_some() || filters.hide_offline || !filters.collection.is_empty() || filters.group != GroupMode::None;
    if narrowed {
        ui.painter().circle_filled(at.right_top() + vec2(-6.0, 7.0), 3.5, p.accent);
    }
    let more = more.on_hover_text(if narrowed { "Mode, group, collection: some are set" } else { "Mode, group, collection, offline maps" });
    Popup::menu(&more).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        if menu(ui, filters, cx, p) {
            ask = Some(Ask::Refresh);
        }
    });

    let sort_w = 132.0;
    let sort = Rect::from_min_size(pos2(right - sort_w, y), vec2(sort_w, CONTROL_H));
    let mut sort_ui = ui.new_child(egui::UiBuilder::new().id_salt("song-list-sort").max_rect(sort).layout(egui::Layout::left_to_right(egui::Align::Center)));
    crate::controls::enabled_ui(&mut sort_ui, !cx.busy, |ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H;
        let shown = SORTS.iter().find(|s| s.0 == filters.sort).map_or("", |s| s.1);
        let combo = crate::controls::combo("start-sort").width(sort_w - 8.0).selected_text(shown).show_ui(ui, |ui| {
            for (value, label) in SORTS {
                ui.selectable_value(&mut filters.sort, value, label);
            }
        });
        combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, !cx.busy, format!("Sort by: {shown}")));
    });
    let sort_by = ui.painter().text(pos2(sort.left() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, "Sort by", FontId::proportional(12.0), p.muted);
    right = sort_by.left() - 12.0;

    let (min, max) = held.unwrap_or(filters.stars);
    let any = min <= 0.0 && max >= STARS_MAX;
    let text = if any { "Any stars".to_string() } else { format!("{}★", stars_range_label(min, max).replace("no limit", "10+")) };
    let stars = Button { style: if any { Style::Plain } else { Style::On }, enabled: !cx.busy, height: CONTROL_H, ..Button::new(&text) };
    let at = pos2(right - stars.width(ui), y);
    let stars = stars.show(ui, egui::Id::unique("song-list-stars"), at, p).on_hover_text("Show only songs with a difficulty in this star range");
    right = stars.rect.left() - 12.0;
    Popup::menu(&stars).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| star_menu(ui, filters, held, p));

    let end = (rect.left() + cx.names_w - 8.0).max(left + 200.0).min(right);
    search(ui, Rect::from_min_max(pos2(left, y), pos2(end, y + CONTROL_H)), filters, cx, p);
    ask
}

fn search(ui: &mut egui::Ui, rect: Rect, filters: &mut Filters, cx: &Cx<'_>, p: &Palette) {
    let focused = ui.memory(|m| m.has_focus(search_id()));
    crate::chrome::squircle(ui.painter(), rect, theme::CONTROL, p.canvas, egui::Stroke::new(1.0, if focused { p.accent } else { p.border }));
    crate::chrome::draw(ui, "Search", pos2(rect.left() + 17.0, rect.center().y), 14.0, p.muted);
    let has_text = !filters.query.is_empty();
    let area = Rect::from_min_max(pos2(rect.left() + 34.0, rect.top()), pos2(rect.right() - if has_text { 30.0 } else { 8.0 }, rect.bottom()));
    let mut inner =
        ui.new_child(egui::UiBuilder::new().id_salt("song-list-search-box").max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Center)));
    crate::controls::add_enabled(
        &mut inner,
        !cx.busy,
        egui::TextEdit::singleline(&mut filters.query)
            .id(search_id())
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(13.0))
            .hint_text("Search, or stars>5 bpm>180 length<3:00")
            .desired_width(f32::INFINITY),
    );
    if has_text {
        let at = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(22.0, 22.0));
        if button::icon(ui, at, egui::Id::unique("song-list-search-clear"), "Close", "Clear search", !cx.busy, p).clicked() {
            filters.query.clear();
        }
    }
}

fn star_menu(ui: &mut egui::Ui, filters: &mut Filters, held: &mut Option<(f64, f64)>, p: &Palette) {
    ui.set_width(230.0);
    let (mut min, mut max) = held.unwrap_or(filters.stars);
    let mut slider = |name: &str, value: &mut f64, to: f64| {
        ui.label(RichText::new(name).size(12.0).color(p.muted));
        ui.spacing_mut().slider_width = 220.0;
        crate::controls::slider(ui, value, 0.0..=to, |s| s.step_by(0.1).show_value(false))
    };
    let low = slider("From", &mut min, 10.0);
    let high = slider("To", &mut max, STARS_MAX);
    // The one that moves stops before the other.
    if low.changed() {
        min = min.min(star_value(max - 0.1));
    } else if high.changed() {
        max = max.max(star_value(min + 0.1));
    }
    ui.label(RichText::new(stars_range_label(min, max)).color(p.text));
    if low.changed() || high.changed() {
        *held = Some((min, max));
    }
    // The search runs once the slider is let go.
    if low.drag_stopped() || high.drag_stopped() || ((low.changed() || high.changed()) && !low.dragged() && !high.dragged()) {
        filters.stars = (min, max);
        *held = None;
    }
    if crate::chrome::secondary_button(ui, "Any stars", filters.stars != (0.0, STARS_MAX)).clicked() {
        filters.stars = (0.0, STARS_MAX);
        *held = None;
    }
}

/// Mode, group, collection and offline maps. `true`: read the Songs folder again.
fn menu(ui: &mut egui::Ui, filters: &mut Filters, cx: &Cx<'_>, p: &Palette) -> bool {
    use crate::controls::{Pick, pick_value};
    ui.set_width(340.0);
    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
    let title = |ui: &mut egui::Ui, text: &str| ui.label(RichText::new(text).size(12.0).color(p.muted));
    title(ui, "Mode");
    pick_value(ui, Pick::SMALL.wrapped(), &mut filters.mode, &MODES.map(|(value, label)| (value, label, "")));
    let converts = crate::chrome::switch_row(ui, &mut filters.converts, "Show converted maps", filters.mode.is_some());
    converts.on_hover_text("Also list osu! maps converted to this mode").on_disabled_hover_text("Pick a mode first");
    title(ui, "Group by");
    pick_value(ui, Pick::SMALL.wrapped(), &mut filters.group, &GROUPS.map(|(value, label)| (value, label, "")));
    if !cx.collections.is_empty() || !filters.collection.is_empty() {
        title(ui, "Collection");
        egui::ScrollArea::vertical().id_salt("start-collection").max_height(150.0).show(ui, |ui| {
            ui.selectable_value(&mut filters.collection, String::new(), "All mapsets");
            if !filters.collection.is_empty() && !cx.collections.iter().any(|c| c.name == filters.collection) {
                let _ = ui.selectable_label(true, format!("{} (not found)", filters.collection));
            }
            for c in cx.collections {
                ui.selectable_value(&mut filters.collection, c.name.clone(), format!("{} ({})", c.name, c.count));
            }
        });
    }
    ui.separator();
    crate::chrome::switch_row(ui, &mut filters.hide_offline, "Hide offline maps", true)
        .on_hover_text("Hide mapsets that were never submitted to osu!: test maps and maps that only exist on this computer");
    let mut refresh = false;
    ui.horizontal(|ui| {
        refresh = crate::chrome::secondary_button(ui, if cx.reading { "Indexing…" } else { "Refresh" }, !cx.reading)
            .on_hover_text("Reads the Songs folder again")
            .clicked();
        if !filters.names().is_empty() && crate::chrome::secondary_button(ui, "Clear filters", true).clicked() {
            filters.clear();
        }
    });
    refresh
}
