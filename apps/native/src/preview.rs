//! The map preview (MAP.md W5-1, Tauri `lib/preview.js`, `MapPreview.svelte`, `PreviewCanvas.svelte`):
//! the open difficulty's objects on an osu! playfield at the playhead, in plain shapes: circles with
//! their combo numbers and approach circles, sliders snaking in with their ball, ticks and reverse
//! arrows, spinners, and follow points. The objects come from the backend's `map_preview_data`
//! (stacked places, paths and timings as osu!lazer works them out). `catch` draws an osu!catch
//! difficulty.
//!
//! Tauri's `clock` (which runs the time on between the editor's updates) is not ported: native
//! reads the playback position every frame.

mod catch;
pub mod slider_render;

use dawsu_application::presentation::{MapPreviewData, MapPreviewResult};
use eframe::egui::{self, Color32, Pos2, Stroke};

/// osu!'s playfield and the 640 × 480 screen it is centred in.
pub const PLAYFIELD: (f64, f64) = (512.0, 384.0);
const SCREEN: (f64, f64) = (640.0, 480.0);
/// `AFTER_HIT` and `SPINNER_FADE`: how long passed objects and spinners take to fade.
pub const AFTER_HIT: f64 = 700.0;
pub const SPINNER_FADE: f64 = 240.0;
const APPROACH_START: f64 = 4.0;
const APPROACH_ALPHA: f64 = 0.9;

pub fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// One object as the preview reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object {
    pub kind: String,
    pub time: f64,
    pub end: f64,
    pub x: f64,
    pub y: f64,
    pub combo: u32,
    pub colour: usize,
    /// The flat path as x, y pairs, and each vertex's distance along it.
    pub path: Vec<f64>,
    pub lengths: Vec<f64>,
    pub spans: usize,
    pub ticks: Vec<f64>,
    /// osu!catch: whether the map plays a hitsound when this lands.
    pub sounds: bool,
}

/// The difficulty's objects with its approach time, fade-in, circle radius and combo colours.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub catch: bool,
    pub preempt: f64,
    pub fade_in: f64,
    pub radius: f64,
    pub colours: Vec<String>,
    pub objects: Vec<Object>,
    /// The running latest fade end, so a long slider that started early is never skipped.
    max_ends: Vec<f64>,
}

impl Model {
    pub fn new(preempt: f64, fade_in: f64, radius: f64, colours: Vec<String>, objects: Vec<Object>) -> Model {
        let mut max = f64::NEG_INFINITY;
        let max_ends = objects
            .iter()
            .map(|o| {
                max = max.max(fade_end(o));
                max
            })
            .collect();
        Model { catch: false, preempt, fade_in, radius, colours, objects, max_ends }
    }
}

impl From<&MapPreviewData> for Model {
    fn from(data: &MapPreviewData) -> Model {
        let objects = data
            .objects
            .iter()
            .map(|o| Object {
                kind: o.kind.to_string(),
                time: o.time,
                end: o.end,
                x: o.x,
                y: o.y,
                combo: o.combo,
                colour: o.colour,
                path: o.path.clone().unwrap_or_default(),
                lengths: o.lengths.clone().unwrap_or_default(),
                spans: o.spans.unwrap_or(1),
                ticks: o.ticks.clone().unwrap_or_default(),
                sounds: o.sounds,
            })
            .collect();
        Model { catch: data.catch, ..Model::new(data.preempt, data.fade_in, f64::from(data.radius), data.colours.clone(), objects) }
    }
}

/// `fit`: the playfield's scale and top left inside a box.
pub fn fit(width: f64, height: f64) -> (f64, f64, f64) {
    let scale = (width / SCREEN.0).min(height / SCREEN.1).max(0.0);
    (scale, (width - PLAYFIELD.0 * scale) / 2.0, (height - PLAYFIELD.1 * scale) / 2.0)
}

fn fade_end(o: &Object) -> f64 {
    o.end + if o.kind == "spinner" { SPINNER_FADE } else { AFTER_HIT }
}

