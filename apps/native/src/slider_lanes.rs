//! Collapsible "Slider sounds" drawer (the `SliderSamples` lanes) directly above the `Song · objects` row:
//! - Header bar (`SliderSamples ▸` / `▾`) persisted in `Preferences::slider_samples_drawer_open`.
//! - Three 1:1 timeline-aligned lanes: `sliderslide`, `sliderwhistle`, and `slidertick`.
//! - `Alt + Left-click` with Draw (Pen) tool or `Double Left-click` with Select tool toggles
//!   rounded DAW-style slider body bars (`sliderslide` / `sliderwhistle`).
//! - Clicking/right-clicking a `slidertick` diamond opens a compact osu!-legal tick editor
//!   (native set coupled with `sliderslide` + custom `+5 ms` green-line `slidertick<N>` overrides).

use crate::theme;
use crate::timeline::{Action, View};
use dawsu_application::{Application, SliderDrawerSnapshot, ViewStateToken};
use dawsu_editor::tools::ToolKind;
use dawsu_foundation::SampleSet;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke, vec2};

pub const HEADER_H: f32 = 26.0;
pub const HEADER_LABEL: &str = "Slider sounds";
pub const WHISTLE_SWITCH_LABEL: &str = "Slide whistle on the selected slider";

/// The rows' names and icons, in the osu! words the lane headers use.
const ROWS: [(&str, crate::lanes::LaneIcon); 3] =
    [("Slide", crate::lanes::LaneIcon::Slide), ("Slide whistle", crate::lanes::LaneIcon::Whistle), ("Tick", crate::lanes::LaneIcon::Tick)];
const ROW_TIPS: [&str; 3] = [
    "Slide: the sound that loops while the cursor follows a slider.",
    "Slide whistle: an addition that loops on top of the slide when a slider has a whistle on its body.",
    "Tick: plays on each slider tick, in the slider's sample set. Click a tick's diamond to give that tick its own sound.",
];

/// A row's height: the lanes' own height, kept between 24 and 30 px so the drawer stays small.
pub fn lane_h(app: &Application) -> f32 {
    app.row_height().clamp(24.0, 30.0)
}

/// The sample set pill and the on/off switch at the right of a row's header `hrect`.
pub fn row_controls(hrect: Rect) -> (Rect, Rect) {
    let mid = hrect.center().y;
    let switch = Rect::from_center_size(Pos2::new(hrect.right() - 24.0, mid), vec2(28.0, 16.0));
    let pill = Rect::from_min_max(Pos2::new(switch.left() - 62.0, mid - 9.0), Pos2::new(switch.left() - 8.0, mid + 9.0));
    (pill, switch)
}

/// The one selected slider: by its Song object, or by its hits in a lane.
fn selected_body(app: &Application) -> Option<usize> {
    let objects = app.selected_song_objects();
    if objects.len() == 1 {
        return objects.first().and_then(|&o| app.slider_body_for_object(o));
    }
    app.document().and_then(|doc| doc.selected_slider_body_index())
}

/// The app's switch (`chrome::switch`) painted at `rect`, dimmed when it cannot be used.
fn paint_switch(painter: &egui::Painter, rect: Rect, on: bool, enabled: bool) {
    let p = theme::palette();
    let fill = if on { p.accent } else { p.selected };
    painter.rect_filled(rect, crate::theme::RADIUS_SMALL, if enabled { fill } else { fill.gamma_multiply(0.45) });
    let x = if on { rect.right() - 8.0 } else { rect.left() + 8.0 };
    painter.circle_filled(Pos2::new(x, rect.center().y), 6.0, if enabled { Color32::WHITE } else { p.muted });
}

/// Per-window UI state for the `SliderSamples` drawer (active placement sets + tick popover).
#[derive(Clone, Debug, PartialEq)]
pub struct SliderLanesState {
    pub slide_set: SampleSet,
    pub whistle_set: SampleSet,
    /// Open tick editor popover: `(body_index, tick_ms, anchor_pos, opened_frame, doc_gen)`.
    pub tick_popover: Option<(usize, f64, Pos2, u64, u64)>,
    /// Per-revision cached slider bodies + custom `+5 ms` tick overrides (zero per-frame `.osu` reparsing).
    cache: Option<(ViewStateToken, SliderDrawerSnapshot)>,
}

