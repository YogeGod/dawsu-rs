use super::*;

/// Whether the volume panel shows a row's hits: a row with a selected hit while any is selected,
/// else the active lane's row (Tauri `visibleVolumeLanes`).
fn shows_volume(row: &Row, any_selected: bool, active: usize) -> bool {
    if any_selected { row.selected.contains(&true) } else { row.members.contains(&active) }
}

/// Whether a press snaps to the nearest hit: any press without Alt (Tauri's `!event.altKey`).
pub(super) fn on_volume_press(pressed: bool, alt: bool) -> bool {
    pressed && !alt
}

/// The scene rows the volume panel shows, which its clicks and the tools' strokes edit (Tauri's
/// `volume_lanes`); the active lane alone when none of its hits are on a row.
pub fn volume_rows(lanes: &Lanes, active: usize) -> Vec<usize> {
    let any_selected = lanes.rows.iter().any(|r| r.selected.contains(&true));
    let mut rows: Vec<usize> = lanes.rows.iter().filter(|r| shows_volume(r, any_selected, active)).flat_map(|r| r.members.iter().copied()).collect();
    if rows.is_empty() && !any_selected {
        rows.push(active);
    }
    rows
}

/// One bar of the volume panel: the moment's time, the volume it shows, whether a shown hit there
/// is selected, and the other shown hits' volumes that differ from it.
#[derive(Clone, Debug, PartialEq)]
pub struct VolumeBar {
    pub ms: f64,
    pub volume: i32,
    pub selected: bool,
    pub others: Vec<i32>,
    pub color: Option<[u8; 3]>,
}

/// The volume panel's bars: the lanes with a selected hit, else the active lane; at each moment the
/// active lane's hit (else the first shown) gives the bar.
pub fn volume_bars(lanes: &Lanes, active: usize) -> Vec<VolumeBar> {
    let any_selected = lanes.rows.iter().any(|r| r.selected.contains(&true));
    let mut hits = Vec::new();
    for row in lanes.rows.iter().filter(|r| shows_volume(r, any_selected, active)) {
        let primary = row.members.contains(&active);
        let row_rgb = row.colour.as_deref().and_then(crate::event_color::parse_hex_rgb);
        for (i, &ms) in row.hits_ms.iter().enumerate() {
            let color = row.hit_colors.get(i).copied().flatten().or(row_rgb);
            hits.push((ms, primary, row.gains.get(i).copied().unwrap_or(100), row.selected.get(i).copied().unwrap_or(false), color));
        }
    }
    // The active lane's hit first at each time; a stable sort keeps the rows' order otherwise.
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    let mut bars: Vec<VolumeBar> = Vec::new();
    for (ms, _, volume, selected, color) in hits {
        match bars.last_mut() {
            Some(bar) if bar.ms == ms => {
                bar.selected |= selected;
                if volume != bar.volume && !bar.others.contains(&volume) {
                    bar.others.push(volume);
                }
            }
            _ => bars.push(VolumeBar { ms, volume, selected, others: Vec::new(), color }),
        }
    }
    bars
}

/// The volume at `y` in the volume panel, on the scale its bars are drawn at (Tauri's pointer
/// `value`: `(height - y) / (height - 3) * 100`), from 5 to 100.
pub fn volume_at(y: f32, top: f32, height: f32) -> i32 {
    let ratio = (height - (y - top)) / (height - 3.0).max(1.0);
    ((ratio * 100.0).round() as i32).clamp(5, 100)
}

pub(super) struct Volume {
    pub(super) line_mode: bool,
    pub(super) vol_handle_bars: Vec<crate::volume_handles::Bar>,
}