/// The first index in `lo..hi` where `pred` holds, else `hi`.
fn bsearch(mut lo: usize, mut hi: usize, pred: impl Fn(usize) -> bool) -> usize {
    while lo < hi {
        let mid = (lo + hi) / 2;
        if pred(mid) { hi = mid } else { lo = mid + 1 }
    }
    lo
}

/// `visible`: the objects on screen at `time`, latest first so the next one is drawn on top.
pub fn visible(model: &Model, time: f64) -> Vec<usize> {
    let start = bsearch(0, model.objects.len(), |i| model.max_ends[i] >= time);
    let mut shown = Vec::new();
    for (i, o) in model.objects.iter().enumerate().skip(start) {
        let appear = o.time - model.preempt;
        if appear > time {
            break;
        }
        if time >= appear && time <= fade_end(o) {
            shown.push(i);
        }
    }
    shown.reverse();
    shown
}

/// `followPointRange`: the pairs (i, i + 1) whose follow points can show at `time`.
pub fn follow_point_range(objects: &[Object], time: f64, preempt: f64) -> (usize, usize) {
    let n = objects.len();
    if n < 2 {
        return (0, 0);
    }
    let start = bsearch(1, n, |i| objects[i].time >= time - 150.0) - 1;
    let end = bsearch(start, n - 1, |i| objects[i].time > time + preempt);
    (start, end)
}

#[cfg_attr(not(test), expect(dead_code, reason = "Tauri's canvas draws with the piece and body opacities and arrowsShown; kept with its recorded cases"))]
/// `opacity`: fading in from (time − preempt), held to the end, then fading out.
pub fn opacity(model: &Model, o: &Object, time: f64) -> f64 {
    let appear = o.time - model.preempt;
    if time < o.end {
        return clamp01((time - appear) / model.fade_in.max(1.0));
    }
    clamp01(1.0 - (time - o.end) / if o.kind == "spinner" { SPINNER_FADE } else { AFTER_HIT })
}

/// `approach`: the approach circle's scale and opacity, until the object's time.
pub fn approach(model: &Model, o: &Object, time: f64) -> Option<(f64, f64)> {
    let appear = o.time - model.preempt;
    if o.kind == "spinner" || time >= o.time || time < appear {
        return None;
    }
    let progress = clamp01((time - appear) / model.preempt);
    let fade_time = (2.0 * model.fade_in).min(model.preempt);
    Some((APPROACH_START + (1.0 - APPROACH_START) * progress, APPROACH_ALPHA * clamp01((time - appear) / fade_time.max(1.0))))
}

/// `snake`: how much of a slider's path is drawn (it snakes in over a third of the preempt).
pub fn snake(model: &Model, o: &Object, time: f64) -> f64 {
    clamp01((time - (o.time - model.preempt)) / (model.preempt / 3.0))
}

pub fn path_length(o: &Object) -> f64 {
    o.lengths.last().copied().unwrap_or(0.0)
}

/// `pointAt`: the point `distance` along the path.
pub fn point_at(o: &Object, distance: f64) -> (f64, f64) {
    let (path, lengths) = (&o.path, &o.lengths);
    let count = path.len() / 2;
    if count == 0 {
        return (o.x, o.y);
    }
    let mut index = bsearch(0, lengths.len(), |i| lengths[i] >= distance);
    if index >= lengths.len() {
        index = count;
    }
    if index == 0 {
        return (path[0], path[1]);
    }
    if index >= count {
        return (path[2 * count - 2], path[2 * count - 1]);
    }
    let (d0, d1) = (lengths[index - 1], lengths[index]);
    let (x0, y0, x1, y1) = (path[2 * index - 2], path[2 * index - 1], path[2 * index], path[2 * index + 1]);
    if (d1 - d0).abs() < 1e-3 {
        return (x0, y0);
    }
    let w = (distance - d0) / (d1 - d0);
    (x0 + (x1 - x0) * w, y0 + (y1 - y0) * w)
}

