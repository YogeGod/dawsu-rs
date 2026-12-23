//! Reusable type-to-filter & sort helper for long dropdown menus and combo lists.
//!
//! Works two ways without extra clicks:
//! - Pressing letters (`P`, `e`, `q`...) while any filterable popup is open filters & sorts
//!   entries immediately (prefix matches first, then word-start, then substring), even when no
//!   text box was clicked first.
//! - In `PopupCloseBehavior::CloseOnClickOutside` popups (`bar`), a visible search field and `×`
//!   clear button sit pinned above the `ScrollArea`; pressing `Esc` once clears the filter without
//!   closing the menu. In standard `ComboBox` popups (`chip`), a compact filter banner shows the
//!   live typed query and `Esc` clears it without swallowing click-to-pick behavior.

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, pos2, vec2};

#[derive(Clone, Default)]
struct FilterState {
    query: String,
    last_pass: u64,
}

fn active_pass_id() -> egui::Id {
    egui::Id::unique("dawsu-list-filter-active-pass")
}

/// True while a filterable dropdown popup rendered in the current or previous frame, so single-key
/// timeline and overview shortcuts stay paused while the user types to filter a list.
pub fn is_active(ctx: &egui::Context) -> bool {
    if !egui::Popup::is_any_open(ctx) {
        return false;
    }
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(active_pass_id())).is_some_and(|p| pass <= p.saturating_add(2))
}

fn mark_active(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(active_pass_id(), pass));
}

fn load_state(ctx: &egui::Context, state_id: egui::Id) -> FilterState {
    let pass = ctx.cumulative_pass_nr();
    let mut state: FilterState = ctx.data(|d| d.get_temp(state_id)).unwrap_or_default();
    if pass > state.last_pass.saturating_add(2) {
        state.query.clear();
    }
    state.last_pass = pass;
    state
}

fn save_state(ctx: &egui::Context, state_id: egui::Id, state: FilterState) {
    ctx.data_mut(|d| d.insert_temp(state_id, state));
}

/// A search box: the magnifier, your text, and a × that clears it. `width` is that of the whole box.
/// The answer is the text field; it says `changed` for the × too.
pub fn field(ui: &mut egui::Ui, id: Option<egui::Id>, query: &mut String, hint: &str, width: f32) -> egui::Response {
    let p = crate::theme::palette();
    let ring = |focused: bool| Stroke::new(1.0, if focused { p.accent_mark() } else { p.border });
    let line = ui.painter().add(egui::Shape::Noop);
    let shown = egui::Frame::new().inner_margin(egui::Margin::symmetric(7, 5)).show(ui, |ui| {
        ui.set_width(width - 14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let (at, _) = ui.allocate_exact_size(vec2(13.0, 13.0), egui::Sense::hover());
            crate::chrome::draw(ui, "Search", at.center(), 13.0, if query.is_empty() { p.muted } else { p.accent_text_on(p.canvas) });
            let clear = if query.is_empty() { 0.0 } else { 17.0 };
            let mut edit = egui::TextEdit::singleline(query)
                .desired_width((ui.available_width() - clear).max(40.0))
                .frame(egui::Frame::NONE)
                .align(egui::Align2::LEFT_CENTER)
                .hint_text(RichText::new(hint).size(12.0).color(p.muted));
            if let Some(id) = id {
                edit = edit.id(id);
            }
            let mut edit = ui.add(edit);
            ui.ctx().accesskit_node_builder(edit.id, |node| node.set_label(hint));
            if !query.is_empty() && ui.add(egui::Button::new(RichText::new("×").size(12.0).color(p.secondary)).frame(false)).on_hover_text("Clear").clicked() {
                query.clear();
                edit.mark_changed();
            }
            edit
        })
        .inner
    });
    let rect = shown.response.rect;
    let look = egui::epaint::RectShape::new(rect, crate::theme::CONTROL, p.canvas, ring(shown.inner.has_focus()), egui::StrokeKind::Inside);
    ui.painter().set(line, look);
    shown.inner
}

