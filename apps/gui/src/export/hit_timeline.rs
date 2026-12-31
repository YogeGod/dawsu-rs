//! The small timeline of an open row in the Export window (owner, 2026-12-22): one line per sound,
//! named and ordered as in the main timeline, with what happens to every hit. It is built once per
//! finished check; a frame only draws the marks in view.

use crate::timeline_paint::DiamondBatch;
use dawsu_application::Application;
use dawsu_application::wheel::{WheelAction, WheelKeys};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::copy::own_changes::KeptChange;
use dawsu_hitsounding::copy::{MomentOutcome, MomentReport};
use eframe::egui::{self, Color32, Rect, Sense, Stroke, pos2, vec2};
use std::collections::{BTreeMap, HashMap, HashSet};

const NAMES_W: f32 = 112.0;
const RULER_H: f32 = 24.0;
const BAR_H: f32 = 32.0;
/// A line's height. More lines than fit `LINES_H` get thinner, down to `LINE_MIN`.
const LINE_MAX: f32 = 30.0;
const LINE_MIN: f32 = 14.0;
const LINES_H: f32 = 210.0;
/// Marks closer than this on one line are drawn as one.
const MERGE_PX: f32 = 2.0;
/// How far from a mark the pointer still means it.
const REACH_PX: f32 = 8.0;
/// The closest zoom, the zoom slider's right end.
const CLOSEST: f64 = 1.0 / 3.0;
/// The time label's room on the ruler.
const LABEL_PX: f64 = 72.0;

/// What happens to one hit. Where marks meet, the later one here is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Fate {
    /// The difficulty has no object for it.
    NoObject,
    Copied,
    /// The mapper changed the object, so it keeps its sounds.
    Yours,
    /// The object cannot hold it, so the difficulty keeps the sound it has there.
    DoesNotFit,
}

impl Fate {
    pub(super) fn of(outcome: &MomentOutcome) -> Self {
        match outcome {
            MomentOutcome::Matched { .. } | MomentOutcome::OnSliderBody { .. } => Fate::Copied,
            MomentOutcome::KeptChange { .. } => Fate::Yours,
            MomentOutcome::DoesNotFit { .. } => Fate::DoesNotFit,
            MomentOutcome::OutsideTolerance { .. } | MomentOutcome::NoTarget | MomentOutcome::DisplacedByLaterMoment { .. } => Fate::NoObject,
        }
    }

    /// The mark's half size, fill and edge. The shapes differ too, not only the colours.
    fn look(self) -> (f32, Color32, Stroke) {
        let p = crate::theme::palette();
        match self {
            Fate::Copied => (6.0, p.play, Stroke::NONE),
            Fate::Yours => (7.0, p.focus, Stroke::new(1.5, p.text)),
            Fate::DoesNotFit => (7.5, p.canvas, Stroke::new(2.0, p.warning)),
            Fate::NoObject => (4.0, p.canvas, Stroke::new(1.2, p.muted)),
        }
    }
}

struct Mark {
    ms: f64,
    fate: Fate,
    /// Why it is not copied.
    why: Option<String>,
}

struct Line {
    name: String,
    /// By time.
    marks: Vec<Mark>,
}

/// The open difficulty's sounds: the line each has in the main timeline, and its name there.
#[derive(Default)]
pub(super) struct Sounds(HashMap<SampleIdentity, (usize, String)>);

impl Sounds {
    pub(super) fn of(app: &Application, shown: &crate::timeline::Lanes) -> Self {
        let Some(document) = app.document() else { return Self::default() };
        let line = |(lane_row, lane): (usize, &SampleIdentity)| {
            let row = shown.rows.iter().position(|row| row.members.contains(&lane_row));
            let at = row.and_then(|row| shown.header.iter().position(|line| *line == crate::lanes::HeaderRow::Lane(row)));
            let name = row.map_or_else(|| dawsu_application::lane_name(lane), |row| shown.rows[row].name.clone());
            // A lane in a closed folder, or one the view leaves out, comes after the others.
            (lane.clone(), (at.unwrap_or(usize::MAX), name))
        };
        Self(document.composer.lanes.iter().enumerate().map(line).collect())
    }

    pub(super) fn line_of(&self, lane: &SampleIdentity) -> (usize, String) {
        self.0.get(lane).cloned().unwrap_or_else(|| (usize::MAX, dawsu_application::lane_name(lane)))
    }
}