/// `pathTo`: the path from its start to `distance`.
pub fn path_to(o: &Object, distance: f64) -> Vec<(f64, f64)> {
    let limit = o.path.len().div_ceil(2).min(o.lengths.len());
    // JS `!(length <= distance)`, which a NaN length also passes.
    let end = bsearch(0, limit, |i| !matches!(o.lengths[i].partial_cmp(&distance), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)));
    let mut points: Vec<(f64, f64)> = (0..end).map(|i| (o.path[2 * i], o.path[2 * i + 1])).collect();
    points.push(point_at(o, distance));
    points
}

/// `sliderProgress`: the span at `time` and how far along the path the ball is, there and back.
pub fn slider_progress(o: &Object, time: f64) -> (usize, f64) {
    let spans = o.spans.max(1) as f64;
    let whole = clamp01((time - o.time) / (o.end - o.time).max(1e-9));
    let span = (spans - 1.0).min((whole * spans).floor());
    let mut along = (whole * spans) % 1.0;
    if whole >= 1.0 {
        along = 1.0;
    }
    if (if whole >= 1.0 { spans - 1.0 } else { span }) as u64 % 2 == 1 {
        along = 1.0 - along;
    }
    (span as usize, along)
}

/// `ball`: the slider ball while the slider runs.
pub fn ball(o: &Object, time: f64) -> Option<(f64, f64)> {
    (o.kind == "slider" && time >= o.time && time <= o.end).then(|| point_at(o, slider_progress(o, time).1 * path_length(o)))
}

#[cfg_attr(not(test), expect(dead_code, reason = "Tauri's canvas draws with the piece and body opacities and arrowsShown; kept with its recorded cases"))]
/// `reverseArrow`: the arrow on the end the ball heads to while that end still turns it back.
pub fn reverse_arrow(o: &Object, time: f64) -> Option<(f64, f64, f64)> {
    if o.kind != "slider" || o.spans < 2 || time > o.end {
        return None;
    }
    let span = if time < o.time { 0 } else { slider_progress(o, time).0 };
    if span >= o.spans - 1 {
        return None;
    }
    let length = path_length(o);
    let to_end = span % 2 == 0;
    let at = point_at(o, if to_end { length } else { 0.0 });
    let before = point_at(o, if to_end { (length - 4.0).max(0.0) } else { length.min(4.0) });
    Some((at.0, at.1, (before.1 - at.1).atan2(before.0 - at.0)))
}

/// `comboColour`.
pub fn combo_colour<'a>(model: &'a Model, o: &Object) -> &'a str {
    model.colours.get(o.colour).map_or("#a0a0a0", String::as_str)
}

fn ball_at(o: &Object, time: f64) -> (f64, f64) {
    point_at(o, slider_progress(o, time.max(o.time).min(o.end)).1 * path_length(o))
}

fn span_duration(o: &Object) -> f64 {
    (o.end - o.time) / o.spans.max(1) as f64
}

/// `pieceOpacity`: a circle piece's fade-in, then 1 → 0 over `AFTER_HIT` after `hit_time`.
pub fn piece_opacity(model: &Model, o: &Object, time: f64, hit_time: f64) -> f64 {
    if time <= hit_time {
        return clamp01((time - (o.time - model.preempt)) / model.fade_in.max(1.0));
    }
    clamp01(1.0 - (time - hit_time) / AFTER_HIT)
}

/// `bodyOpacity`: a slider body's or spinner's fade-in, then 1 → 0 over `SPINNER_FADE`.
pub fn body_opacity(model: &Model, o: &Object, time: f64) -> f64 {
    if time > o.end {
        return clamp01(1.0 - (time - o.end) / SPINNER_FADE);
    }
    clamp01((time - (o.time - model.preempt)) / model.fade_in.max(1.0))
}

