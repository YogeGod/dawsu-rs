//! The Mixer's volume input: the dB readout under a fader takes a typed value (click, type,
//! Enter sets it, Escape or clicking away leaves it), and Shift+click on a fader or its readout
//! resets the volume to 0 dB.

use eframe::egui::{self, Align2, Color32, FontId, Rect};

/// The gain Shift+click resets to: 0 dB, held to the fader's range.
pub fn unity_gain(min: f64, max: f64) -> f64 {
    1f64.clamp(min, max)
}

/// Whether this frame's click was a Shift+click (the held keys, or the click's own modifiers).
pub fn shift_click(ui: &egui::Ui) -> bool {
    ui.input(|i| i.modifiers.shift || i.events.iter().any(|e| matches!(e, egui::Event::PointerButton { modifiers, .. } if modifiers.shift)))
}

/// `parseDb`: typed text to a gain in `min..=max`: "-6", "−3.5 dB", "+2". "-inf", "−∞" and
/// anything under -60 dB (the fader's bottom) give `min`. `None` when the text is no number.
pub fn parse_db(text: &str, min: f64, max: f64) -> Option<f64> {
    let lower = text.trim().replace('−', "-").to_ascii_lowercase();
    let t = lower.strip_suffix("db").unwrap_or(&lower).trim();
    if matches!(t, "-inf" | "-∞" | "-infinity") {
        return Some(min);
    }
    let db: f64 = t.parse().ok().filter(|d: &f64| !d.is_nan())?;
    if db < -60.0 {
        return Some(min);
    }
    Some(super::to_gain(db.min(60.0)).clamp(min, max))
}

/// The text the readout starts typing from: the gain in dB, or nothing for silence.
fn edit_text(gain: f64) -> String {
    let db = super::to_db(gain);
    if db.is_finite() { format!("{:.2}", if db.abs() < 0.005 { 0.0 } else { db }) } else { String::new() }
}

/// The dB readout box at `rect` for the strip `name`. Returns the gain to set: a typed value on
/// Enter, or 0 dB on Shift+click.
pub fn readout(ui: &mut egui::Ui, rect: Rect, id: egui::Id, name: &str, gain: f64, (min, max): (f64, f64), font: f32) -> Option<f64> {
    let p = &crate::theme::palette();
    let edit_id = id.with("edit");
    let text_id = id.with("text");
    if let Some((mut text, first)) = ui.data(|d| d.get_temp::<(String, bool)>(edit_id)) {
        let label = format!("{name} volume value");
        let resp = ui.put(
            rect,
            egui::TextEdit::singleline(&mut text)
                .id(text_id)
                .font(FontId::monospace(font))
                .align(egui::Align2::CENTER_CENTER)
                .margin(egui::vec2(2.0, 0.0))
                .desired_width(rect.width()),
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &label));
        if first {
            resp.request_focus();
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), text_id) {
                let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), text_id);
            }
            ui.data_mut(|d| d.insert_temp(edit_id, (text, false)));
            return None;
        }
        let (enter, escape) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if resp.lost_focus() || !resp.has_focus() || escape {
            ui.data_mut(|d| d.remove::<(String, bool)>(edit_id));
            return if enter && !escape { parse_db(&text, min, max) } else { None };
        }
        ui.data_mut(|d| d.insert_temp(edit_id, (text, false)));
        return None;
    }
    let tip = format!("{name} volume");
    let resp = ui.interact(rect, id, egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
    if resp.hovered() {
        ui.painter().rect_filled(rect, crate::theme::RADIUS_SMALL, Color32::from_black_alpha(115));
    }
    let mut value = super::db_text(gain);
    if id == ui.scope_id().with("master-db") {
        value.push_str(" dB");
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, value, FontId::monospace(font), p.text);
    let resp = resp.on_hover_text("Click to type a volume in dB\nShift+click: 0 dB");
    if !resp.clicked() {
        return None;
    }
    if shift_click(ui) {
        return Some(unity_gain(min, max));
    }
    ui.data_mut(|d| d.insert_temp(edit_id, (edit_text(gain), true)));
    ui.ctx().request_repaint();
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_db_text_maps_to_a_gain_in_range() {
        let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-9);
        assert!(near(parse_db("-6", 0.0, 2.0), 10f64.powf(-0.3)));
        assert!(near(parse_db(" −6 dB ", 0.0, 2.0), 10f64.powf(-0.3)));
        assert!(near(parse_db("+3", 0.0, 1.0), 1.0), "held to the top");
        assert!(near(parse_db("0", 0.2, 1.0), 1.0));
        assert!(near(parse_db("-inf", 0.2, 1.0), 0.2), "-inf is the minimum");
        assert!(near(parse_db("−∞", 0.0, 2.0), 0.0));
        assert!(near(parse_db("-90", 0.0, 2.0), 0.0), "under -60 dB is the minimum");
        assert!(near(parse_db("-59", 0.2, 1.0), 0.2), "held to the bottom");
        assert_eq!(parse_db("loud", 0.0, 2.0), None);
        assert_eq!(parse_db("", 0.0, 2.0), None);
        assert_eq!(parse_db("NaN", 0.0, 2.0), None);
        assert!(near(parse_db("inf", 0.0, 2.0), 2.0), "+inf holds to the top");
        assert_eq!(unity_gain(0.2, 1.0), 1.0);
        assert_eq!(unity_gain(0.0, 2.0), 1.0);
        assert_eq!(edit_text(1.0), "0.00");
        assert_eq!(edit_text(0.0), "");
    }
}
