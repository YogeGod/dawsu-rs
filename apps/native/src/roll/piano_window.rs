//! Compact draggable `Alt+K` 1-octave visual piano window for Keysounds mode.
//!
//! Two integrated tabs in one small floating window:
//! - **Play**: live musical-typing illumination (`roll.held`), click/glissando audition + Tap Record.
//! - **Scale**: clickable 1-octave scale mask editor synced live with the piano roll & Fold rows
//!   (left-click toggles pitch class, right-click or `Shift+Click` sets the scale root).

use super::Roll;
use crate::keysounds as ks;
use dawsu_application::Application;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, pos2, vec2};

const WHITE_PCS: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
const BLACK_SPEC: [(u8, f32); 5] = [(1, 0.68), (3, 1.72), (6, 3.68), (8, 4.70), (10, 5.72)];
const KEYCAPS: [&str; 12] = ["A", "W", "S", "E", "D", "F", "T", "G", "Y", "H", "U", "J"];

/// Active mode tab inside the compact `Alt+K` piano window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PianoTab {
    #[default]
    Play,
    Scale,
}

/// Stable `egui::Id` for the floating `Alt+K` piano window (shared with `lib.rs` `over_graph` exemption).
pub fn piano_window_id() -> egui::Id {
    egui::Id::unique("ks-musical-typing-piano")
}

/// Computes the 12 key rectangles `(pitch_class, rect, is_black)` inside `canvas`.
pub(crate) fn key_rects(canvas: Rect) -> [(u8, Rect, bool); 12] {
    let slot_w = canvas.width() / 7.0;
    let black_w = slot_w * 0.62;
    let black_h = canvas.height() * 0.58;

    let mut out = [(0u8, Rect::NOTHING, false); 12];
    for (slot, &pc) in WHITE_PCS.iter().enumerate() {
        let x0 = canvas.left() + slot as f32 * slot_w + 1.5;
        let x1 = canvas.left() + (slot + 1) as f32 * slot_w - 1.5;
        out[usize::from(pc)] = (pc, Rect::from_min_max(pos2(x0, canvas.top()), pos2(x1, canvas.bottom())), false);
    }
    for (pc, offset) in BLACK_SPEC {
        let x0 = canvas.left() + offset * slot_w;
        out[usize::from(pc)] = (pc, Rect::from_min_size(pos2(x0, canvas.top()), vec2(black_w, black_h)), true);
    }
    out
}

/// Hit-tests `pos` against the 1-octave keyboard, checking black keys before white keys.
pub(crate) fn hit_key(canvas: Rect, pos: Pos2) -> Option<u8> {
    if !canvas.contains(pos) {
        return None;
    }
    let rects = key_rects(canvas);
    for &(pc, rect, is_black) in &rects {
        if is_black && rect.contains(pos) {
            return Some(pc);
        }
    }
    for &(pc, rect, is_black) in &rects {
        if !is_black && rect.contains(pos) {
            return Some(pc);
        }
    }
    None
}

fn mode_pill(ui: &mut egui::Ui, label: &str, access_label: &str, active: bool) -> egui::Response {
    let palette = crate::theme::palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(52.0, 24.0), Sense::click());
    let fill = if active {
        if resp.hovered() { palette.focus } else { palette.accent }
    } else if resp.hovered() {
        palette.hover
    } else {
        palette.control
    };
    let ink = if active { palette.accent_ink } else { palette.secondary };
    ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(11.5), ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, access_label));
    resp
}

fn mini_btn(ui: &mut egui::Ui, label: &str, access_label: &str, w: f32) -> egui::Response {
    let palette = crate::theme::palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    let fill = if resp.hovered() { palette.hover } else { palette.control };
    ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(11.5), palette.secondary);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, access_label));
    resp
}

