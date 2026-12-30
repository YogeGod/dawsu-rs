//! Timeline parts: the Song bar's splitter and header, the Return-to-Playback anchor, the active
//! tool's cursor and the overview strip.

use crate::theme::Palette;
use crate::timeline::{Action, View};
use dawsu_application::Application;
use dawsu_editor::tools::ToolKind;
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke};

pub const SONG_H_DEFAULT: f32 = 84.0;
pub const SONG_H_MIN: f32 = 44.0;
pub const SONG_H_MAX: f32 = 220.0;
/// Share of the Song audio bar height used by gameplay hit circles (kept legible even when shrunk).
pub const SONG_OBJECT_RATIO: f32 = 0.58;

/// Actions emitted by the Song row header's stem control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StemAction {
    /// Flip between Song and attached drum stem.
    Toggle,
    /// Explicitly switch monitoring to drum stem (`true`) or full song (`false`).
    Monitor(bool),
    /// Open the AI drum separation window.
    OpenSeparateWindow,
    /// Open the native file picker to attach a local drum stem file.
    AttachFile,
}

/// Geometry of the title-row stem pill inside the Song header cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongHeaderStemLayout {
    pub title_max_x: f32,
    pub pill: Rect,
    pub segmented: bool,
}

/// Computes non-overlapping placement for the title-row `Song | Drums` pill inside `song_head`
/// across all valid header widths (`170..=250 px`) and heights (`44..=220 px`).
pub fn song_stem_pill_layout(song_head: Rect, has_stem: bool, running: bool) -> SongHeaderStemLayout {
    let compact = song_head.height() < 68.0;
    let title_y = if compact { song_head.top() + 11.0 } else { (song_head.center().y - 16.0).max(song_head.top() + 18.0) };
    let pill_h = if compact { 18.0 } else { 20.0 };
    let segmented = !running && song_head.width() >= 190.0;
    let pill_w = if running {
        72.0_f32.min((song_head.width() - 78.0).max(52.0))
    } else if segmented {
        86.0
    } else if has_stem {
        52.0
    } else {
        50.0
    };
    let pill_right = (song_head.right() - 6.0).max(song_head.left() + 34.0);
    let pill_left = (pill_right - pill_w).max(song_head.left() + 34.0);
    let pill = Rect::from_min_max(Pos2::new(pill_left, (title_y - pill_h * 0.5).max(song_head.top() + 1.0)), Pos2::new(pill_right, title_y + pill_h * 0.5));
    let title_max_x = (pill_left - 6.0).max(song_head.left() + 34.0);
    SongHeaderStemLayout { title_max_x, pill, segmented }
}

/// Sanitizes and clamps a persisted or dragged Song bar height into `44..=220 px`.
pub fn clamp_song_height(height: f32) -> f32 {
    if height.is_finite() { height.clamp(SONG_H_MIN, SONG_H_MAX) } else { SONG_H_DEFAULT }
}

/// Computes the effective Song bar height given the user preference and available timeline height.
pub fn effective_song_height(preferred: f32, timeline_height: f32, ruler_h: f32, guide_h: f32, overview_h: f32) -> f32 {
    let max_fit = (timeline_height - ruler_h - guide_h - overview_h - 80.0).max(SONG_H_MIN);
    clamp_song_height(preferred).min(max_fit)
}

/// Scales Song-row gameplay object diameter proportionally with the resizable Song bar height
/// (`58%` of bar height, `24 px` floor at valid bar heights, capped at `96 px`) so hit circles
/// stay clearly legible even when the Song bar is compact.
pub fn song_object_diameter(song_height: f32) -> f32 {
    if !song_height.is_finite() {
        return SONG_H_DEFAULT * SONG_OBJECT_RATIO;
    }
    let max_d = (song_height - 10.0).clamp(16.0, 96.0);
    let min_d = 24.0_f32.min(max_d);
    (song_height * SONG_OBJECT_RATIO).clamp(min_d, max_d)
}

/// Handles pointer hit-testing and vertical dragging on the bottom edge of the Song audio bar.
/// Returns `true` when the splitter owns the pointer (hover, active drag, or double-click reset).
pub fn update_song_bar_splitter(ui: &mut egui::Ui, song_top: f32, song_bottom: f32, left: f32, right: f32, view: &mut View, actions: &mut Vec<Action>) -> bool {
    let hit = Rect::from_min_max(Pos2::new(left, song_bottom - 3.5), Pos2::new(right, song_bottom + 3.5));
    let (pos, pressed, released, any_down, double_clicked) = ui.input(|i| {
        (
            i.pointer.interact_pos().or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.any_down(),
            i.pointer.button_double_clicked(egui::PointerButton::Primary),
        )
    });
    let over = pos.is_some_and(|pt| hit.contains(pt)) && pos.is_none_or(|pt| ui.ctx().layer_id_at(pt).is_none_or(|l| l.order == egui::Order::Background));

    if over && double_clicked {
        view.song_height = SONG_H_DEFAULT;
        view.song_resizing = false;
        actions.push(Action::SongHeight(SONG_H_DEFAULT));
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        return true;
    }
    if !view.song_resizing && over && pressed && !view.pressing && view.lane_reorder.is_none() {
        view.song_resizing = true;
    }
    if view.song_resizing {
        if let Some(pt) = pos {
            view.song_height = clamp_song_height(pt.y - song_top);
        }
        if released || !any_down {
            view.song_resizing = false;
            actions.push(Action::SongHeight(view.song_height));
        }
    }
    let active = over || view.song_resizing;
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    active
}

