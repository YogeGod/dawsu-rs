//! Draws the short introduction, the Guided Tour and the Extended Deep-Dive Tour. The introduction
//! (`intro`) opens once by itself on the first opened map and cannot be skipped. The two tours
//! (`tour_catalog` has their steps) open from Help and can be closed.

pub(crate) mod intro;

use crate::tour_catalog::{self, CardSide, TourKind, TourStage, TourStep};
use crate::tour_targets;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Shape, Stroke, vec2};

#[cfg(test)]
pub use crate::tour_catalog::{EXTENDED_STEP_COUNT, GUIDED_STEP_COUNT};

/// 1-based step clamp into `1..=max_steps`.
pub fn clamp_step(step: f64, max_steps: usize) -> usize {
    let s = if step.is_finite() { step.trunc() } else { 0.0 };
    if s < 1.0 { 1 } else { (s as usize).min(max_steps.max(1)) }
}

/// Auto-opens once a map is open, not on the Start screen, and not done yet.
pub fn should_auto_open(has_document: bool, show_home: bool, done: bool) -> bool {
    has_document && !show_home && !done
}

fn done_marker(data_root: &std::path::Path) -> std::path::PathBuf {
    data_root.join("quick-start-done")
}

/// Remembers that the introduction is over. When that fails, the mapper hears that it comes again.
fn write_done(data_root: &std::path::Path) {
    let written = std::fs::create_dir_all(data_root)
        .map_err(|e| e.to_string())
        .and_then(|()| dawsu_foundation::safe_write::write_new(&done_marker(data_root), b"1").map_err(|e| e.to_string()));
    if let Err(error) = written {
        crate::toasts::show(crate::toasts::Input {
            tone: "warning",
            title: "Could not remember this".into(),
            body: format!("The introduction will show again the next time you start dawsu!. {error}"),
            ..Default::default()
        });
    }
}

/// Snapshot of user workspace/screen state saved before a tour stages panels/modes so finishing or
/// skipping restores the exact pre-tour state.
#[derive(Clone, Debug)]
pub struct SavedTourLayout {
    pub workspace_preset: dawsu_application::WorkspacePreset,
    pub show_inspector: bool,
    pub show_controller: bool,
    pub show_browser: bool,
    pub right_zone_tab: String,
    pub slider_lanes_open: bool,
    pub mixer_open: bool,
    pub drums_enabled: bool,
    pub keys_mode: bool,
    pub was_overview: bool,
}

/// Event emitted to `editor_screen.rs` whenever a tour opens, changes step, or finishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourTransition {
    Stage(TourStage),
    Finished,
}

#[derive(Default)]
pub struct QuickStart {
    /// Active tour kind (`Guided` or `Extended`).
    pub kind: TourKind,
    /// Active 1-based step, or `0` when closed.
    pub step: usize,
    /// `true` for the introduction on the first map (it cannot be skipped); `false` for the tours in Help.
    pub mandatory: bool,
    /// The one automatic first-run check has happened.
    checked: bool,
    /// Last `(kind, step)` already staged in `editor_screen.rs`.
    staged: Option<(TourKind, usize)>,
    /// Saved panel/workspace state captured on tour start and restored on finish.
    pub saved_layout: Option<SavedTourLayout>,
    /// The screen and the Keysounds mode before the introduction.
    pub(crate) intro_came_from: Option<(crate::overview_screen::Screen, bool)>,
}

impl QuickStart {
    /// Opens the 24-step Guided Tour from Help (closable early via `Close` or `Esc`).
    pub fn open(&mut self) {
        self.kind = TourKind::Guided;
        self.step = 1;
        self.mandatory = false;
        self.staged = None;
    }

    /// Opens the introduction (it cannot be skipped or closed with `Esc`).
    pub fn open_mandatory(&mut self) {
        self.kind = TourKind::Intro;
        self.step = 1;
        self.mandatory = true;
        self.staged = None;
    }

    /// Opens the separate 32-step Extended Deep-Dive Tour (always skippable).
    pub fn open_extended(&mut self) {
        self.kind = TourKind::Extended;
        self.step = 1;
        self.mandatory = false;
        self.staged = None;
    }

    pub fn is_open(&self) -> bool {
        self.step > 0
    }

