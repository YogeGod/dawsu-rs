//! Map › Node graph… (MAP.md W4-3, Tauri `NodeGraphWindow.svelte` and `parts/node-graph/`): the
//! drum detection graph as Simple Flow (source, detectors, beat snap, lanes) or Raw Blocks (the
//! patchbay and the block inspector), the timeline preview, Run, the hits to review and Apply.
//! Every change is one `node_graph_action`; the view is read again after it, every second, and
//! every 150 ms while a run goes. Held controls (the sensitivity line, sliders, a block drag)
//! send their action on release.

use crate::node_graph::*;
use dawsu_application::node_graph::{NodePositionInput, NodeSummaryView, NodeView, ParamSpecView};
use dawsu_application::{Application, NodeGraphAction as A, NodeGraphView};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::collections::HashMap;

enum Drag {
    Pan { origin: (f64, f64, f64, f64), start: Pos2, moved: bool },
    Node { id: String, start: (f64, f64), orig: (f64, f64), at: (f64, f64), moved: bool },
    Wire { node: String, socket: String, from: (f64, f64), to: (f64, f64) },
}

pub struct GraphWindow {
    pub open: bool,
    view: Option<NodeGraphView>,
    polled: f64,
    raw: bool,
    error: String,
    notice: String,
    recipe: &'static str,
    add_open: bool,
    checklist_open: bool,
    /// The patchbay's view box (x, y, width, height), in graph units.
    vb: (f64, f64, f64, f64),
    fitted: bool,
    drag: Option<Drag>,
    /// The sensitivity line held: its block, percent and threshold.
    curve: Option<(String, i64, f64)>,
    /// A slider held: its block and parameter, and the value.
    held: Option<(String, String, f64)>,
    /// Parameter fields being typed in, by `block/param`.
    edits: HashMap<String, String>,
    /// Where the window was drawn last frame (its keys stay off the timeline).
    pub rect: Option<Rect>,
    /// The graph's JSON for the clipboard.
    copy: Option<String>,
}

impl Default for GraphWindow {
    fn default() -> Self {
        GraphWindow {
            open: false,
            view: None,
            polled: 0.0,
            raw: false,
            error: String::new(),
            notice: String::new(),
            recipe: "classic",
            add_open: false,
            checklist_open: false,
            vb: (-40.0, -40.0, 1200.0, 620.0),
            fitted: false,
            drag: None,
            curve: None,
            held: None,
            edits: HashMap::new(),
            rect: None,
            copy: None,
        }
    }
}

impl GraphWindow {
    pub fn show(&mut self) {
        self.open = true;
        self.polled = f64::NEG_INFINITY;
    }

    /// What the graph shows over the timeline (the viewer the preview picked).
    pub fn viewer(&self) -> Option<&dawsu_application::ViewerOverlay> {
        self.view.as_ref().and_then(|v| v.viewer.as_ref())
    }

    /// True while a field or the review list takes the keyboard.
    pub fn modal(&self) -> bool {
        self.checklist_open
    }
}

/// The sensitivity line's y in the 300 by 82 curve box (0.5 loose at the bottom, 2.5 strict on top).
fn curve_y(threshold: f64) -> f64 {
    let t = if threshold.is_finite() { threshold } else { 1.5 }.clamp(0.5, 2.5);
    72.0 - (t - 0.5) / 2.0 * 58.0
}

/// The sensitivity a press at `rel` (0 top to 1 bottom of the curve box) sets.
fn sensitivity_at(rel: f64) -> (i64, f64) {
    let y = (rel * 82.0).clamp(10.0, 72.0);
    let pct = ((1.0 - (72.0 - y) / 58.0) * 100.0 + 0.5).floor() as i64;
    (pct, sensitivity_to_threshold(pct as f64))
}

fn hex(s: &str) -> Color32 {
    Color32::from_hex(s).unwrap_or(Color32::GRAY)
}

fn accent_colour(accent: &str) -> Color32 {
    let p = &crate::theme::palette();
    match accent {
        "clap" => p.clap,
        "hat" => p.hat,
        "kick" => p.kick,
        "source" => p.teal,
        "output" => p.play,
        _ => p.accent,
    }
}

fn stage_tint(stage: &str) -> Color32 {
    let p = &crate::theme::palette();
    match stage {
        "source" => p.teal.gamma_multiply(0.25),
        "listen" => p.kick.gamma_multiply(0.25),
        "detect" => p.control,
        _ => p.percussion.gamma_multiply(0.25),
    }
}

/// Exact semantic stage header background tints from `node-graph.css`.
fn stage_head_bg(accent: &str) -> Color32 {
    match accent {
        "source" => Color32::from_rgb(0x12, 0x17, 0x18),
        "kick" => Color32::from_rgb(0x1b, 0x19, 0x18),
        "clap" => Color32::from_rgb(0x1b, 0x17, 0x1b),
        "hat" => Color32::from_rgb(0x17, 0x17, 0x1c),
        "output" => Color32::from_rgb(0x17, 0x1b, 0x18),
        _ => crate::theme::palette().control,
    }
}

/// A card's stage heading (`.ng-stage-head`): semantic subtle tint, 6 px radius, 11 px bold, rounded badge.
fn stage_head(ui: &mut egui::Ui, text: &str, accent: &str, badge: Option<String>) {
    let fg = accent_colour(accent);
    egui::Frame::new()
        .fill(stage_head_bg(accent))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .corner_radius(6.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(text).size(11.0).family(crate::theme::semi_family()).color(fg));
                if let Some(badge) = badge {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::Frame::new()
                            .fill(fg)
                            .corner_radius(10.0)
                            .inner_margin(egui::Margin::symmetric(7, 1))
                            .show(ui, |ui| {
                                ui.label(RichText::new(badge).size(10.0).family(crate::theme::semi_family()).color(Color32::BLACK));
                            });
                    });
                }
            });
        });
}

fn card(ui: &mut egui::Ui, width: f32, body: impl FnOnce(&mut egui::Ui)) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(12.0)
        .corner_radius(12.0)
        .show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.vertical(body);
        });
}