impl Frame<'_, '_> {
    pub(super) fn prepare_volume(&self, view: &mut View) -> Volume {
        let app = self.app;
        let lanes_data = self.lanes_data;
        let keys = &self.keys;
        // Populate volume bar cache before pointer handling so smart handles can hit-test (C4).
        let (vtok, vlane) = (app.view_state_token().without_transport(), app.active_lane());
        let show_merges = app.preferences().show_set_merges;
        if keys.is_none() && !view.cache.set_merges.as_ref().is_some_and(|(t, s, _)| *t == vtok && *s == show_merges) {
            view.cache.set_merges = Some((vtok, show_merges, crate::timeline_merges::SetMergeOverlay::build(app)));
        }
        if keys.is_none() && !view.cache.volume_bars.as_ref().is_some_and(|(t, a, _)| *t == vtok && *a == vlane) {
            view.cache.volume_bars = Some((vtok, vlane, volume_bars(lanes_data, vlane)));
        }
        let line_mode = !view.mixer && keys.is_none() && app.preferences().volume_lane_line_mode;
        let vol_handle_bars = if keys.is_none() && !line_mode {
            crate::volume_handles::from_timeline_bars(&view.cache.volume_bars.as_ref().expect("populated above").2)
        } else {
            Vec::new()
        };
        Volume { line_mode, vol_handle_bars }
    }

