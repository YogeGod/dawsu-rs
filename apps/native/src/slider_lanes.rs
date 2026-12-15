//! Collapsible "Slider sounds" drawer (the `SliderSamples` lanes) directly below `Song · objects`:
//! - Header bar (`Slider sounds ▸` / `▾`) persisted in `Preferences::slider_samples_drawer_open`.
//! - Three 1:1 timeline-aligned lanes (`Slide`, `Slide whistle`, `Tick`) with timeline grid lines.
//! - `Alt + Left-click` with Draw (Pen) tool or `Double Left-click` with Select tool toggles
//!   osu!-style slider body bars (`sliderslide` / `sliderwhistle`).
//! - Clicking/right-clicking a `slidertick` dot opens a compact osu!-legal tick editor
//!   (native set coupled with `sliderslide`, custom `+5 ms` green-line `slidertick<N>` overrides,
//!   and custom audio file import).

use crate::theme;
use crate::timeline::{Action, View};
use dawsu_application::{Application, SliderDrawerSnapshot, ViewStateToken};
use dawsu_editor::tools::ToolKind;
use dawsu_foundation::SampleSet;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, vec2};
use std::path::PathBuf;

pub const HEADER_H: f32 = 26.0;
pub const HEADER_LABEL: &str = "Slider sounds";
pub const WHISTLE_SWITCH_LABEL: &str = "Slide whistle on the selected slider";

/// The rows' names and icons, in the osu! words the lane headers use.
const ROWS: [(&str, crate::lanes::LaneIcon); 3] =
    [("Slide", crate::lanes::LaneIcon::Slide), ("Slide whistle", crate::lanes::LaneIcon::Whistle), ("Tick", crate::lanes::LaneIcon::Tick)];