/// Paints the Song bar bottom resize divider (accented when hovered or dragged).
pub fn paint_song_bar_splitter(painter: &egui::Painter, song_bottom: f32, left: f32, right: f32, active: bool, p: &Palette) {
    let stroke = if active { Stroke::new(2.0, p.accent) } else { Stroke::new(1.0, p.border) };
    painter.hline(left..=right, song_bottom - 0.5, stroke);
}

/// Paints the Song row header (teal bar, title, M/S/Waveform/Music/Stem controls), adapting cleanly
/// across heights from `44 px` (compact) to `220 px`.
pub fn paint_song_header(ui: &mut egui::Ui, painter: &egui::Painter, app: &Application, view: &mut View, song_head: Rect, actions: &mut Vec<Action>) {
    let p = &crate::theme::palette();
    let head_painter = painter.with_clip_rect(song_head);
    let song_bg = p.chrome;
    head_painter.rect_filled(song_head, 0.0, song_bg);
    let strip = Rect::from_min_size(song_head.min, egui::vec2(24.0, song_head.height()));
    head_painter.rect_filled(strip.with_max_x(strip.left() + 3.), 0.0, p.teal);
    for (x, top, bottom) in [(2.0, 10.0, 13.0), (6.0, 6.0, 17.0), (10.0, 3.0, 21.0), (14.0, 8.0, 15.0), (18.0, 5.0, 18.0), (22.0, 10.0, 13.0)] {
        let at = |v: f32| v * 14.0 / 24.0;
        let left = strip.center().x - 1.;
        let top_y = if song_head.height() < 68. { song_head.top() + 4. } else { song_head.center().y - 23. };
        head_painter.line_segment([Pos2::new(left + at(x), top_y + at(top)), Pos2::new(left + at(x), top_y + at(bottom))], Stroke::new(1.5, p.teal));
    }
    let compact = song_head.height() < 68.0;
    let title_y = if compact { song_head.top() + 11.0 } else { (song_head.center().y - 16.0).max(song_head.top() + 18.0) };
    let btn_h = if compact { 20.0 } else { 25.0 };
    let btn_y = if compact { (song_head.bottom() - btn_h - 3.0).max(song_head.top() + 21.0) } else { title_y + 14.0 };
    let title_size = if compact { 11.5 } else { 13.0 };

    let has_stem = app.has_drum_stem();
    let job_progress = app.stem_separation_job_progress();
    let stem_loading = !has_stem && app.is_drum_stem_loading();
    let stem_running = job_progress.is_some() || stem_loading;
    let stem_layout = song_stem_pill_layout(song_head, has_stem, stem_running);

    let title_avail = stem_layout.title_max_x - (song_head.left() + 34.0);
    let title_text = if title_avail >= 86.0 { "Song · objects" } else { "Song" };
    let title_clip = Rect::from_min_max(Pos2::new(song_head.left() + 30.0, song_head.top()), Pos2::new(stem_layout.title_max_x, song_head.bottom()));
    head_painter.with_clip_rect(title_clip).text(
        Pos2::new(song_head.left() + 34.0, title_y),
        Align2::LEFT_CENTER,
        title_text,
        crate::theme::semibold(title_size),
        p.text,
    );

    paint_song_stem_control(ui, &head_painter, app, stem_layout, has_stem, job_progress, stem_loading, compact, p, actions);

    let song_muted = app.preferences().song_muted;
    let small = |ui: &mut egui::Ui, x: f32, w: f32, text: &str, on: bool, enabled: bool, tip: &str| {
        let x = if song_head.width() < 146.0 { x - 6.0 } else { x };
        let r = Rect::from_min_size(Pos2::new(song_head.left() + x, btn_y), egui::vec2(w, btn_h));
        let response = ui.interact(r, ui.scope_id().with(("song-tool", text)), if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, tip));
        // A lit M is blue and a lit S yellow, as on every lane; the two view buttons keep the soft face.
        let (lit, lit_ink) = match text {
            "M" => (p.accent, p.accent_ink),
            "S" => (p.warning, Color32::BLACK),
            _ => {
                let (fill, _, ink) = crate::ribbon::active_face(p);
                (fill, ink)
            }
        };
        head_painter.rect_filled(r, crate::theme::RADIUS_SMALL, if on { lit } else { p.control });
        let ink = if on {
            lit_ink
        } else if enabled {
            p.secondary
        } else {
            p.disabled
        };
        match crate::chrome::icon(ui.ctx(), text) {
            Some(t) => {
                let isz = if compact { 12.0 } else { 14.0 };
                head_painter.image(t.id(), Rect::from_center_size(r.center(), egui::vec2(isz, isz)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), ink);
            }
            None => {
                head_painter.text(r.center(), Align2::CENTER_CENTER, text, crate::theme::semibold(if compact { 11.0 } else { 12.0 }), ink);
            }
        }
        response.on_hover_text(tip).clicked()
    };
    if small(ui, 34.0, 24.0, "M", song_muted, true, "Mute the song") {
        actions.push(Action::Toggle("muteSong"));
    }
    let song_solo = app.song_solo();
    if small(ui, 62.0, 24.0, "S", song_solo, true, "Solo the song") {
        actions.push(Action::SongSolo(!song_solo));
    }
    if small(ui, 90.0, 24.0, "AudioWaveform", view.show_waveform, true, "Show or hide the song waveform") {
        view.show_waveform = !view.show_waveform;
    }
    if small(ui, 118.0, 24.0, "Ear", view.sound_first, true, "Sound-first · hide missing-object warnings") {
        view.sound_first = !view.sound_first;
    }
}

