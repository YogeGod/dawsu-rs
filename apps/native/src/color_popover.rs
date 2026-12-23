//! Cubase-style 8×2 color swatch popover (`W3-Q2` Option A) and toolbar Event Color well.
//!
//! Used for:
//! - Track colorizing via `Alt/Opt`-click on lane left color bar, track header, or Left Inspector
//! - Independent event/note colorizing via the top ribbon `Color` swatch picker

use crate::event_color::{NoteColors, parse_hex_color32, rgb_to_hex};
use dawsu_application::{Application, drum_view::DrumView, view::SceneSnapshot};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, vec2};
use serde_json::json;

/// 16 Cubase-style dark-UI color swatches arranged in an 8×2 grid (matching `w3-q2-colorizing.png` Option A).
pub const CUBASE_SWATCHES: [(&str, &str, Color32); 16] = [
    // Row 1: warm -> emerald/teal
    ("Coral Red", "#ef4444", Color32::from_rgb(0xef, 0x44, 0x44)),
    ("Tangerine", "#f97316", Color32::from_rgb(0xf9, 0x73, 0x16)),
    ("Amber", "#f59e0b", Color32::from_rgb(0xf5, 0x9e, 0x0b)),
    ("Gold", "#eab308", Color32::from_rgb(0xea, 0xb3, 0x08)),
    ("Lime", "#84cc16", Color32::from_rgb(0x84, 0xcc, 0x16)),
    ("Leaf Green", "#22c55e", Color32::from_rgb(0x22, 0xc5, 0x5e)),
    ("Emerald", "#10b981", Color32::from_rgb(0x10, 0xb9, 0x81)),
    ("Teal", "#14b8a6", Color32::from_rgb(0x14, 0xb8, 0xa6)),
    // Row 2: cool -> violet/pink/slate
    ("Cyan", "#06b6d4", Color32::from_rgb(0x06, 0xb6, 0xd4)),
    ("Sky", "#0ea5e9", Color32::from_rgb(0x0e, 0xa5, 0xe9)),
    ("Blue", "#3b82f6", Color32::from_rgb(0x3b, 0x82, 0xf6)),
    ("Indigo", "#6366f1", Color32::from_rgb(0x63, 0x66, 0xf1)),
    ("Violet", "#8b5cf6", Color32::from_rgb(0x8b, 0x5c, 0xf6)),
    ("Purple", "#a855f7", Color32::from_rgb(0xa8, 0x55, 0xf7)),
    ("Pink", "#ec4899", Color32::from_rgb(0xec, 0x48, 0x99)),
    ("Slate", "#94a3b8", Color32::from_rgb(0x94, 0xa3, 0xb8)),
];

/// The footer hint of a lane color control on a Drums view lane of a drum row: the pick is the
/// instrument's color, saved with the drum map (not the osu! lane color).
pub(crate) const INSTRUMENT_COLOR_HINT: &str = "Instrument color (saved with the drum map)";

/// What an open Cubase 8×2 color popover will colorize on click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColorTarget {
    HitsoundTracks { keys: Vec<String>, label: String, current: Option<String> },
    SampleFolder { group: String, label: String, current: Option<String> },
    HitsoundEvents { count: usize, current: Option<String> },
    KeysoundTrack { track_id: u64, label: String, current: Option<String> },
    KeysoundNotes { track_id: u64, indices: Vec<usize>, current: Option<String> },
}

impl ColorTarget {
    fn is_track(&self) -> bool {
        matches!(self, Self::HitsoundTracks { .. } | Self::SampleFolder { .. } | Self::KeysoundTrack { .. })
    }

    fn is_keysounds(&self) -> bool {
        matches!(self, Self::KeysoundTrack { .. } | Self::KeysoundNotes { .. })
    }

    fn current_hex(&self) -> Option<&str> {
        match self {
            Self::HitsoundTracks { current, .. }
            | Self::SampleFolder { current, .. }
            | Self::HitsoundEvents { current, .. }
            | Self::KeysoundTrack { current, .. }
            | Self::KeysoundNotes { current, .. } => current.as_deref(),
        }
    }