/// `ticksShown`: the ticks still to come, each from partway through its span (x, y, since).
pub fn ticks_shown(model: &Model, o: &Object, time: f64) -> Vec<(f64, f64, f64)> {
    let duration = span_duration(o);
    if duration.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return Vec::new();
    }
    o.ticks
        .iter()
        .filter(|&&at| at > time)
        .filter_map(|&at| {
            let span = ((o.spans.max(1) - 1) as f64).min(((at - o.time) / duration).floor().max(0.0));
            let span_start = o.time + span * duration;
            let appears = at - ((at - span_start) / 2.0 + if span > 0.0 { 200.0 } else { model.preempt * 0.66 });
            (time >= appears).then(|| {
                let (x, y) = ball_at(o, at);
                (x, y, time - appears)
            })
        })
        .collect()
}

/// `arrowsShown`: the reverse arrows still to come, one per turn (x, y, angle, since, fade).
pub fn arrows_shown(model: &Model, o: &Object, time: f64) -> Vec<(f64, f64, f64, f64, f64)> {
    if o.spans < 2 || o.path.len() < 4 {
        return Vec::new();
    }
    let duration = span_duration(o);
    let length = path_length(o);
    (1..o.spans)
        .rev()
        .filter_map(|node| {
            let node_time = o.time + node as f64 * duration;
            let appears = if node == 1 { o.time - model.preempt + model.preempt / 3.0 } else { node_time - duration * 2.0 };
            if time < appears || time >= node_time {
                return None;
            }
            let at_end = node % 2 == 1;
            let at = point_at(o, if at_end { length } else { 0.0 });
            let towards = point_at(o, if at_end { (length - 4.0).max(0.0) } else { length.min(4.0) });
            let fade = if node == 1 { 150.0 } else { duration.min(150.0) };
            Some((at.0, at.1, (towards.1 - at.1).atan2(towards.0 - at.0), time - appears, fade))
        })
        .collect()
}

/// What the preview shows for one answer: the model, `None` for a map that is neither osu! nor
/// osu!catch, or why it could not be read.
type Shown = Result<Option<Model>, String>;

fn shown(answer: Result<MapPreviewResult, String>) -> Shown {
    answer.map(|answer| match answer {
        MapPreviewResult::Supported(data) => Some(Model::from(&data)),
        MapPreviewResult::Unsupported { .. } => None,
    })
}

type PreviewModelKey = (std::path::PathBuf, Option<std::path::PathBuf>, u64);

/// What the preview holds: the model for the open difficulty, asked for again when the
/// difficulty, its guide diff, or its generation (load, Save, revert) changes.
#[derive(Default)]
pub struct Preview {
    model: Option<(PreviewModelKey, Shown)>,
    pending_guide: Option<(PreviewModelKey, std::sync::mpsc::Receiver<Shown>)>,
    pub skin: crate::skin::Skin,
    sliders: slider_render::SliderRenderCache,
}

