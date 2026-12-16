//! Direct Slider Body, Whistle & Tick editor:
//! - Shared instant controls (`show_controls`) used in BOTH the Song-bar right-click popover and
//!   Left Inspector › Selection › Slider body sounds (zero manual "Apply body" button).
//! - Subtle tick dot markers along zoomed-in slider spans on the Song objects bar + right-click
//!   hit-testing (`paint_song_slider_ticks_and_hit_test`).

use crate::theme;
use crate::timeline::{Action, Song, View};
use dawsu_application::{Application, SliderBodyInfo, SliderBodyPreview};
use dawsu_foundation::SampleSet;
use eframe::egui::{self, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, vec2};

/// Persistent UI state for the floating Song-bar slider body popover.
#[derive(Default)]
pub struct SliderPopoverState {
    /// `(body_index, anchor_pos, opened_frame, document_generation)`.
    pub open: Option<(usize, Pos2, u64, u64)>,
    /// Live drag value for the volume slider `(body_index, draft_pct)`.
    pub vol_draft: Option<(usize, i32)>,
}

impl SliderPopoverState {
    pub fn open_at(&mut self, ctx: &egui::Context, body_index: usize, anchor: Pos2, doc_gen: u64) {
        self.open = Some((body_index, anchor, ctx.cumulative_frame_nr(), doc_gen));
        self.vol_draft = None;
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
        self.vol_draft = None;
    }
}

/// Paints subtle slider-tick dots along zoomed-in slider spans on the Song objects bar and emits
/// `Action::OpenSliderBodyPopover` when a slider span is right-clicked.
#[expect(clippy::too_many_arguments, reason = "Song-bar overlay pass from timeline::show")]
pub fn paint_song_slider_ticks_and_hit_test(
    ui: &egui::Ui,
    objects_painter: &egui::Painter,
    song_row: Rect,
    time_left: f32,
    view: &View,
    song: &Song,
    spans: std::ops::Range<usize>,
    object_y: f32,
    diameter: f32,
    allow_right_click: bool,
    actions: &mut Vec<Action>,
) {
    let p = theme::palette();
    let half_band = (diameter * 0.5).max(8.0);
    let tick_col = p.text.gamma_multiply(0.78);
    let tick_outline = p.canvas.gamma_multiply(0.85);
    let right_click = if allow_right_click && !egui::Popup::is_any_open(ui.ctx()) {
        ui.input(|i| i.pointer.secondary_clicked().then(|| i.pointer.interact_pos().or(i.pointer.hover_pos())).flatten())
    } else {
        None
    };
    let mut hit_object: Option<(usize, Pos2)> = None;

    for &(kind, start, end, object) in &song.gameplay_spans[spans] {
        if kind != "slider" {
            continue;
        }
        let x1 = time_left + view.x_of(start);
        let x2 = time_left + view.x_of(end);
        let span_w = (x2 - x1).abs();
        if span_w >= 18.0
            && let Some(ticks) = song.slider_ticks.get(&object)
        {
            for &tick_ms in ticks {
                let tx = time_left + view.x_of(tick_ms);
                if tx >= song_row.left() - 4.0 && tx <= song_row.right() + 4.0 {
                    let center = Pos2::new(tx, object_y);
                    objects_painter.circle_filled(center, 2.5, tick_outline);
                    objects_painter.circle_filled(center, 1.7, tick_col);
                }
            }
        }
        if let Some(pos) = right_click {
            let hit_rect = Rect::from_min_max(Pos2::new(x1.min(x2) - 4.0, object_y - half_band), Pos2::new(x1.max(x2) + 4.0, object_y + half_band));
            if song_row.contains(pos) && hit_rect.contains(pos) {
                hit_object = Some((object, pos));
            }
        }
    }

    if let Some((object, at)) = hit_object {
        actions.push(Action::OpenSliderBodyPopover { object, at });
    }
}