/// Teal-outlined toggle pill used for active band presets, Bleed guard, and Beat Snap switches.
fn teal_pill(ui: &mut egui::Ui, active: bool, label: &str, full_width: bool) -> egui::Response {
    let p = crate::theme::palette();
    let ink = if active { p.teal } else { p.secondary };
    let font = if active { crate::theme::semibold(11.5) } else { FontId::proportional(11.5) };
    let g = ui.painter().layout_no_wrap(label.to_string(), font, ink);
    let w = if full_width { ui.available_width().max(g.size().x + 18.0) } else { g.size().x + 18.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let fill = if active {
        Color32::from_rgb(0x12, 0x17, 0x18)
    } else if resp.hovered() {
        p.hover
    } else {
        p.canvas
    };
    let stroke = Stroke::new(1.0, if active { p.teal } else if resp.hovered() { p.muted } else { p.border });
    ui.painter().rect(rect, egui::CornerRadius::same(6), fill, stroke, egui::StrokeKind::Inside);
    ui.painter().galley(Pos2::new(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp
}

/// Accent-filled divisor pill (`1/4` active `#5ac8fa` + `#08080a`).
fn divisor_pill(ui: &mut egui::Ui, active: bool, label: &str) -> egui::Response {
    let p = crate::theme::palette();
    let ink = if active { p.accent_ink } else { p.secondary };
    let font = if active { crate::theme::semibold(11.5) } else { FontId::proportional(11.5) };
    let g = ui.painter().layout_no_wrap(label.to_string(), font, ink);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new((g.size().x + 16.0).max(34.0), 26.0), Sense::click());
    let fill = if active { p.accent } else if resp.hovered() { p.hover } else { p.control };
    let stroke = if active { Stroke::NONE } else { Stroke::new(1.0, p.border) };
    ui.painter().rect(rect, egui::CornerRadius::same(6), fill, stroke, egui::StrokeKind::Inside);
    ui.painter().galley(Pos2::new(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp
}

fn pick_audio() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().set_title("Pick an audio or stem file").add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file()
}

/// `node_graph_pick_save`: the recipe written with a backup when it replaces a file.
fn save_recipe(app: &Application) -> Result<bool, String> {
    use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome};
    let json = app.node_graph_export_json()?;
    let Some(mut path) = rfd::FileDialog::new().set_title("Save node graph recipe").add_filter("Node graph", &["dawsugraph"]).save_file() else {
        return Ok(false);
    };
    if path.extension().is_none() {
        path.set_extension("dawsugraph");
    }
    match std::fs::read(&path) {
        Ok(expected) => {
            let backups = BackupPolicy::new(dawsu_application::data_folder().join("backups"), 5);
            match safe_write::replace(&path, &expected, json.as_bytes(), &backups).map_err(|e| e.to_string())? {
                WriteOutcome::Saved { .. } => {}
                WriteOutcome::ChangedOnDisk => return Err("The recipe file changed while saving. Choose a new file or try again.".into()),
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => safe_write::create(&path, json.as_bytes()).map_err(|e| e.to_string())?,
        Err(error) => return Err(error.to_string()),
    }
    Ok(true)
}

/// What the window asks of the app this frame, run once drawing ends.
enum Do {
    Act(A, &'static str),
    /// A recipe from the starter list (the patchbay fits it).
    Recipe(&'static str),
    Open,
    Save,
    Browse(String),
    /// Switch to the stem flow: browse for its file, or load the stem recipe.
    Stem,
    Run(bool),
    Arrange,
    Fit,
    CopyJson,
    ShowInEditor,
    Close,
}

fn refresh(app: &mut Application, state: &mut GraphWindow) {
    app.poll_node_graph();
    let view = app.node_graph_view();
    if !state.fitted && !view.nodes.is_empty() {
        state.vb = fit_view_box(&view.nodes);
        state.fitted = true;
    }
    state.view = Some(view);
}

/// Draws the window while it is open. True when the view was read again (the timeline's viewer
/// may have changed).
pub fn window(ctx: &egui::Context, app: &mut Application, state: &mut GraphWindow) -> bool {
    if !state.open {
        state.rect = None;
        return false;
    }
    let now = ctx.input(|i| i.time);
    let running = state.view.as_ref().is_some_and(|v| v.status == "running");
    let mut refreshed = false;
    if now - state.polled >= if running { 0.15 } else { 1.0 } {
        state.polled = now;
        refresh(app, state);
        refreshed = true;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(if running { 150 } else { 1000 }));
    let Some(view) = state.view.take() else { return refreshed };
    let mut todo: Vec<Do> = Vec::new();
    let p = crate::theme::palette();
    let max = ctx.content_rect().size() - Vec2::splat(32.0);
    let shown = egui::Window::new("Node Graph")
        .id(egui::Id::unique("node-graph"))
        .title_bar(false)
        .frame(
            egui::Frame::new()
                .fill(p.canvas)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(10)
                .inner_margin(0),
        )
        .default_size(Vec2::new(1240.0, 780.0).min(max))
        .max_size(max)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            toolbar(ui, &view, state, &mut todo);
            footer(ui, &view, state, &mut todo);
            egui::CentralPanel::default().frame(egui::Frame::new().fill(p.canvas)).show(ui, |ui| {
                if state.raw {
                    raw_blocks(ui, &view, state, &mut todo);
                } else {
                    simple_flow_ui(ui, &view, state, &mut todo);
                }
            });
        });
    state.rect = shown.map(|s| s.response.rect);
    if state.checklist_open {
        checklist(ctx, &view, state, &mut todo);
    }
    if state.raw && !ctx.egui_wants_keyboard_input() && !state.checklist_open && ctx.input(|i| i.pointer.hover_pos()).zip(state.rect).is_some_and(|(p, r)| r.contains(p)) {
        keys(ctx, &view, &mut todo);
    }
    state.view = Some(view);
    for action in todo {
        refreshed |= run(app, state, action);
    }
    if let Some(json) = state.copy.take() {
        ctx.copy_text(json);
    }
    refreshed
}

/// Runs one thing the window asked for; true when the view was read again.
fn run(app: &mut Application, state: &mut GraphWindow, action: Do) -> bool {
    let act = |app: &mut Application, state: &mut GraphWindow, action: A, notice: &str| -> bool {
        state.error.clear();
        if !notice.is_empty() {
            state.notice = notice.to_string();
        }
        if let Err(error) = app.node_graph_action(action) {
            state.error = error;
        }
        refresh(app, state);
        state.error.is_empty()
    };
    match action {
        Do::Act(action, notice) => {
            act(app, state, action, notice);
        }
        Do::Recipe(name) => {
            state.recipe = name;
            if act(app, state, A::LoadPreset { name: name.into() }, "") {
                state.vb = fit_view_box(&state.view.as_ref().map(|v| v.nodes.clone()).unwrap_or_default());
            }
        }
        Do::Open => {
            let Some(path) = rfd::FileDialog::new().set_title("Load node graph recipe").add_filter("Node graph", &["dawsugraph", "json"]).pick_file() else { return false };
            match std::fs::read_to_string(&path) {
                Ok(json) => {
                    if act(app, state, A::ImportJson { json }, "Loaded graph recipe.") {
                        state.vb = fit_view_box(&state.view.as_ref().map(|v| v.nodes.clone()).unwrap_or_default());
                    }
                }
                Err(error) => state.error = format!("Could not read recipe: {error}"),
            }
        }
        Do::Save => match save_recipe(app) {
            Ok(true) => state.notice = "Saved recipe (.dawsugraph).".into(),
            Ok(false) => {}
            Err(error) => state.error = error,
        },
        Do::Browse(node) => {
            if let Some(path) = pick_audio() {
                act(app, state, A::SetParam { node_id: node, param: "path".into(), value: path.to_string_lossy().into_owned().into() }, "Stem audio updated.");
            }
        }
        Do::Stem => {
            let file = state.view.as_ref().and_then(|v| v.nodes.iter().find(|n| n.type_id == "input.file").map(|n| n.id.clone()));
            return run(app, state, file.map_or(Do::Recipe("drum_stem"), Do::Browse));
        }
        Do::Run(locators) => {
            act(app, state, A::SetRangeMode { use_locator_range: locators }, "");
            act(app, state, A::Run, if locators { "Testing L–R loop…" } else { "Analysing whole song…" });
        }
        Do::Arrange => {
            let positions = state.view.as_ref().map(|v| auto_layout(&v.nodes, &v.links)).unwrap_or_default();
            if !positions.is_empty() && act(app, state, A::MoveNodes { positions }, "") {
                state.vb = fit_view_box(&state.view.as_ref().map(|v| v.nodes.clone()).unwrap_or_default());
            }
        }
        Do::Fit => state.vb = fit_view_box(state.view.as_ref().map_or(&[][..], |v| &v.nodes)),
        Do::CopyJson => match app.node_graph_export_json() {
            Ok(json) => {
                state.copy = Some(json);
                state.notice = "Copied graph JSON to clipboard.".into();
            }
            Err(error) => state.error = error,
        },
        Do::ShowInEditor => {
            state.open = false;
            return false;
        }
        Do::Close => {
            app.cancel_node_graph_and_clear_viewer();
            *state = GraphWindow { recipe: state.recipe, raw: state.raw, ..GraphWindow::default() };
            return true;
        }
    }
    true
}

fn toolbar(ui: &mut egui::Ui, view: &NodeGraphView, state: &mut GraphWindow, todo: &mut Vec<Do>) {
    let p = crate::theme::palette();
    let head = egui::Frame::new()
        .fill(p.chrome)
        .corner_radius(egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 })
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            let bar_w = ui.available_width().max(400.0);
            ui.allocate_ui_with_layout(Vec2::new(bar_w, 36.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // 10x10 rotated #5ac8fa diamond + 14 px semibold Node Graph.
                let (dr, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                let c = dr.center();
                let r = 6.5;
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![Pos2::new(c.x, c.y - r), Pos2::new(c.x + r, c.y), Pos2::new(c.x, c.y + r), Pos2::new(c.x - r, c.y)],
                    p.accent,
                    Stroke::NONE,
                ));
                ui.label(RichText::new("Node Graph").size(14.0).family(crate::theme::semi_family()).color(p.text));
                let chip = if view.has_document {
                    format!("{}{}", if view.map_title.is_empty() { "Open map" } else { &view.map_title }, if view.map_version.is_empty() { String::new() } else { format!(" [{}]", view.map_version) })
                } else {
                    "No difficulty open".into()
                };
                egui::Frame::new().fill(p.panel).stroke(Stroke::new(1.0, p.border)).corner_radius(4).inner_margin(egui::Margin::symmetric(9, 3)).show(ui, |ui| {
                    ui.label(RichText::new(chip).size(11.0).color(p.secondary));
                });
                ui.label(RichText::new("Recipe:").size(11.5).color(p.muted));
                let label = RECIPE_OPTIONS.iter().find(|r| r.0 == state.recipe).map_or("", |r| r.1);
                egui::ComboBox::from_id_salt("ng-recipe")
                    .selected_text(RichText::new(label).size(12.0).family(crate::theme::semi_family()).color(p.kick))
                    .show_ui(ui, |ui| {
                        for (id, label) in RECIPE_OPTIONS {
                            if ui.selectable_label(state.recipe == id, label).clicked() {
                                todo.push(Do::Recipe(id));
                            }
                        }
                    });
                if crate::chrome::secondary_button(ui, "Load…", true).clicked() {
                    todo.push(Do::Open);
                }
                if crate::chrome::secondary_button(ui, "Save…", true).clicked() {
                    todo.push(Do::Save);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                        todo.push(Do::Close);
                    }
                    if crate::chrome::teal_button(ui, "Show in Editor", true)
                        .on_hover_text("Return to the main timeline while keeping the curve overlay visible")
                        .clicked()
                    {
                        todo.push(Do::ShowInEditor);
                    }
                    // Segmented view switch (.ng-seg): #151517, 1 px #2b2b30, radius 6.
                    egui::Frame::new().fill(p.panel).stroke(Stroke::new(1.0, p.border)).corner_radius(6).inner_margin(2).show(ui, |ui| {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let seg_btn = |ui: &mut egui::Ui, active: bool, text: &str| {
                                let ink = if active { Color32::WHITE } else { p.secondary };
                                let font = if active { crate::theme::semibold(11.0) } else { FontId::proportional(11.0) };
                                let g = ui.painter().layout_no_wrap(text.to_string(), font, ink);
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 18.0, 24.0), Sense::click());
                                if active {
                                    ui.painter().rect_filled(r, 4.0, p.selected);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(r, 4.0, p.hover);
                                }
                                ui.painter().galley(Pos2::new(r.center().x - g.size().x * 0.5, r.center().y - g.size().y * 0.5), g, ink);
                                resp
                            };
                            if seg_btn(ui, !state.raw, "Simple Flow").clicked() {
                                state.raw = false;
                                state.add_open = false;
                            }
                            if seg_btn(ui, state.raw, &format!("Raw Blocks ({})", view.nodes.len())).clicked() && !state.raw {
                                state.raw = true;
                                todo.push(Do::Fit);
                            }
                        });
                    });
                });
            });
        });
    let hr = head.response.rect;
    ui.painter().line_segment([Pos2::new(hr.left(), hr.bottom() - 0.5), Pos2::new(hr.right(), hr.bottom() - 0.5)], Stroke::new(1.0, p.border));
    let error = if state.error.is_empty() { view.error.clone().unwrap_or_default() } else { state.error.clone() };
    if !error.is_empty() {
        egui::Frame::new().fill(Color32::from_rgba_unmultiplied(0xff, 0x45, 0x3a, 28)).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(error).size(12.0).color(p.error));
        });
    }
}