#[expect(clippy::too_many_arguments, reason = "renders the Song title-row stem control from precomputed layout")]
fn paint_song_stem_control(
    ui: &mut egui::Ui,
    head_painter: &egui::Painter,
    app: &Application,
    layout: SongHeaderStemLayout,
    has_stem: bool,
    job_progress: Option<(dawsu_application::stem_separation::StemSeparationJobState, Option<f32>)>,
    stem_loading: bool,
    compact: bool,
    p: &Palette,
    actions: &mut Vec<Action>,
) {
    let font = crate::theme::semibold(if compact { 10.0 } else { 10.5 });
    let pill = layout.pill;

    if let Some((job_state, frac)) = job_progress {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
        let label = match frac {
            Some(f) => format!("Drums {}%", (f * 100.0).round() as u32),
            None => "Drums…".to_string(),
        };
        let resp = ui.interact(pill, ui.scope_id().with("song-stem-progress"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Drum stem progress: {label}")));
        let fill = if resp.hovered() { p.hover } else { Color32::from_black_alpha(110) };
        head_painter.rect(pill, crate::theme::RADIUS_SMALL, fill, Stroke::new(1.0, p.warning), egui::StrokeKind::Inside);
        if let Some(f) = frac {
            let bar_w = (pill.width() - 2.0) * f.clamp(0.0, 1.0);
            if bar_w > 1.0 {
                let prog = Rect::from_min_size(Pos2::new(pill.left() + 1.0, pill.bottom() - 2.5), egui::vec2(bar_w, 1.5));
                head_painter.rect_filled(prog, 0.0, p.warning);
            }
        }
        head_painter.text(pill.center(), Align2::CENTER_CENTER, &label, font, p.warning);
        let tip = crate::stems::format_job_status(Some(&job_state), true);
        let tip = if tip.is_empty() { "Separating drum stem… click to open progress window".to_string() } else { format!("{tip} (click for details)") };
        if resp.on_hover_text(tip).clicked() {
            actions.push(Action::Stem(StemAction::OpenSeparateWindow));
        }
        return;
    }

    if stem_loading {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        let resp = ui.interact(pill, ui.scope_id().with("song-stem-loading"), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, false, "Drums…"));
        head_painter.rect(pill, crate::theme::RADIUS_SMALL, Color32::from_black_alpha(110), Stroke::new(1.0, p.teal), egui::StrokeKind::Inside);
        head_painter.text(pill.center(), Align2::CENTER_CENTER, "Drums…", font, p.teal);
        resp.on_hover_text("Loading drum stem audio…");
        return;
    }

    if has_stem {
        let monitoring_stem = app.is_monitoring_stem();
        let stem_tip = match app.drum_stem_name() {
            Some(name) => format!("Switch between full song and drum stem ({name}, T)"),
            None => "Switch between full song and separated drum stem (T)".to_string(),
        };
        if layout.segmented {
            let split_x = (pill.left() + pill.width() * 0.46).round();
            let song_rect = Rect::from_min_max(pill.min, Pos2::new(split_x, pill.bottom()));
            let drums_rect = Rect::from_min_max(Pos2::new(split_x, pill.top()), pill.max);
            let song_resp = ui.interact(song_rect, ui.scope_id().with("song-stem-song"), Sense::click());
            let drums_resp = ui.interact(drums_rect, ui.scope_id().with("song-stem-drums"), Sense::click());
            song_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, !monitoring_stem, "Monitor song"));
            drums_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, monitoring_stem, "Monitor drum stem"));

            head_painter.rect_filled(pill, crate::theme::RADIUS_SMALL, Color32::from_black_alpha(89));
            let active_rect = if monitoring_stem { drums_rect } else { song_rect };
            head_painter.rect_filled(active_rect, crate::theme::RADIUS_SMALL, p.teal);
            if !monitoring_stem && drums_resp.hovered() {
                head_painter.rect_filled(drums_rect, crate::theme::RADIUS_SMALL, p.hover);
            } else if monitoring_stem && song_resp.hovered() {
                head_painter.rect_filled(song_rect, crate::theme::RADIUS_SMALL, p.hover);
            }
            head_painter.rect_stroke(pill, crate::theme::RADIUS_SMALL, Stroke::new(1.0, p.teal), egui::StrokeKind::Inside);
            head_painter.text(song_rect.center(), Align2::CENTER_CENTER, "Song", font.clone(), if !monitoring_stem { Color32::BLACK } else { p.secondary });
            head_painter.text(drums_rect.center(), Align2::CENTER_CENTER, "Drums", font, if monitoring_stem { Color32::BLACK } else { p.teal });

            if song_resp.on_hover_text(&stem_tip).clicked() {
                actions.push(Action::Stem(StemAction::Monitor(false)));
            }
            if drums_resp.on_hover_text(&stem_tip).clicked() {
                actions.push(Action::Stem(StemAction::Monitor(true)));
            }
        } else {
            let label = if monitoring_stem { "Drums" } else { "Song" };
            let resp = ui.interact(pill, ui.scope_id().with("song-stem-toggle"), Sense::click());
            let a11y_label = if monitoring_stem { "Monitor drum stem" } else { "Monitor song" };
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, monitoring_stem, a11y_label));
            let fill = if monitoring_stem {
                p.teal
            } else if resp.hovered() {
                p.hover
            } else {
                Color32::from_black_alpha(89)
            };
            head_painter.rect(pill, crate::theme::RADIUS_SMALL, fill, Stroke::new(1.0, p.teal), egui::StrokeKind::Inside);
            head_painter.text(pill.center(), Align2::CENTER_CENTER, label, font, if monitoring_stem { Color32::BLACK } else { p.teal });
            if resp.on_hover_text(stem_tip).clicked() {
                actions.push(Action::Stem(StemAction::Toggle));
            }
        }
        return;
    }

    // No drum stem attached yet: show segmented `Song | Drums` (or compact `+ Stem`) with a 2-option setup popup.
    let popup_anchor = if layout.segmented {
        let split_x = (pill.left() + pill.width() * 0.46).round();
        let song_rect = Rect::from_min_max(pill.min, Pos2::new(split_x, pill.bottom()));
        let drums_rect = Rect::from_min_max(Pos2::new(split_x, pill.top()), pill.max);
        let song_resp = ui.interact(song_rect, ui.scope_id().with("song-stem-song-idle"), Sense::hover());
        let drums_resp = ui.interact(drums_rect, ui.scope_id().with("song-stem-drums-setup"), Sense::click());
        drums_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Drum stem options"));

        crate::chrome::squircle_filled(head_painter, pill, crate::theme::CONTROL, Color32::from_black_alpha(89));
        crate::chrome::squircle_filled(head_painter, song_rect, crate::theme::CONTROL, p.selected);
        if drums_resp.hovered() {
            crate::chrome::squircle_filled(head_painter, drums_rect, crate::theme::CONTROL, p.hover);
        }
        crate::chrome::squircle_stroke(head_painter, pill, crate::theme::CONTROL, Stroke::new(1.0, p.border));
        head_painter.text(song_rect.center(), Align2::CENTER_CENTER, "Song", font.clone(), p.text);
        head_painter.text(drums_rect.center(), Align2::CENTER_CENTER, "Drums", font, if drums_resp.hovered() { p.text } else { p.secondary });
        song_resp.on_hover_text("Playing full song. Click Drums to separate or attach a drum stem.");
        drums_resp.on_hover_text("No drum stem yet. Click to separate with AI or attach a file.")
    } else {
        let resp = ui.interact(pill, ui.scope_id().with("song-stem-setup"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Drum stem options"));
        let fill = if resp.hovered() { p.hover } else { Color32::from_black_alpha(89) };
        crate::chrome::squircle(head_painter, pill, crate::theme::CONTROL, fill, Stroke::new(1.0, p.border));
        head_painter.text(pill.center(), Align2::CENTER_CENTER, "+ Stem", font, if resp.hovered() { p.text } else { p.secondary });
        resp.on_hover_text("Separate or attach a drum stem")
    };

    egui::Popup::menu(&popup_anchor).show(|ui| {
        crate::theme::menu(ui);
        let sep_supported = dawsu_application::stem_separation::STEM_SEPARATION_SUPPORTED;
        let sep_btn = crate::controls::add_enabled(ui, sep_supported, egui::Button::new("Separate drums with AI…"))
            .on_disabled_hover_text("AI drum separation is not included in this build.");
        if sep_btn.clicked() {
            actions.push(Action::Stem(StemAction::OpenSeparateWindow));
            ui.close();
        }
        if ui.button("Attach stem file…").clicked() {
            actions.push(Action::Stem(StemAction::AttachFile));
            ui.close();
        }
    });
}

/// Pro Tools-style Return-to-Playback anchor alpha at `time_sec`:
/// - `None` when `return_on_stop` is disabled.
/// - `Some(1.0)` steady when stopped or when `reduced_motion` is enabled.
/// - Blinks at ~1.5 Hz while playing (`1.0` on-phase / `0.18` off-phase).
pub fn return_anchor_alpha(return_on_stop: bool, playing: bool, reduced_motion: bool, time_sec: f64) -> Option<f32> {
    if !return_on_stop {
        return None;
    }
    if !playing || reduced_motion {
        return Some(1.0);
    }
    let period = 1.0 / 1.5;
    let phase = (time_sec.rem_euclid(period)) / period;
    Some(if phase < 0.5 { 1.0 } else { 0.18 })
}

pub(crate) fn playhead_ink(p: &Palette) -> Color32 {
    if p.playhead == crate::theme::DARK.playhead { Color32::from_rgb(239, 240, 246) } else { p.playhead }
}

/// Paints the stationary Return-to-Playback anchor playhead (when enabled) and the moving playhead.
#[expect(clippy::too_many_arguments, reason = "renders both playhead layers from timeline geometry")]
pub fn paint_playheads(
    painter: &egui::Painter,
    main: Rect,
    time_left: f32,
    view: &View,
    playhead_ms: f64,
    anchor_ms: f64,
    return_on_stop: bool,
    playing: bool,
    reduced_motion: bool,
    time_sec: f64,
    p: &Palette,
) {
    if let Some(alpha) = return_anchor_alpha(return_on_stop, playing, reduced_motion, time_sec) {
        let ax = time_left + view.x_of(anchor_ms);
        if (time_left..=main.right()).contains(&ax) && (ax - time_left - view.x_of(playhead_ms)).abs() > 1. {
            let line_col = p.accent.gamma_multiply(alpha * 0.85);
            let cap_col = p.accent.gamma_multiply(alpha);
            painter.line_segment([Pos2::new(ax, main.top()), Pos2::new(ax, main.bottom())], Stroke::new(1.5, line_col));
            // Pro Tools-style top diamond / caret marker at the ruler top edge.
            let top = main.top() + 1.0;
            let diamond = vec![Pos2::new(ax, top), Pos2::new(ax + 5.0, top + 5.0), Pos2::new(ax, top + 10.0), Pos2::new(ax - 5.0, top + 5.0)];
            painter.add(Shape::convex_polygon(diamond, cap_col, Stroke::new(1.0, p.canvas)));
        }
    }
    let px = time_left + view.x_of(playhead_ms);
    if (time_left..=main.right()).contains(&px) {
        let y = main.top() + 7.;
        let ink = playhead_ink(p);
        painter.line_segment([Pos2::new(px, y), Pos2::new(px, main.bottom())], Stroke::new(1.5, ink));
        painter.add(Shape::convex_polygon(vec![Pos2::new(px - 5., y), Pos2::new(px + 5., y), Pos2::new(px, y + 8.)], ink, Stroke::NONE));
    }
}

/// The skin anchors the stick at (5, 5) on the 22-point sprite, including at 2x.
const DRUMSTICK_SIZE: f32 = 22.;
pub const DRUMSTICK_HOTSPOT: egui::Vec2 = egui::vec2(5. / DRUMSTICK_SIZE, 5. / DRUMSTICK_SIZE);

/// Where the Pencil sprite's nib sits, as a fraction of the sprite's size (bottom-left of the
/// Lucide `Pencil` icon).
pub const PENCIL_HOTSPOT: egui::Vec2 = egui::vec2(0.09, 0.91);

/// Resolves the effective active tool including live modifier overrides (e.g. holding `Alt`
/// switches temporarily to `ToolKind::Draw` / Drumstick).
pub fn effective_tool(base: ToolKind, alt_held: bool) -> ToolKind {
    if alt_held { ToolKind::Draw } else { base }
}

/// Resolves the effective Keysounds tool: holding `Alt` temporarily overrides `Select` to `Draw`
/// (Pencil), while `Split + Alt` remains `Split` so Cubase `Alt+click` repeated splits work.
pub fn keysound_effective_tool(base: crate::tools::KeysoundTool, alt_draw_override: bool) -> crate::tools::KeysoundTool {
    if alt_draw_override && base == crate::tools::KeysoundTool::Select { crate::tools::KeysoundTool::Draw } else { base }
}

/// Platform cursor icon matching the effective active tool. Draw hides it: the drumstick sprite
/// (`paint_tool_cursor_badge`) is the cursor, so the pointer never shows twice.
pub fn tool_cursor_icon(tool: ToolKind) -> egui::CursorIcon {
    match tool {
        ToolKind::Select => egui::CursorIcon::Default,
        ToolKind::Grab => egui::CursorIcon::PointingHand,
        ToolKind::Draw => egui::CursorIcon::None,
        ToolKind::Erase | ToolKind::Range | ToolKind::Mute | ToolKind::Ramp => egui::CursorIcon::Crosshair,
    }
}

/// Platform cursor icon for the Keysounds piano roll (`Draw` hides OS cursor in favor of `Pencil`).
pub fn keysound_tool_cursor_icon(tool: crate::tools::KeysoundTool) -> egui::CursorIcon {
    match tool {
        crate::tools::KeysoundTool::Select => egui::CursorIcon::Default,
        crate::tools::KeysoundTool::Draw => egui::CursorIcon::None,
        crate::tools::KeysoundTool::Split | crate::tools::KeysoundTool::Erase => egui::CursorIcon::Crosshair,
    }
}

/// Bundled Lucide/custom icon name (`icon_data.rs`) for every editor tool.
pub fn tool_icon_name(tool: ToolKind) -> &'static str {
    match tool {
        ToolKind::Select => "MousePointer2",
        ToolKind::Grab => "Hand",
        ToolKind::Range => "Scan",
        ToolKind::Draw => "Drumstick",
        ToolKind::Erase => "Eraser",
        ToolKind::Mute => "VolumeX",
        ToolKind::Ramp => "TrendingUp",
    }
}

