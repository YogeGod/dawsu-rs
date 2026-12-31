//! The problem map: Inspector › Difficulty's strip of this difficulty's Save problems and hits with
//! no object across the song, and the Objects overview's count of every issue with Previous, Next
//! and a fix.

use dawsu_application::Application;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke};

pub(crate) mod card;

/// A Save problem: the file it is for, its time and what is wrong.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub target: String,
    pub time: f64,
    pub message: String,
}

/// What the strip is drawn from (`problemStripData`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StripData {
    pub name: String,
    pub path: String,
    pub duration: f64,
    pub problems: Vec<Problem>,
    pub orphaned: Vec<f64>,
    pub objects: Vec<f64>,
    pub view_start: f64,
    pub view_width: f64,
}

/// One mark on the strip: a time (or several in one pixel column) with Save problems or hits with
/// no object, where it sits (percent of the strip) and its label.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub orphaned: bool,
    pub time: f64,
    pub label: String,
    pub count: usize,
    pub left: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strip {
    pub name: String,
    pub marks: Vec<Mark>,
    pub ticks: Vec<f64>,
    /// The part the timeline shows: left and width, percent.
    pub frame: Option<(f64, f64)>,
    pub unsaved: usize,
    pub orphaned: usize,
}

/// `signedClock`: a time as Next problem writes it, with a minus sign before the song starts.
pub fn signed_clock(ms: f64) -> String {
    format!("{}{}", if ms < 0.0 { "−" } else { "" }, crate::transport::clock(ms.abs()))
}

/// `/^At \S+ ms\b/`: a message that already says its own time.
fn says_its_time(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("At ") else { return false };
    let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    if word_end == 0 {
        return false;
    }
    let Some(after) = rest[word_end..].strip_prefix(" ms") else { return false };
    after.chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
}

/// `problemStrip`: the marks (one kind in one pixel column merge), object ticks and the view frame.
pub fn problem_strip(data: Option<&StripData>, width: f64) -> Strip {
    let Some(data) = data else { return Strip::default() };
    let columns = ((width + 0.5).floor()).max(1.0);
    let length = if data.duration > 0.0 { data.duration } else { 1.0 };
    let fraction = |time: f64| (time / length).clamp(0.0, 1.0);
    let percent = |value: f64| (value * 1e6 + 0.5).floor() / 1e4;
    let column = |time: f64| (fraction(time) * columns).floor();
    // Save problems by time, each message once, in the order their times first come.
    let mut messages: Vec<(f64, Vec<&str>)> = Vec::new();
    for problem in data.problems.iter().filter(|p| p.target == data.path) {
        match messages.iter_mut().find(|m| m.0 == problem.time) {
            Some(entry) => {
                if !entry.1.contains(&problem.message.as_str()) {
                    entry.1.push(&problem.message);
                }
            }
            None => messages.push((problem.time, vec![&problem.message])),
        }
    }
    let mut single: Vec<Mark> = messages
        .iter()
        .map(|(time, list)| {
            let text = list.join(" ");
            let label = if says_its_time(&text) { text } else { format!("{} · {text}", signed_clock(*time)) };
            Mark { orphaned: false, time: *time, label, count: 1, left: 0.0 }
        })
        .chain(data.orphaned.iter().map(|&time| Mark {
            orphaned: true,
            time,
            label: format!("{} · Hit with no object", signed_clock(time)),
            count: 1,
            left: 0.0,
        }))
        .collect();
    single.sort_by(|a, b| a.time.total_cmp(&b.time));
    let mut marks: Vec<Mark> = Vec::new();
    let mut last: [Option<usize>; 2] = [None, None];
    for mark in single {
        let kind = usize::from(mark.orphaned);
        if let Some(into) = last[kind].map(|i| &mut marks[i])
            && column(into.time) == column(mark.time)
        {
            into.count += 1;
            into.label = format!(
                "{} · {}",
                signed_clock(into.time),
                if into.orphaned { format!("{} hits with no object", into.count) } else { crate::status::issue_label(into.count) }
            );
            continue;
        }
        last[kind] = Some(marks.len());
        marks.push(Mark { left: percent(fraction(mark.time)), ..mark });
    }
    let mut seen: Vec<f64> = Vec::new();
    for &time in &data.objects {
        let c = column(time);
        if !seen.contains(&c) {
            seen.push(c);
        }
    }
    let ticks = seen.into_iter().map(|c| percent(c / columns)).collect();
    let frame = (data.view_start.is_finite() && data.view_width > 0.0)
        .then(|| (percent(fraction(data.view_start)), percent(fraction(data.view_start + data.view_width) - fraction(data.view_start))));
    Strip { name: data.name.clone(), marks, ticks, frame, unsaved: messages.len(), orphaned: data.orphaned.len() }
}