fn footer(ui: &mut egui::Ui, view: &NodeGraphView, state: &mut GraphWindow, todo: &mut Vec<Do>) {
    let p = crate::theme::palette();
    egui::Panel::bottom("ng-footer")
        .frame(egui::Frame::new().fill(p.chrome).corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: 10, se: 10 }).inner_margin(egui::Margin::symmetric(14, 10)))
        .show(ui, |ui| {
            let fr = ui.max_rect();
            ui.painter().line_segment([Pos2::new(fr.left() - 14.0, fr.top() - 10.0), Pos2::new(fr.right() + 14.0, fr.top() - 10.0)], Stroke::new(1.0, p.border));
            ui.spacing_mut().item_spacing.y = 6.0;
            // The timeline preview: the viewer's curve or hits over the analysed range, with checked diamonds.
            ui.horizontal(|ui| {
                let socket = view.viewer_socket.as_ref().map(|s| format!(" · {}.{}", s.node, s.socket)).unwrap_or_default();
                ui.label(RichText::new(format!("TIMELINE PREVIEW (synced with main editor){socket}")).size(10.5).family(crate::theme::semi_family()).color(p.muted));
                if view.viewer_socket.is_some() && ui.small_button("Clear Preview").clicked() {
                    todo.push(Do::Act(A::SetViewerTarget { node: None, socket: None }, ""));
                }
            });
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 78.0), Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect(rect, 6.0, hex("#08080a"), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            let start = view.range_from_ms;
            let end = view.range_to_ms.max(start + 1.0);
            let x_of = |ms: f64| f64::from(rect.left()) + (ms - start) / (end - start) * f64::from(rect.width());
            match visible_viewer_overlay(view.viewer.as_ref(), start, end, x_of, f64::from(rect.top()) + 8.0, f64::from(rect.height()) - 24.0) {
                Some(Overlay::Curve(points)) if !points.is_empty() => {
                    let line: Vec<Pos2> = points.iter().map(|(x, y)| Pos2::new(*x as f32, *y as f32)).collect();
                    painter.add(egui::Shape::line(line, Stroke::new(1.6, hex("#f1ad67"))));
                }
                Some(Overlay::Events(marks)) => {
                    for (x, _) in marks {
                        painter.vline(x as f32, rect.top() + 6.0..=rect.bottom() - 18.0, Stroke::new(1.0, hex("#62d6cf")));
                    }
                }
                _ => {}
            }
            for proposal in view.batch.iter().flat_map(|b| &b.proposals).filter(|p| p.checked) {
                let x = x_of(proposal.time_ms) as f32;
                let colour = hex(if contains(&proposal.slot, &["snare", "clap"]) { "#e28dd1" } else if contains(&proposal.slot, &["hat"]) { "#9c9cfc" } else { "#f1ad67" });
                let y = rect.bottom() - 10.0;
                painter.add(egui::Shape::convex_polygon(vec![Pos2::new(x, y - 4.0), Pos2::new(x + 4.0, y), Pos2::new(x, y + 4.0), Pos2::new(x - 4.0, y)], colour, Stroke::NONE));
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if view.status == "running" {
                    ui.label(RichText::new(format!("Analysing audio… {}%", view.done)).color(p.play));
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        todo.push(Do::Act(A::Cancel, ""));
                    }
                } else if view.batch.as_ref().is_some_and(|b| b.stale) {
                    ui.label(RichText::new("Map or graph changed since last run. Run again before applying.").size(12.0).color(p.warning));
                } else if let Some(batch) = &view.batch {
                    ui.label(RichText::new(format!("Ready · {} checked hits (1 undo step)", batch.counts.checked)).size(12.0).color(p.play));
                } else {
                    ui.label(RichText::new(if state.notice.is_empty() { "Pick lanes and click Run or Test L–R Loop." } else { &state.notice }).size(12.0).color(p.muted));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let checked = view.batch.as_ref().map_or(0, |b| b.counts.checked);
                    let can_apply = view.batch.as_ref().is_some_and(|b| !b.stale && b.counts.checked > 0);
                    if crate::chrome::primary_button(ui, &format!("Apply {checked} Hits"), can_apply).clicked() {
                        todo.push(Do::Act(A::Apply, "Applied hits to map (Ctrl+Z in editor to undo)."));
                    }
                    if crate::chrome::secondary_button(ui, "Run Whole Song", view.has_document).clicked() {
                        todo.push(Do::Run(false));
                    }
                    if crate::chrome::teal_button(ui, "Test L–R Loop", view.has_document && view.has_locator_range).clicked() {
                        todo.push(Do::Run(true));
                    }
                    if view.can_select_last_hits && crate::chrome::secondary_button(ui, "Select Last Hits", true).clicked() {
                        todo.push(Do::Act(A::SelectLastHits, "Selected last applied hits in editor."));
                    }
                    if view.batch.is_some() && crate::chrome::secondary_button(ui, &format!("Review Hits ({checked})"), true).clicked() {
                        state.checklist_open = true;
                    }
                });
            });
        });
}

