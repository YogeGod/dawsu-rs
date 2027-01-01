//! The command palette, opened with Ctrl+K: every command of the editor's catalogue, found by label,
//! menu or shortcut, ranked by `score_match`.

use dawsu_application::Application;
use eframe::egui;

fn is_word_boundary(text: &[char], index: usize) -> bool {
    index == 0 || matches!(text[index - 1], ' ' | '/' | '-' | '·' | '+' | '…')
}

fn find(text: &[char], token: &[char]) -> Option<usize> {
    if token.is_empty() {
        return Some(0);
    }
    text.windows(token.len()).position(|w| w == token)
}

fn fuzzy_subsequence_score(text: &[char], token: &[char]) -> i64 {
    let (mut ti, mut score, mut consecutive, mut first) = (0, 0i64, 0i64, None);
    for (i, &c) in text.iter().enumerate() {
        if ti >= token.len() {
            break;
        }
        if c == token[ti] {
            first.get_or_insert(i);
            consecutive += 1;
            score += 10 + consecutive * 6 + if is_word_boundary(text, i) { 14 } else { 0 };
            ti += 1;
        } else {
            consecutive = 0;
        }
    }
    if ti < token.len() {
        return 0;
    }
    (score - first.unwrap_or(0) as i64 * 2).clamp(40, 280)
}

fn score_token(label: &[char], group: &[char], shortcuts: &str, token: &str) -> i64 {
    let tok: Vec<char> = token.chars().collect();
    if label == tok.as_slice() {
        return 1000;
    }
    if label.starts_with(&tok) {
        return 860 - (label.len() as i64).min(40);
    }
    if let Some(at) = find(label, &tok) {
        return if is_word_boundary(label, at) { 720 - at as i64 } else { 560 - (at as i64).min(60) };
    }
    let compact_shortcut: String = shortcuts.chars().filter(|c| !c.is_whitespace() && *c != '+').collect();
    let compact_token: String = token.chars().filter(|c| !c.is_whitespace() && *c != '+').collect();
    if !shortcuts.is_empty() && (shortcuts.contains(token) || (compact_token.chars().count() >= 2 && compact_shortcut.contains(&compact_token))) {
        return if shortcuts.starts_with(token) { 460 } else { 410 };
    }
    if group == tok.as_slice() {
        return 380;
    }
    if group.starts_with(&tok) {
        return 340;
    }
    if find(group, &tok).is_some() {
        return 300;
    }
    let sub = fuzzy_subsequence_score(label, &tok);
    if sub > 0 {
        return sub;
    }
    let combined: Vec<char> = group.iter().copied().chain([' ']).chain(label.iter().copied()).collect();
    let combined_sub = fuzzy_subsequence_score(&combined, &tok);
    if combined_sub > 0 {
        return (combined_sub as f64 * 0.75).round() as i64;
    }
    0
}

/// `scoreMatch`: how well `query` finds the command `label` in menu `group` with shortcuts `keys`;
/// 0 when it does not. An empty query matches everything (1).
pub fn score_match(label: &str, group: &str, keys: &[&str], query: &str) -> i64 {
    // Lowercase and whitespace follow Unicode; label and group positions count chars, not bytes.
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return 1;
    }
    let label_lower = label.to_lowercase();
    let bonus = if label_lower == query {
        400
    } else if label_lower.starts_with(&query) {
        220
    } else if label_lower.contains(&query) {
        100
    } else {
        0
    };
    let label: Vec<char> = label_lower.chars().collect();
    let group: Vec<char> = group.to_lowercase().chars().collect();
    let shortcuts = keys.join(" ").to_lowercase();
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let mut total = 0;
    for token in &tokens {
        let score = score_token(&label, &group, &shortcuts, token);
        if score <= 0 {
            return 0;
        }
        total += score;
    }
    (total as f64 / tokens.len() as f64).round() as i64 + bonus
}