    fn heading(&self) -> &'static str {
        match self {
            Self::SampleFolder { .. } => "Choose Folder Color",
            _ if self.is_track() => "Choose Track Color",
            _ => "Choose Event Color",
        }
    }

    fn badge(&self) -> String {
        match self {
            Self::SampleFolder { label, .. } => label.clone(),
            Self::HitsoundTracks { .. } | Self::KeysoundTrack { .. } => "Alt-click".into(),
            Self::HitsoundEvents { count, .. } => format!("{count} sel"),
            Self::KeysoundNotes { indices, .. } => format!("{} sel", indices.len()),
        }
    }

    fn footer_hint(&self) -> &'static str {
        match self {
            Self::SampleFolder { .. } => "Colors this sample-set folder header",
            _ if self.is_track() => "Propagates to non-overridden notes",
            Self::HitsoundEvents { count: 0, .. } => "Select hits to override event color",
            _ => "Overrides track color for selected",
        }
    }
}

/// Persistent state for the floating Cubase 8×2 color swatch popover.
#[derive(Default)]
pub struct ColorPopoverState {
    pub open: Option<(Pos2, ColorTarget, u64)>,
    toolbar_rect: Option<Rect>,
    /// The footer hint, worked out once per opening (the frame it opened on, the hint): a drum
    /// lane lookup builds the drum view, too much for every frame.
    hint: Option<(u64, &'static str)>,
}

impl ColorPopoverState {
    pub fn open_at(&mut self, ctx: &egui::Context, anchor: Pos2, target: ColorTarget) {
        self.open = Some((anchor, target, ctx.cumulative_frame_nr()));
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
    }
}

/// Renders the compact top-ribbon `Color` swatch well for independent Event/Note colorizing.
/// When `compact` is `true`, renders only the swatch chip inside a `26×26` button while
/// preserving the `"Event Color"` AccessKit label and hover tooltip.
pub fn toolbar_event_color_well(
    ui: &mut egui::Ui,
    app: &Application,
    scene: Option<&SceneSnapshot>,
    roll: &crate::roll::Roll,
    keys_mode: bool,
    popover: &mut ColorPopoverState,
    compact: bool,
) {
    let p = crate::theme::palette();
    let (count, current_hex, preview_rgb, target_opt) = if keys_mode {
        let indices = roll.selected_note_indices();
        let count = indices.len();
        let hex = roll.selected_note_color().flatten();
        let rgb = hex.as_deref().and_then(parse_hex_color32);
        let target = roll.track_id().filter(|_| count > 0).map(|track_id| ColorTarget::KeysoundNotes { track_id, indices, current: hex.clone() });
        (count, hex, rgb, target)
    } else {
        let count = scene.and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count);
        let rgb_arr = app.selected_event_color().flatten();
        let hex = rgb_arr.map(rgb_to_hex);
        let rgb = rgb_arr.map(|[r, g, b]| Color32::from_rgb(r, g, b));
        let target = Some(ColorTarget::HitsoundEvents { count, current: hex.clone() });
        (count, hex, rgb, target)
    };

    let enabled = target_opt.is_some() && !app.is_busy() && !app.is_stroke_open();
    let active = popover.open.as_ref().is_some_and(|(_, t, _)| !t.is_track());