fn colour(hex: &str, alpha: f64) -> Color32 {
    let c = Color32::from_hex(hex).unwrap_or(Color32::from_gray(0xa0));
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

fn white(alpha: f64) -> Color32 {
    Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Draws the preview into a 4:3 box the width of `ui`, at the playhead.
/// `max_width` caps the playfield (Tauri's Inspector frame is at most 176 px wide; its own window
/// is not capped). The skin row follows it; returns the newly selected skin ID when changed.
pub fn show(ui: &mut egui::Ui, app: &dawsu_application::Application, preview: &mut Preview, max_width: f32) -> Option<String> {
    let Some(doc) = app.document() else {
        ui.label(egui::RichText::new("Open a difficulty to see its objects").weak());
        return None;
    };
    let path = doc.path.clone();
    let use_guide = doc.hs_mode || doc.file.hit_objects_shared().is_empty();
    let guide_path = use_guide.then(|| app.guide_active_path().map(|(_, p)| p.to_path_buf())).flatten();
    let gen_id = app.document_generation();
    let key = (path, guide_path.clone(), gen_id);
    if let Some((pending_key, rx)) = &preview.pending_guide {
        if *pending_key != key {
            preview.pending_guide = None;
        } else if let Ok(loaded) = rx.try_recv() {
            preview.model = Some((key.clone(), loaded));
            preview.pending_guide = None;
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
    if preview.model.as_ref().is_none_or(|(k, _)| *k != key) {
        if let Some(gp) = guide_path {
            if preview.pending_guide.as_ref().is_none_or(|(pk, _)| *pk != key) {
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let res = shown(dawsu_application::presentation::load_guide_preview_from_disk(&gp, gen_id));
                    let _ = tx.send(res);
                    ctx.request_repaint();
                });
                preview.pending_guide = Some((key.clone(), rx));
            }
            ui.label(egui::RichText::new("Loading guide preview…").small().weak());
            return None;
        } else {
            let shown = shown(dawsu_application::presentation::map_preview_data(app, &key.0));
            preview.model = Some((key, shown));
        }
    }
    let (model_key, model) = match &preview.model {
        Some((k, Ok(Some(model)))) => (k, model),
        Some((_, Ok(None))) | None => {
            ui.label(egui::RichText::new("The preview shows osu! and osu!catch maps only").weak());
            return None;
        }
        Some((_, Err(error))) => {
            ui.label(egui::RichText::new(format!("No preview: {error}")).weak());
            return None;
        }
    };
    if model.objects.is_empty() {
        ui.label(egui::RichText::new("No gameplay objects in this diff (pick a Guide diff to preview).").small().weak());
        return None;
    }
    let full = ui.available_width();
    let width = full.min(max_width);
    let (row, _) = ui.allocate_exact_size(egui::vec2(full, width * 0.75), egui::Sense::hover());
    let rect = egui::Rect::from_center_size(row.center(), egui::vec2(width, width * 0.75));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, crate::theme::RADIUS_SMALL, Color32::from_gray(0x10));
    let (scale, left, top) = fit(f64::from(rect.width()), f64::from(rect.height()));
    let at_local = |(x, y): (f64, f64)| Pos2::new((left + x * scale) as f32, (top + y * scale) as f32);
    let at = |(x, y): (f64, f64)| rect.min + at_local((x, y)).to_vec2();
    painter.rect_stroke(egui::Rect::from_min_max(at((0.0, 0.0)), at(PLAYFIELD)), 0.0, Stroke::new(1.0, Color32::from_gray(0x30)), egui::StrokeKind::Inside);
    let time = app.visual_position_ms();
    if model.catch {
        catch::paint(&painter, model, time, scale, at);
        ui.add_space(8.0);
        return preview.skin.picker(ui, app);
    }
    let r = (model.radius * scale) as f32;
    let skin_slider_border = preview.skin.slider_border(ui.ctx());
    let skin_slider_track = preview.skin.slider_track(ui.ctx());

    // Follow points between consecutive objects of a combo, from one's end to the next's start.
    let (start, end) = follow_point_range(&model.objects, time, model.preempt);
    for i in start..end {
        let (a, b) = (&model.objects[i], &model.objects[i + 1]);
        if b.combo == 1 || a.kind == "spinner" || b.kind == "spinner" {
            continue;
        }
        let from = if a.kind == "slider" { ball_at(a, a.end) } else { (a.x, a.y) };
        let (dx, dy) = (b.x - from.0, b.y - from.1);
        let distance = dx.hypot(dy);
        let mut d = 48.0;
        while d < distance - 32.0 {
            let t = d / distance;
            let fade_at = a.end + (b.time - a.end) * t;
            let alpha = clamp01((time - (fade_at - model.preempt)) / 400.0) * clamp01(1.0 - (time - fade_at) / 150.0);
            if alpha > 0.0 {
                painter.circle_filled(at((from.0 + dx * t, from.1 + dy * t)), (2.0 * scale) as f32, white(alpha * 0.8));
            }
            d += 32.0;
        }
    }

    for index in visible(model, time) {
        let o = &model.objects[index];
        // A skin's own combo colours come first (Tauri `skinComboColour`).
        let skin_colour = preview.skin.combo_colour(ui.ctx(), o.colour);
        let fill = skin_colour.as_deref().unwrap_or(combo_colour(model, o));
        match o.kind.as_str() {
            "spinner" => {
                let alpha = body_opacity(model, o, time);
                let grow = clamp01((time - (o.time - model.preempt / 2.0)) / (model.preempt / 2.0));
                let centre = at((256.0, 192.0));
                painter.circle_stroke(centre, (grow * 180.0 * scale) as f32, Stroke::new(3.0, white(alpha * 0.8)));
                painter.circle_filled(centre, 4.0, white(alpha));
            }
            kind => {
                if kind == "slider" {
                    let alpha = body_opacity(model, o, time);
                    if alpha > 0.0 {
                        let snaked = snake(model, o, time);
                        let total_len = path_length(o);
                        let drawn_local: Vec<Pos2> = path_to(o, snaked * total_len).into_iter().map(at_local).collect();
                        let combo_col = colour(fill, 1.0);
                        let style = slider_render::SliderStyle {
                            border: skin_slider_border.unwrap_or(Color32::WHITE),
                            track: skin_slider_track.unwrap_or_else(|| slider_render::default_track_colour(combo_col)),
                        };
                        let slider_key = (model_key.1.as_ref().unwrap_or(&model_key.0).clone(), model_key.2);
                        preview.sliders.paint(&painter, &slider_key, index, rect, scale, &drawn_local, r, snaked, (total_len * scale) as f32, style, alpha);
                        if snaked >= 0.999
                            && let Some(&tail_local) = drawn_local.last()
                        {
                            let tail = rect.min + tail_local.to_vec2();
                            preview.skin.slider_end(&painter, tail, r, combo_col, alpha as f32);
                        }
                        for (x, y, since) in ticks_shown(model, o, time) {
                            painter.circle_filled(at((x, y)), r * 0.2 * (0.5 + 0.5 * clamp01(since / 600.0)) as f32, white(alpha * clamp01(since / 150.0)));
                        }
                        for (x, y, angle, since, fade) in arrows_shown(model, o, time) {
                            let tip = at((x, y));
                            let a = clamp01(since / fade) * alpha;
                            if a > 0.0 && !preview.skin.reverse_arrow(&painter, tip, r, angle as f32, a as f32) {
                                let (dx, dy) = (angle.cos() as f32, angle.sin() as f32);
                                let points = vec![tip + egui::vec2(dx, dy) * r * 0.6, tip + egui::vec2(-dy, dx) * r * 0.4, tip + egui::vec2(dy, -dx) * r * 0.4];
                                painter.add(egui::Shape::convex_polygon(points, white(a), Stroke::NONE));
                            }
                        }
                    }
                }
                // The head (a circle, or the slider's start), hit at its time.
                let alpha = piece_opacity(model, o, time, o.time);
                if alpha > 0.0 {
                    let centre = at((o.x, o.y));
                    // The combo colour until its time, then white (`drawPiece`).
                    let tint = if time > o.time { "#ffffff" } else { fill };
                    if !preview.skin.piece(&painter, centre, r, colour(tint, 1.0), alpha as f32, o.combo) {
                        painter.circle(centre, r - 1.0, colour(tint, alpha * 0.85), Stroke::new(2.0, white(alpha)));
                        painter.text(centre, egui::Align2::CENTER_CENTER, o.combo.to_string(), egui::FontId::proportional(r * 0.9), white(alpha));
                    }
                }
                if let Some((scale_by, approach_alpha)) = approach(model, o, time) {
                    let ring = r * scale_by as f32;
                    if !preview.skin.approach(&painter, at((o.x, o.y)), ring, colour(fill, 1.0), approach_alpha as f32) {
                        painter.circle_stroke(at((o.x, o.y)), ring, Stroke::new(2.0, colour(fill, approach_alpha)));
                    }
                }
                if let Some(ball) = ball(o, time) {
                    painter.circle(at(ball), r * 0.8, white(0.15), Stroke::new(2.0, white(1.0)));
                }
            }
        }
    }
    ui.add_space(8.0);
    preview.skin.picker(ui, app)
    // No repaint request here: `repaint::repaint_policy` already paces playback (P2-05).
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// An error is said as one; only a map of another mode gets "osu! and osu!catch maps only".
    #[test]
    fn an_unreadable_map_says_why_not_standard_only() {
        assert!(matches!(shown(Err("The open difficulty changed.".into())), Err(e) if e == "The open difficulty changed."));
        let unsupported = MapPreviewResult::Unsupported { path: "a.osu".into(), key: 1, unsupported: true };
        assert!(matches!(shown(Ok(unsupported)), Ok(None)));
    }

    /// Draws the preview once and returns how many objects its model holds.
    fn objects_shown(app: &dawsu_application::Application, preview: &mut Preview) -> Option<usize> {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = show(ui, app, preview, 176.0);
        });
        out.textures_delta.clear();
        match &preview.model {
            Some((_, Ok(Some(model)))) => Some(model.objects.len()),
            _ => None,
        }
    }

    fn settle(app: &mut dawsu_application::Application) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while app.is_busy() && std::time::Instant::now() < deadline {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// The same difficulty read again from disk (File › Revert, here with a second circle in the
    /// file) is asked for again, not shown from the model of the first read.
    #[test]
    fn a_difficulty_read_again_is_previewed_again() {
        let scratch = dawsu_test_support::Scratch::new("native-preview-generation");
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        let body = |objects: &str| {
            format!(
                "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle: Song\nArtist: Artist\nCreator: Me\nVersion: Hard\n\n\
                 [Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n\
                 [TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{objects}"
            )
        };
        std::fs::write(&map, body("256,192,1000,1,0,0:0:0:0:\n")).unwrap();
        let mut app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        settle(&mut app);
        let generation = app.document_generation();
        let mut preview = Preview::default();
        assert_eq!(objects_shown(&app, &mut preview), Some(1), "first read");
        std::fs::write(&map, body("256,192,1000,1,0,0:0:0:0:\n100,100,2000,1,0,0:0:0:0:\n")).unwrap();
        app.revert_document();
        settle(&mut app);
        assert_ne!(app.document_generation(), generation, "read again: {:?}", app.error());
        assert_eq!(objects_shown(&app, &mut preview), Some(2), "the second read is shown, not the cached first model");
    }

    #[test]
    fn an_osu_catch_difficulty_has_a_preview_too() {
        let scratch = dawsu_test_support::Scratch::new("native-preview-catch");
        let map = scratch.path("Rain.osu");
        std::fs::write(&map, dawsu_test_support::save_pack_bytes("synthetic/catch-fruits-juice-bananas.osu")).unwrap();
        let mut app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
        app.request_open(map);
        settle(&mut app);
        let mut preview = Preview::default();
        assert!(objects_shown(&app, &mut preview).is_some_and(|objects| objects > 4), "{:?}", app.error());
        assert!(matches!(&preview.model, Some((_, Ok(Some(model)))) if model.catch));
    }

    fn close(a: f64, b: &Value) -> bool {
        (a - b.as_f64().unwrap()).abs() < 1e-6
    }

    fn model_of(v: &Value) -> Model {
        let f = |x: &Value, k: &str| x[k].as_f64().unwrap_or(0.0);
        let list = |x: &Value, k: &str| -> Vec<f64> { x[k].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect()).unwrap_or_default() };
        let objects = v["objects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| Object {
                kind: o["kind"].as_str().unwrap().into(),
                time: f(o, "time"),
                end: f(o, "end"),
                x: f(o, "x"),
                y: f(o, "y"),
                combo: o["combo"].as_u64().unwrap() as u32,
                colour: o["colour"].as_u64().unwrap() as usize,
                path: list(o, "path"),
                lengths: list(o, "lengths"),
                spans: o["spans"].as_u64().unwrap_or(1) as usize,
                ticks: list(o, "ticks"),
                sounds: true,
            })
            .collect();
        let colours = v["colours"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect();
        Model::new(f(v, "preempt"), f(v, "fadeIn"), f(v, "radius"), colours, objects)
    }

    #[test]
    fn the_preview_equals_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/map-preview.json")).unwrap();
        let model = model_of(&c["model"]);
        let point = |got: Option<(f64, f64)>, want: &Value| match got {
            Some((x, y)) => close(x, &want[0]) && close(y, &want[1]),
            None => want.is_null(),
        };
        for frame in c["frames"].as_array().unwrap() {
            let t = frame[0].as_f64().unwrap();
            let shown: Vec<u64> = frame[1].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
            assert_eq!(visible(&model, t).iter().map(|&i| i as u64).collect::<Vec<_>>(), shown, "visible {t}");
            for (o, want) in model.objects.iter().zip(frame[2].as_array().unwrap()) {
                assert!(close(opacity(&model, o, t), &want[0]), "opacity {t}");
                match approach(&model, o, t) {
                    Some((s, a)) => assert!(close(s, &want[1][0]) && close(a, &want[1][1]), "approach {t}"),
                    None => assert!(want[1].is_null(), "approach {t}"),
                }
                assert!(close(snake(&model, o, t), &want[2]), "snake {t}");
                assert!(point(ball(o, t), &want[3]), "ball {t} {:?}", ball(o, t));
                match reverse_arrow(o, t) {
                    Some((x, y, a)) => assert!(close(x, &want[4][0]) && close(y, &want[4][1]) && close(a, &want[4][2]), "arrow {t}"),
                    None => assert!(want[4].is_null(), "arrow {t}"),
                }
                let ticks = ticks_shown(&model, o, t);
                assert_eq!(ticks.len(), want[5].as_array().unwrap().len(), "ticks {t}");
                for (k, w) in ticks.iter().zip(want[5].as_array().unwrap()) {
                    assert!(close(k.0, &w[0]) && close(k.1, &w[1]) && close(k.2, &w[2]), "tick {t}");
                }
                let arrows = arrows_shown(&model, o, t);
                assert_eq!(arrows.len(), want[6].as_array().unwrap().len(), "arrows {t}");
                for (k, w) in arrows.iter().zip(want[6].as_array().unwrap()) {
                    assert!(close(k.0, &w[0]) && close(k.1, &w[1]) && close(k.2, &w[2]) && close(k.3, &w[3]) && close(k.4, &w[4]), "arrows {t}");
                }
                assert!(close(piece_opacity(&model, o, t, o.time), &want[7]), "piece {t}");
                assert!(close(body_opacity(&model, o, t), &want[8]), "body {t}");
            }
            let (s, e) = follow_point_range(&model.objects, t, model.preempt);
            assert_eq!((s as u64, e as u64), (frame[3][0].as_u64().unwrap(), frame[3][1].as_u64().unwrap()), "follow {t}");
        }
        for (o, cases) in [1, 4, 5].iter().map(|&i| &model.objects[i]).zip(c["points"].as_array().unwrap()) {
            for x in cases.as_array().unwrap() {
                let d = x[0].as_f64().unwrap();
                assert!(point(Some(point_at(o, d)), &x[1]), "pointAt {d}");
                let got = path_to(o, d);
                assert_eq!(got.len(), x[2].as_array().unwrap().len(), "pathTo {d}");
                for (g, w) in got.iter().zip(x[2].as_array().unwrap()) {
                    assert!(point(Some(*g), w), "pathTo {d}");
                }
            }
        }
        for x in c["fits"].as_array().unwrap() {
            let (scale, left, top) = fit(x[0].as_f64().unwrap(), x[1].as_f64().unwrap());
            assert!(close(scale, &x[2]["scale"]) && close(left, &x[2]["x"]) && close(top, &x[2]["y"]), "{x}");
        }
        for (o, want) in model.objects.iter().zip(c["colours"].as_array().unwrap()) {
            assert_eq!(combo_colour(&model, o), want.as_str().unwrap());
        }
    }
}