/// Interactive search bar for `CloseOnClickOutside` popups (`MenuButton` / `Popup::menu`).
/// Returns the normalized query string.
pub fn bar(ui: &mut egui::Ui, id_salt: impl std::hash::Hash + std::fmt::Debug, placeholder: &str) -> String {
    let ctx = ui.ctx().clone();
    mark_active(&ctx);
    let state_id = ui.make_persistent_id(("list-filter-state", &id_salt));
    let edit_id = ui.make_persistent_id(("list-filter-edit", &id_salt));
    let mut state = load_state(&ctx, state_id);

    let resp = field(ui, Some(edit_id), &mut state.query, placeholder, 202.0);
    let has_focus = resp.has_focus();
    if has_focus {
        if !state.query.is_empty() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            state.query.clear();
            resp.surrender_focus();
        }
    } else if !ctx.text_edit_focused() {
        capture_unfocused_keys(&ctx, &mut state.query);
    }

    let trimmed = state.query.trim().to_string();
    save_state(&ctx, state_id, state);
    ui.add_space(4.0);
    trimmed
}

/// Passive type-to-filter chip for standard `ComboBox` popups (never steals clicks or closes the
/// ComboBox when shown; captures typing automatically and clears on first `Esc`).
pub fn chip(ui: &mut egui::Ui, id_salt: impl std::hash::Hash + std::fmt::Debug, placeholder: &str) -> String {
    let ctx = ui.ctx().clone();
    mark_active(&ctx);
    let state_id = ui.make_persistent_id(("list-filter-state", &id_salt));
    let mut state = load_state(&ctx, state_id);
    if !ctx.text_edit_focused() {
        capture_unfocused_keys(&ctx, &mut state.query);
    }

    let p = crate::theme::palette();
    let active = !state.query.is_empty();
    let fill = if active { Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 28) } else { p.chrome };
    let stroke_col = if active { Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 110) } else { p.border };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke_col))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if let Some(tex) = crate::chrome::icon(ui.ctx(), "Search") {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().image(tex.id(), r, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), if active { p.accent_text() } else { p.muted });
                }
                if active {
                    ui.label(RichText::new(&state.query).size(11.5).strong().color(p.text));
                    ui.label(RichText::new("(Esc clears)").size(10.5).color(p.muted));
                } else {
                    ui.label(RichText::new(placeholder).size(11.0).color(p.muted));
                }
            });
        });

    let trimmed = state.query.trim().to_string();
    save_state(&ctx, state_id, state);
    ui.add_space(3.0);
    trimmed
}

/// Reads typed text, Backspace, and Escape directly from `ctx` even when no `TextEdit` is focused.
pub fn capture_unfocused_keys(ctx: &egui::Context, query: &mut String) {
    let has_text_event = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(s) if s.chars().any(|c| !c.is_control()))));
    let clear_on_esc = !query.is_empty();
    let mut consumed_esc = false;

    ctx.input_mut(|i| {
        let mut next = Vec::with_capacity(i.events.len());
        for ev in i.events.drain(..) {
            match ev {
                egui::Event::Text(ref s) if has_text_event => {
                    let mut kept = false;
                    for c in s.chars() {
                        if !c.is_control() && !(c == ' ' && query.is_empty()) {
                            query.push(c);
                            kept = true;
                        }
                    }
                    if !kept {
                        next.push(ev);
                    }
                }
                egui::Event::Key { key: egui::Key::Backspace, pressed: true, modifiers, .. } if !modifiers.ctrl && !modifiers.command && !modifiers.alt => {
                    query.pop();
                }
                egui::Event::Key { key: egui::Key::Escape, pressed: true, modifiers, .. } if clear_on_esc && modifiers == egui::Modifiers::NONE => {
                    consumed_esc = true;
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } if !modifiers.ctrl && !modifiers.command && !modifiers.alt => {
                    if let Some(ch) = key_to_char(key, modifiers.shift)
                        && !(ch == ' ' && query.is_empty())
                    {
                        if !has_text_event {
                            query.push(ch);
                        }
                    } else {
                        next.push(ev);
                    }
                }
                other => next.push(other),
            }
        }
        i.events = next;
    });

    if consumed_esc {
        query.clear();
    }
}

fn key_to_char(key: egui::Key, shift: bool) -> Option<char> {
    use egui::Key::*;
    let ch = match key {
        A => 'a',
        B => 'b',
        C => 'c',
        D => 'd',
        E => 'e',
        F => 'f',
        G => 'g',
        H => 'h',
        I => 'i',
        J => 'j',
        K => 'k',
        L => 'l',
        M => 'm',
        N => 'n',
        O => 'o',
        P => 'p',
        Q => 'q',
        R => 'r',
        S => 's',
        T => 't',
        U => 'u',
        V => 'v',
        W => 'w',
        X => 'x',
        Y => 'y',
        Z => 'z',
        Num0 => return Some(if shift { ')' } else { '0' }),
        Num1 => return Some(if shift { '!' } else { '1' }),
        Num2 => return Some(if shift { '@' } else { '2' }),
        Num3 => return Some(if shift { '#' } else { '3' }),
        Num4 => return Some(if shift { '$' } else { '4' }),
        Num5 => return Some(if shift { '%' } else { '5' }),
        Num6 => return Some(if shift { '^' } else { '6' }),
        Num7 => return Some(if shift { '&' } else { '7' }),
        Num8 => return Some(if shift { '*' } else { '8' }),
        Num9 => return Some(if shift { '(' } else { '9' }),
        Space => return Some(' '),
        Minus => return Some(if shift { '_' } else { '-' }),
        Period => return Some('.'),
        _ => return None,
    };
    Some(if shift { ch.to_ascii_uppercase() } else { ch })
}