impl Default for SliderLanesState {
    fn default() -> Self {
        Self { slide_set: SampleSet::Soft, whistle_set: SampleSet::Soft, tick_popover: None, cache: None }
    }
}

impl SliderLanesState {
    pub fn close_popover(&mut self) {
        self.tick_popover = None;
    }
}

/// Height reserved between the Measure Ruler and `Song · objects` for the `SliderSamples` drawer.
pub fn height(app: &Application, keysounds: bool) -> f32 {
    if keysounds || app.document().is_none() {
        return 0.0;
    }
    if app.preferences().slider_samples_drawer_open { HEADER_H + 3.0 * lane_h(app) } else { HEADER_H }
}

/// Paints the collapsible `SliderSamples` header + optional 3 lanes and handles clicks/toggles.
/// Returns `true` if the pointer interacted inside the drawer (so ruler scrub stays suppressed).
pub fn show(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    app: &Application,
    view: &mut View,
    drawer_rect: Rect,
    time_left: f32,
    actions: &mut Vec<Action>,
) -> bool {
    if drawer_rect.height() <= 0.5 {
        return false;
    }
    let (start_ms, ms_per_px) = (view.start_ms, view.ms_per_px);
    let x_of = |ms: f64| ((ms - start_ms) / ms_per_px) as f32;
    let state = &mut view.slider_lanes;
    let p = theme::palette();
    let open = app.preferences().slider_samples_drawer_open;
    let tok = app.view_state_token().without_transport();
    if !state.cache.as_ref().is_some_and(|(t, _)| *t == tok) {
        state.cache = Some((tok, app.slider_drawer_snapshot()));
    }
    let snapshot = &state.cache.as_ref().expect("populated above").1;
    let bodies = &snapshot.bodies;
    let tick_overrides = &snapshot.tick_overrides;

    // 1. Header: "Slider sounds", a fold arrow and how many sliders the difficulty has. The
    // timeline side stays empty: how to edit is in the tooltips, not floating in the timeline.
    let header_rect = Rect::from_min_max(drawer_rect.min, Pos2::new(drawer_rect.right(), drawer_rect.top() + HEADER_H));
    let header_left = Rect::from_min_max(header_rect.min, Pos2::new(time_left, header_rect.bottom()));

    painter.rect_filled(header_rect, 0.0, p.chrome);
    painter.hline(header_rect.x_range(), header_rect.bottom() - 0.5, Stroke::new(1.0, p.border));
    painter.vline(time_left - 0.5, drawer_rect.y_range(), Stroke::new(1.0, p.border));

    let toggle_resp = ui.interact(header_left, ui.scope_id().with("slider-samples-toggle"), egui::Sense::click());
    toggle_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, HEADER_LABEL));
    if toggle_resp.hovered() {
        painter.rect_filled(header_left, 0.0, p.control);
    }
    crate::chrome::chevron(painter, Pos2::new(header_left.left() + 14., header_left.center().y), open, p.secondary);
    painter.text(Pos2::new(header_left.left() + 28.0, header_left.center().y), Align2::LEFT_CENTER, HEADER_LABEL, theme::semibold(12.5), p.text);
    let whistle_count = bodies.iter().filter(|b| b.whistle).count();
    let count = match bodies.len() {
        1 => "1 slider".to_owned(),
        n => format!("{n} sliders"),
    };
    painter.text(Pos2::new(header_left.right() - 10.0, header_left.center().y), Align2::RIGHT_CENTER, count, FontId::proportional(11.0), p.muted);
    let toggle_resp = toggle_resp.on_hover_text(format!(
        "The sounds a slider plays along its body: the slide, the slide whistle ({whistle_count} sliders have it) and the ticks.\nClick to {} the rows.",
        if open { "hide" } else { "show" }
    ));
    if toggle_resp.clicked() {
        actions.push(Action::ToggleSliderSamplesDrawer);
    }

    let pointer_in_drawer = ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).is_some_and(|pos| drawer_rect.contains(pos));
    if !open {
        return pointer_in_drawer && ui.input(|i| i.pointer.primary_pressed());
    }

    // 2. Three rows styled as the lanes below: icon tile, name, sample set, and for the whistle
    // an on/off switch. With one slider selected they show and change that slider; with none,
    // the set is the one the next slider you turn on gets.
    let lane_h = lane_h(app);
    let y0 = header_rect.bottom();
    let row = |i: f32| Rect::from_min_max(Pos2::new(time_left, y0 + lane_h * i), Pos2::new(drawer_rect.right(), y0 + lane_h * (i + 1.0)));
    let (slide_rect, whistle_rect, tick_rect) = (row(0.0), row(1.0), row(2.0));
    let selected = selected_body(app).and_then(|i| bodies.iter().find(|b| b.index == i));
    let tool_tip = match app.tool() {
        ToolKind::Draw => "In the row: Alt+click a slider's bar to change it.",
        ToolKind::Select => "In the row: double-click a slider's bar to change it.",
        _ => "Use the Select tool (double-click) or the Draw tool (Alt+click) to change a slider's bar.",
    };

    for (idx, lrect) in [slide_rect, whistle_rect, tick_rect].into_iter().enumerate() {
        let hrect = Rect::from_min_max(Pos2::new(drawer_rect.left(), lrect.top()), Pos2::new(time_left, lrect.bottom()));
        painter.rect_filled(hrect, 0.0, p.panel);
        painter.rect_filled(lrect, 0.0, if idx % 2 == 0 { p.canvas } else { crate::timeline_ux::blend(p.canvas, p.panel, 0.55) });
        painter.hline(drawer_rect.x_range(), lrect.bottom() - 0.5, Stroke::new(1.0, p.border));
        let mid = hrect.center().y;
        let (name, icon) = ROWS[idx];
        let tile = crate::lanes::lane_tile_rect(hrect.left(), mid, lane_h, false);
        crate::lanes::paint_lane_tile(painter, tile, icon, p.control, p.secondary);
        painter.text(Pos2::new(tile.right() + 10.0, mid), Align2::LEFT_CENTER, name, theme::semibold(12.5), p.text);
        let (pill, switch) = row_controls(hrect);
        let name_resp = ui.interact(
            Rect::from_min_max(tile.min, Pos2::new(pill.left() - 2.0, tile.bottom())),
            ui.scope_id().with(("slider-row-name", idx)),
            egui::Sense::hover(),
        );
        name_resp.on_hover_text(format!("{}\n{tool_tip}", ROW_TIPS[idx]));

        if idx == 2 {
            // osu!: a tick plays in its slider's sample set; one tick can get its own sound.
            let set = selected.and_then(|b| b.set).map_or("Slide's set", set_word);
            painter.text(Pos2::new(pill.right(), mid), Align2::RIGHT_CENTER, set, FontId::proportional(11.5), p.muted);
            continue;
        }
        let whistle = idx == 1;
        let shown_set = match (selected, whistle) {
            (Some(b), false) => b.set.unwrap_or(state.slide_set),
            (Some(b), true) if b.whistle => b.whistle_set.or(b.set).unwrap_or(state.whistle_set),
            (_, false) => state.slide_set,
            (_, true) => state.whistle_set,
        };
        let resp = ui.interact(pill, ui.scope_id().with(("slider-set-pill", idx)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name} sample set")));
        let ink = set_color(shown_set);
        painter.rect_filled(pill, crate::theme::RADIUS_SMALL, if resp.hovered() { p.control } else { crate::timeline_ux::blend(p.panel, ink, 0.16) });
        painter.rect_stroke(pill, crate::theme::RADIUS_SMALL, Stroke::new(1.0, ink.gamma_multiply(0.55)), egui::StrokeKind::Inside);
        painter.text(pill.center(), Align2::CENTER_CENTER, set_word(shown_set), theme::semibold(11.0), ink);
        // A click sets the selected slider's set only where it has that sound (its whistle off: the next one).
        let target = if selected.is_some_and(|b| !whistle || b.whistle) { "the selected slider" } else { "the next slider you turn on" };
        let resp = resp.on_hover_text(format!("{name} sample set of {target}. Click: Normal, Soft, Drum."));
        if resp.clicked() || resp.secondary_clicked() {
            let next = cycle_set(shown_set);
            match (selected, whistle) {
                (Some(b), false) => actions.push(Action::ToggleSliderSlideLane { body_index: b.index, set: next }),
                (Some(b), true) if b.whistle => actions.push(Action::ToggleSliderWhistleLane { body_index: b.index, set: next }),
                _ => {}
            }
            if whistle {
                state.whistle_set = next;
            } else {
                state.slide_set = next;
            }
        }
        if whistle {
            let on = selected.is_some_and(|b| b.whistle);
            let resp =
                ui.interact(switch, ui.scope_id().with("slider-whistle-switch"), if selected.is_some() { egui::Sense::click() } else { egui::Sense::hover() });
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, selected.is_some(), on, WHISTLE_SWITCH_LABEL));
            paint_switch(painter, switch, on, selected.is_some());
            let resp = resp.on_hover_text(if selected.is_some() {
                "Turn the slide whistle of the selected slider on or off."
            } else {
                "Select one slider to turn its slide whistle on or off."
            });
            if let Some(b) = selected
                && resp.clicked()
            {
                let set = if on { b.whistle_set.or(b.set).unwrap_or(state.whistle_set) } else { state.whistle_set };
                actions.push(Action::ToggleSliderWhistleLane { body_index: b.index, set });
            }
        }
    }

    // 3. Paint slider body capsules & tick diamonds + handle Alt+Click (Draw) / Double-click (Select).
    let (hover_pos, primary_pressed, alt_down, double_clicked, secondary_clicked) = ui.input(|i| {
        let alt_event = i.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed: true, modifiers, .. } if modifiers.alt
            )
        });
        (
            i.pointer.interact_pos().or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.modifiers.alt || alt_event,
            i.pointer.button_double_clicked(egui::PointerButton::Primary),
            i.pointer.secondary_clicked(),
        )
    });
    let pointer_on_bg = hover_pos.is_none_or(|pos| ui.ctx().layer_id_at(pos).is_none_or(|l| l.order == egui::Order::Background));
    let allow_edit = !app.is_busy() && !app.is_stroke_open() && !egui::Popup::is_any_open(ui.ctx()) && state.tick_popover.is_none() && pointer_on_bg;

    let clip_slide = painter.with_clip_rect(slide_rect);
    let clip_whistle = painter.with_clip_rect(whistle_rect);
    let clip_tick = painter.with_clip_rect(tick_rect);

    let mut open_tick_popover = None;
    for body in bodies {
        let x1 = time_left + x_of(body.start_ms);
        let x2 = time_left + x_of(body.end_ms);
        if x2 < time_left - 8.0 || x1 > drawer_rect.right() + 8.0 {
            continue;
        }
        let bx1 = x1.max(time_left);
        let bx2 = x2.min(drawer_rect.right()).max(bx1 + 6.0);

        // `sliderslide` bar
        let s_bar = Rect::from_min_max(Pos2::new(bx1, slide_rect.top() + 3.0), Pos2::new(bx2, slide_rect.bottom() - 3.0));
        let s_resp = ui.interact(s_bar, ui.scope_id().with(("slider-slide-bar", body.index)), egui::Sense::click());
        let s_col = set_color(body.set.unwrap_or(SampleSet::Normal));
        let s_hovered = s_resp.hovered() || hover_pos.is_some_and(|hp| s_bar.contains(hp));
        paint_capsule(&clip_slide, s_bar, s_col, &body.slide_label, s_hovered);
        let s_triggered = allow_edit
            && match app.tool() {
                ToolKind::Draw => primary_pressed && alt_down && s_hovered,
                ToolKind::Select => s_resp.double_clicked() || (double_clicked && s_hovered),
                _ => false,
            };
        if s_triggered {
            actions.push(Action::ToggleSliderSlideLane { body_index: body.index, set: state.slide_set });
        }

        // `sliderwhistle` bar (or dashed hover preview when off)
        let w_bar = Rect::from_min_max(Pos2::new(bx1, whistle_rect.top() + 3.0), Pos2::new(bx2, whistle_rect.bottom() - 3.0));
        let w_resp = ui.interact(w_bar, ui.scope_id().with(("slider-whistle-bar", body.index)), egui::Sense::click());
        let w_hovered = w_resp.hovered() || hover_pos.is_some_and(|hp| w_bar.contains(hp));
        if body.whistle {
            let w_col = set_color(body.whistle_set.or(body.set).unwrap_or(SampleSet::Soft));
            paint_capsule(&clip_whistle, w_bar, w_col, &body.whistle_label, w_hovered);
        } else if w_hovered {
            clip_whistle.rect_filled(w_bar, crate::theme::RADIUS_SMALL, p.accent.gamma_multiply(0.10));
            clip_whistle.rect_stroke(w_bar, crate::theme::RADIUS_SMALL, Stroke::new(1.0, p.accent.gamma_multiply(0.55)), egui::StrokeKind::Inside);
        }
        let w_triggered = allow_edit
            && match app.tool() {
                ToolKind::Draw => primary_pressed && alt_down && w_hovered,
                ToolKind::Select => w_resp.double_clicked() || (double_clicked && w_hovered),
                _ => false,
            };
        if w_triggered {
            actions.push(Action::ToggleSliderWhistleLane { body_index: body.index, set: state.whistle_set });
        }

        // `slidertick` diamonds along `body.tick_times_ms`
        for &tick_ms in &body.tick_times_ms {
            let tx = time_left + x_of(tick_ms);
            if tx < time_left - 6.0 || tx > drawer_rect.right() + 6.0 {
                continue;
            }
            let center = Pos2::new(tx, tick_rect.center().y);
            let custom = tick_overrides.get(&(tick_ms.round() as i64)).copied();
            let col = if custom.is_some() { p.warning } else { s_col };
            let hit_r = 7.0;
            let hovered = hover_pos.is_some_and(|hp| (hp - center).length() <= hit_r);
            paint_diamond(&clip_tick, center, if hovered { 5.2 } else { 4.2 }, col, hovered);
            if allow_edit && hovered && (primary_pressed || secondary_clicked) {
                open_tick_popover = Some((body.index, tick_ms, center, ui.ctx().cumulative_frame_nr(), app.document_generation()));
            }
        }
    }
    if let Some(pop) = open_tick_popover {
        state.tick_popover = Some(pop);
    }

    pointer_in_drawer && (primary_pressed || double_clicked)
}