/// One difficulty's hits, by sound.
#[derive(Default)]
pub(super) struct HitTimeline {
    lines: Vec<Line>,
    first_ms: f64,
    last_ms: f64,
}

impl HitTimeline {
    /// `own`: the changes of the mapper that stay. They have marks where no hit lands too.
    pub(super) fn of(moments: &[MomentReport], own: &[KeptChange], sounds: &Sounds, why: impl Fn(&MomentOutcome) -> String) -> Self {
        let mut lines: BTreeMap<(usize, String), Vec<Mark>> = BTreeMap::new();
        let (mut first_ms, mut last_ms) = (f64::INFINITY, f64::NEG_INFINITY);
        for moment in moments.iter().filter(|moment| !moment.lanes.is_empty()) {
            let (ms, fate) = (moment.source_time.ms(), Fate::of(&moment.outcome));
            (first_ms, last_ms) = (first_ms.min(ms), last_ms.max(ms));
            let why = (fate != Fate::Copied).then(|| why(&moment.outcome));
            for lane in &moment.lanes {
                lines.entry(sounds.line_of(lane)).or_default().push(Mark { ms, fate, why: why.clone() });
            }
        }
        let met: HashSet<_> = moments
            .iter()
            .filter_map(|moment| match moment.outcome {
                MomentOutcome::KeptChange { target_place, .. } if !moment.lanes.is_empty() => Some(target_place),
                _ => None,
            })
            .collect();
        for change in own.iter().filter(|change| !met.contains(&change.place)) {
            let ms = change.time.ms();
            (first_ms, last_ms) = (first_ms.min(ms), last_ms.max(ms));
            for lane in super::own::shown_lanes(change) {
                lines.entry(sounds.line_of(lane)).or_default().push(Mark { ms, fate: Fate::Yours, why: Some(super::words::OWN.into()) });
            }
        }
        let lines = lines.into_iter().map(|((_, name), mut marks)| {
            marks.sort_by(|a, b| a.ms.total_cmp(&b.ms));
            Line { name, marks }
        });
        let lines: Vec<Line> = lines.collect();
        if lines.is_empty() {
            return Self::default();
        }
        Self { lines, first_ms, last_ms }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub(super) fn has(&self, fate: Fate) -> bool {
        self.lines.iter().flat_map(|line| &line.marks).any(|mark| mark.fate == fate)
    }

    fn line_height(&self) -> f32 {
        (LINES_H / self.lines.len().max(1) as f32).floor().clamp(LINE_MIN, LINE_MAX)
    }

    pub(super) fn height(&self) -> f32 {
        RULER_H + self.line_height() * self.lines.len() as f32 + BAR_H
    }
}

#[cfg(test)]
impl HitTimeline {
    /// Where a timeline drawn in `time` has the hit at `ms`.
    pub(super) fn place(&self, look: &Look, ms: f64, time: Rect) -> egui::Pos2 {
        let line = self.lines.iter().position(|line| line.marks.iter().any(|mark| mark.ms == ms)).unwrap();
        pos2(time.left() + look.x_of(ms), line_y(time, self.line_height(), line))
    }
}

impl Line {
    /// The marks in view with their x, those less than `MERGE_PX` apart as one.
    fn in_view(&self, look: &Look) -> Vec<(f32, &Mark)> {
        let edge = f64::from(REACH_PX) * look.ms_per_px;
        let from = self.marks.partition_point(|mark| mark.ms < look.start_ms - edge);
        let end = look.end_ms() + edge;
        let mut shown: Vec<(f32, &Mark)> = Vec::new();
        for mark in self.marks[from..].iter().take_while(|mark| mark.ms <= end) {
            let x = look.x_of(mark.ms);
            match shown.last_mut() {
                Some((at, drawn)) if x - *at < MERGE_PX => {
                    if mark.fate > drawn.fate {
                        *drawn = mark;
                    }
                }
                _ => shown.push((x, mark)),
            }
        }
        shown
    }
}

/// The part of the song the timelines show. All rows share it, so zoom and place stay when another
/// row opens.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Look {
    pub(super) start_ms: f64,
    /// Zero until the first timeline is drawn, which then shows all its hits.
    pub(super) ms_per_px: f64,
    /// The width of the time area it was drawn in.
    width: f32,
    /// The playhead was in view, so a playing song takes the view along.
    follows: bool,
}