/// One issue the Objects overview counts: a Save problem, a hit with no object, an empty object.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub time: f64,
    pub kind: &'static str,
    pub label: String,
    /// Add normal (empty) or Fix orphan (orphaned) can mend it.
    pub fixable: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diagnostics {
    pub problem_count: usize,
    pub orphaned_count: usize,
    pub empty_count: usize,
    pub points: Vec<Point>,
}

/// The timeline can only navigate timed issues. The Save bar also counts untimed warnings.
pub fn consolidate(problems: &[Problem], orphaned: &[f64], empty: &[f64]) -> Diagnostics {
    let mut points = Vec::with_capacity(problems.len() + orphaned.len() + empty.len());
    for p in problems.iter().filter(|p| p.time.is_finite()) {
        let label = if p.message.is_empty() { "Save conflict".into() } else { p.message.clone() };
        points.push(Point { time: p.time, kind: "problem", label, fixable: false });
    }
    let problem_count = points.len();
    points.extend(orphaned.iter().filter(|t| t.is_finite()).map(|&time| Point { time, kind: "orphaned", label: "Hit with no object".into(), fixable: true }));
    let orphaned_count = points.len() - problem_count;
    points.extend(empty.iter().filter(|t| t.is_finite()).map(|&time| Point { time, kind: "empty", label: "Empty object".into(), fixable: true }));
    let empty_count = points.len() - problem_count - orphaned_count;
    points.sort_by(|a, b| a.time.total_cmp(&b.time));
    Diagnostics { problem_count, orphaned_count, empty_count, points }
}

/// `stepDiagnostic`: the next issue after the playhead (or the one before), wrapping round.
pub fn step(points: &[Point], playhead_ms: f64, forward: bool) -> Option<&Point> {
    let now = if playhead_ms.is_finite() { playhead_ms } else { 0.0 };
    if forward { points.iter().find(|p| p.time > now + 1.0).or(points.first()) } else { points.iter().rev().find(|p| p.time < now - 1.0).or(points.last()) }
}

/// This difficulty's strip data from the editor.
pub fn strip_data(app: &Application, scene: &dawsu_application::view::SceneSnapshot, objects: &[f64], view_start: f64, view_width: f64) -> StripData {
    let path = scene.path.to_string_lossy().into_owned();
    StripData {
        name: scene.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        problems: app
            .output_problems()
            .iter()
            .filter(|p| p.time.is_finite())
            .map(|p| Problem { target: p.target.to_string_lossy().into_owned(), time: p.time, message: p.message.clone() })
            .collect(),
        orphaned: scene.orphaned_hits.clone(),
        objects: objects.to_vec(),
        duration: app.duration_ms(),
        view_start,
        view_width,
        path,
    }
}