/// Renders the floating Song-bar slider body popover when open.
pub fn show_popover(ctx: &egui::Context, app: &mut Application, state: &mut SliderPopoverState, dismiss: bool) {
    if dismiss {
        state.close();
        return;
    }
    let Some((body_index, anchor, opened_frame, doc_gen)) = state.open else {
        return;
    };
    if doc_gen != app.document_generation() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.close();
        return;
    }
    let Some(info) = app.slider_body_info(body_index) else {
        state.close();
        return;
    };

    let p = theme::palette();
    let screen = ctx.content_rect();
    let pop_w = 278.0;
    let pop_h = 248.0;
    let pos = Pos2::new(
        anchor.x.clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(screen.left() + 8.0)),
        (anchor.y + 8.0).clamp(screen.top() + 8.0, (screen.bottom() - pop_h - 8.0).max(screen.top() + 8.0)),
    );
    let busy = app.is_busy() || app.is_stroke_open();
    let mut close_clicked = false;

    let area = egui::Area::new(egui::Id::unique("slider-body-popover")).order(egui::Order::Foreground).fixed_pos(pos).interactable(true).show(ctx, |ui| {
        crate::theme::surface().inner_margin(12).show(ui, |ui| {
            ui.set_width(pop_w - 24.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Slider body sounds").size(12.5).family(theme::semi_family()).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = ui.add(egui::Button::new(RichText::new("×").size(13.0).color(p.muted)).frame(false));
                    if close.on_hover_text("Close (Esc)").clicked() {
                        close_clicked = true;
                    }
                    ui.label(RichText::new(format!("{:.0}–{:.0} ms", info.start_ms, info.end_ms)).size(10.5).color(p.muted));
                });
            });
            ui.add_space(6.0);
            show_controls(ui, app, &info, &mut state.vol_draft, busy);
        });
    });

    if close_clicked {
        state.close();
        return;
    }

    if ctx.cumulative_frame_nr() > opened_frame {
        let outside = ctx.input(|i| {
            (i.pointer.primary_pressed() || i.pointer.secondary_pressed()) && i.pointer.interact_pos().is_some_and(|pos| !area.response.rect.contains(pos))
        });
        if outside {
            state.close();
        }
    }
}