    /// Closed with automatic check already done so headless unit/smoke tests stay unobstructed.
    #[cfg(test)]
    pub(crate) fn without_auto_open() -> Self {
        Self { kind: TourKind::Guided, step: 0, mandatory: false, checked: true, staged: None, saved_layout: None, intro_came_from: None }
    }

    /// Directly jumps to a `(kind, 1-based step)` in tests and screenshot capture.
    #[cfg(test)]
    pub(crate) fn jump_for_test(&mut self, kind: TourKind, step: usize, mandatory: bool) {
        self.checked = true;
        self.kind = kind;
        self.mandatory = mandatory;
        self.step = clamp_step(step as f64, kind.step_count());
        self.staged = None;
    }

    /// `mark_done`: the introduction does not come again after this.
    fn finish(&mut self, data_root: &std::path::Path, mark_done: bool) {
        if mark_done {
            write_done(data_root);
        }
        self.step = 0;
        self.mandatory = false;
        self.staged = None;
    }
}

/// Takes the presses of `key` out of the frame, so nothing under the tour gets them. `true` for a
/// new press: a key that stays down goes one step.
fn take_press(input: &mut egui::InputState, key: egui::Key) -> bool {
    let mut new = false;
    input.events.retain(|event| match event {
        egui::Event::Key { key: k, pressed: true, repeat, .. } if *k == key => {
            new |= !*repeat;
            false
        }
        _ => true,
    });
    new
}

/// Computes the four dark scrim rectangles surrounding `hole` inside `screen`.
pub fn scrim_rects(screen: Rect, hole: Rect) -> [Rect; 4] {
    let h = hole.intersect(screen);
    if !h.is_positive() {
        return [screen, Rect::NOTHING, Rect::NOTHING, Rect::NOTHING];
    }
    [
        Rect::from_min_max(screen.min, Pos2::new(screen.right(), h.top())),
        Rect::from_min_max(Pos2::new(screen.left(), h.bottom()), screen.max),
        Rect::from_min_max(Pos2::new(screen.left(), h.top()), Pos2::new(h.left(), h.bottom())),
        Rect::from_min_max(Pos2::new(h.right(), h.top()), Pos2::new(screen.right(), h.bottom())),
    ]
}

/// Places a `(card_w, card_h)` card beside `hole` without overlapping `hole` or leaving `screen`.
pub fn place_card(screen: Rect, hole: Rect, preferred: CardSide, card_w: f32, card_h: f32) -> (Rect, CardSide) {
    let margin = 14.0;
    let gap = 14.0;
    let order = match preferred {
        CardSide::Below => [CardSide::Below, CardSide::Above, CardSide::Right, CardSide::Left],
        CardSide::Above => [CardSide::Above, CardSide::Below, CardSide::Right, CardSide::Left],
        CardSide::Right => [CardSide::Right, CardSide::Left, CardSide::Below, CardSide::Above],
        CardSide::Left => [CardSide::Left, CardSide::Right, CardSide::Below, CardSide::Above],
    };

    let min_x = screen.left() + margin;
    let max_x = (screen.right() - margin - card_w).max(min_x);
    let min_y = screen.top() + margin;
    let max_y = (screen.bottom() - margin - card_h).max(min_y);

    for side in order {
        let fits = match side {
            CardSide::Below => hole.bottom() + gap + card_h <= screen.bottom() - margin,
            CardSide::Above => hole.top() - gap - card_h >= screen.top() + margin,
            CardSide::Right => hole.right() + gap + card_w <= screen.right() - margin,
            CardSide::Left => hole.left() - gap - card_w >= screen.left() + margin,
        };
        if fits {
            let (x, y) = match side {
                CardSide::Below => ((hole.center().x - card_w * 0.5).clamp(min_x, max_x), hole.bottom() + gap),
                CardSide::Above => ((hole.center().x - card_w * 0.5).clamp(min_x, max_x), hole.top() - gap - card_h),
                CardSide::Right => (hole.right() + gap, (hole.center().y - card_h * 0.5).clamp(min_y, max_y)),
                CardSide::Left => (hole.left() - gap - card_w, (hole.center().y - card_h * 0.5).clamp(min_y, max_y)),
            };
            return (Rect::from_min_size(Pos2::new(x, y), vec2(card_w, card_h)), side);
        }
    }

    let x = (screen.center().x - card_w * 0.5).clamp(min_x, max_x);
    let y = (screen.center().y - card_h * 0.5).clamp(min_y, max_y);
    (Rect::from_min_size(Pos2::new(x, y), vec2(card_w, card_h)), preferred)
}