/// Paints a subtle vertical snap-aligned hairline across the timeline lanes and volume/velocity
/// strip underneath whenever the Draw tool (or Alt+Draw) hovers the grid.
pub fn paint_draw_snap_guide(painter: &egui::Painter, main: Rect, time_left: f32, snapped_x: f32, p: &Palette) {
    if snapped_x < time_left || snapped_x > main.right() {
        return;
    }
    let x = crate::grid::line_center(snapped_x, painter.pixels_per_point());
    let color = p.accent.gamma_multiply(0.45);
    painter.vline(x, main.top()..=main.bottom(), Stroke::new(1.0, color));
}

/// Paints a crisp non-interactive floating tool icon badge beside the mouse pointer on the Tooltip
/// layer for the effective active tool (including live `Alt` Draw/Drumstick override).
pub fn paint_tool_cursor_badge(ctx: &egui::Context, pointer: Pos2, tool: ToolKind, alt_override: bool, p: &Palette) {
    let ink = if alt_override { p.accent_text() } else { p.text };
    if tool == ToolKind::Draw {
        // The stick already includes its black edge. Keep its white face under Alt, too.
        // Match a system cursor: display scaling affects it, editor zoom does not.
        let scale = ctx.native_pixels_per_point().unwrap_or(1.);
        let name = if scale > 1.0 { "DrumstickCursor2x" } else { "DrumstickCursor" };
        if let Some(texture) = crate::chrome::icon(ctx, name) {
            let ppp = ctx.pixels_per_point();
            let side = DRUMSTICK_SIZE * scale;
            let size = egui::Vec2::splat(side.round() / ppp);
            let origin = ((pointer.to_vec2() * ppp).round() - (DRUMSTICK_HOTSPOT * side).round()) / ppp;
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dawsu-drumstick-cursor")));
            painter.image(texture.id(), Rect::from_min_size(origin.to_pos2(), size), Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)), Color32::WHITE);
        } else {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        return;
    }
    let glyph = match tool {
        ToolKind::Select => "S",
        ToolKind::Grab => "G",
        ToolKind::Range => "R",
        ToolKind::Draw => "D",
        ToolKind::Erase => "E",
        ToolKind::Mute => "M",
        ToolKind::Ramp => "V",
    };
    paint_cursor_badge_frame(ctx, pointer, tool_icon_name(tool), glyph, alt_override || tool != ToolKind::Select, ink, p);
}