fn contains(text: &str, words: &[&str]) -> bool {
    let lower = text.to_lowercase();
    words.iter().any(|w| lower.contains(w))
}

fn checklist(ctx: &egui::Context, view: &NodeGraphView, state: &mut GraphWindow, todo: &mut Vec<Do>) {
    let Some(batch) = &view.batch else {
        state.checklist_open = false;
        return;
    };
    let p = crate::theme::palette();
    let title = format!("Review Proposed Hits ({} / {})", batch.counts.checked, batch.counts.total);
    let mut open = true;
    let spec = crate::chrome::ModalSpec::new("ng-checklist", &title, 540.0);
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            egui::ScrollArea::vertical().max_height(420.0).show_rows(ui, 24.0, batch.proposals.len(), |ui, rows| {
                for item in &batch.proposals[rows] {
                    ui.horizontal(|ui| {
                        let mut checked = item.checked;
                        if ui.checkbox(&mut checked, "").changed() {
                            todo.push(Do::Act(A::ToggleProposal { id: item.id.clone(), checked }, ""));
                        }
                        ui.label(RichText::new(format!("{} ms", (item.time_ms + 0.5).floor())).monospace());
                        ui.label(RichText::new(&item.slot).strong());
                        ui.label(RichText::new(format!("→ {}", item.lane_name)).color(p.secondary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(fixed(item.strength, 2)).color(p.secondary));
                        });
                    });
                }
            });
        });
        let mut close_now = false;
        m.footer(|ui| {
            if crate::chrome::secondary_button(ui, "All", true).clicked() {
                todo.push(Do::Act(A::SetAllProposals { checked: true }, ""));
            }
            if crate::chrome::secondary_button(ui, "None", true).clicked() {
                todo.push(Do::Act(A::SetAllProposals { checked: false }, ""));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::primary_button(ui, "Done", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });
    if !open {
        state.checklist_open = false;
    }
}

/// Raw Blocks' keys: Ctrl+Z and Ctrl+Y (or Ctrl+Shift+Z) undo and redo in the graph, Ctrl+D
/// duplicates, Delete and Backspace remove the selected blocks.
fn keys(ctx: &egui::Context, view: &NodeGraphView, todo: &mut Vec<Do>) {
    ctx.input_mut(|i| {
        if i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y) {
            todo.push(Do::Act(A::Redo, ""));
        } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z) {
            todo.push(Do::Act(A::Undo, ""));
        } else if !view.selected_nodes.is_empty() && i.consume_key(egui::Modifiers::COMMAND, egui::Key::D) {
            todo.push(Do::Act(A::DuplicateSelected { offset_x: 30.0, offset_y: 30.0 }, ""));
        } else if !view.selected_nodes.is_empty() && (i.consume_key(egui::Modifiers::NONE, egui::Key::Delete) || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)) {
            todo.push(Do::Act(A::RemoveNodes { ids: view.selected_nodes.clone() }, ""));
        }
    });
}

fn set(node: &str, param: &str, value: serde_json::Value) -> Do {
    Do::Act(A::SetParam { node_id: node.into(), param: param.into(), value }, "")
}

fn viewer_is(view: &NodeGraphView, node: &str, socket: &str) -> bool {
    view.viewer_socket.as_ref().is_some_and(|s| s.node == node && s.socket == socket)
}

fn preview_toggle(view: &NodeGraphView, node: &str, socket: &str) -> Do {
    let on = viewer_is(view, node, socket);
    Do::Act(A::SetViewerTarget { node: (!on).then(|| node.to_string()), socket: (!on).then(|| socket.to_string()) }, "")
}