/// The times the view can reach: the song, and hits outside it.
#[derive(Clone, Copy, Debug)]
struct Reach {
    from: f64,
    to: f64,
}

impl Reach {
    fn of(timeline: &HitTimeline, duration_ms: f64) -> Self {
        let pad = timeline.pad();
        Self { from: (timeline.first_ms - pad).min(0.0), to: (timeline.last_ms + pad).max(duration_ms) }
    }

    /// The widest zoom: everything in view.
    fn widest(self, width: f32) -> f64 {
        ((self.to - self.from) / f64::from(width.max(1.0))).max(CLOSEST)
    }
}

impl HitTimeline {
    /// Room beside the first and last hit when all hits are in view.
    fn pad(&self) -> f64 {
        ((self.last_ms - self.first_ms) * 0.04).max(500.0)
    }
}

impl Look {
    fn x_of(&self, ms: f64) -> f32 {
        ((ms - self.start_ms) / self.ms_per_px) as f32
    }

    fn ms_of(&self, x: f32) -> f64 {
        self.start_ms + f64::from(x) * self.ms_per_px
    }

    fn end_ms(&self) -> f64 {
        self.ms_of(self.width)
    }

    fn keep_inside(&mut self, reach: Reach) {
        self.ms_per_px = self.ms_per_px.clamp(CLOSEST, reach.widest(self.width));
        let latest = reach.to - f64::from(self.width) * self.ms_per_px;
        self.start_ms = self.start_ms.min(latest).max(reach.from);
    }

    /// All hits in view.
    fn fit(&mut self, timeline: &HitTimeline, reach: Reach) {
        let pad = timeline.pad();
        self.ms_per_px = (timeline.last_ms - timeline.first_ms + 2.0 * pad) / f64::from(self.width.max(1.0));
        self.start_ms = timeline.first_ms - pad;
        self.keep_inside(reach);
    }

    /// Zooms by `factor` (above 1 zooms out); the time at `x` stays where it is.
    fn zoom(&mut self, x: f32, factor: f64, reach: Reach) {
        let at = self.ms_of(x);
        self.ms_per_px = (self.ms_per_px * factor).clamp(CLOSEST, reach.widest(self.width));
        self.start_ms = at - f64::from(x) * self.ms_per_px;
        self.keep_inside(reach);
    }

    /// Puts `ms` in the middle, with the zoom as it is.
    pub(super) fn show(&mut self, ms: f64) {
        self.start_ms = ms - f64::from(self.width) * self.ms_per_px / 2.0;
    }

    /// Goes to the playhead when the song plays, wherever the view is now.
    pub(super) fn follow(&mut self) {
        self.follows = true;
    }

    /// Turns the page when a playing song leaves the view. `moved`: the mapper just moved the view,
    /// which ends that until the playhead is in view again.
    fn turn_page(&mut self, at: Playing, moved: bool, reach: Reach) {
        let in_view = (self.start_ms..=self.end_ms()).contains(&at.playhead_ms);
        if in_view || moved {
            self.follows = in_view;
        } else if at.playing && self.follows {
            self.start_ms = at.playhead_ms - f64::from(self.width) * self.ms_per_px * 0.1;
            self.keep_inside(reach);
        }
    }
}

/// What the timeline needs to know about the app.
#[derive(Clone, Copy)]
pub(super) struct Playing {
    pub(super) playhead_ms: f64,
    pub(super) playing: bool,
    pub(super) duration_ms: f64,
    /// What the wheel does with each of `WheelKeys::ALL` held, as in the main timeline.
    pub(super) wheel: [WheelAction; 5],
}