/// Paints the floating cursor sprite (`Pencil` in Draw) or tool badge (`Scissors` / `Eraser`) for
/// the Keysounds piano roll.
pub fn paint_keysound_tool_cursor_badge(ctx: &egui::Context, pointer: Pos2, tool: crate::tools::KeysoundTool, alt_override: bool, p: &Palette) {
    let ink = if alt_override { p.accent_text() } else { p.text };
    if tool == crate::tools::KeysoundTool::Draw {
        paint_tool_cursor_sprite(ctx, pointer, "Pencil", PENCIL_HOTSPOT, "dawsu-pencil-cursor", ink);
        return;
    }
    let glyph = match tool {
        crate::tools::KeysoundTool::Select => "S",
        crate::tools::KeysoundTool::Split => "C",
        crate::tools::KeysoundTool::Draw => "D",
        crate::tools::KeysoundTool::Erase => "E",
    };
    paint_cursor_badge_frame(ctx, pointer, tool.icon(), glyph, alt_override || tool != crate::tools::KeysoundTool::Select, ink, p);
}

fn paint_cursor_badge_frame(ctx: &egui::Context, pointer: Pos2, icon_name: &str, fallback_glyph: &str, highlight: bool, ink: Color32, p: &Palette) {
    let badge_size = egui::vec2(22.0, 22.0);
    let screen = ctx.content_rect().shrink(4.0);
    let desired = pointer + egui::vec2(14.0, 16.0);
    let min = Pos2::new(
        desired.x.clamp(screen.left(), (screen.right() - badge_size.x).max(screen.left())),
        desired.y.clamp(screen.top(), (screen.bottom() - badge_size.y).max(screen.top())),
    );
    let rect = Rect::from_min_size(min, badge_size);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dawsu-tool-cursor-badge")));
    let stroke = if highlight { Stroke::new(1.5, p.accent) } else { Stroke::new(1.0, p.border) };
    let fill = Color32::from_rgba_unmultiplied(p.chrome.r(), p.chrome.g(), p.chrome.b(), 238);
    painter.rect(rect, crate::theme::RADIUS_SMALL, fill, stroke, egui::StrokeKind::Inside);
    if let Some(tex) = crate::chrome::icon(ctx, icon_name) {
        painter.image(tex.id(), Rect::from_center_size(rect.center(), egui::vec2(13.0, 13.0)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), ink);
    } else {
        painter.text(rect.center(), Align2::CENTER_CENTER, fallback_glyph, crate::theme::semibold(11.0), ink);
    }
}