fn is_token_boundary(ch: char) -> bool {
    matches!(ch, ' ' | '-' | '_' | '/' | '·' | '—' | '.' | '(' | ')' | '[')
}

fn match_rank(text_lower: &str, q_lower: &str) -> Option<u8> {
    if text_lower.starts_with(q_lower) {
        return Some(0);
    }
    let word_start = text_lower.char_indices().any(|(idx, ch)| idx > 0 && is_token_boundary(ch) && text_lower[idx + ch.len_utf8()..].starts_with(q_lower));
    if word_start {
        return Some(1);
    }
    if text_lower.contains(q_lower) {
        return Some(2);
    }
    let mut words = q_lower.split_whitespace();
    let first = words.next()?;
    if text_lower.contains(first) && words.all(|w| text_lower.contains(w)) {
        return Some(3);
    }
    None
}

/// Filters `items` by `query` and sorts matches with prefix hits first, then word-boundary hits,
/// then substrings (alphabetically within each tier). Empty queries return the original order.
pub fn filter_indices<T>(items: &[T], query: &str, label: impl Fn(&T) -> String) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..items.len()).collect();
    }
    let mut ranked: Vec<(u8, String, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let text = label(item).to_lowercase();
            match_rank(&text, &q).map(|rank| (rank, text, idx))
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    ranked.into_iter().map(|(_, _, idx)| idx).collect()
}

/// Empty-state label shown inside a filtered dropdown when nothing matches a non-empty `query`.
pub fn empty_notice(ui: &mut egui::Ui, query: &str) {
    if query.trim().is_empty() {
        return;
    }
    let p = crate::theme::palette();
    ui.label(RichText::new(format!("No matches for \"{query}\"")).small().color(p.muted));
}

/// Ensure PopupCloseBehavior is easy to keep aligned across menu call sites.
pub fn stay_open_menu_config() -> egui::containers::menu::MenuConfig {
    egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_indices_ranks_prefix_ahead_of_word_and_substring_and_handles_empty() {
        let items = ["Compressor", "FabFilter Pro-Q 3", "Parametric EQ", "Pitch Shifter", "Reverb"];
        assert_eq!(filter_indices(&items, "", |s| (*s).to_string()), vec![0, 1, 2, 3, 4]);
        let p_matches = filter_indices(&items, "p", |s| (*s).to_string());
        let p_labels: Vec<&str> = p_matches.iter().map(|&i| items[i]).collect();
        assert_eq!(p_labels, vec!["Parametric EQ", "Pitch Shifter", "FabFilter Pro-Q 3", "Compressor"]);

        let multi = filter_indices(&items, "fab q", |s| (*s).to_string());
        assert_eq!(multi, vec![1]);
    }

    #[test]
    fn capture_unfocused_keys_records_letters_backspace_and_escape() {
        let ctx = egui::Context::default();
        let mut query = String::new();
        ctx.run_ui(
            egui::RawInput {
                events: vec![
                    egui::Event::Key { key: egui::Key::P, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
                    egui::Event::Key { key: egui::Key::R, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
                ],
                ..Default::default()
            },
            |ui| {
                capture_unfocused_keys(ui.ctx(), &mut query);
            },
        )
        .textures_delta
        .clear();
        assert_eq!(query, "pr");

        ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Backspace,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                capture_unfocused_keys(ui.ctx(), &mut query);
            },
        )
        .textures_delta
        .clear();
        assert_eq!(query, "p");

        let mut esc_left = true;
        ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }],
                ..Default::default()
            },
            |ui| {
                capture_unfocused_keys(ui.ctx(), &mut query);
                esc_left = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
            },
        )
        .textures_delta
        .clear();
        assert_eq!(query, "");
        assert!(!esc_left, "first Escape must clear query without closing popup");
    }
}