fn simple_flow_ui(ui: &mut egui::Ui, view: &NodeGraphView, state: &mut GraphWindow, todo: &mut Vec<Do>) {
    let p = crate::theme::palette();
    let flow = simple_flow(view);
    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin::same(16)).show(ui, |ui| {
            // Proportional 1 : 1.5 : 1 : 1 flex widths (matching `node-graph.css`) so all 4 columns
            // fit cleanly inside the window without clipping the right-hand Hitsound Lanes card.
            let inner_budget = (ui.available_width() - 42.0 - 96.0 - 8.0).max(860.0);
            let col_w = (inner_budget / 4.5).max(185.0);
            let det_w = (col_w * 1.5).max(300.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                // 1. Source audio.
                card(ui, col_w, |ui| {
                    stage_head(ui, "1 · SOURCE AUDIO", "source", None);
                    let mut is_stem = flow.is_stem;
                    if crate::chrome::segmented_tabs(ui, &mut is_stem, &[(false, "Song Audio", true), (true, "Stem File…", true)]) {
                        if is_stem {
                            todo.push(Do::Stem);
                        } else {
                            todo.push(Do::Recipe("classic"));
                        }
                    }
                    if let Some(file) = flow.file {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(node_subtitle(file, &view.slots)).size(11.5).color(p.secondary));
                            if ui.small_button("Browse…").clicked() {
                                todo.push(Do::Browse(file.id.clone()));
                            }
                        });
                    }
                    ui.label(RichText::new("Analyse Range").size(11.5).color(p.muted));
                    let mut loc = view.use_locator_range;
                    if crate::chrome::segmented_tabs(ui, &mut loc, &[(false, "Whole Song", true), (true, "L–R Loop", view.has_locator_range)]) {
                        todo.push(Do::Act(A::SetRangeMode { use_locator_range: loc }, ""));
                    }
                    // Isolate Drums switch card (.ng-switch-card): #0e0e10, 1 px #2b2b30, #34c759 ON pill.
                    if let Some(hpss) = flow.hpss {
                        let on = !hpss.muted;
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::click());
                        let stroke = Stroke::new(1.0, if resp.hovered() { p.teal } else { p.border });
                        let painter = ui.painter();
                        painter.rect(rect, 8.0, p.canvas, stroke, egui::StrokeKind::Inside);
                        let title_g = painter.layout_no_wrap("Isolate Drums".into(), crate::theme::semibold(12.0), p.text);
                        painter.galley(Pos2::new(rect.left() + 10.0, rect.top() + 9.0), title_g, p.text);
                        let pill_text = if on { "ON" } else { "OFF" };
                        let pill_bg = if on { p.play } else { p.control };
                        let pill_ink = if on { Color32::BLACK } else { p.muted };
                        let pg = painter.layout_no_wrap(pill_text.into(), crate::theme::semibold(10.0), pill_ink);
                        let pr = Rect::from_min_size(Pos2::new(rect.right() - 10.0 - pg.size().x - 16.0, rect.top() + 8.0), Vec2::new(pg.size().x + 16.0, 18.0));
                        painter.rect_filled(pr, 9.0, pill_bg);
                        painter.galley(Pos2::new(pr.center().x - pg.size().x * 0.5, pr.center().y - pg.size().y * 0.5), pg, pill_ink);
                        let sub_g = painter.layout("Suppresses vocals & guitars before picking hits.".into(), FontId::proportional(10.5), p.muted, (rect.width() - 20.0).max(80.0));
                        painter.galley(Pos2::new(rect.left() + 10.0, rect.top() + 27.0), sub_g, p.muted);
                        if resp.clicked() {
                            todo.push(Do::Act(A::SetMuted { node_id: hpss.id.clone(), muted: !hpss.muted }, ""));
                        }
                    }
                    if crate::chrome::secondary_button(ui, &format!("▸ Expand Raw Blocks ({})", view.nodes.len()), true).clicked() {
                        state.raw = true;
                        todo.push(Do::Fit);
                    }
                });
                // 2. Detectors.
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    if flow.detectors.is_empty() {
                        card(ui, det_w, |ui| {
                            stage_head(ui, "2 · DETECTORS", "detect", None);
                            ui.label(RichText::new("This custom graph has no standard peak detectors. Switch to Raw Blocks or pick a starter recipe above.").color(p.secondary));
                            if crate::chrome::secondary_button(ui, "Open Raw Blocks Editor", true).clicked() {
                                state.raw = true;
                                todo.push(Do::Fit);
                            }
                        });
                    }
                    for det in &flow.detectors {
                        card(ui, det_w, |ui| detector(ui, view, det, state, todo));
                    }
                });
                // 3. Beat snap.
                card(ui, col_w, |ui| {
                    stage_head(ui, "3 · BEAT SNAP", "detect", None);
                    let Some(snap) = flow.snap else {
                        ui.label(RichText::new("No Beat Snap block in this graph.").color(p.secondary));
                        return;
                    };
                    let divisors: Vec<i64> = match snap.params.get("divisors") {
                        Some(serde_json::Value::Array(items)) => items.iter().filter_map(serde_json::Value::as_i64).collect(),
                        _ => vec![4],
                    };
                    ui.label(RichText::new("Allowed Grid Divisions").size(11.5).color(p.muted));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                        for d in BEAT_DIVISORS {
                            if divisor_pill(ui, divisors.contains(&d), &format!("1/{d}")).clicked() {
                                let mut next: Vec<i64> = if divisors.contains(&d) { divisors.iter().copied().filter(|x| *x != d).collect() } else { divisors.iter().copied().chain([d]).collect() };
                                next.sort_unstable();
                                if next.is_empty() {
                                    next = vec![d];
                                }
                                todo.push(set(&snap.id, "divisors", next.into()));
                            }
                        }
                    });
                    let current = snap.params.get("toleranceMs").and_then(serde_json::Value::as_f64).unwrap_or(20.0);
                    let mut value = state.held.as_ref().filter(|h| h.0 == snap.id && h.1 == "toleranceMs").map_or(current, |h| h.2);
                    ui.label(RichText::new(format!("Snap window: ±{} ms", (value + 0.5).floor())).size(11.5).color(p.muted));
                    let slider = ui.add(egui::Slider::new(&mut value, 5.0..=50.0).step_by(1.0).show_value(false));
                    if slider.changed() {
                        state.held = Some((snap.id.clone(), "toleranceMs".into(), value));
                    }
                    if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                        state.held = None;
                        todo.push(set(&snap.id, "toleranceMs", js_value(value)));
                    }
                    let lag = snap.params.get("measureLag").and_then(serde_json::Value::as_bool) != Some(false);
                    if teal_pill(ui, lag, if lag { "✓ Auto lag align" } else { "○ Auto lag align off" }, true).clicked() {
                        todo.push(set(&snap.id, "measureLag", (!lag).into()));
                    }
                    let drop = snap.params.get("dropOffGrid").and_then(serde_json::Value::as_bool) != Some(false);
                    if teal_pill(ui, drop, if drop { "✓ Drop off-grid noise" } else { "○ Keep off-grid hits" }, true).clicked() {
                        todo.push(set(&snap.id, "dropOffGrid", (!drop).into()));
                    }
                });
                // 4. Hitsound lanes.
                card(ui, col_w, |ui| {
                    stage_head(ui, "4 · HITSOUND LANES", "output", None);
                    if flow.slots.is_empty() {
                        ui.label(RichText::new("Add an Output Lane block in Raw Blocks to route hits onto your beatmap.").color(p.secondary));
                    }
                    for (slot, hits) in &flow.slots {
                        egui::Frame::new()
                            .fill(p.canvas)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(8)
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 6.0;
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("{} slot", slot.slot)).size(12.0).family(crate::theme::semi_family()));
                                    if let Some(hits) = hits {
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(format!("{hits} hits")).size(11.0).color(p.accent));
                                        });
                                    }
                                });
                                lane_combo(ui, view, &slot.slot, slot.bound_lane_key.as_deref(), "Choose hitsound lane…", todo);
                            });
                    }
                    ui.label(RichText::new("Changing lanes remaps hits immediately without re-analysing audio.").size(11.5).color(p.muted));
                });
            });
        });
    });
}

fn lane_combo(ui: &mut egui::Ui, view: &NodeGraphView, slot: &str, bound: Option<&str>, none: &str, todo: &mut Vec<Do>) {
    let shown = bound.and_then(|k| view.lanes.iter().find(|l| l.key == k)).map_or_else(|| none.to_string(), |l| l.name.clone());
    egui::ComboBox::from_id_salt(("ng-lane", slot, none)).selected_text(shown).width(220.0).show_ui(ui, |ui| {
        if ui.selectable_label(bound.is_none(), none).clicked() {
            todo.push(Do::Act(A::SetBinding { slot: slot.into(), lane_key: None }, ""));
        }
        for lane in &view.lanes {
            let label = format!("{}{}", lane.name, if lane.hidden { " (hidden)" } else { "" });
            if ui.selectable_label(bound == Some(lane.key.as_str()), label).clicked() {
                todo.push(Do::Act(A::SetBinding { slot: slot.into(), lane_key: Some(lane.key.clone()) }, ""));
            }
        }
    });
}