/// Paints a crisp filled + bordered triangular pointer beak on the facing edge of `card` aimed at `hole`.
fn paint_pointer_arrow(painter: &egui::Painter, card: Rect, hole: Rect, side: CardSide, fill: Color32, stroke: Stroke) {
    let tip_len = 9.0;
    let half_base = 8.0;
    let corner_pad = 18.0;
    let (base_a, tip, base_b) = match side {
        CardSide::Below => {
            let cx = hole.center().x.clamp(card.left() + corner_pad, card.right() - corner_pad);
            let y = card.top();
            (Pos2::new(cx - half_base, y + 0.5), Pos2::new(cx, y - tip_len), Pos2::new(cx + half_base, y + 0.5))
        }
        CardSide::Above => {
            let cx = hole.center().x.clamp(card.left() + corner_pad, card.right() - corner_pad);
            let y = card.bottom();
            (Pos2::new(cx - half_base, y - 0.5), Pos2::new(cx, y + tip_len), Pos2::new(cx + half_base, y - 0.5))
        }
        CardSide::Right => {
            let cy = hole.center().y.clamp(card.top() + corner_pad, card.bottom() - corner_pad);
            let x = card.left();
            (Pos2::new(x + 0.5, cy - half_base), Pos2::new(x - tip_len, cy), Pos2::new(x + 0.5, cy + half_base))
        }
        CardSide::Left => {
            let cy = hole.center().y.clamp(card.top() + corner_pad, card.bottom() - corner_pad);
            let x = card.right();
            (Pos2::new(x - 0.5, cy - half_base), Pos2::new(x + tip_len, cy), Pos2::new(x - 0.5, cy + half_base))
        }
    };
    painter.add(Shape::convex_polygon(vec![base_a, tip, base_b], fill, Stroke::NONE));
    painter.line_segment([base_a, tip], stroke);
    painter.line_segment([tip, base_b], stroke);
}