#[cfg(not(test))]
static MARK_FOCUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    static MARK_FOCUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether a strip mark had the keyboard last frame: the timeline then leaves Left, Right, Home and
/// End to the strip.
pub fn set_mark_focused(on: bool) {
    #[cfg(not(test))]
    MARK_FOCUSED.store(on, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    MARK_FOCUSED.with(|flag| flag.set(on));
}

pub fn take_mark_focused() -> bool {
    #[cfg(not(test))]
    {
        MARK_FOCUSED.swap(false, std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(test)]
    {
        MARK_FOCUSED.with(|flag| flag.replace(false))
    }
}

/// `problemMarkHandlers().key`: the mark Left, Right, Home or End moves to from `index` of `count`
/// marks (kept within them); none for other keys (Enter clicks the mark as usual).
pub fn mark_key(key: egui::Key, index: usize, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let next = match key {
        egui::Key::ArrowLeft => index.saturating_sub(1),
        egui::Key::ArrowRight => index + 1,
        egui::Key::Home => 0,
        egui::Key::End => count - 1,
        _ => return None,
    };
    Some(next.min(count - 1))
}

/// Only a Save problem owns a details card. An orphan or empty object must
/// never leave the explanation for the previous hit on screen.
pub(crate) fn go_to_issue(app: &mut Application, time: f64, save_index: Option<usize>) {
    if let Some(index) = save_index {
        app.show_problem(index);
    } else {
        app.close_problem();
        app.seek(time);
    }
}

pub fn show_strip(ui: &mut egui::Ui, data: &StripData) -> Option<Mark> {
    let p = &crate::theme::palette();
    let width = ui.available_width();
    let strip = problem_strip(Some(data), f64::from(width));
    ui.label(RichText::new(&strip.name).small().weak());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 18.0), egui::Sense::hover());
    if !rect.is_positive() {
        return None;
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, crate::theme::RADIUS_SMALL, p.panel);
    let x = |percent: f64| rect.left() + (percent / 100.0) as f32 * rect.width();
    for &tick in &strip.ticks {
        painter.vline(x(tick), (rect.bottom() - 5.0)..=rect.bottom(), Stroke::new(1.0, p.muted));
    }
    if let Some((left, span)) = strip.frame {
        painter.rect_stroke(
            Rect::from_min_max(Pos2::new(x(left), rect.top()), Pos2::new(x(left + span).max(x(left) + 2.0), rect.bottom())),
            crate::theme::RADIUS_SMALL,
            Stroke::new(1.0, Color32::from_white_alpha(90)),
            egui::StrokeKind::Inside,
        );
    }
    let mut jump = None;
    let mut focused = None;
    if rect.width() < 6.0 {
        return None;
    }
    for (index, mark) in strip.marks.iter().enumerate() {
        // Save problems are the amber squares (dawsu's output-problem colour), hits with no object the accent.
        let colour = if mark.orphaned { p.accent } else { Color32::from_rgb(0xf5, 0x9e, 0x0b) };
        let square = Rect::from_center_size(Pos2::new(x(mark.left).clamp(rect.left() + 3.0, rect.right() - 3.0), rect.center().y - 2.0), egui::vec2(6.0, 6.0));
        let response = ui.interact(square.expand(2.0), ui.scope_id().with(("problem-mark", index)), egui::Sense::click()).on_hover_text(&mark.label);
        painter.rect_filled(square, crate::theme::RADIUS_MARK, if response.hovered() { Color32::WHITE } else { colour });
        if response.has_focus() {
            focused = Some(index);
            painter.rect_stroke(square.expand(2.0), crate::theme::RADIUS_SMALL, Stroke::new(1.0, p.focus_text()), egui::StrokeKind::Outside);
        }
        if response.clicked() {
            jump = Some(mark.clone());
        }
    }
    // The strip is one Tab stop; Left, Right, Home and End move between its marks.
    if let Some(at) = focused {
        set_mark_focused(true);
        let pressed = ui.input(|i| {
            [egui::Key::ArrowLeft, egui::Key::ArrowRight, egui::Key::Home, egui::Key::End].into_iter().find(|k| i.key_pressed(*k) && i.modifiers.is_none())
        });
        if let Some(next) = pressed.and_then(|k| mark_key(k, at, strip.marks.len())) {
            ui.memory_mut(|m| m.request_focus(ui.scope_id().with(("problem-mark", next))));
        }
    }
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if strip.orphaned == 1 { "1 hit with no object".to_string() } else { format!("{} hits with no object", strip.orphaned) })
                .small()
                .color(p.accent_text()),
        );
        // Save problems are known only after a Save check, so no zero is shown.
        if strip.unsaved > 0 {
            ui.label(RichText::new(crate::status::issue_label(strip.unsaved)).small().color(Color32::from_rgb(0xf5, 0x9e, 0x0b)));
        }
    });
    jump
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/problems.rs"]
mod tests;