fn detector(ui: &mut egui::Ui, view: &NodeGraphView, det: &Detector<'_>, state: &mut GraphWindow, todo: &mut Vec<Do>) {
    let p = crate::theme::palette();
    let held = state.curve.as_ref().filter(|c| c.0 == det.peaks.id);
    let pct = held.map_or(det.sensitivity, |c| c.1);
    let threshold = held.map_or_else(|| det.peaks.params.get("threshold").and_then(serde_json::Value::as_f64).unwrap_or(1.5), |c| c.2);
    stage_head(ui, &format!("2 · {}", det.title.to_uppercase()), det.accent, Some(det.found.map_or_else(|| "Not run".into(), |n| format!("{n} found"))));
    if let Some(flux) = det.flux {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            for (_, label, lo, hi) in BAND_PRESETS {
                let active = flux.params.get("loHz").and_then(serde_json::Value::as_f64) == Some(lo) && flux.params.get("hiHz").and_then(serde_json::Value::as_f64) == Some(hi);
                if teal_pill(ui, active, label, false).clicked() {
                    todo.push(set(&flux.id, "loHz", js_value(lo)));
                    todo.push(set(&flux.id, "hiHz", js_value(hi)));
                }
            }
        });
    }
    // The curve well (.ng-well / .ng-curve-svg): #08080a, 1 px #2b2b30, 6 px radius, 82 px height.
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 82.0), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect(rect, 6.0, hex("#08080a"), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let sx = rect.width() / 300.0;
    let to = |x: f64, y: f64| Pos2::new(rect.left() + x as f32 * sx, rect.top() + y as f32);
    if let Some(NodeSummaryView::Curve { sparkline, .. }) = det.curve_source.and_then(|n| n.summary.as_ref()) {
        let values: Vec<f64> = sparkline.iter().map(|v| f64::from(*v)).collect();
        let line: Vec<Pos2> = sparkline_points(&values, 300.0, 68.0, 8.0).into_iter().map(|(x, y)| to(x, y)).collect();
        painter.add(egui::Shape::line(line, Stroke::new(2.0, accent_colour(det.accent))));
    }
    let y = curve_y(threshold);
    let yellow = hex("#efc16a");
    painter.extend(egui::Shape::dashed_line(&[to(0.0, y), to(300.0, y)], Stroke::new(1.5, yellow), 5.0, 4.0));
    let tag = Rect::from_min_size(to(252.0, (y - 9.0).max(2.0)), Vec2::new(44.0 * sx, 17.0));
    painter.rect_filled(tag, 4.0, yellow);
    painter.text(tag.center(), Align2::CENTER_CENTER, format!("{pct}%"), FontId::proportional(10.0), Color32::from_rgb(0x11, 0x11, 0x11));
    painter.text(to(8.0, 5.0), Align2::LEFT_TOP, format!("Drag line up/down, sensitivity {pct}%"), FontId::proportional(9.5), p.muted);
    if let Some(pos) = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on()) {
        let (pct, threshold) = sensitivity_at(f64::from((pos.y - rect.top()) / rect.height()));
        state.curve = Some((det.peaks.id.clone(), pct, threshold));
    }
    if (response.drag_stopped() || response.clicked()) && let Some((id, _, threshold)) = state.curve.take() {
        todo.push(set(&id, "threshold", js_value(threshold)));
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Sensitivity: {pct}% · Gap: {} ms", (det.min_gap_ms + 0.5).floor())).size(11.0).color(p.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if crate::chrome::secondary_button(ui, "Edit block ▸", true).clicked() {
                state.raw = true;
                todo.push(Do::Act(A::SelectNodes { ids: vec![det.peaks.id.clone()] }, ""));
                todo.push(Do::Fit);
            }
            if let Some(source) = det.curve_source {
                let on = viewer_is(view, &source.id, "curve");
                if teal_pill(ui, on, if on { "● Previewing" } else { "Preview" }, false).clicked() {
                    todo.push(preview_toggle(view, &source.id, "curve"));
                }
            }
            if let Some(bleed) = det.bleed
                && teal_pill(ui, !bleed.muted, &format!("Bleed guard: {}", if bleed.muted { "Off" } else { "Auto" }), false).clicked()
            {
                todo.push(Do::Act(A::SetMuted { node_id: bleed.id.clone(), muted: !bleed.muted }, ""));
            }
        });
    });
}

fn raw_blocks(ui: &mut egui::Ui, view: &NodeGraphView, state: &mut GraphWindow, todo: &mut Vec<Do>) {
    ui.horizontal(|ui| {
        if ui.button("+ Add Block ▾").clicked() {
            state.add_open = !state.add_open;
        }
        if ui.button("Auto-arrange").clicked() {
            todo.push(Do::Arrange);
        }
        if ui.button("Fit").clicked() {
            todo.push(Do::Fit);
        }
        if ui.add_enabled(view.can_undo, egui::Button::new("Undo")).clicked() {
            todo.push(Do::Act(A::Undo, ""));
        }
        if ui.add_enabled(view.can_redo, egui::Button::new("Redo")).clicked() {
            todo.push(Do::Act(A::Redo, ""));
        }
        if ui.button("Copy JSON").clicked() {
            todo.push(Do::CopyJson);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for slot in view.slots.iter().rev() {
                lane_combo(ui, view, &slot.slot, slot.bound_lane_key.as_deref(), &format!("{} → Unbound", slot.slot), todo);
            }
            if !view.slots.is_empty() {
                ui.label("Slots:");
            }
        });
    });
    egui::Panel::right("ng-inspector").exact_size(290.0).show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| inspector(ui, view, state, todo));
    });
    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| canvas(ui, view, state, todo));
}