const ROW_TIPS: [&str; 3] = [
    "Slide: the sound that loops while the cursor follows a slider.",
    "Slide whistle: an addition that loops on top of the slide when a slider has a whistle on its body.",
    "Tick: plays on each slider tick, in the slider's sample set. Click a tick dot to change that tick's sample.",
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

/// Height reserved directly below `Song · objects` for the `SliderSamples` drawer.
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
            crate::chrome::paint_switch(painter, switch, on, selected.is_some());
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

    // 2b. Timeline grid lines across the three rows, aligned pixel-for-pixel with Song objects and Lanes.
    if let Some(spec) = app.document().map(crate::grid::Spec::of) {
        let grid_rect = Rect::from_min_max(Pos2::new(time_left, y0), drawer_rect.max);
        let width = (drawer_rect.right() - time_left).max(0.0);
        if width > 0.0 {
            let marks = crate::grid::lane_marks(&spec, start_ms, start_ms + f64::from(width) * ms_per_px, 1.0 / ms_per_px);
            crate::grid::paint_lines(painter, grid_rect, &marks, time_left, &p);
        }
    }

    // 3. Paint osu!-style slider body bars & clickable tick dots + handle Alt+Click (Draw) / Double-click (Select).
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
    let pad_y = 4.0f32.min((lane_h - 6.0).max(0.0) * 0.5);
    let bar_h = (lane_h - 2.0 * pad_y).max(6.0);
    let end_r = bar_h * 0.5;

    let mut open_tick_popover = None;
    for body in bodies {
        let x1 = time_left + x_of(body.start_ms);
        let x2 = time_left + x_of(body.end_ms);
        if x2 < time_left - end_r - 8.0 || x1 > drawer_rect.right() + end_r + 8.0 {
            continue;
        }
        let hit_x1 = (x1 - end_r).max(time_left);
        let hit_x2 = (x2 + end_r).min(drawer_rect.right()).max(hit_x1 + 6.0);
        let cx1 = x1.max(time_left - 24.0);
        let cx2 = x2.min(drawer_rect.right() + 24.0).max(cx1);
        let track_x1 = cx1 - end_r;
        let track_x2 = cx2 + end_r;

        // `sliderslide` osu!-style stadium bar
        let s_bar = Rect::from_min_max(Pos2::new(hit_x1, slide_rect.top() + pad_y), Pos2::new(hit_x2, slide_rect.bottom() - pad_y));
        let s_track = Rect::from_min_max(Pos2::new(track_x1, slide_rect.top() + pad_y), Pos2::new(track_x2, slide_rect.bottom() - pad_y));
        let s_resp = ui
            .interact(s_bar, ui.scope_id().with(("slider-slide-bar", body.index)), egui::Sense::click())
            .on_hover_text(format!("{} (slide)\n{tool_tip}", body.slide_label));
        let s_col = set_color(body.set.unwrap_or(SampleSet::Normal));
        let s_hovered = s_resp.hovered() || hover_pos.is_some_and(|hp| s_bar.contains(hp));
        paint_osu_slider_bar(&clip_slide, s_track, x1, x2, s_col, s_hovered);
        let s_triggered = allow_edit
            && match app.tool() {
                ToolKind::Draw => primary_pressed && alt_down && s_hovered,
                ToolKind::Select => s_resp.double_clicked() || (double_clicked && s_hovered),
                _ => false,
            };
        if s_triggered {
            actions.push(Action::ToggleSliderSlideLane { body_index: body.index, set: state.slide_set });
        }

        // `sliderwhistle` osu!-style stadium bar (or subtle ghost stadium preview when off and hovered)
        let w_bar = Rect::from_min_max(Pos2::new(hit_x1, whistle_rect.top() + pad_y), Pos2::new(hit_x2, whistle_rect.bottom() - pad_y));
        let w_track = Rect::from_min_max(Pos2::new(track_x1, whistle_rect.top() + pad_y), Pos2::new(track_x2, whistle_rect.bottom() - pad_y));
        let w_tip = if body.whistle { format!("{} (slide whistle)\n{tool_tip}", body.whistle_label) } else { format!("Slide whistle off\n{tool_tip}") };
        let w_resp = ui.interact(w_bar, ui.scope_id().with(("slider-whistle-bar", body.index)), egui::Sense::click()).on_hover_text(w_tip);
        let w_hovered = w_resp.hovered() || hover_pos.is_some_and(|hp| w_bar.contains(hp));
        if body.whistle {
            let w_col = set_color(body.whistle_set.or(body.set).unwrap_or(SampleSet::Soft));
            paint_osu_slider_bar(&clip_whistle, w_track, x1, x2, w_col, w_hovered);
        } else if w_hovered {
            clip_whistle.rect_filled(w_track, theme::radius_round(w_track), p.accent.gamma_multiply(0.10));
            clip_whistle.rect_stroke(w_track, theme::radius_round(w_track), Stroke::new(1.0, Color32::from_white_alpha(140)), egui::StrokeKind::Inside);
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

        // `slidertick` osu!-style clickable tick dots along `body.tick_times_ms`
        for (tick_idx, &tick_ms) in body.tick_times_ms.iter().enumerate() {
            let tx = time_left + x_of(tick_ms);
            if tx < time_left - 8.0 || tx > drawer_rect.right() + 8.0 {
                continue;
            }
            let center = Pos2::new(tx, tick_rect.center().y);
            let custom = tick_overrides.get(&(tick_ms.round() as i64)).copied();
            let col = if custom.is_some() { p.warning } else { crate::timeline_ux::blend(s_col, Color32::WHITE, 0.35) };
            let is_open_here = state.tick_popover.is_some_and(|(b, ms, _, _, _)| b == body.index && (ms - tick_ms).abs() < 0.5);
            let hit_r = 9.0;
            let hit_rect = Rect::from_center_size(center, vec2(hit_r * 2.0, hit_r * 2.0)).intersect(tick_rect);
            let tick_label = match custom {
                Some((set, idx)) => format!("{}-slidertick{idx}", set_slug(set)),
                None => format!("{} slidertick (default)", set_word(body.set.unwrap_or(SampleSet::Normal))),
            };
            let t_resp = ui.interact(hit_rect, ui.scope_id().with(("slider-tick-dot", body.index, tick_idx)), egui::Sense::click());
            let a11y_label = format!("Slider tick at {tick_ms:.0} ms ({tick_label})");
            t_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, a11y_label.clone()));
            let t_resp = t_resp.on_hover_text(format!("{tick_label} — click to change tick sample"));
            let hovered = t_resp.hovered() || hover_pos.is_some_and(|hp| (hp - center).length() <= hit_r);
            paint_osu_tick_dot(&clip_tick, center, col, custom.is_some(), hovered || is_open_here);
            let clicked = t_resp.clicked() || t_resp.secondary_clicked() || (hovered && (primary_pressed || secondary_clicked));
            if allow_edit && clicked {
                open_tick_popover = Some((body.index, tick_ms, center, ui.ctx().cumulative_frame_nr(), app.document_generation()));
            }
        }
    }
    if let Some(pop) = open_tick_popover {
        state.tick_popover = Some(pop);
    }

    pointer_in_drawer && (primary_pressed || double_clicked)
}