/// One command the palette offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub label: String,
    pub group: String,
    pub keys: Vec<String>,
}

/// The catalogue's commands, each in the first menu that holds it (else "Commands").
pub fn entries(app: &Application) -> Vec<Entry> {
    app.shortcuts()
        .into_iter()
        .map(|(id, label, keys)| {
            let group = crate::menus_data::MENUS.iter().find(|(_, rows)| crate::menus_data::contains_command(rows, id)).map_or("Commands", |(title, _)| title);
            Entry { id: id.to_string(), label: label.to_string(), group: group.to_string(), keys }
        })
        .collect()
}

/// Names of windows that are gone, for mappers who look for them.
const OLD_NAMES: [(&str, &str); 1] = [("reviewOutput", "Copy hitsounds")];

/// `MAX_RECENT`: the palette remembers this many commands.
pub const MAX_RECENT: usize = 8;

/// With no query, the recent commands first (most recent first), then the rest in catalogue order;
/// with one, the matches best first, a recent one before an equal match.
pub fn rank<'a>(entries: &'a [Entry], query: &str, recent: &[String]) -> Vec<&'a Entry> {
    let query = query.trim();
    let recent_pos = |id: &str| recent.iter().position(|r| r == id).unwrap_or(usize::MAX);
    let mut scored: Vec<(i64, usize, usize, &Entry)> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let old_names = OLD_NAMES.iter().filter(|(id, _)| *id == e.id).map(|(_, name)| score_match(name, "", &[], query));
            let score = if query.is_empty() {
                1
            } else {
                score_match(&e.label, &e.group, &e.keys.iter().map(String::as_str).collect::<Vec<_>>(), query).max(old_names.max().unwrap_or(0))
            };
            (score, recent_pos(&e.id), i, e)
        })
        .filter(|(score, ..)| *score > 0)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    scored.into_iter().map(|(.., e)| e).collect()
}

/// `recordRecent`: the run command first, without repeats, at most `MAX_RECENT`.
pub fn record_recent(recent: &[String], id: &str) -> Vec<String> {
    if id.is_empty() {
        return recent.to_vec();
    }
    std::iter::once(id.to_string()).chain(recent.iter().filter(|r| *r != id).cloned()).take(MAX_RECENT).collect()
}

fn recent_file() -> std::path::PathBuf {
    crate::prefs::data::folder().join("palette-recent.json")
}

/// `readRecent`: the kept list, or none when it is missing or unreadable.
fn read_recent() -> Vec<String> {
    std::fs::read_to_string(recent_file())
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        .map(|list| list.into_iter().filter(|id| !id.is_empty()).take(MAX_RECENT).collect())
        .unwrap_or_default()
}

#[derive(Default)]
pub struct Palette {
    open: bool,
    query: String,
    selected: usize,
    recent: Vec<String>,
}

impl Palette {
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn open(&mut self) {
        *self = Palette { open: true, recent: read_recent(), ..Palette::default() };
    }
    pub fn close(&mut self) {
        self.open = false;
    }
}