/// The patchbay: blocks, their sockets and the wires between them. Drag a block to move it, from
/// an output to an input to wire them, the background to pan; the wheel zooms; a click on a wire
/// disconnects it.
fn canvas(ui: &mut egui::Ui, view: &NodeGraphView, state: &mut GraphWindow, todo: &mut Vec<Do>) {
    let p = &crate::theme::palette();
    let rect = ui.available_rect_before_wrap();
    let response = ui.interact(rect, ui.scope_id().with("ng-canvas"), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.canvas);
    // The view box fits the rect, centred, as an SVG viewBox does.
    let (vx, vy, vw, vh) = state.vb;
    let scale = (f64::from(rect.width()) / vw).min(f64::from(rect.height()) / vh);
    let centre = (vx + vw / 2.0, vy + vh / 2.0);
    let to_screen = |x: f64, y: f64| Pos2::new(rect.center().x + ((x - centre.0) * scale) as f32, rect.center().y + ((y - centre.1) * scale) as f32);
    let to_graph = |pos: Pos2| (centre.0 + f64::from(pos.x - rect.center().x) / scale, centre.1 + f64::from(pos.y - rect.center().y) / scale);
    // Where a dragged block is drawn (last frame's drag; the closures must not hold `state`).
    let dragged = match &state.drag {
        Some(Drag::Node { id, at, .. }) => Some((id.clone(), *at)),
        _ => None,
    };
    let at = |node: &NodeView| dragged.as_ref().filter(|d| d.0 == node.id).map_or((node.x, node.y), |d| d.1);
    let node_of = |id: &str| view.nodes.iter().find(|n| n.id == id);
    let hit_r = (6.0 * scale).max(7.0) as f32;
    let socket_at = |pos: Pos2, output: bool| -> Option<(&NodeView, String)> {
        view.nodes.iter().rev().find_map(|n| {
            let sockets = if output { &n.outputs } else { &n.inputs };
            sockets.iter().find(|s| to_screen_pair(&to_screen, socket_pos(n, &s.id, output, at(n))).distance(pos) <= hit_r).map(|s| (n, s.id.clone()))
        })
    };
    let node_under = |pos: Pos2| -> Option<&NodeView> {
        let (gx, gy) = to_graph(pos);
        view.nodes.iter().rev().find(|n| {
            let (x, y) = at(n);
            gx >= x && gx <= x + NODE_WIDTH && gy >= y && gy <= y + node_height(n)
        })
    };
    let wire_points = |from: (f64, f64), to: (f64, f64)| link_path(from, to).map(|(x, y)| to_screen(x, y));
    let link_ends = |l: &dawsu_application::node_graph::LinkView| -> Option<((f64, f64), (f64, f64))> {
        let (from, to) = (node_of(&l.from_node)?, node_of(&l.to_node)?);
        Some((socket_pos(from, &l.from_socket, true, at(from)), socket_pos(to, &l.to_socket, false, at(to))))
    };

    // Press, drag and release.
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        state.drag = Some(if let Some((node, socket)) = socket_at(origin, true) {
            let from = socket_pos(node, &socket, true, at(node));
            Drag::Wire { node: node.id.clone(), socket, from, to: to_graph(origin) }
        } else if let Some(node) = node_under(origin) {
            todo.push(Do::Act(A::SelectNodes { ids: vec![node.id.clone()] }, ""));
            Drag::Node { id: node.id.clone(), start: to_graph(origin), orig: (node.x, node.y), at: (node.x, node.y), moved: false }
        } else {
            Drag::Pan { origin: state.vb, start: origin, moved: false }
        });
    }
    if let Some(pos) = response.interact_pointer_pos().filter(|_| response.dragged()) {
        match &mut state.drag {
            Some(Drag::Pan { origin, start, moved }) => {
                let (dx, dy) = (f64::from(pos.x - start.x) / scale, f64::from(pos.y - start.y) / scale);
                *moved |= dx.hypot(dy) * scale > 2.0;
                state.vb = (origin.0 - dx, origin.1 - dy, origin.2, origin.3);
            }
            Some(Drag::Node { start, orig, at, moved, .. }) => {
                let (gx, gy) = to_graph(pos);
                let (nx, ny) = (orig.0 + gx - start.0, orig.1 + gy - start.1);
                *moved |= (nx - orig.0).hypot(ny - orig.1) > 1.5;
                *at = ((nx + 0.5).floor(), (ny + 0.5).floor());
            }
            Some(Drag::Wire { to, .. }) => *to = to_graph(pos),
            None => {}
        }
    }
    if response.drag_stopped() {
        let end = response.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.hover_pos()));
        match state.drag.take() {
            Some(Drag::Pan { moved: false, .. }) => todo.push(Do::Act(A::SelectNodes { ids: Vec::new() }, "")),
            Some(Drag::Node { id, at, moved: true, .. }) => todo.push(Do::Act(A::MoveNodes { positions: vec![NodePositionInput { id, x: at.0, y: at.1 }] }, "")),
            Some(Drag::Wire { node, socket, .. }) => {
                if let Some((to, to_socket)) = end.and_then(|e| socket_at(e, false))
                    && to.id != node
                {
                    todo.push(Do::Act(A::Connect { from_node: node, from_socket: socket, to_node: to.id.clone(), to_socket }, ""));
                }
            }
            _ => {}
        }
    }
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let near_wire = view.links.iter().find(|l| {
            link_ends(l).is_some_and(|(a, b)| {
                let curve = egui::epaint::CubicBezierShape::from_points_stroke(wire_points(a, b), false, Color32::TRANSPARENT, Stroke::NONE);
                curve.flatten(Some(0.5)).windows(2).any(|s| segment_distance(pos, s[0], s[1]) <= 5.0)
            })
        });
        if let Some(node) = node_under(pos) {
            todo.push(Do::Act(A::SelectNodes { ids: vec![node.id.clone()] }, ""));
        } else if let Some(l) = near_wire {
            todo.push(Do::Act(A::Disconnect { from_node: l.from_node.clone(), from_socket: l.from_socket.clone(), to_node: l.to_node.clone(), to_socket: l.to_socket.clone() }, ""));
        } else {
            todo.push(Do::Act(A::SelectNodes { ids: Vec::new() }, ""));
        }
    }
    // The wheel zooms about the pointer.
    if let Some(pos) = response.hover_pos() {
        let wheel: f32 = ui.input(|i| i.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum());
        if wheel != 0.0 {
            let factor = if wheel > 0.0 { 0.88 } else { 1.14 };
            let (gx, gy) = to_graph(pos);
            let (w, h) = ((vw * factor).clamp(360.0, 8000.0), (vh * factor).clamp(200.0, 4500.0));
            // Keep the point under the pointer where it is.
            let (rx, ry) = (f64::from(pos.x - rect.center().x) / scale, f64::from(pos.y - rect.center().y) / scale);
            let new_scale = (f64::from(rect.width()) / w).min(f64::from(rect.height()) / h);
            let (cx, cy) = (gx - rx * scale / new_scale, gy - ry * scale / new_scale);
            state.vb = (cx - w / 2.0, cy - h / 2.0, w, h);
        }
    }

    // Wires, then the one being drawn, then the blocks.
    for l in &view.links {
        if let Some((a, b)) = link_ends(l) {
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(wire_points(a, b), false, Color32::TRANSPARENT, Stroke::new(2.0, hex(socket_colour(&l.socket_type)))));
        }
    }
    if let Some(Drag::Wire { from, to, .. }) = &state.drag {
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(wire_points(*from, *to), false, Color32::TRANSPARENT, Stroke::new(2.0, p.text.gamma_multiply(0.6))));
    }
    let s = scale as f32;
    let font = |size: f32| FontId::proportional((size * s).max(6.0));
    for node in &view.nodes {
        let (x, y) = at(node);
        let meta = node_meta(&node.type_id);
        let selected = view.selected_nodes.contains(&node.id);
        let fade = if node.muted { 0.45 } else { 1.0 };
        let card = Rect::from_min_max(to_screen(x, y), to_screen(x + NODE_WIDTH, y + node_height(node)));
        painter.rect(card, 8.0 * s, p.panel.gamma_multiply(fade), if selected { Stroke::new(2.0, p.accent) } else { Stroke::new(1.0, p.border) }, egui::StrokeKind::Inside);
        let head = Rect::from_min_max(card.min, to_screen(x + NODE_WIDTH, y + NODE_HEADER_H));
        painter.rect_filled(head, 6.0 * s, stage_tint(meta.stage).gamma_multiply(fade));
        painter.text(to_screen(x + 10.0, y + 13.0), Align2::LEFT_CENTER, &meta.title, font(12.0), p.text.gamma_multiply(fade));
        let badge = node_badge_text(node);
        if !badge.is_empty() {
            let b = Rect::from_min_max(to_screen(x + NODE_WIDTH - 48.0, y + 6.0), to_screen(x + NODE_WIDTH - 6.0, y + 20.0));
            painter.rect_filled(b, 7.0 * s, p.control);
            painter.text(b.center(), Align2::CENTER_CENTER, badge, font(9.0), p.secondary);
        }
        if let Some(NodeSummaryView::Curve { sparkline, .. }) = node.summary.as_ref().filter(|_| has_curve(node)) {
            let values: Vec<f64> = sparkline.iter().map(|v| f64::from(*v)).collect();
            let line: Vec<Pos2> = sparkline_points(&values, NODE_WIDTH - 20.0, 20.0, 2.0).into_iter().map(|(px, py)| to_screen(x + 10.0 + px, y + 34.0 + py)).collect();
            painter.add(egui::Shape::line(line, Stroke::new(1.5, hex("#f1ad67"))));
        } else {
            painter.text(to_screen(x + 10.0, y + 36.0), Align2::LEFT_CENTER, node_subtitle(node, &view.slots), font(10.0), p.secondary.gamma_multiply(fade));
        }
        for (sockets, output) in [(&node.inputs, false), (&node.outputs, true)] {
            for socket in sockets {
                let (sx, sy) = socket_pos(node, &socket.id, output, (x, y));
                painter.circle_filled(to_screen(sx, sy), (5.0 * s).max(3.0), hex(socket_colour(&socket.socket_type)));
                let (label_x, align) = if output { (sx - 10.0, Align2::RIGHT_CENTER) } else { (sx + 10.0, Align2::LEFT_CENTER) };
                painter.text(to_screen(label_x, sy), align, &socket.id, font(10.0), p.secondary.gamma_multiply(fade));
            }
        }
    }
    // The block list, over the patchbay's top left.
    if state.add_open {
        let place = (((vx + vw * 0.4) + 0.5).floor(), ((vy + vh * 0.4) + 0.5).floor());
        egui::Area::new(ui.scope_id().with("ng-add")).fixed_pos(rect.min + Vec2::splat(8.0)).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(300.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Add a Processing Block").strong());
                    if ui.button("Close").clicked() {
                        state.add_open = false;
                    }
                });
                egui::ScrollArea::vertical().max_height(rect.height() - 60.0).show(ui, |ui| {
                    for item in &view.catalog {
                        let meta = node_meta(&item.type_id);
                        let text = format!("{} ({})\n{}", meta.title, meta.stage, meta.description);
                        if ui.add(egui::Button::new(text).wrap()).clicked() {
                            state.add_open = false;
                            todo.push(Do::Act(A::AddNode { type_id: item.type_id.clone(), x: place.0, y: place.1 }, ""));
                        }
                    }
                });
            });
        });
    }
}

