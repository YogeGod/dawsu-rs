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
use std::collections::BTreeSet;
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

/// Under this width a row's name needs the room: the set shrinks to its letter.
const ROOMY: f32 = 242.0;
/// Under this width the icon goes too, as on the lanes, and "Slide whistle" is "Whistle".
const TIGHT: f32 = 204.0;

/// The sample set pill and the on/off switch at the right of a row's header `hrect`.
pub fn row_controls(hrect: Rect) -> (Rect, Rect) {
    let mid = hrect.center().y;
    let compact = hrect.width() < ROOMY;
    let switch = Rect::from_center_size(Pos2::new(hrect.right() - if compact { 18.0 } else { 24.0 }, mid), vec2(26.0, 16.0));
    let pill_w = if compact { 22.0 } else { 54.0 };
    let gap = if compact { 4.0 } else { 8.0 };
    let pill = Rect::from_min_max(Pos2::new(switch.left() - gap - pill_w, mid - 9.0), Pos2::new(switch.left() - gap, mid + 9.0));
    (pill, switch)
}

/// Per-window UI state for the `SliderSamples` drawer (active placement sets, selection, tick popover).
#[derive(Clone, Debug, PartialEq)]
pub struct SliderLanesState {
    pub slide_set: SampleSet,
    pub whistle_set: SampleSet,
    /// Open tick editor popover: `(body_index, tick_ms, anchor_pos, opened_frame, doc_gen)`.
    pub tick_popover: Option<(usize, f64, Pos2, u64, u64)>,
    /// Multi-selected slider body indices in the `Slider sounds` drawer.
    pub selected_bodies: BTreeSet<usize>,
    selection_anchor: Option<usize>,
    marquee_start: Option<Pos2>,
    selected_doc_gen: u64,
    /// Saved multi-selection from the first click of a double-click on a selected bar.
    pre_click_selection: Option<(f64, BTreeSet<usize>)>,
    /// True when the user last clicked inside the Slider sounds drawer; cleared on outside click.
    pub focused: bool,
    /// Last-drawn expanded drawer rect (used to scope `Ctrl+A` to slider sounds while hovering/editing).
    last_drawer_rect: Rect,
    /// Per-revision cached slider bodies + custom `+5 ms` tick overrides (zero per-frame `.osu` reparsing).
    cache: Option<(ViewStateToken, SliderDrawerSnapshot)>,
}

impl Default for SliderLanesState {
    fn default() -> Self {
        Self {
            slide_set: SampleSet::Soft,
            whistle_set: SampleSet::Soft,
            tick_popover: None,
            selected_bodies: BTreeSet::new(),
            selection_anchor: None,
            marquee_start: None,
            selected_doc_gen: 0,
            pre_click_selection: None,
            focused: false,
            last_drawer_rect: Rect::NOTHING,
            cache: None,
        }
    }
}

impl SliderLanesState {
    pub fn close_popover(&mut self) {
        self.tick_popover = None;
    }

    fn clear_selection(&mut self) {
        self.selected_bodies.clear();
        self.selection_anchor = None;
        self.marquee_start = None;
        self.pre_click_selection = None;
    }

    /// Sorted selected slider body indices (drawer selection, else Song-bar / hit-selected sliders).
    pub fn selected_bodies_vec(&self, app: &Application) -> Vec<usize> {
        let body_count = app.document().map_or(0, |d| d.composer.hitsounds().bodies().len());
        if self.selected_doc_gen == app.document_generation() && !self.selected_bodies.is_empty() {
            return self.selected_bodies.iter().copied().filter(|&i| i < body_count).collect();
        }
        let mut out: BTreeSet<usize> = app.selected_song_objects().iter().filter_map(|&o| app.slider_body_for_object(o)).collect();
        if out.is_empty()
            && let Some(idx) = app.document().and_then(|doc| doc.selected_slider_body_index())
        {
            out.insert(idx);
        }
        out.into_iter().filter(|&i| i < body_count).collect()
    }