/// Picks an audio file for a custom slider tick via the native dialog, or the test hook in `#[cfg(test)]`.
fn pick_tick_sample_file() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(file) = TICK_SAMPLE_FILE_FOR_TEST.with(|p| p.borrow_mut().take()) {
        return Some(file);
    }
    #[cfg(not(test))]
    if let Some(file) = rfd::FileDialog::new().set_title("Choose slider tick audio file").add_filter("Audio sample", &["wav", "ogg", "mp3", "flac"]).pick_file()
    {
        return Some(file);
    }
    None
}

#[cfg(test)]
thread_local! {
    /// File `pick_tick_sample_file` returns in headless smoke tests.
    pub(crate) static TICK_SAMPLE_FILE_FOR_TEST: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Renders the floating `slidertick` editor popover when a tick dot is clicked.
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
    let pop_w = 282.0;
    let pop_h = 276.0;
    let pos = Pos2::new(
        anchor.x.clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(screen.left() + 8.0)),
        (anchor.y + 10.0).clamp(screen.top() + 8.0, (screen.bottom() - pop_h - 8.0).max(screen.top() + 8.0)),
    );
    let current_custom = app.slider_tick_override_at(tick_ms);
    let custom_files = app.custom_slidertick_samples();
    let target_set = current_custom.map(|(s, _)| s).or(info.set).unwrap_or(SampleSet::Soft);
    let mut close_now = false;
    let mut browse_clicked = false;

    let area = egui::Area::new(egui::Id::unique("slider-tick-popover")).order(egui::Order::Foreground).fixed_pos(pos).interactable(true).show(ctx, |ui| {
        crate::theme::surface().inner_margin(10).show(ui, |ui| {
            ui.set_width(pop_w - 20.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Slider tick").size(12.0).family(theme::semi_family()).color(p.text));
                ui.label(RichText::new(format!("{tick_ms:.0} ms")).size(10.5).color(p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("×").size(13.0).color(p.muted)).frame(false)).on_hover_text("Close (Esc)").clicked() {
                        close_now = true;
                    }
                    if ui.small_button("▶").on_hover_text("Audition tick").clicked() {
                        let _ = app.audition_slider_tick_at(body_index, tick_ms);
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Native set (osu! rule: shared with sliderslide)").size(10.0).color(p.muted));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (set, lbl) in [(SampleSet::Normal, "Normal"), (SampleSet::Soft, "Soft"), (SampleSet::Drum, "Drum")] {
                    let active = current_custom.is_none() && info.set == Some(set);
                    if tick_choice_button(ui, active, false, lbl, &format!("Tick set {lbl}"), 54.0).clicked()
                        && let Err(err) = app.set_slider_tick_native_set(body_index, tick_ms, set)
                    {
                        app.set_error(Some(err));
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Custom tick sample (+5 ms green line)").size(10.0).color(p.muted));
            ui.add_space(2.0);
            if let Some((set, idx)) = current_custom {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}-slidertick{idx}", set_slug(set))).size(10.5).color(p.warning));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Reset to default").clicked()
                            && let Err(err) = app.set_slider_tick_override(body_index, tick_ms, None)
                        {
                            app.set_error(Some(err));
                        }
                    });
                });
                ui.add_space(3.0);
            }
            let browse = egui::Button::new(RichText::new("Browse audio file…").size(11.0).color(p.text))
                .fill(p.control)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(theme::RADIUS_SMALL))
                .min_size(vec2(ui.available_width(), 22.0));
            if ui.add(browse).on_hover_text("Import a WAV, OGG, MP3, or FLAC file into this mapset as a custom slidertick sample").clicked() {
                browse_clicked = true;
            }
            if !custom_files.is_empty() {
                ui.add_space(4.0);
                egui::ScrollArea::vertical().id_salt("slider-tick-custom-files").max_height(84.0).show(ui, |ui| {
                    for (set, idx, filename) in &custom_files {
                        let active = current_custom == Some((*set, *idx));
                        if ui.selectable_label(active, filename).clicked() {
                            match app.set_slider_tick_override(body_index, tick_ms, Some((*set, *idx))) {
                                Ok(()) if app.preferences().audition => {
                                    let _ = app.audition_slider_tick_at(body_index, tick_ms);
                                }
                                Ok(()) => {}
                                Err(err) => app.set_error(Some(err)),
                            }
                        }
                    }
                });
            }
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Custom index ({}-slidertickN)", set_slug(target_set))).size(10.0).color(p.muted));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for idx in 2u32..=8 {
                    let active = current_custom == Some((target_set, idx));
                    let has_file = custom_files.iter().any(|(s, i, _)| *s == target_set && *i == idx);
                    let tip = format!("Use {}-slidertick{idx}{}", set_slug(target_set), if has_file { " (in mapset)" } else { "" });
                    if tick_choice_button(ui, active, has_file, &idx.to_string(), &format!("Custom tick index {idx}"), 28.0).on_hover_text(tip).clicked() {
                        match app.set_slider_tick_override(body_index, tick_ms, Some((target_set, idx))) {
                            Ok(()) if app.preferences().audition => {
                                let _ = app.audition_slider_tick_at(body_index, tick_ms);
                            }
                            Ok(()) => {}
                            Err(err) => app.set_error(Some(err)),
                        }
                    }
                }
            });
        });
    });

    if browse_clicked {
        if let Some(path) = pick_tick_sample_file()
            && let Err(err) = app.import_custom_slidertick_sample(body_index, tick_ms, target_set, &path)
        {
            app.set_error(Some(err));
        }
        return;
    }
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