/// Paints a tool sprite directly as the pointer cursor (OS cursor hidden): dark shadow then `ink`
/// sprite, with `hotspot` anchored on `pointer`.
fn paint_tool_cursor_sprite(ctx: &egui::Context, pointer: Pos2, icon_name: &str, hotspot: egui::Vec2, layer_id: &'static str, ink: Color32) {
    let Some(tex) = crate::chrome::icon(ctx, icon_name) else { return };
    let size = egui::vec2(24.0, 24.0);
    let rect = Rect::from_min_size(pointer - size * hotspot, size);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique(layer_id)));
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    painter.image(tex.id(), rect.translate(egui::vec2(1.0, 1.0)), uv, Color32::from_black_alpha(160));
    painter.image(tex.id(), rect, uv, ink);
}

/// Computes the clamped viewport rectangle inside the overview `strip` so negative `start_ms` or
/// zoomed-out views never overflow left into the `"Objects overview"` header cell or past `strip.right()`.
pub fn overview_viewport_rect(strip: Rect, start_ms: f64, end_ms: f64, duration_ms: f64) -> Option<Rect> {
    if !duration_ms.is_finite() || duration_ms <= 0.0 || strip.width() <= 0.0 {
        return None;
    }
    let t0 = (start_ms / duration_ms).clamp(0.0, 1.0) as f32;
    let t1 = (end_ms / duration_ms).clamp(0.0, 1.0) as f32;
    let left = strip.left() + t0 * strip.width();
    let right = strip.left() + t1 * strip.width();
    let min_w = 4.0f32.min(strip.width());
    if right - left < min_w {
        let mid = ((left + right) * 0.5).clamp(strip.left() + min_w * 0.5, strip.right() - min_w * 0.5);
        Some(Rect::from_min_max(Pos2::new(mid - min_w * 0.5, strip.top()), Pos2::new(mid + min_w * 0.5, strip.bottom())))
    } else {
        Some(Rect::from_min_max(
            Pos2::new(left.clamp(strip.left(), strip.right()), strip.top()),
            Pos2::new(right.clamp(strip.left(), strip.right()), strip.bottom()),
        ))
    }
}