/// Renders the floating `slidertick` editor popover when a tick diamond is clicked.
pub fn show_tick_popover(ctx: &egui::Context, app: &mut Application, state: &mut SliderLanesState, dismiss: bool) {
    if dismiss {
        state.close_popover();
        return;
    }
    let Some((body_index, tick_ms, anchor, opened_frame, doc_gen)) = state.tick_popover else {
        return;
    };
    if doc_gen != app.document_generation() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.close_popover();
        return;
    }
    let Some(info) = app.slider_body_info(body_index) else {
        state.close_popover();
        return;
    };
    let p = theme::palette();
    let screen = ctx.content_rect();
    let pop_w = 264.0;
    let pop_h = 210.0;
    let pos = Pos2::new(
        anchor.x.clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(screen.left() + 8.0)),
        (anchor.y + 10.0).clamp(screen.top() + 8.0, (screen.bottom() - pop_h - 8.0).max(screen.top() + 8.0)),
    );
    let current_custom = app.slider_tick_override_at(tick_ms);
    let custom_files = app.custom_slidertick_samples();
    let mut close_now = false;

    let area = egui::Area::new(egui::Id::unique("slider-tick-popover")).order(egui::Order::Foreground).fixed_pos(pos).interactable(true).show(ctx, |ui| {
        crate::theme::surface().inner_margin(10).show(ui, |ui| {
            ui.set_width(pop_w - 20.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Slider tick").size(12.0).family(theme::semi_family()).color(p.text));
                ui.label(RichText::new(format!("{tick_ms:.0} ms")).size(10.5).color(p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("×").size(13.0).color(p.muted)).frame(false)).clicked() {
                        close_now = true;
                    }
                    if ui.small_button("▶").on_hover_text("Audition tick").clicked() {
                        let _ = app.audition_slider_tick_at(body_index, tick_ms);
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Native set (osu! rule: shared with sliderslide)").size(10.0).color(p.muted));
            ui.horizontal(|ui| {
                for (set, lbl) in [(SampleSet::Normal, "Normal"), (SampleSet::Soft, "Soft"), (SampleSet::Drum, "Drum")] {
                    let active = current_custom.is_none() && info.set == Some(set);
                    let resp = ui.selectable_label(active, lbl);
                    if resp.clicked() {
                        let _ = app.set_slider_tick_native_set(body_index, tick_ms, set);
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Custom tick sample (+5 ms green line)").size(10.0).color(p.muted));
            if let Some((set, idx)) = current_custom {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}-slidertick{idx}", set_slug(set))).size(10.5).color(p.warning));
                    if ui.small_button("Reset").clicked() {
                        let _ = app.set_slider_tick_override(body_index, tick_ms, None);
                    }
                });
            }
            if custom_files.is_empty() {
                let set = info.set.unwrap_or(SampleSet::Soft);
                if ui.small_button(format!("Use custom index 2 ({}-slidertick2)", set_slug(set))).clicked() {
                    let _ = app.set_slider_tick_override(body_index, tick_ms, Some((set, 2)));
                }
            } else {
                egui::ScrollArea::vertical().max_height(96.0).show(ui, |ui| {
                    for (set, idx, filename) in &custom_files {
                        let active = current_custom == Some((*set, *idx));
                        if ui.selectable_label(active, filename).clicked() {
                            let _ = app.set_slider_tick_override(body_index, tick_ms, Some((*set, *idx)));
                        }
                    }
                });
            }
        });
    });

    if close_now {
        state.close_popover();
        return;
    }
    if ctx.cumulative_frame_nr() > opened_frame {
        let outside = ctx.input(|i| {
            (i.pointer.primary_pressed() || i.pointer.secondary_pressed()) && i.pointer.interact_pos().is_some_and(|pos| !area.response.rect.contains(pos))
        });
        if outside {
            state.close_popover();
        }
    }
}

fn paint_capsule(painter: &egui::Painter, rect: Rect, accent: Color32, label: &str, hovered: bool) {
    let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), if hovered { 72 } else { 46 });
    let stroke = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), if hovered { 235 } else { 175 });
    painter.rect_filled(rect, crate::theme::RADIUS_SMALL, fill);
    painter.rect_stroke(rect, crate::theme::RADIUS_SMALL, Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
    if rect.width() >= 42.0 {
        painter.text(Pos2::new(rect.left() + 6.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(10.0), theme::palette().text);
    }
}

fn paint_diamond(painter: &egui::Painter, c: Pos2, r: f32, col: Color32, hovered: bool) {
    let pts = vec![Pos2::new(c.x, c.y - r), Pos2::new(c.x + r, c.y), Pos2::new(c.x, c.y + r), Pos2::new(c.x - r, c.y)];
    let stroke = if hovered { Stroke::new(1.5, theme::palette().text) } else { Stroke::new(1.0, theme::palette().canvas) };
    painter.add(egui::Shape::convex_polygon(pts, col, stroke));
}

fn set_color(set: SampleSet) -> Color32 {
    let p = theme::palette();
    match set {
        SampleSet::Normal => p.teal,
        SampleSet::Soft => p.accent,
        SampleSet::Drum => p.kick,
    }
}

fn set_word(set: SampleSet) -> &'static str {
    match set {
        SampleSet::Normal => "Normal",
        SampleSet::Soft => "Soft",
        SampleSet::Drum => "Drum",
    }
}

fn set_slug(set: SampleSet) -> &'static str {
    match set {
        SampleSet::Normal => "normal",
        SampleSet::Soft => "soft",
        SampleSet::Drum => "drum",
    }
}

fn cycle_set(set: SampleSet) -> SampleSet {
    match set {
        SampleSet::Normal => SampleSet::Soft,
        SampleSet::Soft => SampleSet::Drum,
        SampleSet::Drum => SampleSet::Normal,
    }
}