impl Playing {
    pub(super) fn of(app: &Application) -> Self {
        let osu = app.preferences().key_preset == "osu!" || app.live_sync_osu_scroll_active();
        Self {
            playhead_ms: app.visual_position_ms(),
            playing: app.is_playing(),
            duration_ms: app.duration_ms(),
            wheel: WheelKeys::ALL.map(|keys| crate::status::wheel_action(app, osu, keys)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Asked {
    Seek(f64),
    /// A command of the editor: the osu! preset's wheel steps.
    Command(&'static str),
}

/// Draws `timeline` as wide as the ui. `name` is the difficulty, for screen readers.
pub(super) fn draw(ui: &mut egui::Ui, name: &str, timeline: &HitTimeline, look: &mut Look, at: Playing) -> Option<Asked> {
    let p = crate::theme::palette();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), timeline.height()), Sense::hover());
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - BAR_H), rect.max);
    let time = Rect::from_min_max(pos2(rect.left() + NAMES_W, rect.top()), pos2(rect.right(), bar.top()));
    let reach = Reach::of(timeline, at.duration_ms);
    look.width = time.width();
    if look.ms_per_px == 0.0 {
        look.fit(timeline, reach);
    }
    ui.painter().rect_filled(rect, crate::theme::RADIUS_PANEL, p.canvas);
    let before = *look;
    bottom_bar(ui, bar, timeline, look, reach);
    let hits = ui.interact(time, ui.scope_id().with("hits"), Sense::click_and_drag());
    hits.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, format!("Hits in {name}")));
    let mut asked = wheel(ui, time, look, reach, at.wheel);
    if hits.dragged() {
        look.start_ms -= f64::from(hits.drag_delta().x) * look.ms_per_px;
    }
    look.keep_inside(reach);
    look.turn_page(at, *look != before, reach);

    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    paint_lines(&painter, rect, time, timeline, look);
    let over = hits.hover_pos().and_then(|pointer| mark_at(timeline, look, time, pointer));
    paint_marks(&painter, time, timeline, look, over.map(|(line, mark)| (line, mark.ms)));
    paint_playhead(&painter, time, look, at.playhead_ms);
    painter.rect_stroke(rect, crate::theme::RADIUS_PANEL, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);

    let hits = match over {
        Some((line, mark)) => hits.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text_at_pointer(hover_text(&timeline.lines[line].name, mark)),
        None => hits,
    };
    if hits.clicked()
        && let Some(pointer) = hits.interact_pointer_pos()
    {
        let ms = over.map_or_else(|| look.ms_of(pointer.x - time.left()), |(_, mark)| mark.ms);
        asked = Some(Asked::Seek(ms.max(0.0)));
    }
    asked
}

fn hover_text(sound: &str, mark: &Mark) -> String {
    format!("{} · {sound}\n{}", super::words::time(mark.ms), mark.why.as_deref().unwrap_or("Copied"))
}

/// The wheel as in the main timeline: zoom, move, and the osu! preset's steps of the playhead. Where
/// that one scrolls its lanes, the wheel scrolls the window's list.
fn wheel(ui: &egui::Ui, time: Rect, look: &mut Look, reach: Reach, actions: [WheelAction; 5]) -> Option<Asked> {
    if !ui.rect_contains_pointer(time) {
        return None;
    }
    let width = time.width();
    let (mut turned, mut pan_px, mut mods) = (egui::Vec2::ZERO, egui::Vec2::ZERO, ui.input(|i| i.modifiers));
    ui.input(|i| {
        for event in &i.events {
            if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event {
                let (step, pan) = crate::timeline::wheel_px(*unit, width);
                turned += *delta * step;
                pan_px += *delta * pan;
                mods = *modifiers;
            }
        }
    });
    let held = WheelKeys::held(mods.ctrl || mods.command, mods.shift, mods.alt);
    let horizontal = turned.x.abs() > turned.y.abs();
    let action = if horizontal && held != WheelKeys::CtrlShift { WheelAction::Pan } else { actions[held as usize] };
    if action != WheelAction::ScrollLanes {
        // The rest of a smooth scroll comes in later frames; it is not for the list either.
        ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    }
    if turned == egui::Vec2::ZERO {
        return None;
    }
    let up = turned.y > 0.0;
    match action {
        WheelAction::Zoom => {
            let x = ui.input(|i| i.pointer.hover_pos()).map_or(width / 2.0, |pointer| pointer.x - time.left());
            look.zoom(x, (-f64::from(turned.y) * 0.0075).exp(), reach);
            None
        }
        WheelAction::Pan => {
            look.start_ms -= f64::from(if horizontal { pan_px.x } else { pan_px.y }) * look.ms_per_px;
            None
        }
        WheelAction::Seek => Some(Asked::Command(if up { "seekBack" } else { "seekForward" })),
        WheelAction::SeekFar => Some(Asked::Command(if up { "seekBackFar" } else { "seekForwardFar" })),
        WheelAction::ScrollLanes | WheelAction::Snap | WheelAction::LaneHeight | WheelAction::Nothing => None,
    }
}