/// Paints the Objects overview strip with strict clipping inside `band`/`strip` so diamonds,
/// viewport box, and playhead never bleed into the header/Diffs cell or outside the strip.
/// The header cell's `"Objects overview"` label and diagnostics controls are painted by
/// `diagnostics::show` so they share the header width cleanly without overflowing into `strip`.
#[expect(clippy::too_many_arguments, reason = "renders cached overview bins/dots and clamped viewport frame")]
pub fn paint_overview_strip(
    painter: &egui::Painter,
    overview: Rect,
    time_left: f32,
    width: f32,
    view: &View,
    song: &crate::timeline::Song,
    playhead_ms: f64,
    bins: &[(usize, f32)],
    dots: &[(usize, usize, usize, i32)],
    overview_columns: usize,
    columns: usize,
    p: &Palette,
) {
    painter.rect_filled(overview, 0.0, p.overview);
    painter.hline(overview.x_range(), overview.top(), Stroke::new(1.0, p.border));
    let strip = Rect::from_min_max(Pos2::new(time_left, overview.top() + 4.0), Pos2::new(overview.right() - 8.0, overview.bottom() - 4.0));
    let duration_ms = song.duration_ms;
    if duration_ms <= 0.0 || strip.width() <= 0.0 {
        return;
    }
    let band = Rect::from_min_max(Pos2::new(strip.left(), overview.top()), Pos2::new(strip.right(), overview.bottom()));
    let band_painter = painter.with_clip_rect(band);
    crate::cycle_ruler::kiai::paint_overview(&band_painter, band, song);
    // Every overview diamond goes into one anti-aliased mesh: one shape, not one per dot.
    let feathering = 1.0 / painter.ctx().pixels_per_point();
    let (mut mesh, mut path) = (egui::Mesh::default(), egui::epaint::tessellator::Path::default());
    let mut diamond = |c: Pos2, half: f32, fill: Color32| {
        path.clear();
        path.add_line_loop(&[Pos2::new(c.x, c.y - half), Pos2::new(c.x + half, c.y), Pos2::new(c.x, c.y + half), Pos2::new(c.x - half, c.y)]);
        path.fill(feathering, fill, &mut mesh);
    };
    let object_y = if dots.is_empty() { band.center().y } else { band.top() + 7.0 };
    for &(col, strength) in bins {
        let x = band.left() + (col as f32 + 0.5) * band.width() / overview_columns.max(1) as f32;
        diamond(Pos2::new(x, object_y), if dots.is_empty() { 3.5 } else { 2.5 }, Color32::from_rgba_unmultiplied(196, 196, 196, (strength * 255.0) as u8));
    }
    for (col, row, count, volume) in crate::timeline::overview::visible_dots(dots, overview.height()) {
        let x = band.left() + (col as f32 + 0.5) * band.width() / columns.max(1) as f32;
        let y = crate::timeline::overview::row_y(band, row, count);
        diamond(Pos2::new(x, y), 2.0, crate::timeline::overview_colour(volume));
    }
    if !mesh.vertices.is_empty() {
        band_painter.add(Shape::mesh(mesh));
    }
    let strip_painter = painter.with_clip_rect(strip);
    if let Some(window) = overview_viewport_rect(strip, view.start_ms, view.ms_of(width), duration_ms) {
        strip_painter.rect_stroke(window, crate::theme::RADIUS_SMALL, Stroke::new(1.0, p.secondary), egui::StrokeKind::Inside);
    }
    if playhead_ms.is_finite() {
        let px = strip.left() + (playhead_ms / duration_ms).clamp(0.0, 1.0) as f32 * strip.width();
        strip_painter.line_segment([Pos2::new(px, strip.top()), Pos2::new(px, strip.bottom())], Stroke::new(1.0, p.text));
    }
}