    let draw_btn = |ui: &mut egui::Ui| {
        let swatch_only = compact || ui.ctx().content_rect().width() < 1680.0;
        let label = "Color";
        let font = if active { crate::theme::semibold(12.0) } else { FontId::proportional(12.0) };
        let ink = if !enabled {
            p.disabled
        } else if active {
            p.accent_text_on(p.selected)
        } else {
            p.text
        };
        let galley = (!swatch_only).then(|| ui.painter().layout_no_wrap(label.into(), font, ink));
        let total_w = galley.as_ref().map_or(if compact { 24.0 } else { 26.0 }, |g| g.size().x + 36.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(total_w, 26.0), if enabled { Sense::click() } else { Sense::hover() });
        let visible = rect.intersect(ui.clip_rect());
        popover.toolbar_rect = visible.is_positive().then_some(visible);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "Event Color"));
        let fill = if active {
            p.selected
        } else if enabled && resp.hovered() {
            p.hover
        } else if compact {
            p.control
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
        }
        let stroke = if active {
            Stroke::new(1.0, p.accent)
        } else if compact {
            Stroke::new(1.0, p.border)
        } else {
            Stroke::NONE
        };
        if stroke != Stroke::NONE {
            ui.painter().rect_stroke(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), stroke, egui::StrokeKind::Inside);
        }

        // Swatch preview chip (centered in compact/narrow mode, left of label on wide viewports).
        let chip_center = if swatch_only { rect.center() } else { Pos2::new(rect.left() + 13.0, rect.center().y) };
        let chip = Rect::from_center_size(chip_center, vec2(13.0, 13.0));
        if let Some(c) = preview_rgb {
            ui.painter().rect(
                chip,
                CornerRadius::same(crate::theme::RADIUS_SMALL),
                c,
                Stroke::new(1.0, Color32::from_white_alpha(190)),
                egui::StrokeKind::Inside,
            );
        } else {
            // Subtle neutral swatch indicating track-inherited / default color.
            let chip_fill = if enabled { p.control } else { p.panel };
            ui.painter().rect(
                chip,
                CornerRadius::same(crate::theme::RADIUS_SMALL),
                chip_fill,
                Stroke::new(1.0, if enabled { p.secondary } else { p.border }),
                egui::StrokeKind::Inside,
            );
            ui.painter().line_segment(
                [Pos2::new(chip.left() + 2.5, chip.bottom() - 2.5), Pos2::new(chip.right() - 2.5, chip.top() + 2.5)],
                Stroke::new(1.0, if enabled { p.muted } else { p.disabled }),
            );
        }
        if let Some(g) = galley {
            ui.painter().galley(Pos2::new(chip.right() + 7.0, rect.center().y - g.size().y * 0.5), g, ink);
        }

        let tip = if let Some(hex) = current_hex.as_deref() {
            format!("Event color override ({hex}, {count} selected). Click to change or reset")
        } else if count > 0 {
            format!("Colorize {count} selected event{} (overrides track color)", if count == 1 { "" } else { "s" })
        } else if !keys_mode {
            "Switch Note colors (Volume / Lane), or select hits to override event color".into()
        } else {
            "Select one or more events or notes to assign an independent event color".into()
        };
        if resp.on_hover_text(tip).clicked() && enabled {
            if active {
                popover.close();
            } else if let Some(target) = target_opt {
                popover.open_at(ui.ctx(), Pos2::new(rect.left(), rect.bottom() + 4.0), target);
            }
        }
    };
    if compact {
        draw_btn(ui);
    } else {
        crate::chrome::well(ui, 32.0, draw_btn);
    }
}

/// Reusable Cubase 8×2 swatch grid + `Reset to Default` action.
/// Returns `Some(Some(hex))` when a swatch is clicked, `Some(None)` on `Reset to Default`.
pub fn inline_swatch_grid(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    current: Option<&str>,
    footer_hint: Option<&str>,
) -> Option<Option<String>> {
    let p = crate::theme::palette();
    let mut picked: Option<Option<String>> = None;
    let current_lower = current.map(str::to_ascii_lowercase);

    egui::Grid::new(id_salt).spacing(vec2(5.0, 5.0)).min_col_width(24.0).show(ui, |ui| {
        for (i, (name, hex, color)) in CUBASE_SWATCHES.into_iter().enumerate() {
            let selected = current_lower.as_deref() == Some(hex);
            let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, format!("{name} ({hex})")));
            let inner = rect.shrink(if selected { 2.0 } else { 1.0 });
            ui.painter().rect_filled(inner, CornerRadius::same(crate::theme::RADIUS_SMALL), color);
            if selected {
                ui.painter().rect_stroke(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Inside);
            } else if resp.hovered() {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(crate::theme::RADIUS_SMALL),
                    Stroke::new(1.5, Color32::from_white_alpha(200)),
                    egui::StrokeKind::Inside,
                );
            }
            if resp.on_hover_text(format!("{name} ({hex})")).clicked() {
                picked = Some(Some(hex.to_string()));
            }
            if i % 8 == 7 {
                ui.end_row();
            }
        }
    });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let reset = ui.add(
            egui::Button::new(RichText::new("Reset to Default").size(11.5).color(p.text))
                .fill(p.control)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(crate::theme::RADIUS_SMALL)
                .min_size(vec2(106.0, 24.0)),
        );
        if reset.clicked() {
            picked = Some(None);
        }
        if let Some(hint) = footer_hint {
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(hint).size(10.5).color(p.muted)).wrap());
        }
    });

    picked
}