    /// True when `Ctrl+A` should select only slider sounds (drawer open and focused, hovered, or
    /// already holding a slider-sound selection).
    pub fn is_editing_sliders(&self, app: &Application, ctx: &egui::Context) -> bool {
        if !app.preferences().slider_samples_drawer_open || app.document().is_none() {
            return false;
        }
        let has_sel = self.selected_doc_gen == app.document_generation() && !self.selected_bodies.is_empty();
        let hovered = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| self.last_drawer_rect.contains(p));
        self.focused || has_sel || hovered
    }

    /// Selects every slider body in the open difficulty inside the `Slider sounds` drawer.
    pub fn select_all(&mut self, app: &Application) {
        let count = app.document().map_or(0, |d| d.composer.hitsounds().bodies().len());
        self.selected_doc_gen = app.document_generation();
        self.selected_bodies = (0..count).collect();
        self.selection_anchor = count.checked_sub(1);
        self.focused = true;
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
    let p = theme::palette();
    let open = app.preferences().slider_samples_drawer_open;
    let header_rect = Rect::from_min_max(drawer_rect.min, Pos2::new(drawer_rect.right(), drawer_rect.top() + HEADER_H));
    let header_left = Rect::from_min_max(header_rect.min, Pos2::new(time_left, header_rect.bottom()));
    let lane_h = lane_h(app);
    let y0 = header_rect.bottom();
    let row = |i: f32| Rect::from_min_max(Pos2::new(time_left, y0 + lane_h * i), Pos2::new(drawer_rect.right(), y0 + lane_h * (i + 1.0)));
    let (slide_rect, whistle_rect, tick_rect) = (row(0.0), row(1.0), row(2.0));

    // Paint row fills, active cycle tint (matching the lanes below), and aligned timeline grid lines before borrowing `view.slider_lanes`.
    if open {
        let editor = crate::grid::editor_palette(&p);
        for lrect in [slide_rect, whistle_rect, tick_rect] {
            let hrect = Rect::from_min_max(Pos2::new(drawer_rect.left(), lrect.top()), Pos2::new(time_left, lrect.bottom()));
            painter.rect_filled(hrect, 0.0, p.panel);
            painter.rect_filled(lrect, 0.0, editor.grid_bg);
            painter.hline(hrect.x_range(), lrect.bottom() - 0.5, Stroke::new(1.0, p.border));
            painter.hline(lrect.x_range(), lrect.bottom() - 0.5, Stroke::new(1.0, editor.grid));
        }
        let grid_rect = Rect::from_min_max(Pos2::new(time_left, y0), drawer_rect.max);
        crate::cycle_ruler::paint_cycle_tint(ui, painter, grid_rect, app, view, time_left, &p);
        let width = (drawer_rect.right() - time_left).max(0.0);
        if width > 0.0
            && let Some(spec) = app.document().map(crate::grid::Spec::of)
        {
            let marks = crate::grid::lane_marks(&spec, start_ms, start_ms + f64::from(width) * ms_per_px, 1.0 / ms_per_px);
            crate::grid::paint_editor_lines(painter, grid_rect, &marks, time_left, &editor, app.preferences().stable_snap_colors);
        }
    }

    let state = &mut view.slider_lanes;
    let doc_gen = app.document_generation();
    if state.selected_doc_gen != doc_gen {
        state.clear_selection();
        state.selected_doc_gen = doc_gen;
    }
    let tok = app.view_state_token().without_transport();
    if !state.cache.as_ref().is_some_and(|(t, _)| *t == tok) {
        state.cache = Some((tok, app.slider_drawer_snapshot()));
    }
    let body_count = state.cache.as_ref().expect("populated above").1.bodies.len();
    state.selected_bodies.retain(|&i| i < body_count);
    let mut selected_indices = state.selected_bodies_vec(app);
    let snapshot = &state.cache.as_ref().expect("populated above").1;
    let (bodies, tick_overrides) = (&snapshot.bodies, &snapshot.tick_overrides);

    // 1. Header: "Slider sounds", fold arrow, and slider/selection count.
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
    let count = if selected_indices.len() > 1 {
        format!("{} selected", selected_indices.len())
    } else if bodies.len() == 1 {
        "1 slider".to_owned()
    } else {
        format!("{} sliders", bodies.len())
    };
    if header_left.width() >= 185.0 {
        painter.text(Pos2::new(header_left.right() - 10.0, header_left.center().y), Align2::RIGHT_CENTER, &count, FontId::proportional(11.0), p.muted);
    }
    let toggle_resp = toggle_resp.on_hover_text(format!(
        "{count}\nThe sounds a slider plays along its body: the slide, the slide whistle ({whistle_count} sliders have it) and the ticks.\nClick to {} the rows.",
        if open { "hide" } else { "show" }
    ));
    if toggle_resp.clicked() {
        actions.push(Action::ToggleSliderSamplesDrawer);
    }

    let pointer_in_drawer = ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).is_some_and(|pos| drawer_rect.contains(pos));
    if !open {
        state.last_drawer_rect = Rect::NOTHING;
        state.focused = false;
        return pointer_in_drawer && ui.input(|i| i.pointer.primary_pressed());
    }
    state.last_drawer_rect = drawer_rect;
    if ui.input(|i| i.pointer.primary_pressed() || i.pointer.secondary_pressed()) {
        state.focused = pointer_in_drawer;
    }

    // 2. Three row headers: icon tile, name, sample set pill, and whistle switch.
    let selected_list: Vec<&dawsu_application::SliderBodyInfo> = selected_indices.iter().filter_map(|&i| bodies.get(i)).collect();
    let tool_tip = match app.tool() {
        ToolKind::Draw => "Click to select (Ctrl/Shift multi-select). Alt+click a bar to change it; right-click for menu.",
        ToolKind::Select => "Click or drag-select (Ctrl/Shift multi-select). Double-click a bar to change it; right-click for menu.",
        _ => "Click to select sliders; use Select (double-click) or Draw (Alt+click) or right-click to edit.",
    };

    let (narrow, tight) = (time_left - drawer_rect.left() < ROOMY, time_left - drawer_rect.left() < TIGHT);
    for (idx, lrect) in [slide_rect, whistle_rect, tick_rect].into_iter().enumerate() {
        let hrect = Rect::from_min_max(Pos2::new(drawer_rect.left(), lrect.top()), Pos2::new(time_left, lrect.bottom()));
        let mid = hrect.center().y;
        let (name, icon) = ROWS[idx];
        let shown_name = if tight && idx == 1 { "Whistle" } else { name };
        let mut tile = crate::lanes::lane_tile_rect(hrect.left(), mid, lane_h, false);
        if tight {
            tile = tile.translate(egui::vec2(hrect.left() + 12.0 - tile.right(), 0.0));
        } else {
            crate::lanes::paint_lane_tile(painter, tile, icon, p.control, p.secondary);
        }
        let (pill, switch) = row_controls(hrect);
        let name_x = tile.right() + 10.0;
        let name_right = if idx == 2 { hrect.right() - 8.0 } else { pill.left() - 4.0 };
        let name_budget = (name_right - name_x).max(16.0);
        let mut name_job = egui::text::LayoutJob::simple_singleline(shown_name.to_owned(), theme::semibold(12.5), p.text);
        name_job.wrap = egui::text::TextWrapping::truncate_at_width(name_budget);
        let name_galley = ui.fonts_mut(|f| f.layout_job(name_job));
        let name_end = name_x + name_galley.size().x;
        painter.galley(Pos2::new(name_x, mid - name_galley.size().y * 0.5), name_galley, p.text);
        ui.interact(
            Rect::from_min_max(tile.min, Pos2::new((pill.left() - 2.0).max(tile.right()), tile.bottom())),
            ui.scope_id().with(("slider-row-name", idx)),
            egui::Sense::hover(),
        )
        .on_hover_text(format!("{}\n{tool_tip}", ROW_TIPS[idx]));

        if idx == 2 {
            let set_lbl = match selected_list.as_slice() {
                [] => "Slide's set",
                [first, rest @ ..] if rest.iter().all(|b| b.set == first.set) => first.set.map_or("Slide's set", set_word),
                _ => "Mixed",
            };
            let lbl_w = painter.layout_no_wrap(set_lbl.to_owned(), FontId::proportional(11.5), p.muted).size().x;
            if pill.right() - name_end >= lbl_w + 8.0 {
                painter.text(Pos2::new(pill.right(), mid), Align2::RIGHT_CENTER, set_lbl, FontId::proportional(11.5), p.muted);
            }
            continue;
        }
        let whistle = idx == 1;
        let whistle_on_list: Vec<&dawsu_application::SliderBodyInfo> = selected_list.iter().copied().filter(|b| b.whistle).collect();
        let active_list = if whistle { &whistle_on_list } else { &selected_list };
        let fallback_set = if whistle { state.whistle_set } else { state.slide_set };
        let set_of = |b: &dawsu_application::SliderBodyInfo| if whistle { b.whistle_set.or(b.set) } else { b.set }.unwrap_or(fallback_set);
        let (shown_set, mixed_pill) = match active_list.as_slice() {
            [] => (fallback_set, false),
            [first, rest @ ..] => {
                let s0 = set_of(first);
                (s0, rest.iter().any(|b| set_of(b) != s0))
            }
        };
        // The small letter is drawn 22 × 18: the click area is the row's height.
        let hit = Rect::from_center_size(pill.center(), vec2(pill.width().max(24.0), lane_h.max(24.0)));
        let resp = ui.interact(hit, ui.scope_id().with(("slider-set-pill", idx)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name} sample set")));
        let ink = set_color(shown_set);
        let set_text = match (mixed_pill, narrow) {
            (true, false) => "Mixed",
            (true, true) => "*",
            (false, false) => set_word(shown_set),
            (false, true) => set_word(shown_set).get(..1).unwrap_or_default(),
        };
        painter.rect_filled(pill, crate::theme::RADIUS_SMALL, if resp.hovered() { p.control } else { crate::timeline_ux::blend(p.panel, ink, 0.16) });
        painter.rect_stroke(pill, crate::theme::RADIUS_SMALL, Stroke::new(1.0, ink.gamma_multiply(0.55)), egui::StrokeKind::Inside);
        painter.text(pill.center(), Align2::CENTER_CENTER, set_text, theme::semibold(11.0), ink);
        let target = match (whistle, active_list.len()) {
            (_, 0) => "the next slider you turn on",
            (_, 1) => "the selected slider",
            (true, _) => "all selected sliders with whistle",
            (false, _) => "all selected sliders",
        };
        let resp = resp.on_hover_text(format!("{name} sample set of {target}. Click: Normal, Soft, Drum."));
        if resp.clicked() || resp.secondary_clicked() {
            let next = cycle_set(shown_set);
            if !whistle && !selected_indices.is_empty() {
                actions.push(Action::SetSliderSlideBatch { bodies: selected_indices.clone(), set: next });
            } else if whistle && !whistle_on_list.is_empty() {
                actions.push(Action::SetSliderWhistleBatch { bodies: whistle_on_list.iter().map(|b| b.index).collect(), whistle: true, set: Some(next) });
            }
            if whistle {
                state.whistle_set = next;
            } else {
                state.slide_set = next;
            }
        }
        if whistle {
            let any_selected = !selected_list.is_empty();
            let all_on = any_selected && selected_list.iter().all(|b| b.whistle);
            let resp = ui.interact(switch, ui.scope_id().with("slider-whistle-switch"), if any_selected { egui::Sense::click() } else { egui::Sense::hover() });
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, any_selected, all_on, WHISTLE_SWITCH_LABEL));
            crate::chrome::paint_switch(painter, switch, all_on, any_selected);
            let tip = match selected_list.len() {
                0 => "Select one or more sliders to turn their slide whistle on or off.",
                1 => "Turn the slide whistle of the selected slider on or off.",
                _ => "Turn slide whistle on or off for all selected sliders.",
            };
            if any_selected && resp.on_hover_text(tip).clicked() {
                let (on_next, set) = if all_on { (false, None) } else { (true, Some(state.whistle_set)) };
                actions.push(Action::SetSliderWhistleBatch { bodies: selected_indices.clone(), whistle: on_next, set });
            }
        }
    }

    // 3. Multi-select (Click / Ctrl / Shift / Marquee / Esc), paint bars & tick dots, and handle edits.
    let (
        hover_pos,
        drag_pos,
        primary_pressed,
        primary_down,
        primary_released,
        alt_down,
        ctrl_down,
        shift_down,
        double_clicked,
        secondary_clicked,
        esc_pressed,
        now_sec,
    ) = ui.input(|i| {
        let mut press_pos = None;
        let (mut alt_e, mut ctrl_e, mut shift_e) = (false, false, false);
        for e in &i.events {
            if let egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers } = e {
                press_pos = Some(*pos);
                alt_e |= modifiers.alt;
                ctrl_e |= modifiers.ctrl || modifiers.command;
                shift_e |= modifiers.shift;
            }
        }
        (
            press_pos.or(i.pointer.interact_pos()).or(i.pointer.hover_pos()),
            i.pointer.interact_pos().or(i.pointer.latest_pos()).or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.modifiers.alt || alt_e,
            i.modifiers.ctrl || i.modifiers.command || ctrl_e,
            i.modifiers.shift || shift_e,
            i.pointer.button_double_clicked(egui::PointerButton::Primary),
            i.pointer.secondary_clicked(),
            i.key_pressed(egui::Key::Escape),
            i.time,
        )
    });
    let pointer_on_bg = hover_pos.is_none_or(|pos| ui.ctx().layer_id_at(pos).is_none_or(|l| l.order == egui::Order::Background));
    let allow_edit = !app.is_busy() && !app.is_stroke_open() && !egui::Popup::is_any_open(ui.ctx()) && state.tick_popover.is_none() && pointer_on_bg;

    let (clip_slide, clip_whistle, clip_tick) = (painter.with_clip_rect(slide_rect), painter.with_clip_rect(whistle_rect), painter.with_clip_rect(tick_rect));
    let pad_y = 4.0f32.min((lane_h - 6.0).max(0.0) * 0.5);
    let end_r = (lane_h - 2.0 * pad_y).max(6.0) * 0.5;
    let bars_rect = Rect::from_min_max(slide_rect.min, whistle_rect.max);

    let hit_span = |body: &dawsu_application::SliderBodyInfo| -> Option<(f32, f32)> {
        let (x1, x2) = (time_left + x_of(body.start_ms), time_left + x_of(body.end_ms));
        if x2 < time_left - end_r - 8.0 || x1 > drawer_rect.right() + end_r + 8.0 {
            return None;
        }
        let hx1 = (x1 - end_r).max(time_left);
        Some((hx1, (x2 + end_r).min(drawer_rect.right()).max(hx1 + 6.0)))
    };
    let bar_at = |pos: Pos2| -> Option<usize> {
        let in_y = (pos.y >= slide_rect.top() + pad_y && pos.y <= slide_rect.bottom() - pad_y)
            || (pos.y >= whistle_rect.top() + pad_y && pos.y <= whistle_rect.bottom() - pad_y);
        in_y.then(|| bodies.iter().find_map(|b| hit_span(b).filter(|&(a, c)| pos.x >= a && pos.x <= c).map(|_| b.index))).flatten()
    };

    if allow_edit && esc_pressed && !state.selected_bodies.is_empty() {
        state.selected_bodies.clear();
        state.selection_anchor = None;
        state.marquee_start = None;
        state.pre_click_selection = None;
        selected_indices.clear();
    }
    if allow_edit
        && primary_pressed
        && !alt_down
        && !double_clicked
        && let Some(pos) = hover_pos
        && bars_rect.contains(pos)
    {
        if let Some(idx) = bar_at(pos) {
            if ctrl_down {
                if state.selected_bodies.is_empty() {
                    state.selected_bodies.extend(selected_indices.iter().copied());
                }
                if !state.selected_bodies.remove(&idx) {
                    state.selected_bodies.insert(idx);
                }
                state.selection_anchor = Some(idx);
                state.pre_click_selection = None;
            } else if shift_down {
                let anchor = state.selection_anchor.or_else(|| selected_indices.first().copied()).unwrap_or(idx);
                state.selected_bodies = (anchor.min(idx)..=anchor.max(idx)).filter(|&i| i < bodies.len()).collect();
                state.selection_anchor = Some(anchor);
                state.pre_click_selection = None;
            } else {
                let prev: BTreeSet<usize> =
                    if state.selected_bodies.is_empty() { selected_indices.iter().copied().collect() } else { state.selected_bodies.clone() };
                // The second press of a double-click finds only its own bar selected: what the first one found counts.
                let second = prev.iter().eq([&idx]) && state.pre_click_selection.as_ref().is_some_and(|(t, old)| now_sec - t < 0.65 && old.contains(&idx));
                if !second {
                    state.pre_click_selection = (prev.len() > 1 && prev.contains(&idx)).then_some((now_sec, prev));
                }
                state.selected_bodies = std::iter::once(idx).collect();
                state.selection_anchor = Some(idx);
            }
            if app.tool() == ToolKind::Select {
                state.marquee_start = Some(pos);
            }
            selected_indices = state.selected_bodies.iter().copied().collect();
        } else if app.tool() == ToolKind::Select {
            state.marquee_start = Some(pos);
        } else if !ctrl_down && !shift_down {
            state.selected_bodies.clear();
            state.selection_anchor = None;
            state.pre_click_selection = None;
            selected_indices.clear();
        }
    }
    if !allow_edit {
        state.marquee_start = None;
    }
    let mut active_marquee: Option<Rect> = None;
    if let Some(start) = state.marquee_start {
        let cur = drag_pos.unwrap_or(start);
        let dragged = (cur - start).length() > 4.0;
        if primary_released || !primary_down {
            state.marquee_start = None;
            if dragged {
                let mrect = Rect::from_two_pos(start, cur).intersect(bars_rect);
                if !(ctrl_down || shift_down) {
                    state.selected_bodies.clear();
                }
                for b in bodies {
                    if let Some((hx1, hx2)) = hit_span(b)
                        && hx2 >= mrect.left()
                        && hx1 <= mrect.right()
                    {
                        state.selected_bodies.insert(b.index);
                    }
                }
                state.selection_anchor = state.selected_bodies.iter().next().copied();
                state.pre_click_selection = None;
                selected_indices = state.selected_bodies.iter().copied().collect();
            } else if bar_at(start).is_none() && !ctrl_down && !shift_down {
                state.selected_bodies.clear();
                state.selection_anchor = None;
                state.pre_click_selection = None;
                selected_indices.clear();
            }
        } else if dragged {
            active_marquee = Some(Rect::from_two_pos(start, cur).intersect(bars_rect));
        }
    }

    let mut open_tick_popover = None;
    for body in bodies {
        let Some((hit_x1, hit_x2)) = hit_span(body) else { continue };
        let (x1, x2) = (time_left + x_of(body.start_ms), time_left + x_of(body.end_ms));
        let cx1 = x1.max(time_left - 24.0);
        let cx2 = x2.min(drawer_rect.right() + 24.0).max(cx1);
        let (track_x1, track_x2) = (cx1 - end_r, cx2 + end_r);
        let is_selected = selected_indices.contains(&body.index);

        // `sliderslide` osu!-style stadium bar
        let s_bar = Rect::from_min_max(Pos2::new(hit_x1, slide_rect.top() + pad_y), Pos2::new(hit_x2, slide_rect.bottom() - pad_y));
        let s_track = Rect::from_min_max(Pos2::new(track_x1, slide_rect.top() + pad_y), Pos2::new(track_x2, slide_rect.bottom() - pad_y));
        let s_resp = ui
            .interact(s_bar, ui.scope_id().with(("slider-slide-bar", body.index)), egui::Sense::click())
            .on_hover_text(format!("{} (slide)\n{tool_tip}", body.slide_label));
        crate::slider_popover::bar_context_menu(&s_resp, body.index, &selected_indices, actions);
        let s_col = set_color(body.set.unwrap_or(SampleSet::Normal));
        let s_hovered = s_resp.hovered() || hover_pos.is_some_and(|hp| s_bar.contains(hp));
        paint_osu_slider_bar(&clip_slide, s_track, x1, x2, s_col, s_hovered, is_selected);
        let s_dbl = s_resp.double_clicked() || (double_clicked && s_hovered);
        let s_triggered = allow_edit
            && match app.tool() {
                ToolKind::Draw => primary_pressed && alt_down && s_hovered,
                ToolKind::Select => s_dbl,
                _ => false,
            };
        if s_triggered {
            if s_dbl
                && let Some((t, old)) = state.pre_click_selection.take()
                && (now_sec - t) < 0.65
                && old.contains(&body.index)
            {
                state.selected_bodies = old;
                selected_indices = state.selected_bodies.iter().copied().collect();
            }
            if selected_indices.len() > 1 && selected_indices.contains(&body.index) {
                let next = if body.set == Some(state.slide_set) { cycle_set(state.slide_set) } else { state.slide_set };
                actions.push(Action::SetSliderSlideBatch { bodies: selected_indices.clone(), set: next });
            } else {
                actions.push(Action::ToggleSliderSlideLane { body_index: body.index, set: state.slide_set });
            }
        }

        // `sliderwhistle` osu!-style stadium bar (or subtle ghost stadium preview when off and hovered/selected)
        let w_bar = Rect::from_min_max(Pos2::new(hit_x1, whistle_rect.top() + pad_y), Pos2::new(hit_x2, whistle_rect.bottom() - pad_y));
        let w_track = Rect::from_min_max(Pos2::new(track_x1, whistle_rect.top() + pad_y), Pos2::new(track_x2, whistle_rect.bottom() - pad_y));
        let w_tip = if body.whistle { format!("{} (slide whistle)\n{tool_tip}", body.whistle_label) } else { format!("Slide whistle off\n{tool_tip}") };
        let w_resp = ui.interact(w_bar, ui.scope_id().with(("slider-whistle-bar", body.index)), egui::Sense::click()).on_hover_text(w_tip);
        crate::slider_popover::bar_context_menu(&w_resp, body.index, &selected_indices, actions);
        let w_hovered = w_resp.hovered() || hover_pos.is_some_and(|hp| w_bar.contains(hp));
        if body.whistle {
            let w_col = set_color(body.whistle_set.or(body.set).unwrap_or(SampleSet::Soft));
            paint_osu_slider_bar(&clip_whistle, w_track, x1, x2, w_col, w_hovered, is_selected);
        } else if w_hovered || is_selected {
            let fill = if is_selected { p.warning.gamma_multiply(0.10) } else { p.accent.gamma_multiply(0.10) };
            let stroke = if is_selected { Stroke::new(1.5, p.warning.gamma_multiply(0.75)) } else { Stroke::new(1.0, Color32::from_white_alpha(140)) };
            clip_whistle.rect_filled(w_track, theme::radius_round(w_track), fill);
            clip_whistle.rect_stroke(w_track, theme::radius_round(w_track), stroke, egui::StrokeKind::Inside);
        }
        let w_dbl = w_resp.double_clicked() || (double_clicked && w_hovered);
        let w_triggered = allow_edit
            && match app.tool() {
                ToolKind::Draw => primary_pressed && alt_down && w_hovered,
                ToolKind::Select => w_dbl,
                _ => false,
            };
        if w_triggered {
            if w_dbl
                && let Some((t, old)) = state.pre_click_selection.take()
                && (now_sec - t) < 0.65
                && old.contains(&body.index)
            {
                state.selected_bodies = old;
                selected_indices = state.selected_bodies.iter().copied().collect();
            }
            if selected_indices.len() > 1 && selected_indices.contains(&body.index) {
                let all_match = selected_indices.iter().filter_map(|&i| bodies.get(i)).all(|b| b.whistle && b.whistle_set.or(b.set) == Some(state.whistle_set));
                let (whistle, set) = if all_match { (false, None) } else { (true, Some(state.whistle_set)) };
                actions.push(Action::SetSliderWhistleBatch { bodies: selected_indices.clone(), whistle, set });
            } else {
                actions.push(Action::ToggleSliderWhistleLane { body_index: body.index, set: state.whistle_set });
            }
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
            let t_resp = t_resp.on_hover_text(format!("{tick_label}. Click to change tick sample."));
            let hovered = t_resp.hovered() || hover_pos.is_some_and(|hp| (hp - center).length() <= hit_r);
            paint_osu_tick_dot(&clip_tick, center, col, custom.is_some(), hovered || is_open_here);
            let clicked = t_resp.clicked() || t_resp.secondary_clicked() || (hovered && (primary_pressed || secondary_clicked));
            if allow_edit && clicked {
                open_tick_popover = Some((body.index, tick_ms, center, ui.ctx().cumulative_frame_nr(), app.document_generation()));
            }
        }
    }
    if let Some(mrect) = active_marquee {
        let clip = painter.with_clip_rect(bars_rect);
        clip.rect_filled(mrect, crate::theme::RADIUS_MARK, p.accent.gamma_multiply(0.16));
        clip.rect_stroke(mrect, crate::theme::RADIUS_MARK, Stroke::new(1.2, p.accent), egui::StrokeKind::Inside);
    }
    if let Some(pop) = open_tick_popover {
        state.tick_popover = Some(pop);
    }

    pointer_in_drawer && (primary_pressed || double_clicked || state.marquee_start.is_some())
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
    use crate::controls::{Choice, Pick};
    let mut close_now = false;
    let mut browse_clicked = false;

    let area = egui::Area::new(egui::Id::unique("slider-tick-popover")).order(egui::Order::Foreground).fixed_pos(pos).interactable(true).show(ctx, |ui| {
        crate::theme::surface().inner_margin(10).show(ui, |ui| {
            ui.set_width(pop_w - 20.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Slider tick").size(12.0).family(theme::semi_family()).color(p.text));
                ui.label(RichText::new(format!("{tick_ms:.0} ms")).size(10.5).color(p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(crate::chrome::corner_room(10.0));
                    if ui.add(egui::Button::new("▶").min_size(egui::vec2(28.0, 24.0))).on_hover_text("Audition tick").clicked() {
                        let _ = app.audition_slider_tick_at(body_index, tick_ms);
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Native set (osu! rule: shared with sliderslide)").size(10.0).color(p.muted));
            ui.add_space(2.0);
            let sets =
                [(SampleSet::Normal, "Normal", "Tick set Normal"), (SampleSet::Soft, "Soft", "Tick set Soft"), (SampleSet::Drum, "Drum", "Tick set Drum")];
            let choices = sets.map(|(set, label, name)| Choice::new(set, label, current_custom.is_none() && info.set == Some(set)).name(name));
            if let Some(set) = Pick::SMALL.show(ui, &choices)
                && let Err(err) = app.set_slider_tick_native_set(body_index, tick_ms, set)
            {
                app.set_error(Some(err));
            }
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
            close_now = crate::chrome::corner_close(ui, 10.0, "Close", "Close (Esc)").clicked();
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

/// Paints an osu!-style stadium slider bar (darkened track shade + crisp white/silver or gold
/// selection rim + circular head & tail endcaps), keeping labels in hover tooltips.
fn paint_osu_slider_bar(painter: &egui::Painter, track_rect: Rect, x1: f32, x2: f32, accent: Color32, hovered: bool, selected: bool) {
    let base_fill = crate::wave::track_shade(accent);
    let track_fill = if hovered {
        crate::timeline_ux::blend(base_fill, accent, 0.22)
    } else if selected {
        crate::timeline_ux::blend(base_fill, accent, 0.14)
    } else {
        base_fill
    };
    let rim_col = if selected { theme::palette().warning } else { Color32::from_white_alpha(if hovered { 235 } else { 175 }) };
    let rim_w = if selected { 2.0 } else { 1.5 };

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