fn has_curve(node: &NodeView) -> bool {
    matches!(&node.summary, Some(NodeSummaryView::Curve { sparkline, .. }) if !sparkline.is_empty())
}

fn to_screen_pair(to_screen: &impl Fn(f64, f64) -> Pos2, p: (f64, f64)) -> Pos2 {
    to_screen(p.0, p.1)
}

fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

/// The selected block's settings (`GraphInspector.svelte`).
fn inspector(ui: &mut egui::Ui, view: &NodeGraphView, state: &mut GraphWindow, todo: &mut Vec<Do>) {
    let p = &crate::theme::palette();
    for issue in &view.validation_issues {
        ui.label(RichText::new(issue).color(p.warning));
    }
    let Some(node) = view.selected_nodes.first().and_then(|id| view.nodes.iter().find(|n| n.id == *id)) else {
        ui.label(RichText::new("Click any block on the canvas to edit its controls, or drag between circles to connect blocks. Press Del to delete or Ctrl+Z to undo.").color(p.secondary));
        return;
    };
    let meta = node_meta(&node.type_id);
    ui.label(RichText::new(&meta.title).strong());
    ui.label(RichText::new(format!("{} · {}", node.id, node.type_id)).small().color(p.secondary));
    ui.label(RichText::new(meta.description).small().color(p.secondary));
    ui.horizontal(|ui| {
        if ui.add(egui::Button::selectable(node.muted, if node.muted { "Turn On" } else { "Bypass (Mute)" })).clicked() {
            todo.push(Do::Act(A::SetMuted { node_id: node.id.clone(), muted: !node.muted }, ""));
        }
        if ui.button("Duplicate").clicked() {
            todo.push(Do::Act(A::DuplicateSelected { offset_x: 30.0, offset_y: 30.0 }, ""));
        }
        if ui.button(RichText::new("Delete").color(p.error)).clicked() {
            todo.push(Do::Act(A::RemoveNodes { ids: vec![node.id.clone()] }, ""));
        }
    });
    for out in &node.outputs {
        let on = viewer_is(view, &node.id, &out.id);
        let label = if on { format!("● Previewing {} on Timeline", out.id) } else { format!("Preview {} on Timeline", out.id) };
        if ui.add(egui::Button::selectable(on, label)).clicked() {
            todo.push(preview_toggle(view, &node.id, &out.id));
        }
    }
    if node.type_id == "input.file" && ui.button("Browse Audio File…").clicked() {
        todo.push(Do::Browse(node.id.clone()));
    }
    ui.separator();
    let (basic, advanced): (Vec<&ParamSpecView>, Vec<&ParamSpecView>) = node.param_specs.iter().partition(|s| !param_meta(&node.type_id, &s.id).2);
    for spec in basic {
        param_row(ui, node, spec, state, todo, true);
    }
    if !advanced.is_empty() {
        egui::CollapsingHeader::new(format!("Advanced DSP Settings ({})", advanced.len())).id_salt(("ng-adv", &node.id)).show(ui, |ui| {
            for spec in advanced {
                param_row(ui, node, spec, state, todo, false);
            }
        });
    }
}

/// One parameter's control. Basic rows have the sensitivity slider and the checkbox; Advanced
/// rows show those as fields, as the Tauri inspector does.
fn param_row(ui: &mut egui::Ui, node: &NodeView, spec: &ParamSpecView, state: &mut GraphWindow, todo: &mut Vec<Do>, basic: bool) {
    let (label, control, _) = param_meta(&node.type_id, &spec.id);
    let current = node.params.get(&spec.id).filter(|v| !v.is_null()).unwrap_or(&spec.default);
    if basic && control == "sensitivity" {
        let pct = threshold_to_sensitivity(current.as_f64().unwrap_or(f64::NAN)) as f64;
        let mut value = state.held.as_ref().filter(|h| h.0 == node.id && h.1 == spec.id).map_or(pct, |h| h.2);
        ui.label(format!("{label}: {}%", value as i64));
        let slider = ui.add(egui::Slider::new(&mut value, 0.0..=100.0).step_by(1.0).show_value(false));
        if slider.changed() {
            state.held = Some((node.id.clone(), spec.id.clone(), value));
        }
        if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
            state.held = None;
            todo.push(set(&node.id, &spec.id, js_value(sensitivity_to_threshold(value))));
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.label(&label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if basic && spec.socket_type == "bool" {
                let mut on = current.as_bool().unwrap_or(false);
                if ui.checkbox(&mut on, "").changed() {
                    todo.push(set(&node.id, &spec.id, on.into()));
                }
            } else if spec.socket_type == "enum" && !spec.enum_values.is_empty() {
                let shown = current.as_str().map_or_else(|| current.to_string(), str::to_string);
                egui::ComboBox::from_id_salt(("ng-enum", &node.id, &spec.id)).selected_text(&shown).show_ui(ui, |ui| {
                    for choice in &spec.enum_values {
                        if ui.selectable_label(*choice == shown, choice).clicked() {
                            todo.push(set(&node.id, &spec.id, choice.clone().into()));
                        }
                    }
                });
            } else {
                let key = format!("{}/{}", node.id, spec.id);
                let formatted = format_param_value(&spec.socket_type, &spec.default, node.params.get(&spec.id));
                let mut text = state.edits.get(&key).cloned().unwrap_or_else(|| formatted.clone());
                let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(120.0));
                if field.has_focus() {
                    state.edits.insert(key.clone(), text.clone());
                }
                if field.lost_focus() {
                    state.edits.remove(&key);
                    if text != formatted {
                        match parse_param_input(&spec.socket_type, &spec.default, &text, false) {
                            Ok(value) => todo.push(set(&node.id, &spec.id, value)),
                            Err(error) => state.error = error.into(),
                        }
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sensitivity_line_and_a_press_on_it_agree() {
        // A press where the line is drawn sets the line's own sensitivity, top to bottom.
        for pct in [0, 25, 50, 75, 100] {
            let threshold = sensitivity_to_threshold(f64::from(pct));
            let (got, again) = sensitivity_at(curve_y(threshold) / 82.0);
            assert_eq!((got, again), (i64::from(pct), threshold));
        }
        // Above the box the JS reads -7 % (its press clamps to y 10, the line's top is y 14); the
        // threshold still clamps to the strictest.
        assert_eq!(sensitivity_at(0.0), (-7, 2.5));
        assert_eq!(sensitivity_at(1.0), (100, 0.5), "below it the loosest");
    }
}