/// Instant slider body, whistle, tick, and volume controls shared by both the Song-bar popover and
/// Left Inspector › Selection › Slider body sounds.
pub fn show_controls(ui: &mut egui::Ui, app: &mut Application, info: &SliderBodyInfo, vol_draft: &mut Option<(usize, i32)>, busy: bool) {
    let p = theme::palette();

    // 1. Slide & tick sample set (segmented Normal | Soft | Drum).
    ui.horizontal(|ui| {
        ui.label(RichText::new("Slide & tick").size(11.5).color(p.secondary));
        if info.set.is_none() {
            ui.label(RichText::new("· Current sample").size(10.5).color(p.muted));
        }
    });
    ui.add_space(3.0);
    let set_enabled = !busy && info.set.is_some();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (set, label, a11y) in [
            (SampleSet::Normal, "Normal", "Slide & tick Normal"),
            (SampleSet::Soft, "Soft", "Slide & tick Soft"),
            (SampleSet::Drum, "Drum", "Slide & tick Drum"),
        ] {
            let active = info.set == Some(set);
            if seg_button(ui, set_enabled, active, label, a11y).clicked()
                && let Err(err) = app.edit_slider_body_at(info.index, Some(set), Some(info.whistle_set), info.whistle, info.volume)
            {
                app.set_error(Some(err));
            }
        }
    });

    ui.add_space(7.0);

    // 2. Slide whistle switch + whistle sample set (Auto | Normal | Soft | Drum).
    ui.horizontal(|ui| {
        ui.label(RichText::new("Slide whistle").size(11.5).color(p.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sw = ui.add_enabled_ui(!busy, |ui| crate::chrome::switch(ui, info.whistle)).inner;
            if sw.clicked()
                && let Err(err) = app.edit_slider_body_at(info.index, None, Some(info.whistle_set), !info.whistle, info.volume)
            {
                app.set_error(Some(err));
            }
        });
    });
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (choice, label, a11y) in [
            (None, "Auto", "Whistle Auto"),
            (Some(SampleSet::Normal), "Normal", "Whistle Normal"),
            (Some(SampleSet::Soft), "Soft", "Whistle Soft"),
            (Some(SampleSet::Drum), "Drum", "Whistle Drum"),
        ] {
            let active = info.whistle_set == choice;
            if seg_button(ui, !busy, active, label, a11y).clicked()
                && let Err(err) = app.edit_slider_body_at(info.index, None, Some(choice), info.whistle, info.volume)
            {
                app.set_error(Some(err));
            }
        }
    });

    ui.add_space(7.0);

    // 3. Body volume (5%..=100%, live drag draft committed once on release).
    let mut vol = match *vol_draft {
        Some((idx, v)) if idx == info.index => v,
        _ => info.volume.clamp(5, 100),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new("Body volume").size(11.5).color(p.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{vol}%")).size(11.5).monospace().color(p.text));
        });
    });
    let slider_resp = ui.add_enabled(!busy, egui::Slider::new(&mut vol, 5..=100).show_value(false));
    if slider_resp.dragged() {
        *vol_draft = Some((info.index, vol));
    }
    if slider_resp.drag_stopped() || (slider_resp.changed() && !slider_resp.dragged()) {
        *vol_draft = None;
        if vol != info.volume
            && let Err(err) = app.edit_slider_body_at(info.index, None, Some(info.whistle_set), info.whistle, vol)
        {
            app.set_error(Some(err));
        }
    }
    ui.label(RichText::new("Changing body volume also updates the slider head.").size(10.0).color(p.muted));

    ui.add_space(6.0);

    // 4. Active sample summary + tick count + instant audition buttons.
    let tick_count = info.tick_times_ms.len();
    let tick_summary = if tick_count == 0 {
        "No ticks".to_owned()
    } else if tick_count == 1 {
        format!("1 tick ({})", info.tick_label)
    } else {
        format!("{tick_count} ticks ({})", info.tick_label)
    };
    ui.label(RichText::new(format!("{} · {}", info.slide_label, tick_summary)).size(10.5).color(p.muted));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if preview_button(ui, !busy, "▶ Slide", &format!("Preview {}", info.slide_label)).clicked()
            && let Err(err) = app.audition_slider_body(info.index, SliderBodyPreview::Slide)
        {
            app.set_error(Some(err));
        }
        if preview_button(ui, !busy && tick_count > 0, "▶ Tick", &format!("Preview {}", info.tick_label)).clicked()
            && let Err(err) = app.audition_slider_body(info.index, SliderBodyPreview::Tick)
        {
            app.set_error(Some(err));
        }
        if preview_button(ui, !busy, "▶ Whistle", &format!("Preview {}", info.whistle_label)).clicked()
            && let Err(err) = app.audition_slider_body(info.index, SliderBodyPreview::Whistle)
        {
            app.set_error(Some(err));
        }
    });
}