/// Renders the floating Cubase 8×2 color swatch popover when open and dispatches color mutations.
/// `drum_lanes`: the Drums view, whose drum lanes take their instrument's color ([`set_lanes_color`]).
pub fn show_popover(
    ctx: &egui::Context,
    state: &mut ColorPopoverState,
    app: &mut Application,
    drum_lanes: (&mut DrumView, Option<&SceneSnapshot>),
    roll: &mut crate::roll::Roll,
    dismiss: bool,
    keys_mode: bool,
) {
    if dismiss {
        state.toolbar_rect = None;
        state.close();
        return;
    }
    let Some((anchor, target, opened_frame)) = state.open.clone() else {
        return;
    };
    if target.is_keysounds() != keys_mode {
        state.close();
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.close();
        return;
    }
    let p = crate::theme::palette();
    let screen = ctx.content_rect();
    let pop_w = 300.0;
    let pop_h = if keys_mode { 146.0 } else { 200.0 };
    let pos = Pos2::new(
        anchor.x.clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(screen.left() + 8.0)),
        anchor.y.clamp(screen.top() + 8.0, (screen.bottom() - pop_h - 8.0).max(screen.top() + 8.0)),
    );
    if !keys_mode {
        crate::event_color::load_note_colors(app.data_root());
    }

    let hint = match state.hint {
        Some((frame, hint)) if frame == opened_frame => hint,
        _ => {
            let (drums, scene) = (&*drum_lanes.0, drum_lanes.1);
            let hint = match &target {
                ColorTarget::HitsoundTracks { keys, .. } if drums.instrument_color_of_colour_keys(app, scene, keys).is_some() => INSTRUMENT_COLOR_HINT,
                _ => target.footer_hint(),
            };
            state.hint = Some((opened_frame, hint));
            hint
        }
    };
    let mut chosen: Option<Option<String>> = None;
    let area = egui::Area::new(egui::Id::unique("cubase-color-popover")).order(egui::Order::Foreground).fixed_pos(pos).interactable(true).show(ctx, |ui| {
        crate::theme::surface().inner_margin(12).show(ui, |ui| {
            ui.set_width(pop_w - 24.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(target.heading()).size(12.5).family(crate::theme::semi_family()).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let badge = target.badge();
                    let bg = p.control;
                    let g = ui.painter().layout_no_wrap(badge, FontId::proportional(10.0), p.muted);
                    let (br, _) = ui.allocate_exact_size(vec2(g.size().x + 12.0, 18.0), Sense::hover());
                    ui.painter().rect(br, CornerRadius::same(crate::theme::RADIUS_SMALL), bg, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                    ui.painter().galley(Pos2::new(br.center().x - g.size().x * 0.5, br.center().y - g.size().y * 0.5), g, p.muted);
                });
            });
            ui.add_space(8.0);
            let swatches_enabled = !matches!(target, ColorTarget::HitsoundEvents { count: 0, .. });
            chosen =
                crate::controls::enabled_ui(ui, swatches_enabled, |ui| inline_swatch_grid(ui, "cubase-popover-swatches", target.current_hex(), Some(hint)))
                    .inner;
            if !keys_mode {
                ui.add_space(8.0);
                let div = ui.available_rect_before_wrap();
                ui.painter().hline(div.left()..=div.right(), div.top(), Stroke::new(1.0, p.border));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Note colors").size(12.0).color(p.secondary))
                        .on_hover_text("Switch hit diamonds between volume node colors and lane colors");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut mode = crate::event_color::note_colors();
                        if crate::chrome::segmented_tabs(ui, &mut mode, &[(NoteColors::Volume, "Volume", true), (NoteColors::Lane, "Lane", true)])
                            && let Err(error) = crate::event_color::set_note_colors(app.data_root(), mode)
                        {
                            crate::toasts::show(crate::toasts::Input {
                                tone: "error",
                                title: "Note colors not saved".into(),
                                body: format!("{error}\nThe change applies now but is lost when dawsu! restarts."),
                                ..Default::default()
                            });
                        }
                    });
                });
            }
        });
    });

    if let Some(choice) = chosen {
        dispatch_choice(app, drum_lanes, roll, &target, choice);
        state.close();
        return;
    }

    // Dismiss on outside click after the opening frame (except clicks on the toolbar toggle well,
    // which handles its own open/close toggle on click release).
    let frame_now = ctx.cumulative_frame_nr();
    if frame_now > opened_frame {
        let toolbar_rect = state.toolbar_rect;
        let outside_click = ctx.input(|i| {
            (i.pointer.primary_pressed() || i.pointer.secondary_pressed())
                && i.pointer.interact_pos().is_some_and(|pos| !area.response.rect.contains(pos) && !toolbar_rect.is_some_and(|r| r.contains(pos)))
        });
        if outside_click {
            state.close();
        }
    }
}