/// The time between two labels on the ruler.
fn label_step(ms_per_px: f64) -> f64 {
    const STEPS: [f64; 12] = [100.0, 250.0, 500.0, 1e3, 2e3, 5e3, 10e3, 15e3, 30e3, 60e3, 120e3, 300e3];
    STEPS.into_iter().find(|step| step / ms_per_px >= LABEL_PX).unwrap_or(600e3)
}

fn ruler_text(ms: f64, step: f64) -> String {
    let whole = ms.round() as i64;
    let seconds = format!("{}:{:02}", whole / 60_000, whole / 1000 % 60);
    if step < 1000.0 { format!("{seconds}.{:03}", whole % 1000) } else { seconds }
}

/// The ruler, the lines and their names.
fn paint_lines(painter: &egui::Painter, rect: Rect, time: Rect, timeline: &HitTimeline, look: &Look) {
    let p = crate::theme::palette();
    let top = crate::theme::RADIUS_PANEL;
    let ruler = Rect::from_min_size(rect.min, vec2(rect.width(), RULER_H));
    painter.rect_filled(ruler, egui::CornerRadius { nw: top, ne: top, sw: 0, se: 0 }, p.ruler);
    let line_h = timeline.line_height();
    let font = egui::FontId::proportional(if line_h < 18.0 { 10.5 } else { 12.5 });
    for (i, line) in timeline.lines.iter().enumerate() {
        let band = Rect::from_min_size(pos2(rect.left(), ruler.bottom() + i as f32 * line_h), vec2(rect.width(), line_h));
        if i % 2 == 0 {
            painter.rect_filled(band, 0.0, p.alternate_row);
        }
        let mut job = egui::text::LayoutJob::simple_singleline(line.name.clone(), font.clone(), p.text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(NAMES_W - 20.0);
        let name = painter.layout_job(job);
        painter.galley(pos2(band.left() + 12.0, band.center().y - name.size().y / 2.0), name, p.text);
    }
    let inside = painter.with_clip_rect(time.intersect(painter.clip_rect()));
    let half = label_step(look.ms_per_px) / 2.0;
    let mut at = (look.start_ms.max(0.0) / half).floor() * half;
    while at <= look.end_ms() {
        let x = (time.left() + look.x_of(at)).round() + 0.5;
        let labelled = (at / half).round() as i64 % 2 == 0;
        inside.vline(x, (ruler.top() + if labelled { 6.0 } else { 16.0 })..=time.bottom(), Stroke::new(1.0, if labelled { p.grid_bar } else { p.grid_beat }));
        if labelled {
            inside.text(pos2(x + 4.0, ruler.center().y), egui::Align2::LEFT_CENTER, ruler_text(at, half * 2.0), egui::FontId::monospace(10.5), p.secondary);
        }
        at += half;
    }
}

fn line_y(time: Rect, line_h: f32, line: usize) -> f32 {
    time.top() + RULER_H + (line as f32 + 0.5) * line_h
}

/// The line and the mark under the pointer. One that does not fit goes before the others.
fn mark_at<'a>(timeline: &'a HitTimeline, look: &Look, time: Rect, pointer: egui::Pos2) -> Option<(usize, &'a Mark)> {
    let from_top = pointer.y - time.top() - RULER_H;
    let line = (from_top >= 0.0).then(|| (from_top / timeline.line_height()) as usize).filter(|line| *line < timeline.lines.len())?;
    let x = pointer.x - time.left();
    let near = timeline.lines[line].in_view(look).into_iter().filter(|(at, _)| (at - x).abs() <= REACH_PX);
    near.min_by(|(a, mark_a), (b, mark_b)| {
        let yellow = |mark: &Mark| mark.fate != Fate::DoesNotFit;
        yellow(mark_a).cmp(&yellow(mark_b)).then((a - x).abs().total_cmp(&(b - x).abs()))
    })
    .map(|(_, mark)| (line, mark))
}