/// Group-editing controls for 2+ selected sliders in Left Inspector › Selection › Slider body sounds,
/// applying every change across `body_indices` in a single Undo step.
pub fn show_multi_controls(ui: &mut egui::Ui, app: &mut Application, body_indices: &[usize], vol_draft: &mut Option<i32>, busy: bool) {
    let infos: Vec<SliderBodyInfo> = body_indices.iter().filter_map(|&i| app.slider_body_info(i)).collect();
    if infos.is_empty() {
        *vol_draft = None;
        return;
    }
    let p = theme::palette();

    // 1. Slide & tick sample set (Normal | Soft | Drum).
    let first_set = infos[0].set;
    let mixed_set = infos.iter().any(|b| b.set != first_set);
    let uniform_set = (!mixed_set).then_some(first_set).flatten();
    let any_settable = infos.iter().any(|b| b.set.is_some());
    ui.horizontal(|ui| {
        ui.label(RichText::new("Slide & tick").size(11.5).color(p.secondary));
        if mixed_set {
            ui.label(RichText::new("· Mixed").size(10.5).color(p.muted));
        } else if !any_settable {
            ui.label(RichText::new("· Current sample").size(10.5).color(p.muted));
        }
    });
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (set, label, a11y) in [
            (SampleSet::Normal, "Normal", "Slide & tick Normal"),
            (SampleSet::Soft, "Soft", "Slide & tick Soft"),
            (SampleSet::Drum, "Drum", "Slide & tick Drum"),
        ] {
            let active = uniform_set == Some(set);
            if seg_button(ui, !busy && any_settable, active, label, a11y).clicked()
                && let Err(err) = app.set_slider_bodies_slide_batch(body_indices, set)
            {
                app.set_error(Some(err));
            }
        }
    });

    ui.add_space(7.0);

    // 2. Slide whistle switch + whistle sample set (Normal | Soft | Drum).
    let all_whistle = infos.iter().all(|b| b.whistle);
    let any_whistle = infos.iter().any(|b| b.whistle);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Slide whistle").size(11.5).color(p.secondary));
        if any_whistle && !all_whistle {
            ui.label(RichText::new("· Mixed").size(10.5).color(p.muted));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sw = ui.add_enabled_ui(!busy, |ui| crate::chrome::switch(ui, all_whistle)).inner;
            sw.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, !busy, all_whistle, "Slide whistle"));
            if sw.clicked()
                && let Err(err) = app.set_slider_bodies_whistle_batch(body_indices, !all_whistle, None)
            {
                app.set_error(Some(err));
            }
        });
    });
    ui.add_space(3.0);
    let eff_w = |b: &SliderBodyInfo| b.whistle_set.or(b.set);
    let on_whistles: Vec<Option<SampleSet>> = infos.iter().filter(|b| b.whistle).map(eff_w).collect();
    let uniform_w = match on_whistles.as_slice() {
        [first, rest @ ..] if rest.iter().all(|s| s == first) => *first,
        _ => None,
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (set, label, a11y) in
            [(SampleSet::Normal, "Normal", "Whistle Normal"), (SampleSet::Soft, "Soft", "Whistle Soft"), (SampleSet::Drum, "Drum", "Whistle Drum")]
        {
            let active = uniform_w == Some(set);
            if seg_button(ui, !busy, active, label, a11y).clicked()
                && let Err(err) = app.set_slider_bodies_whistle_batch(body_indices, true, Some(set))
            {
                app.set_error(Some(err));
            }
        }
    });

    ui.add_space(7.0);

    // 3. Body volume (5%..=100%, live drag draft committed once on release across all selected sliders).
    let lo = infos.iter().map(|b| b.volume.clamp(5, 100)).min().unwrap_or(100);
    let hi = infos.iter().map(|b| b.volume.clamp(5, 100)).max().unwrap_or(100);
    let mut vol = vol_draft.unwrap_or_else(|| if lo == hi { lo } else { (lo + hi) / 2 });
    let readout = if vol_draft.is_some() || lo == hi { format!("{vol}%") } else { format!("{lo}–{hi}%") };
    ui.horizontal(|ui| {
        ui.label(RichText::new("Body volume").size(11.5).color(p.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(readout).size(11.5).monospace().color(p.text));
        });
    });
    let slider_resp = ui.add_enabled(!busy, egui::Slider::new(&mut vol, 5..=100).show_value(false));
    if slider_resp.dragged() {
        *vol_draft = Some(vol);
    }
    if slider_resp.drag_stopped() || (slider_resp.changed() && !slider_resp.dragged()) {
        *vol_draft = None;
        if let Err(err) = app.set_slider_bodies_volume_batch(body_indices, vol) {
            app.set_error(Some(err));
        }
    }
    ui.label(RichText::new("Changing body volume also updates slider heads.").size(10.0).color(p.muted));

    ui.add_space(6.0);
    let total_ticks: usize = infos.iter().map(|b| b.tick_times_ms.len()).sum();
    ui.label(RichText::new(format!("{} sliders · {total_ticks} ticks", infos.len())).size(10.5).color(p.muted));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if preview_button(ui, !busy, "▶ Slide", &format!("Preview {}", infos[0].slide_label)).clicked()
            && let Err(err) = app.audition_slider_body(infos[0].index, SliderBodyPreview::Slide)
        {
            app.set_error(Some(err));
        }
        if preview_button(ui, !busy, "▶ Whistle", &format!("Preview {}", infos[0].whistle_label)).clicked()
            && let Err(err) = app.audition_slider_body(infos[0].index, SliderBodyPreview::Whistle)
        {
            app.set_error(Some(err));
        }
    });
}