/// Renders the compact floating `Alt+K` 1-octave piano window when Musical Typing is active.
pub fn show(ctx: &egui::Context, app: &mut Application, roll: &mut Roll) {
    let palette = crate::theme::palette();
    if !roll.typing.enabled {
        if let Some(pitch) = roll.piano_mouse_pitch.take() {
            roll.release_live_source(app, super::HoldSource::PianoWindow(pitch));
        }
        return;
    }

    let content = ctx.content_rect();
    let default_pos = pos2((content.center().x - 163.0).max(content.left() + 12.0), (content.bottom() - 210.0).max(content.top() + 80.0));
    let frame = crate::theme::surface().inner_margin(10);

    let mut close_now = false;
    egui::Window::new("Musical Typing Piano")
        .id(piano_window_id())
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .movable(true)
        .constrain(true)
        .default_pos(default_pos)
        .frame(frame)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 8.0);

            // 1. Compact top bar: Play | Scale segmented pills, octave stepper, velocity, close.
            ui.horizontal(|ui| {
                if mode_pill(ui, "Play", "Play mode", roll.piano_tab == PianoTab::Play)
                    .on_hover_text("Play and audition notes (live keyboard illumination)")
                    .clicked()
                {
                    roll.piano_tab = PianoTab::Play;
                }
                if mode_pill(ui, "Scale", "Scale mode", roll.piano_tab == PianoTab::Scale)
                    .on_hover_text("Click keys to customize the active scale; right-click or Shift+click sets the root")
                    .clicked()
                {
                    roll.piano_tab = PianoTab::Scale;
                }

                ui.add_space(6.0);
                if mini_btn(ui, "−", "Octave down", 20.0).on_hover_text("Octave down (Z)").clicked() {
                    roll.release_typing_holds(app);
                    roll.typing.base_pitch = ks::clamp_base_pitch(f64::from(roll.typing.base_pitch) - 12.0);
                }
                let oct = ks::octave_label(f64::from(roll.typing.base_pitch));
                ui.label(RichText::new(oct).size(11.5).family(crate::theme::semi_family()).color(palette.secondary));
                if mini_btn(ui, "+", "Octave up", 20.0).on_hover_text("Octave up (X)").clicked() {
                    roll.release_typing_holds(app);
                    roll.typing.base_pitch = ks::clamp_base_pitch(f64::from(roll.typing.base_pitch) + 12.0);
                }

                ui.add_space(4.0);
                let mut vel = i32::from(roll.typing.velocity);
                let vel_resp = ui.add_sized(vec2(46.0, 22.0), egui::DragValue::new(&mut vel).range(1..=127).speed(0.5).prefix("v"));
                if vel_resp.changed() {
                    roll.typing.velocity = ks::clamp_velocity(f64::from(vel));
                }
                vel_resp.on_hover_text("Note velocity (C / V)");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // The X is higher than the row: it takes the space above and below it.
                    let (at, _) = ui.allocate_exact_size(vec2(crate::chrome::CLOSE, 22.0), Sense::hover());
                    let x = egui::Rect::from_center_size(at.center(), egui::Vec2::splat(crate::chrome::CLOSE));
                    if crate::chrome::close_at(ui, x, Sense::click(), "Close piano", "Close Musical Typing piano (Alt+K or Esc)").clicked() {
                        close_now = true;
                    }
                });
            });

            // 2. 1-octave piano canvas (7 white keys + 5 recessed black keys).
            let (canvas, resp) = ui.allocate_exact_size(vec2(304.0, 112.0), Sense::click_and_drag());
            let hover_pc = resp.hover_pos().and_then(|p| hit_key(canvas, p));
            let base = roll.typing.base_pitch;

            match roll.piano_tab {
                PianoTab::Play => {
                    let (primary_down, primary_pressed) = ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_pressed()));
                    let hovered_pc = if primary_down && (resp.is_pointer_button_down_on() || resp.dragged()) {
                        resp.interact_pointer_pos().and_then(|p| hit_key(canvas, p))
                    } else if primary_pressed && resp.hovered() {
                        resp.hover_pos().and_then(|p| hit_key(canvas, p))
                    } else {
                        None
                    };
                    if let Some(pc) = hovered_pc {
                        let pitch = base.saturating_add(pc).min(127);
                        if roll.piano_mouse_pitch != Some(pitch) {
                            if let Some(prev) = roll.piano_mouse_pitch.take() {
                                roll.release_live_source(app, crate::roll::HoldSource::PianoWindow(prev));
                            }
                            roll.piano_mouse_pitch = Some(pitch);
                            roll.press_live_note(app, crate::roll::HoldSource::PianoWindow(pitch), pitch, roll.typing.velocity);
                        }
                        if !primary_down && let Some(prev) = roll.piano_mouse_pitch.take() {
                            roll.release_live_source(app, crate::roll::HoldSource::PianoWindow(prev));
                        }
                    } else if let Some(prev) = roll.piano_mouse_pitch.take() {
                        roll.release_live_source(app, crate::roll::HoldSource::PianoWindow(prev));
                    }
                }
                PianoTab::Scale => {
                    if let Some(prev) = roll.piano_mouse_pitch.take() {
                        roll.release_live_source(app, crate::roll::HoldSource::PianoWindow(prev));
                    }
                    if resp.clicked()
                        && let Some(pc) = resp.interact_pointer_pos().and_then(|p| hit_key(canvas, p))
                    {
                        if ui.input(|i| i.modifiers.shift) {
                            roll.set_scale_root_pitch_class(pc);
                        } else {
                            roll.toggle_scale_pitch_class(pc);
                            if app.preferences().audition {
                                let pitch = base.saturating_add(pc).min(127);
                                roll.preview(app, pitch, 80);
                            }
                        }
                    } else if resp.secondary_clicked()
                        && let Some(pc) = resp.interact_pointer_pos().and_then(|p| hit_key(canvas, p))
                    {
                        roll.set_scale_root_pitch_class(pc);
                    }
                }
            }

            let scale_mask = roll.active_scale_mask();
            let non_chromatic = scale_mask != 0x0FFF;
            let rects = key_rects(canvas);
            let painter = ui.painter();

            let is_pc_active = |pc: u8| -> bool {
                match roll.piano_tab {
                    PianoTab::Play => {
                        let pitch = base.saturating_add(pc).min(127);
                        roll.piano_mouse_pitch == Some(pitch)
                            || roll.is_pitch_held(pitch)
                            || roll.held.iter().any(|code| ks::pitch_for_code(code, f64::from(base)) == Some(pitch))
                    }
                    PianoTab::Scale => (scale_mask >> pc) & 1 == 1,
                }
            };

            // Paint white keys first.
            for &pc in &WHITE_PCS {
                let (_, rect, _) = rects[usize::from(pc)];
                let active = is_pc_active(pc);
                let hovered = hover_pc == Some(pc);
                let fill = match (active, hovered) {
                    (true, true) => palette.focus,
                    (true, false) => palette.accent,
                    (false, true) => palette.selected,
                    (false, false) => palette.major,
                };
                painter.rect_filled(
                    rect,
                    CornerRadius {
                        nw: crate::theme::RADIUS_SMALL,
                        ne: crate::theme::RADIUS_SMALL,
                        sw: crate::theme::RADIUS_SMALL,
                        se: crate::theme::RADIUS_SMALL,
                    },
                    fill,
                );

                let in_scale = (scale_mask >> pc) & 1 == 1;
                if roll.piano_tab == PianoTab::Play && non_chromatic && in_scale && !active {
                    let bar = Rect::from_min_max(pos2(rect.left() + 4.0, rect.bottom() - 3.5), pos2(rect.right() - 4.0, rect.bottom() - 1.0));
                    painter.rect_filled(bar, CornerRadius::same(crate::theme::RADIUS_MARK), palette.accent.gamma_multiply(0.65));
                }

                let ink = if active { palette.accent_ink } else { palette.secondary };
                painter.text(pos2(rect.center().x, rect.bottom() - 13.0), Align2::CENTER_CENTER, ks::NAMES[usize::from(pc)], crate::theme::semibold(11.0), ink);
                if roll.piano_tab == PianoTab::Play {
                    let cap_ink = if active { palette.accent_ink.gamma_multiply(0.75) } else { palette.secondary.gamma_multiply(0.65) };
                    painter.text(
                        pos2(rect.center().x, rect.bottom() - 28.0),
                        Align2::CENTER_CENTER,
                        KEYCAPS[usize::from(pc)],
                        FontId::proportional(9.0),
                        cap_ink,
                    );
                }
                if pc == roll.scale_root && (roll.piano_tab == PianoTab::Scale || non_chromatic) {
                    let dot_y = if roll.piano_tab == PianoTab::Scale { rect.bottom() - 26.0 } else { rect.bottom() - 39.0 };
                    painter.circle_filled(pos2(rect.center().x, dot_y), 2.6, Color32::WHITE);
                }
            }

            // Paint black keys on top with a dark 2.5 px recessed cutout border.
            for (pc, _) in BLACK_SPEC {
                let (_, rect, _) = rects[usize::from(pc)];
                let cutout = Rect::from_min_max(pos2(rect.left() - 2.5, rect.top()), pos2(rect.right() + 2.5, rect.bottom() + 2.5));
                painter.rect_filled(cutout, CornerRadius { nw: 0, ne: 0, sw: crate::theme::RADIUS_SMALL, se: crate::theme::RADIUS_SMALL }, palette.panel);

                let active = is_pc_active(pc);
                let hovered = hover_pc == Some(pc);
                let fill = match (active, hovered) {
                    (true, true) => palette.focus,
                    (true, false) => palette.accent,
                    (false, true) => palette.control,
                    (false, false) => palette.canvas,
                };
                painter.rect_filled(
                    rect,
                    CornerRadius {
                        nw: crate::theme::RADIUS_MARK,
                        ne: crate::theme::RADIUS_MARK,
                        sw: crate::theme::RADIUS_SMALL,
                        se: crate::theme::RADIUS_SMALL,
                    },
                    fill,
                );

                let in_scale = (scale_mask >> pc) & 1 == 1;
                if roll.piano_tab == PianoTab::Play && non_chromatic && in_scale && !active {
                    let bar = Rect::from_min_max(pos2(rect.left() + 3.0, rect.bottom() - 3.0), pos2(rect.right() - 3.0, rect.bottom() - 1.0));
                    painter.rect_filled(bar, CornerRadius::same(crate::theme::RADIUS_MARK), palette.accent.gamma_multiply(0.65));
                }

                let ink = if active { palette.accent_ink } else { palette.muted };
                painter.text(pos2(rect.center().x, rect.bottom() - 11.0), Align2::CENTER_CENTER, ks::NAMES[usize::from(pc)], crate::theme::semibold(9.5), ink);
                if roll.piano_tab == PianoTab::Play {
                    let cap_ink = if active { palette.accent_ink.gamma_multiply(0.75) } else { palette.muted.gamma_multiply(0.7) };
                    painter.text(pos2(rect.center().x, rect.top() + 12.0), Align2::CENTER_CENTER, KEYCAPS[usize::from(pc)], FontId::proportional(8.5), cap_ink);
                }
                if pc == roll.scale_root && (roll.piano_tab == PianoTab::Scale || non_chromatic) {
                    painter.circle_filled(pos2(rect.center().x, rect.bottom() - 23.0), 2.3, Color32::WHITE);
                }
            }

            if let Some(pc) = hover_pc {
                let note_name = ks::NAMES[usize::from(pc)];
                let tip = match roll.piano_tab {
                    PianoTab::Play => {
                        let pitch = base.saturating_add(pc).min(127);
                        format!("{} ({}): click or press {} to play", ks::pitch_name(pitch), note_name, KEYCAPS[usize::from(pc)])
                    }
                    PianoTab::Scale => format!("{note_name}: click to toggle in scale, right-click or Shift+click to set root"),
                };
                resp.on_hover_text(tip);
            }

            // 3. Compact footer hint + Fold toggle in Scale mode.
            ui.horizontal(|ui| match roll.piano_tab {
                PianoTab::Play => {
                    ui.label(RichText::new("A–' play · Z/X oct · C/V vel · Esc close").size(10.5).color(palette.secondary));
                }
                PianoTab::Scale => {
                    let root = ks::NAMES[usize::from(roll.scale_root % 12)];
                    let scale_name = roll.scale_display_name();
                    ui.label(RichText::new(format!("{root} {scale_name} · Right-click root")).size(10.5).color(palette.secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_fold = !roll.is_chromatic_scale();
                        let active = roll.fold && can_fold;
                        crate::controls::enabled_ui(ui, can_fold, |ui| {
                            let (rect, fold_resp) = ui.allocate_exact_size(vec2(42.0, 20.0), Sense::click());
                            let fill = if active {
                                palette.accent
                            } else if fold_resp.hovered() && can_fold {
                                palette.hover
                            } else {
                                palette.control
                            };
                            let ink = if active {
                                palette.accent_ink
                            } else if can_fold {
                                palette.secondary
                            } else {
                                palette.muted.gamma_multiply(0.55)
                            };
                            ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
                            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Fold", crate::theme::semibold(10.5), ink);
                            fold_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, can_fold, active, "Fold rows"));
                            if fold_resp.on_hover_text("Fold piano roll rows to active scale").clicked() {
                                roll.fold = !roll.fold;
                            }
                        });
                    });
                }
            });
        });

    if close_now {
        if roll.typing.enabled {
            roll.toggle_typing(app);
        }
        if let Some(prev) = roll.piano_mouse_pitch.take() {
            roll.release_live_source(app, crate::roll::HoldSource::PianoWindow(prev));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_key_prioritizes_black_keys_over_white_keys() {
        let canvas = Rect::from_min_size(pos2(10.0, 20.0), vec2(304.0, 112.0));
        let rects = key_rects(canvas);
        // Center of C# (pc = 1) overlaps the C/D white-key seam and must hit C#.
        let c_sharp_center = rects[1].1.center();
        assert_eq!(hit_key(canvas, c_sharp_center), Some(1));
        // Below the black key height on the first white key must hit C (pc = 0).
        let c_lower = pos2(rects[0].1.center().x, canvas.bottom() - 10.0);
        assert_eq!(hit_key(canvas, c_lower), Some(0));
        // Outside canvas returns None.
        assert_eq!(hit_key(canvas, pos2(0.0, 0.0)), None);
    }

    #[test]
    fn custom_scale_toggle_never_empties_mask_and_snaps_to_presets() {
        let mut roll = Roll::default();
        assert!(roll.is_chromatic_scale());
        assert_eq!(roll.scale_display_name(), "Chromatic");

        // Toggling C# off from Chromatic creates a custom 11-note scale.
        roll.toggle_scale_pitch_class(1);
        assert_eq!(roll.scale_display_name(), "Custom");
        assert!(!roll.is_chromatic_scale());
        assert_eq!(roll.active_scale_mask() & (1 << 1), 0);

        // Toggling C# back on snaps cleanly back to Chromatic preset.
        roll.toggle_scale_pitch_class(1);
        assert!(roll.custom_scale_mask.is_none());
        assert_eq!(roll.scale, "chromatic");
        assert_eq!(roll.scale_display_name(), "Chromatic");

        // Removing 11 notes leaves 1 note; toggling the last remaining note is refused.
        for pc in 1..12u8 {
            roll.toggle_scale_pitch_class(pc);
        }
        assert_eq!(roll.active_scale_mask(), 1u16 << 0);
        roll.toggle_scale_pitch_class(0);
        assert_eq!(roll.active_scale_mask(), 1u16 << 0, "scale mask must never become empty");
    }

    #[test]
    fn set_scale_root_moves_root_and_keeps_root_bit_in_custom_mask() {
        let mut roll = Roll::default();
        roll.toggle_scale_pitch_class(3); // remove D# from chromatic -> custom mask without D#
        assert_eq!(roll.active_scale_mask() & (1 << 3), 0);
        roll.set_scale_root_pitch_class(3);
        assert_eq!(roll.scale_root, 3);
        assert_ne!(roll.active_scale_mask() & (1 << 3), 0, "root pitch class must stay included");
    }
}