/// A lane color control's pick for the lanes with these color keys: on a Drums view lane of a
/// drum row it sets the instrument's own color (`None`: its standard color), the color that lane
/// shows; anywhere else the lanes' osu! lane color.
pub(crate) fn set_lanes_color(app: &mut Application, drums: &mut DrumView, scene: Option<&SceneSnapshot>, keys: &[String], color: Option<&str>) {
    if let Err(err) = drums.set_lanes_color(app, scene, keys, color) {
        app.set_error(Some(err));
    }
}

fn dispatch_choice(
    app: &mut Application,
    (drums, scene): (&mut DrumView, Option<&SceneSnapshot>),
    roll: &mut crate::roll::Roll,
    target: &ColorTarget,
    choice: Option<String>,
) {
    match target {
        ColorTarget::HitsoundTracks { keys, .. } => set_lanes_color(app, drums, scene, keys, choice.as_deref()),
        ColorTarget::SampleFolder { group, .. } => {
            if let Err(err) = app.set_folder_color(group, choice.as_deref()) {
                app.set_error(Some(err));
            }
        }
        ColorTarget::HitsoundEvents { .. } => {
            if let Err(err) = app.set_selected_event_color(choice.as_deref()) {
                app.set_error(Some(err));
            }
        }
        ColorTarget::KeysoundTrack { track_id, .. } => {
            roll.send(
                app,
                json!({
                    "kind": "set_track_color",
                    "trackId": track_id,
                    "color": choice,
                }),
            );
        }
        ColorTarget::KeysoundNotes { track_id, indices, .. } => {
            roll.send(
                app,
                json!({
                    "kind": "set_note_colors",
                    "trackId": track_id,
                    "noteIndices": indices,
                    "color": choice,
                }),
            );
        }
    }
}