    pub(super) fn volume_panel(&mut self, ui: &mut egui::Ui, view: &mut View, painter: &egui::Painter, volume: &Volume) {
        let app = self.app;
        let keys = &self.keys;
        let response = &self.response;
        let p = &self.palette;
        let actions = &mut self.actions;
        let Layout { rect, header_w, time_left, lower_h, volume_lane, lower_grip, .. } = self.layout;
        // The bottom split above Overview: shared left column with Volume/Velocity | Mixer segmented
        // control, plus the Volume lane, the Velocity lane (roll/velocity.rs)
        // or the docked Mixer (editor_screen.rs draws it inside view.mixer_rect).
        if app.preferences().show_controller && lower_h > 0.0 {
            let volume_header = Rect::from_min_max(Pos2::new(rect.left(), volume_lane.top()), Pos2::new(time_left, volume_lane.bottom()));
            painter.rect_filled(volume_header, 0.0, p.panel);
            if view.mixer {
                painter.rect_filled(volume_lane, 0.0, p.canvas);
                view.mixer_rect = Some(volume_lane);
            } else if keys.is_none() {
                painter.rect_filled(volume_lane, 0.0, p.canvas);
            }
            painter.hline(rect.left()..=rect.right(), volume_lane.top() + 0.5, crate::panel_sizes::edge_stroke(lower_grip, p));
            if !view.mixer {
                painter.vline(time_left - 0.5, volume_lane.top()..=volume_lane.bottom(), Stroke::new(1.0, p.border));
                volume_line::show_panel_header(ui, painter, app, view, keys.as_ref(), rect.left(), header_w, volume_lane, volume.line_mode, actions);
            }
            if !view.mixer && keys.is_none() {
                let lane_h = volume_lane.height();
                let y_of = |volume: f32| volume_lane.top() + lane_h - 1.0 - volume.clamp(0.0, 100.0) * (lane_h - 3.0) / 100.0;
                let volume_painter = painter.with_clip_rect(volume_lane);
                volume_painter.rect_filled(volume_lane, 0.0, p.volume);
                for percent in [100.0f32, 75.0, 50.0, 25.0, 0.0] {
                    let y = y_of(percent);
                    let major = percent == 100.0 || percent == 50.0 || percent == 0.0;
                    volume_painter.hline(volume_lane.x_range(), y, Stroke::new(1.0, if major { p.border } else { p.grid_sub }));
                    if if major { lane_h >= 64.0 } else { lane_h >= 96.0 } {
                        let (at, align) = if percent == 0.0 { (y - 1.0, Align2::LEFT_BOTTOM) } else { (y + 2.0, Align2::LEFT_TOP) };
                        volume_painter.text(Pos2::new(time_left + 5.0, at), align, format!("{percent}"), FontId::proportional(10.0), p.muted);
                    }
                }
                if volume.line_mode {
                    let bars = view.cache.volume_bars.as_ref().expect("populated above").2.clone();
                    volume_line::paint_and_interact_line(ui, &volume_painter, app, view, volume_lane, time_left, &bars, &y_of, actions);
                } else {
                    // Pass 1 (M5): ghost pre-drag bars behind live bars; then bars + Pass 2 smart handles overlay.
                    crate::volume_handles::paint_ghosts(&volume_painter, &view.vol_handles, volume_lane, true, |ms| time_left + view.x_of(ms), y_of);
                    let shown = &view.cache.volume_bars.as_ref().expect("populated above").2;
                    // Bars come in time order; draw discrete velocity stems in Per-note mode.
                    let r = crate::song_cull::point_range(|i| shown[i].ms, shown.len(), view.ms_of(-8.0), view.ms_of(volume_lane.right() - time_left + 8.0));
                    for bar in &shown[r] {
                        let x = time_left + view.x_of(bar.ms);
                        let top = y_of(bar.volume as f32);
                        if x < time_left - 8.0 || x > volume_lane.right() + 8.0 {
                            continue;
                        }
                        let colour = crate::event_color::resolve_volume_stem_color(bar.volume, bar.color);
                        volume_painter.rect_filled(Rect::from_min_max(Pos2::new(x - 2.5, top), Pos2::new(x + 2.5, volume_lane.bottom())), 0.0, colour);
                        volume_painter.rect_filled(
                            Rect::from_min_size(Pos2::new(x - 2.5, (top - 2.0).max(volume_lane.top())), egui::vec2(5.0, 5.0)),
                            0.0,
                            if bar.selected { egui::Color32::WHITE } else { colour },
                        );
                        for &other in &bar.others {
                            volume_painter.rect_filled(
                                Rect::from_min_size(Pos2::new(x - 3.0, y_of(other as f32) - 0.5), egui::vec2(6.0, 1.5)),
                                0.0,
                                egui::Color32::WHITE,
                            );
                        }
                    }
                    let bars: Vec<(f64, i32)> = shown.iter().map(|b| (b.ms, b.volume)).collect();
                    let vh_cfg = crate::volume_handles::Config {
                        id_salt: "hitsounds-vol",
                        lane: volume_lane,
                        bounds: dawsu_editor::volume_transform::ValueBounds::HITSOUNDS,
                        suffix: "%",
                        bar_reach_px: 10.0,
                        ramp_active: matches!(app.tool(), dawsu_editor::tools::ToolKind::Ramp | dawsu_editor::tools::ToolKind::Draw)
                            || ui.input(|i| i.modifiers.shift),
                        backend_stroke_open: Some(app.is_stroke_open()),
                        mean_override: app.active_volume_transform_mean(),
                        scope_rows: &self.volume_scope,
                        allow_marquee: !app.is_busy() && !view.pressing && app.tool() != dawsu_editor::tools::ToolKind::Draw,
                    };
                    let (vstart, vscale) = (view.start_ms, view.ms_per_px);
                    let vh_events = crate::volume_handles::show_overlay(
                        ui,
                        &volume_painter,
                        &mut view.vol_handles,
                        &volume.vol_handle_bars,
                        &vh_cfg,
                        |ms| time_left + ((ms - vstart) / vscale) as f32,
                        y_of,
                    );
                    crate::volume_handles::push_timeline_actions(vh_events, &self.volume_scope, |x| view.ms_of(x - time_left), actions);
                    // The volume bubble: suppressed while smart handles or a volume stroke are active (C4).
                    let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| {
                        volume_lane.contains(*p)
                            && response.hovered()
                            && !view.pressing
                            && !view.vol_handles.is_active()
                            && !view.vol_handles.contains_handle(*p)
                    });
                    let double = hover.is_some() && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
                    if let Some((ms, value)) = crate::volume_bubble::show(
                        ui,
                        &bars,
                        volume_lane,
                        view.ms_per_px,
                        |ms| time_left + view.x_of(ms),
                        |x| view.ms_of(x - time_left),
                        hover,
                        double,
                    ) {
                        actions.push(Action::MomentVolume { ms, value, lanes: self.volume_scope.clone() });
                    }
                }
            }
        }
    }
}