fn seg_button(ui: &mut egui::Ui, enabled: bool, active: bool, label: &str, a11y_label: &str) -> egui::Response {
    let p = theme::palette();
    let font = if active { theme::semibold(11.0) } else { FontId::proportional(11.0) };
    let ink = if !enabled {
        p.disabled
    } else if active {
        p.accent_text_on(p.selected)
    } else {
        p.text
    };
    let fill = if active { p.selected } else { p.control };
    let stroke = if active { Stroke::new(1.0, p.accent) } else { Stroke::new(1.0, p.border) };
    let btn = egui::Button::new(RichText::new(label).font(font).color(ink))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .min_size(vec2(48.0, 22.0));
    let resp = ui.add_enabled(enabled, btn);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, a11y_label));
    resp
}

fn preview_button(ui: &mut egui::Ui, enabled: bool, label: &str, tip: &str) -> egui::Response {
    let p = theme::palette();
    let ink = if enabled { p.text } else { p.disabled };
    let btn = egui::Button::new(RichText::new(label).size(11.0).color(ink))
        .fill(p.control)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .min_size(vec2(64.0, 22.0));
    ui.add_enabled(enabled, btn).on_hover_text(tip)
}

/// Right-click context menu for one or multiple selected slider bars in the `Slider sounds` drawer.
pub(crate) fn bar_context_menu(resp: &egui::Response, body_index: usize, selected: &[usize], actions: &mut Vec<crate::timeline::Action>) {
    let targets = if selected.len() > 1 && selected.contains(&body_index) { selected.to_vec() } else { vec![body_index] };
    let scope = if targets.len() > 1 { format!("{} sliders", targets.len()) } else { "slider".to_owned() };
    resp.context_menu(|ui| {
        crate::theme::menu(ui);
        ui.label(RichText::new(format!("Apply to {scope}")).size(11.0).color(theme::palette().muted));
        ui.separator();
        for (set, label) in [(SampleSet::Normal, "Slide: Normal"), (SampleSet::Soft, "Slide: Soft"), (SampleSet::Drum, "Slide: Drum")] {
            if ui.button(label).clicked() {
                actions.push(crate::timeline::Action::SetSliderSlideBatch { bodies: targets.clone(), set });
                ui.close();
            }
        }
        ui.separator();
        for (set, label) in [(SampleSet::Normal, "Whistle: Normal"), (SampleSet::Soft, "Whistle: Soft"), (SampleSet::Drum, "Whistle: Drum")] {
            if ui.button(label).clicked() {
                actions.push(crate::timeline::Action::SetSliderWhistleBatch { bodies: targets.clone(), whistle: true, set: Some(set) });
                ui.close();
            }
        }
        if ui.button("Remove whistle").clicked() {
            actions.push(crate::timeline::Action::SetSliderWhistleBatch { bodies: targets.clone(), whistle: false, set: None });
            ui.close();
        }
    });
}