fn tick_choice_button(ui: &mut egui::Ui, active: bool, highlight_border: bool, label: &str, a11y_label: &str, min_w: f32) -> egui::Response {
    let p = theme::palette();
    let font = if active { theme::semibold(11.0) } else { FontId::proportional(11.0) };
    let ink = if active { p.accent_text_on(p.selected) } else { p.text };
    let fill = if active { p.selected } else { p.control };
    let stroke = if active {
        Stroke::new(1.0, p.accent)
    } else if highlight_border {
        Stroke::new(1.0, p.warning.gamma_multiply(0.75))
    } else {
        Stroke::new(1.0, p.border)
    };
    let btn = egui::Button::new(RichText::new(label).font(font).color(ink))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(theme::RADIUS_SMALL))
        .min_size(vec2(min_w, 22.0));
    let resp = ui.add(btn);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, a11y_label));
    resp
}

/// Paints an osu!-style stadium slider bar (darkened track shade + crisp white/silver rim +
/// circular head & tail endcaps), keeping labels in hover tooltips rather than noisy text pills.
fn paint_osu_slider_bar(painter: &egui::Painter, track_rect: Rect, x1: f32, x2: f32, accent: Color32, hovered: bool) {
    let base_fill = crate::wave::track_shade(accent);
    let track_fill = if hovered { crate::timeline_ux::blend(base_fill, accent, 0.22) } else { base_fill };
    let rim_col = Color32::from_white_alpha(if hovered { 235 } else { 175 });
    let rim_w = 1.5;

    painter.rect_filled(track_rect, theme::radius_round(track_rect), track_fill);
    let inner = track_rect.shrink(rim_w * 0.5);
    if inner.width() > 0.0 && inner.height() > 0.0 {
        painter.rect_stroke(inner, theme::radius_round(inner), Stroke::new(rim_w, rim_col), egui::StrokeKind::Middle);
    }

    let cy = track_rect.center().y;
    let end_r = (track_rect.height() * 0.5 - rim_w * 0.5).max(2.0);
    let clip = painter.clip_rect();
    let cap_fill = if hovered { crate::timeline_ux::blend(accent, Color32::WHITE, 0.14) } else { accent };
    let cap_stroke = Stroke::new(rim_w, rim_col);
    if x2 - x1 >= 2.0 && x2 >= clip.left() - end_r - 2.0 && x2 <= clip.right() + end_r + 2.0 {
        painter.circle(Pos2::new(x2, cy), end_r, cap_fill, cap_stroke);
    }
    if x1 >= clip.left() - end_r - 2.0 && x1 <= clip.right() + end_r + 2.0 {
        painter.circle(Pos2::new(x1, cy), end_r, cap_fill, cap_stroke);
    }
}

/// Paints an osu!-style circular slider tick dot with a dark outer rim and bright specular center.
fn paint_osu_tick_dot(painter: &egui::Painter, c: Pos2, col: Color32, is_custom: bool, highlighted: bool) {
    let p = theme::palette();
    let r = if highlighted { 5.5 } else { 4.5 };
    if highlighted || is_custom {
        painter.circle_filled(c, r + 2.5, col.gamma_multiply(if highlighted { 0.34 } else { 0.20 }));
    }
    let outer_stroke = if highlighted { Stroke::new(1.2, Color32::WHITE) } else { Stroke::NONE };
    painter.circle(c, r + 1.0, p.canvas, outer_stroke);
    painter.circle_filled(c, r, col);
    painter.circle_filled(c, (r * 0.42).max(1.5), Color32::from_white_alpha(230));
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