fn paint_marks(painter: &egui::Painter, time: Rect, timeline: &HitTimeline, look: &Look, over: Option<(usize, f64)>) {
    let line_h = timeline.line_height();
    let small = (line_h / LINE_MAX).max(0.6);
    let painter = painter.with_clip_rect(time.intersect(painter.clip_rect()));
    let shown: Vec<_> = timeline.lines.iter().map(|line| line.in_view(look)).collect();
    // The marks that matter most are drawn last, over their neighbours.
    for fate in [Fate::NoObject, Fate::Copied, Fate::Yours, Fate::DoesNotFit] {
        let (half, fill, edge) = fate.look();
        let mut batch = DiamondBatch::with_capacity(shown.iter().map(Vec::len).sum());
        for (line, marks) in shown.iter().enumerate() {
            for (x, mark) in marks.iter().filter(|(_, mark)| mark.fate == fate) {
                let grown = if over == Some((line, mark.ms)) { 1.25 } else { 1.0 };
                batch.push(time.left() + x, line_y(time, line_h, line), half * small * grown, half * small * grown, fill, edge);
            }
        }
        batch.finish(&painter);
    }
}

/// One mark of `fate`, as the legend shows it.
pub(super) fn paint_mark(painter: &egui::Painter, center: egui::Pos2, fate: Fate) {
    let (half, fill, edge) = fate.look();
    let mut batch = DiamondBatch::with_capacity(1);
    batch.push(center.x, center.y, half, half, fill, edge);
    batch.finish(painter);
}

fn paint_playhead(painter: &egui::Painter, time: Rect, look: &Look, playhead_ms: f64) {
    let x = time.left() + look.x_of(playhead_ms);
    if !(time.left()..=time.right()).contains(&x) {
        return;
    }
    let ink = crate::theme::palette().playhead;
    painter.vline(x, time.y_range(), Stroke::new(1.5, ink));
    let tip = [pos2(x - 5.0, time.top()), pos2(x + 5.0, time.top()), pos2(x, time.top() + 6.0)];
    painter.add(egui::Shape::convex_polygon(tip.to_vec(), ink, Stroke::NONE));
}

/// The scroll bar and the zoom slider.
fn bottom_bar(ui: &mut egui::Ui, bar: Rect, timeline: &HitTimeline, look: &mut Look, reach: Reach) {
    use crate::zoom_sliders::{STRIP_W, TimeAsk, time_strip};
    let p = crate::theme::palette();
    let round = crate::theme::RADIUS_PANEL;
    ui.painter().rect_filled(bar, egui::CornerRadius { nw: 0, ne: 0, sw: round, se: round }, p.ruler);
    let strip = Rect::from_min_max(pos2(bar.right() - STRIP_W, bar.top() + 2.0), bar.max - vec2(4.0, 2.0));
    match time_strip(ui, strip, look.ms_per_px, reach.widest(look.width)) {
        Some(TimeAsk::Fit) => look.fit(timeline, reach),
        Some(TimeAsk::Factor(factor)) => look.zoom(look.width / 2.0, factor, reach),
        None => {}
    }

    let track = Rect::from_min_max(pos2(bar.left() + 12.0, bar.center().y - 4.0), pos2(strip.left() - 12.0, bar.center().y + 4.0));
    let all = reach.to - reach.from;
    let shown = f64::from(look.width) * look.ms_per_px / all;
    let handle_w = (track.width() * shown as f32).clamp(18.0, track.width());
    let left = track.left() + (track.width() - handle_w) * ((look.start_ms - reach.from) / (all * (1.0 - shown)).max(1.0)) as f32;
    let handle = Rect::from_min_size(pos2(left, track.top()), vec2(handle_w, track.height()));
    let response = ui.interact(track.expand2(vec2(0.0, 5.0)), ui.scope_id().with("scroll"), Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ScrollBar, true, "Song position"));
    if response.dragged() {
        look.start_ms += f64::from(response.drag_delta().x / (track.width() - handle_w).max(1.0)) * all * (1.0 - shown);
    } else if response.clicked()
        && let Some(pointer) = response.interact_pointer_pos()
        && !handle.x_range().contains(pointer.x)
    {
        look.show(reach.from + f64::from((pointer.x - track.left()) / track.width()) * all);
    }
    look.keep_inside(reach);
    let active = response.hovered() || response.dragged();
    ui.painter().rect_filled(track, crate::theme::radius_round(track), p.canvas);
    ui.painter().rect_filled(handle, crate::theme::radius_round(handle), if active { p.muted } else { p.disabled });
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/export/hit_timeline_tests.rs"]
mod tests;