/// Helper to draw an `Alt`-clickable track-header color badge in the Left Inspector.
pub fn inspector_track_color_pill(ui: &mut egui::Ui, current: Option<&str>, label: &str) -> egui::Response {
    let p = crate::theme::palette();
    let chip_color = current.and_then(parse_hex_color32).unwrap_or(p.disabled);
    let name = current
        .and_then(|hex| {
            let lower = hex.to_ascii_lowercase();
            CUBASE_SWATCHES.iter().find(|(_, h, _)| *h == lower).map(|(n, _, _)| *n)
        })
        .or_else(|| current.map(crate::colour::tint_name))
        .unwrap_or("Default");
    let g = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(12.0), p.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 36.0, 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Track color for {label}")));
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.hover);
    }
    ui.painter().rect(
        Rect::from_center_size(Pos2::new(rect.left() + 14.0, rect.center().y), vec2(14.0, 14.0)),
        CornerRadius::same(crate::theme::RADIUS_SMALL),
        chip_color,
        Stroke::new(1.0, Color32::from_white_alpha(140)),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(Pos2::new(rect.left() + 28.0, rect.center().y - g.size().y * 0.5), g, p.text);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubase_palette_has_16_unique_valid_hex_swatches() {
        let mut seen = std::collections::HashSet::new();
        assert_eq!(CUBASE_SWATCHES.len(), 16);
        for (name, hex, color) in CUBASE_SWATCHES {
            assert!(!name.is_empty());
            assert!(seen.insert(hex), "duplicate swatch {hex}");
            assert_eq!(parse_hex_color32(hex), Some(color), "RGB mismatch for {name} {hex}");
        }
    }

    /// R-DRUM-VIEW-IGNORE-OSU-COLOR: an osu! lane color set in the Hitsounds view does not show on
    /// a Drums view lane (instrument color, else the standard color); the color popover there names
    /// the instrument color, and Reset to Default gives the standard color back.
    #[test]
    fn a_drums_view_lane_ignores_the_osu_lane_color() {
        use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
        use egui_kittest::kittest::Queryable;
        let scratch = dawsu_test_support::Scratch::new("kittest-drum-view-ignores-osu-color");
        let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Ignore Osu Color (Tests) [Test].osu");
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, map_path);
        settle_jobs(&mut harness, "after opening the map");
        let ctx = harness.ctx.clone();
        let open = |harness: &mut egui_kittest::Harness<'_, crate::Native>, lane: &crate::timeline::Row| {
            let target = ColorTarget::HitsoundTracks { keys: lane.member_colour_keys.clone(), label: lane.name.clone(), current: lane.colour.clone() };
            harness.state_mut().color_popover.open_at(&ctx, egui::pos2(300.0, 200.0), target);
            harness.run_steps(2);
        };

        // Hitsounds view: the popover sets the osu! lane color and says so.
        let lane = harness.state().lanes.rows.first().expect("a Hitsounds view lane").clone();
        open(&mut harness, &lane);
        assert!(harness.query_by_label_contains("Propagates to non-overridden notes").is_some(), "the osu! lane hint in the Hitsounds view");
        assert!(harness.query_by_label_contains(INSTRUMENT_COLOR_HINT).is_none());
        harness.get_by_label("Coral Red (#ef4444)").click();
        harness.run_steps(3);
        assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
        // Color every osu! lane, so the drum lane checked below has one whatever lanes it merges.
        let all_keys: Vec<String> = harness.state().scene.as_ref().unwrap().lanes.iter().map(|l| l.colour_key.clone()).collect();
        harness.state_mut().app.set_lanes_color(&all_keys, Some("#ef4444")).unwrap();
        harness.run_steps(2);

        harness.get_by_label("Drums").click();
        harness.run_steps(3);
        settle_jobs(&mut harness, "after entering the Drums view");
        assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "the Drums view is on");
        let row = harness
            .state()
            .drum_view
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .find(|r| r.assigned && r.color.is_none())
            .expect("an assigned drum row with no own color")
            .clone();
        let drum_lane = |native: &crate::Native| native.lanes.rows.iter().find(|l| l.name == row.name).expect("the drum's Drums view lane").clone();
        let lane = drum_lane(harness.state());
        assert_eq!(lane.colour.as_deref(), Some(row.standard_color.as_str()), "the osu! lane color does not show on the drum lane");

        // The popover on the drum lane: the instrument color hint, not the osu! lane hint.
        open(&mut harness, &lane);
        assert!(harness.query_by_label_contains(INSTRUMENT_COLOR_HINT).is_some(), "the instrument color hint on a drum lane");
        assert!(harness.query_by_label_contains("Propagates to non-overridden notes").is_none(), "no osu! lane hint on a drum lane");
        harness.get_by_label("Tangerine (#f97316)").click();
        harness.run_steps(3);
        assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
        assert_eq!(drum_lane(harness.state()).colour.as_deref(), Some("#f97316"), "the instrument color shows");

        // Reset to Default: the standard color, not the osu! lane color.
        let lane = drum_lane(harness.state());
        open(&mut harness, &lane);
        harness.get_by_label("Reset to Default").click();
        harness.run_steps(3);
        assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
        assert_eq!(drum_lane(harness.state()).colour.as_deref(), Some(row.standard_color.as_str()), "Reset gives the standard color");
    }

    #[test]
    fn color_popover_toggles_note_colors_between_volume_and_lane() {
        use crate::event_color::{NoteColors, note_colors, read_note_colors};
        use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
        use egui_kittest::kittest::Queryable;

        let scratch = dawsu_test_support::Scratch::new("kittest-color-popover-note-mode");
        let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Note Color Toggle (Tests) [Test].osu");
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, map_path);
        settle_jobs(&mut harness, "after opening the map");

        // Select hits and open the toolbar Color pill popover.
        harness.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::A);
        harness.run_steps(2);
        harness.get_by_label("Event Color").click();
        harness.run_steps(2);
        assert!(harness.state().color_popover.is_open(), "Event Color popover opens");
        assert!(harness.query_by_label("Note colors").is_some(), "Note colors row renders inside popover");
        assert_eq!(note_colors(), NoteColors::Volume, "Volume is the default");

        // Switch to Lane inside the popover: updates live, persists, and keeps popover open.
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "Lane").click();
        harness.run_steps(2);
        assert_eq!(note_colors(), NoteColors::Lane);
        assert_eq!(read_note_colors(harness.state().app.data_root()), NoteColors::Lane);
        assert!(harness.state().color_popover.is_open(), "toggling note color mode keeps popover open");

        // Switch back to Volume inside the popover.
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "Volume").click();
        harness.run_steps(2);
        assert_eq!(note_colors(), NoteColors::Volume);
        assert_eq!(read_note_colors(harness.state().app.data_root()), NoteColors::Volume);
    }
}