/// Draws the palette while it is open; Enter runs the chosen command, Esc closes it.
pub fn show(ctx: &egui::Context, app: &mut Application, palette: &mut Palette) {
    if !palette.open {
        return;
    }
    let all = entries(app);
    let ranked = rank(&all, &palette.query, &palette.recent);
    let visible_len = ranked.len().min(40);
    palette.selected = palette.selected.min(visible_len.saturating_sub(1));
    let (enter, escape, down, up, pointer_moved) = ctx.input(|i| {
        (
            i.key_pressed(egui::Key::Enter),
            i.key_pressed(egui::Key::Escape),
            i.key_pressed(egui::Key::ArrowDown),
            i.key_pressed(egui::Key::ArrowUp),
            i.pointer.delta() != egui::Vec2::ZERO,
        )
    });
    if down {
        palette.selected = (palette.selected + 1).min(visible_len.saturating_sub(1));
    }
    if up {
        palette.selected = palette.selected.saturating_sub(1);
    }
    let p = crate::theme::palette();
    let mut run = None;
    let screen = ctx.content_rect();
    let top_y = (screen.height() * 0.13).clamp(48.0, 140.0);
    let list_max_h = (screen.height() * 0.54).clamp(180.0, 400.0);
    let modal = egui::Modal::new(egui::Id::unique("command-palette"))
        .backdrop_color(crate::theme::scrim())
        .area(egui::Area::new(egui::Id::unique("command-palette-area")).anchor(egui::Align2::CENTER_TOP, [0.0, top_y]))
        .frame(crate::theme::surface().inner_margin(0))
        .show(ctx, |ui| {
            let width = 560.0f32.min((screen.width() - 40.0).max(320.0));
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;

            let search_resp = egui::Frame::new()
                .fill(p.chrome)
                .corner_radius(egui::CornerRadius { nw: crate::theme::DIALOG, ne: crate::theme::DIALOG, sw: 0, se: 0 })
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(egui::vec2((width - 28.0).max(160.0), 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if let Some(tex) = crate::chrome::icon(ui.ctx(), "Search") {
                            let (ir, _) = ui.allocate_exact_size(egui::Vec2::splat(16.0), egui::Sense::hover());
                            ui.painter().image(tex.id(), ir, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), p.muted);
                        }
                        let esc_w = 34.0;
                        let clear_w = if palette.query.is_empty() { 0.0 } else { 26.0 };
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut palette.query)
                                .frame(egui::Frame::NONE)
                                .font(egui::FontId::proportional(14.0))
                                .hint_text("Type a command…")
                                .desired_width((ui.available_width() - esc_w - clear_w - 10.0).max(120.0)),
                        );
                        ui.ctx().accesskit_node_builder(edit.id, |b| b.set_label("Command palette search"));
                        edit.request_focus();
                        if edit.changed() {
                            palette.selected = 0;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::Frame::new()
                                .fill(p.canvas)
                                .stroke(egui::Stroke::new(1.0, p.border))
                                .corner_radius(crate::theme::RADIUS_SMALL)
                                .inner_margin(egui::Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.label(egui::RichText::new("Esc").size(10.0).monospace().color(p.muted));
                                });
                            if !palette.query.is_empty()
                                && ui
                                    .add(egui::Button::new(egui::RichText::new("×").size(12.0).color(p.secondary)).frame(false))
                                    .on_hover_text("Clear search")
                                    .clicked()
                            {
                                palette.query.clear();
                                palette.selected = 0;
                            }
                        });
                    });
                });
            let sr = search_resp.response.rect;
            ui.painter().line_segment([egui::pos2(sr.left(), sr.bottom() - 0.5), egui::pos2(sr.right(), sr.bottom() - 0.5)], egui::Stroke::new(1.0, p.border));

            egui::Frame::NONE.inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                ui.set_width((width - 12.0).max(160.0));
                egui::ScrollArea::vertical().id_salt("command-palette-list").max_height(list_max_h).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let row_w = ui.available_width();
                    let active_bg = active_row_fill(&p);
                    let active_group = crate::schemes::readable_ink(active_bg, &[p.muted, p.secondary, p.text]);
                    for (i, entry) in ranked.iter().take(40).enumerate() {
                        let active = i == palette.selected;
                        let is_recent = palette.recent.contains(&entry.id);
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, 34.0), egui::Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, &entry.label));
                        let fill = if active {
                            active_bg
                        } else if resp.hovered() {
                            p.hover
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        let stroke = if active { egui::Stroke::new(1.0, p.accent) } else { egui::Stroke::NONE };
                        let painter = ui.painter();
                        if fill != egui::Color32::TRANSPARENT || active {
                            painter.rect(rect, egui::CornerRadius::same(crate::theme::RADIUS_SMALL), fill, stroke, egui::StrokeKind::Inside);
                        }
                        let mut x = rect.left() + 10.0;
                        if active {
                            painter.circle_filled(egui::pos2(x + 3.0, rect.center().y), 3.0, p.accent);
                            x += 12.0;
                        }
                        let label_ink = if active { crate::schemes::text_on(p.text, active_bg) } else { p.text };
                        let label_g = painter.layout_no_wrap(entry.label.clone(), egui::FontId::proportional(13.0), label_ink);
                        painter.galley(egui::pos2(x, rect.center().y - label_g.size().y * 0.5), label_g.clone(), label_ink);
                        x += label_g.size().x + 8.0;
                        if is_recent {
                            let recent_ink = crate::schemes::text_on(p.accent, p.control);
                            let bg = painter.layout_no_wrap("Recent".into(), crate::theme::semibold(10.0), recent_ink);
                            let pr = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 9.0), egui::vec2(bg.size().x + 12.0, 18.0));
                            painter.rect_filled(pr, egui::CornerRadius::same(crate::theme::RADIUS_SMALL), p.control);
                            painter.galley(egui::pos2(pr.center().x - bg.size().x * 0.5, pr.center().y - bg.size().y * 0.5), bg, recent_ink);
                        }
                        let mut rx = rect.right() - 10.0;
                        if let Some(key) = entry.keys.first().filter(|k| !k.is_empty()) {
                            let kg = painter.layout_no_wrap(key.clone(), egui::FontId::monospace(11.0), p.secondary);
                            let kr =
                                egui::Rect::from_min_size(egui::pos2(rx - kg.size().x - 12.0, rect.center().y - 10.0), egui::vec2(kg.size().x + 12.0, 20.0));
                            painter.rect(
                                kr,
                                egui::CornerRadius::same(crate::theme::RADIUS_SMALL),
                                p.canvas,
                                egui::Stroke::new(1.0, p.border),
                                egui::StrokeKind::Inside,
                            );
                            painter.galley(egui::pos2(kr.center().x - kg.size().x * 0.5, kr.center().y - kg.size().y * 0.5), kg, p.secondary);
                            rx = kr.left() - 8.0;
                        }
                        let group_ink = if active { active_group } else { p.muted };
                        let gg = painter.layout_no_wrap(entry.group.clone(), egui::FontId::proportional(11.0), group_ink);
                        if rx - gg.size().x > x + 8.0 {
                            painter.galley(egui::pos2(rx - gg.size().x, rect.center().y - gg.size().y * 0.5), gg, group_ink);
                        }
                        if active && (up || down) {
                            resp.scroll_to_me(None);
                        }
                        if resp.hovered() && pointer_moved {
                            palette.selected = i;
                        }
                        if resp.clicked() {
                            run = Some(entry.id.clone());
                        }
                    }
                    if ranked.is_empty() {
                        ui.add_space(12.0);
                        ui.centered_and_justified(|ui| {
                            ui.label(egui::RichText::new("No matching commands").size(12.5).color(p.muted));
                        });
                    }
                });
            });
        });
    if modal.backdrop_response.clicked() {
        palette.open = false;
    }
    if enter {
        run = run.or_else(|| ranked.get(palette.selected).map(|e| e.id.clone()));
    }
    if let Some(id) = run {
        palette.open = false;
        palette.recent = record_recent(&palette.recent, &id);
        if let Ok(text) = serde_json::to_string(&palette.recent) {
            let _ = dawsu_foundation::safe_write::write_new(&recent_file(), text.as_bytes());
        }
        crate::input::run_command_with_clipboard(ctx, app, &id);
    } else if escape {
        palette.open = false;
    }
}

/// The active command row: the panel tinted toward the scheme's accent (Obsidian: close to #084266).
fn active_row_fill(p: &crate::theme::Palette) -> egui::Color32 {
    p.panel.lerp_to_gamma(p.accent, 0.3)
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/palette.rs"]
mod tests;