/// Opens the introduction on the first map, renders the dimmed spotlight scrim + pointer card of
/// the introduction or a tour, and returns any layout transition for `editor_screen.rs`.
pub fn show(ctx: &egui::Context, app: &dawsu_application::Application, home: bool, draw_key: Option<&str>, tour: &mut QuickStart) -> Option<TourTransition> {
    // Not over a question of the app: its keys would answer that too.
    let asked = ctx.memory(|m| m.top_modal_layer().is_some());
    if !tour.checked && !asked && tour.step == 0 && app.document().is_some() && !home && !app.first_launch() {
        tour.checked = true;
        if should_auto_open(true, false, done_marker(app.data_root()).is_file()) {
            tour.open_mandatory();
        }
    }
    if tour.step == 0 {
        return None;
    }

    let steps: Vec<TourStep> = tour_catalog::steps_for(tour.kind, draw_key);
    let total = steps.len();
    let step = clamp_step(tour.step as f64, total);
    let current = &steps[step - 1];
    let mut transition = None;
    if tour.staged != Some((tour.kind, step)) {
        tour.staged = Some((tour.kind, step));
        transition = Some(TourTransition::Stage(current.stage));
    }

    let last = step == total;
    let p = crate::theme::palette();
    let accent = p.accent_text();
    let screen = ctx.content_rect();

    let raw_target = tour_targets::get(ctx, current.target);
    let hole = raw_target
        .map(|r| r.expand(5.0).intersect(screen))
        .filter(|r| r.is_positive())
        // The introduction waits in the middle until the difficulties are read.
        .or_else(|| (tour.kind == TourKind::Intro).then_some(Rect::NOTHING))
        .unwrap_or_else(|| Rect::from_center_size(Pos2::new(screen.center().x, screen.top() + 72.0), vec2(120.0, 36.0)));

    // 1. Dimmed backdrop scrim with a bright spotlight cutout + input blocker over the whole editor.
    let scrim_color = Color32::from_black_alpha(156);
    egui::Area::new(egui::Id::unique("quick-start-scrim")).order(egui::Order::Foreground).fixed_pos(screen.min).interactable(true).show(ctx, |ui| {
        ui.set_clip_rect(screen);
        let _ = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
        let painter = ui.painter();
        for band in scrim_rects(screen, hole) {
            if band.is_positive() {
                painter.rect_filled(band, 0.0, scrim_color);
            }
        }
        if raw_target.is_some() {
            let halo = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 72);
            painter.rect_stroke(hole.expand(2.5), CornerRadius::same(crate::theme::RADIUS_SMALL), Stroke::new(3.0, halo), egui::StrokeKind::Outside);
            painter.rect_stroke(hole, CornerRadius::same(crate::theme::RADIUS_SMALL), Stroke::new(2.0, p.accent), egui::StrokeKind::Outside);
        }
    });

    let skippable = !tour.mandatory || tour.kind == TourKind::Extended;
    let (kb_back, kb_next, kb_esc) = ctx.input_mut(|i| {
        let mut take = |key| take_press(i, key);
        let next = take(egui::Key::ArrowRight) | take(egui::Key::Enter);
        (take(egui::Key::ArrowLeft), next, take(egui::Key::Escape))
    });

    let card_w = 384.0_f32.min((screen.width() - 28.0).max(260.0));
    let est_h = 186.0;
    let (card_rect, resolved_side) = if hole.is_positive() {
        place_card(screen, hole, current.side, card_w, est_h)
    } else {
        (Rect::from_center_size(screen.center(), vec2(card_w, est_h)), current.side)
    };

    let card_fill = p.panel;
    let card_stroke = Stroke::new(1.25, p.accent);
    let mut go_back = kb_back && step > 1;
    let mut go_next = kb_next;
    let mut close_now = skippable && kb_esc;
    let mut start_extended = false;

    let kicker = match tour.kind {
        TourKind::Intro => format!("{} · {step} OF {total}", current.chapter.to_uppercase()),
        TourKind::Guided => format!("GUIDED TOUR · {} · {step} OF {total}", current.chapter.to_uppercase()),
        TourKind::Extended => format!("EXTENDED TOUR · {} · {step} OF {total}", current.chapter.to_uppercase()),
    };

    let card_area =
        egui::Area::new(egui::Id::unique("quick-start-card")).order(egui::Order::Tooltip).fixed_pos(card_rect.min).interactable(true).show(ctx, |ui| {
            let frame = crate::theme::surface()
                .fill(card_fill)
                .stroke(card_stroke)
                .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
                .inner_margin(egui::Margin::same(14));
            frame.show(ui, |ui| {
                ui.set_width(card_w - 28.0);
                ui.spacing_mut().item_spacing.y = 8.0;

                ui.horizontal(|ui| {
                    ui.label(RichText::new(&kicker).size(10.5).family(crate::theme::semi_family()).color(accent));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let bar_w = 88.0;
                        let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, 5.0), Sense::hover());
                        ui.painter().rect_filled(bar_rect, crate::theme::RADIUS_MARK, p.control);
                        let fill_w = (bar_w * (step as f32 / total as f32)).clamp(4.0, bar_w);
                        let prog = Rect::from_min_size(bar_rect.min, vec2(fill_w, bar_rect.height()));
                        ui.painter().rect_filled(prog, crate::theme::RADIUS_MARK, accent);
                    });
                });

                ui.label(RichText::new(current.title).size(15.0).family(crate::theme::semi_family()).color(p.text));
                ui.label(RichText::new(&current.body).size(12.5).color(p.secondary));
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let back_enabled = step > 1;
                    let bg_ink = if back_enabled { p.text } else { p.disabled };
                    let bg_g = ui.painter().layout_no_wrap("Back".into(), crate::theme::medium(12.0), bg_ink);
                    let (br, back) = ui.allocate_exact_size(vec2(bg_g.size().x + 22.0, 30.0), if back_enabled { Sense::click() } else { Sense::hover() });
                    back.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, back_enabled, "Back"));
                    let bfill = if !back_enabled {
                        p.chrome
                    } else if back.hovered() {
                        p.hover
                    } else {
                        p.control
                    };
                    ui.painter().rect_filled(br, CornerRadius::same(crate::theme::RADIUS_SMALL), bfill);
                    ui.painter().galley(Pos2::new(br.center().x - bg_g.size().x * 0.5, br.center().y - bg_g.size().y * 0.5), bg_g, bg_ink);
                    if back_enabled && back.clicked() {
                        back.surrender_focus();
                        go_back = true;
                    }

                    let next_label = match (last, tour.kind) {
                        (false, _) => "Next",
                        (true, TourKind::Intro) => "Finish",
                        (true, _) => "Finish tour",
                    };
                    let ng = ui.painter().layout_no_wrap(next_label.into(), crate::theme::semibold(12.0), p.accent_ink);
                    let (nr, next) = ui.allocate_exact_size(vec2(ng.size().x + 26.0, 30.0), Sense::click());
                    next.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, next_label));
                    let nfill = if next.hovered() { p.focus } else { p.accent };
                    ui.painter().rect_filled(nr, CornerRadius::same(crate::theme::RADIUS_SMALL), nfill);
                    ui.painter().galley(Pos2::new(nr.center().x - ng.size().x * 0.5, nr.center().y - ng.size().y * 0.5), ng, p.accent_ink);
                    if next.clicked() {
                        next.surrender_focus();
                        go_next = true;
                    }

                    // Final card of Guided Tour offers a 1-click launch into the Extended Deep-Dive Tour.
                    if last && tour.kind == TourKind::Guided {
                        let eg = ui.painter().layout_no_wrap("Extended tour…".into(), crate::theme::medium(12.0), accent);
                        let (er, ext) = ui.allocate_exact_size(vec2(eg.size().x + 18.0, 30.0), Sense::click());
                        ext.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Extended tour"));
                        let efill = if ext.hovered() { p.hover } else { p.control };
                        ui.painter().rect(er, CornerRadius::same(crate::theme::RADIUS_SMALL), efill, Stroke::new(1.0, accent), egui::StrokeKind::Inside);
                        ui.painter().galley(Pos2::new(er.center().x - eg.size().x * 0.5, er.center().y - eg.size().y * 0.5), eg, accent);
                        if ext.clicked() {
                            ext.surrender_focus();
                            start_extended = true;
                        }
                    }

                    if skippable {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let dismiss_text = if tour.kind == TourKind::Extended { "Skip tour" } else { "Close" };
                            let dismiss_a11y = if tour.kind == TourKind::Extended { "Skip tour" } else { "Close tour" };
                            let cg = ui.painter().layout_no_wrap(dismiss_text.into(), egui::FontId::proportional(12.0), p.muted);
                            let (cr, close) = ui.allocate_exact_size(vec2(cg.size().x + 14.0, 26.0), Sense::click());
                            close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, dismiss_a11y));
                            let cink = if close.hovered() { p.text } else { p.muted };
                            ui.painter().galley(Pos2::new(cr.center().x - cg.size().x * 0.5, cr.center().y - cg.size().y * 0.5), cg, cink);
                            if close.clicked() {
                                close.surrender_focus();
                                close_now = true;
                            }
                        });
                    }
                });
            });
        });

    // Tab stays on the card: Enter on a button under it would press that one.
    ctx.memory_mut(|m| m.set_modal_layer(card_area.response.layer_id));

    if raw_target.is_some() {
        let arrow_painter = ctx.layer_painter(card_area.response.layer_id);
        paint_pointer_arrow(&arrow_painter, card_area.response.rect, hole, resolved_side, card_fill, card_stroke);
    }

    if start_extended {
        write_done(app.data_root());
        tour.open_extended();
        let next_steps = tour_catalog::steps_for(TourKind::Extended, draw_key);
        tour.staged = Some((TourKind::Extended, 1));
        ctx.request_repaint();
        return Some(TourTransition::Stage(next_steps[0].stage));
    }
    if close_now {
        // Closed early: the introduction still comes with the first map.
        tour.finish(app.data_root(), false);
        ctx.request_repaint();
        return Some(TourTransition::Finished);
    }
    if go_back {
        let next_step = clamp_step(step as f64 - 1.0, total);
        tour.step = next_step;
        tour.staged = Some((tour.kind, next_step));
        ctx.request_repaint();
        return Some(TourTransition::Stage(steps[next_step - 1].stage));
    }
    if go_next {
        if last {
            tour.finish(app.data_root(), tour.kind != TourKind::Extended);
            ctx.request_repaint();
            return Some(TourTransition::Finished);
        }
        let next_step = clamp_step(step as f64 + 1.0, total);
        tour.step = next_step;
        tour.staged = Some((tour.kind, next_step));
        ctx.request_repaint();
        return Some(TourTransition::Stage(steps[next_step - 1].stage));
    }

    transition
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tour_catalog::{TourMode, extended_steps, guided_steps};
    use std::collections::HashSet;

    #[test]
    fn guided_and_extended_tours_cover_all_modes_with_clean_copy() {
        let guided = guided_steps(Some("3"));
        assert_eq!(guided.len(), GUIDED_STEP_COUNT);
        assert!(guided.iter().any(|s| s.stage.mode == TourMode::Drums), "Guided tour must cover Drums");
        assert!(guided.iter().any(|s| s.stage.mode == TourMode::Keysounds), "Guided tour must cover Keysounds");
        assert!(guided[6].body.contains("Draw (3)"));

        let extended = extended_steps(Some("3"));
        assert_eq!(extended.len(), EXTENDED_STEP_COUNT);
        assert!(extended.iter().any(|s| s.stage.mode == TourMode::Overview), "Extended tour must cover Overview");
        assert!(extended.iter().any(|s| s.stage.mode == TourMode::Drums), "Extended tour must cover Drums");
        assert!(extended.iter().any(|s| s.stage.mode == TourMode::Keysounds), "Extended tour must cover Keysounds");
        assert!(extended.iter().any(|s| s.stage.mixer), "Extended tour must cover Mixer");

        for (label, list) in [("guided", &guided), ("extended", &extended)] {
            let mut slugs = HashSet::new();
            for (i, s) in list.iter().enumerate() {
                assert!(slugs.insert(s.slug), "{label} duplicate slug at {}", i + 1);
                assert!(!s.title.trim().is_empty());
                assert!(s.body.len() >= 80 && s.body.len() <= 340, "{label} step {} body len {}", i + 1, s.body.len());
                let lower = format!("{} {}", s.title, s.body).to_ascii_lowercase();
                for forbidden in ["logic pro", "cubase", "ableton", "reaper", "fl studio", "bitwig", "ipad", "apple"] {
                    assert!(!lower.contains(forbidden), "{label} step {} mentions forbidden brand '{forbidden}'", i + 1);
                }
            }
        }
        assert_eq!(clamp_step(0.0, GUIDED_STEP_COUNT), 1);
        assert_eq!(clamp_step(999.0, EXTENDED_STEP_COUNT), EXTENDED_STEP_COUNT);
        assert!(should_auto_open(true, false, false));
        assert!(!should_auto_open(true, false, true));
    }

    #[test]
    fn scrim_rects_cover_screen_without_overlapping_spotlight_hole() {
        let screen = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1600.0, 900.0));
        let hole = Rect::from_min_max(Pos2::new(400.0, 100.0), Pos2::new(620.0, 148.0));
        let bands = scrim_rects(screen, hole);
        let total_area: f32 = bands.iter().map(|r| r.width().max(0.0) * r.height().max(0.0)).sum();
        let expected_area = screen.width() * screen.height() - hole.width() * hole.height();
        assert!((total_area - expected_area).abs() < 1.0);
        for band in bands {
            assert!(!band.intersect(hole).is_positive());
        }
    }

    #[test]
    fn place_card_keeps_card_inside_screen_and_clear_of_spotlight() {
        let screen = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1280.0, 720.0));
        let cases = [
            (Rect::from_min_size(Pos2::new(16.0, 8.0), vec2(220.0, 36.0)), CardSide::Below),
            (Rect::from_min_size(Pos2::new(1020.0, 8.0), vec2(240.0, 36.0)), CardSide::Below),
            (Rect::from_min_size(Pos2::new(0.0, 140.0), vec2(240.0, 480.0)), CardSide::Right),
            (Rect::from_min_size(Pos2::new(980.0, 140.0), vec2(300.0, 480.0)), CardSide::Left),
            (Rect::from_min_size(Pos2::new(0.0, 650.0), vec2(1280.0, 70.0)), CardSide::Above),
        ];
        for (hole, side) in cases {
            let (card, _) = place_card(screen, hole, side, 384.0, 186.0);
            assert!(screen.contains_rect(card), "card {card:?} escaped screen {screen:?}");
            assert!(!card.intersect(hole).is_positive(), "card {card:?} overlapped hole {hole:?}");
        }
    }
}