/// Blends `a` towards `b` by `t` (`0.0..=1.0`), preserving full opacity.
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_height_clamps_to_44_through_220() {
        assert_eq!(clamp_song_height(10.0), SONG_H_MIN);
        assert_eq!(clamp_song_height(84.0), SONG_H_DEFAULT);
        assert_eq!(clamp_song_height(500.0), SONG_H_MAX);
        assert_eq!(clamp_song_height(f32::NAN), SONG_H_DEFAULT);
    }

    #[test]
    fn song_object_diameter_scales_proportionally_with_song_bar_height() {
        let d44 = song_object_diameter(SONG_H_MIN);
        let d84 = song_object_diameter(SONG_H_DEFAULT);
        let d160 = song_object_diameter(160.0);
        let d220 = song_object_diameter(SONG_H_MAX);
        assert!(d44 >= 24.0, "44 px min Song bar must keep circles >= 24 px, got {d44}");
        assert!((d84 - SONG_H_DEFAULT * SONG_OBJECT_RATIO).abs() < 1e-3, "84 px must use 58% ratio (~48.7 px), got {d84}");
        assert!(d44 < d84 && d84 < d160 && d160 < d220, "diameter must grow monotonically: {d44}, {d84}, {d160}, {d220}");
        assert_eq!(d220, 96.0, "tall Song bars cap hit circle diameter at 96 px");
        for (h, d) in [(44.0, d44), (84.0, d84), (160.0, d160), (220.0, d220)] {
            assert!(d >= 24.0 && d <= h - 10.0, "diameter {d} must fit inside {h} px Song bar with padding");
        }
        assert_eq!(song_object_diameter(20.0), 16.0, "synthetic tiny height never panics clamp");
        assert!((song_object_diameter(f32::NAN) - d84).abs() < 1e-3, "non-finite height matches default 84 px diameter");
    }

    #[test]
    fn return_anchor_blinks_at_1_5_hz_when_playing_and_stays_steady_otherwise() {
        assert_eq!(return_anchor_alpha(false, true, false, 0.0), None);
        assert_eq!(return_anchor_alpha(true, false, false, 0.0), Some(1.0));
        assert_eq!(return_anchor_alpha(true, false, false, 0.4), Some(1.0));
        // Playing at 1.5 Hz (period ~0.6667 s): on in [0, 0.333), dim in [0.333, 0.667), on again at 0.7.
        assert_eq!(return_anchor_alpha(true, true, false, 0.05), Some(1.0));
        assert!(return_anchor_alpha(true, true, false, 0.40).unwrap() < 0.5);
        assert_eq!(return_anchor_alpha(true, true, false, 0.72), Some(1.0));
        // Reduced motion keeps the anchor steady even while playing.
        assert_eq!(return_anchor_alpha(true, true, true, 0.40), Some(1.0));
    }

    #[test]
    fn overview_viewport_clamps_negative_start_and_overrun_end_inside_strip() {
        let strip = Rect::from_min_max(Pos2::new(220.0, 800.0), Pos2::new(1020.0, 837.0));
        let w = overview_viewport_rect(strip, -1000.0, 15_000.0, 10_000.0).unwrap();
        assert_eq!(w.left(), strip.left());
        assert_eq!(w.right(), strip.right());
        // Very narrow zoomed-in window still stays visible (>= 4 px) and inside strip.
        let tiny = overview_viewport_rect(strip, 9999.0, 10_000.0, 10_000.0).unwrap();
        assert!(tiny.width() >= 4.0);
        assert!(tiny.left() >= strip.left() && tiny.right() <= strip.right());
    }

    #[test]
    fn effective_tool_resolves_alt_draw_override_and_every_tool_has_icon() {
        assert_eq!(effective_tool(ToolKind::Select, false), ToolKind::Select);
        assert_eq!(effective_tool(ToolKind::Select, true), ToolKind::Draw);
        assert_eq!(effective_tool(ToolKind::Erase, true), ToolKind::Draw);
        for tool in ToolKind::ALL {
            assert!(!tool_icon_name(tool).is_empty());
        }
    }

    #[test]
    fn song_stem_pill_fits_inside_header_without_overlapping_buttons_across_all_sizes() {
        for width in [170.0_f32, 184.0, 190.0, 205.0, 250.0] {
            for height in [44.0_f32, 68.0, 84.0, 220.0] {
                let head = Rect::from_min_size(Pos2::new(0.0, 100.0), egui::vec2(width, height));
                let compact = height < 68.0;
                let title_y = if compact { head.top() + 11.0 } else { (head.center().y - 16.0).max(head.top() + 18.0) };
                let btn_h = if compact { 20.0 } else { 25.0 };
                let btn_y = if compact { (head.bottom() - btn_h - 3.0).max(head.top() + 21.0) } else { title_y + 14.0 };
                for (has_stem, running) in [(false, false), (true, false), (false, true)] {
                    let layout = song_stem_pill_layout(head, has_stem, running);
                    assert!(head.contains_rect(layout.pill), "w={width} h={height} pill {:?} escapes {head:?}", layout.pill);
                    assert!(layout.pill.bottom() <= btn_y, "w={width} h={height} pill bottom {} overlaps buttons at {btn_y}", layout.pill.bottom());
                    assert!(layout.title_max_x >= head.left() + 34.0);
                    assert_eq!(layout.segmented, !running && width >= 190.0);
                }
            }
        }
    }
}
