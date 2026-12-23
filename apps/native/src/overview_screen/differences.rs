//! The list of differences beside the rows: where the selected difficulty's hitsounds differ from
//! the main difficulty's, by song section. A click moves the playhead there and zooms in; the open
//! difficulty stays open, so the list stays too.

use super::integrity::{finding_text, missing_ink, name_of, stamp, summary};
use super::{Ask, button, sections_ui};
use crate::map_scene::paint;
use crate::theme;
use dawsu_application::Application;
use dawsu_application::mapset_overview::DiffSummary;
use dawsu_application::mapset_overview::sections::Section;
use dawsu_hitsounding::integrity::{FindingKind, IntegrityReport};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, pos2, vec2};
use std::path::PathBuf;

/// The list's width beside the rows.
pub(crate) const WIDTH: f32 = 316.0;
/// One line of the list.
const LINE_H: f32 = 28.0;
/// The most differences the list shows.
const MAX: usize = 2000;
const TOP_H: f32 = 62.0;

/// One difference.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    pub(crate) ms: f64,
    pub(crate) text: String,
    /// The main difficulty has a hit here that this one misses.
    pub(crate) missing: bool,
}

/// The report's differences by time (volume-only ones and layered moments too).
pub(crate) fn items(report: &IntegrityReport) -> Vec<Item> {
    let findings = report.findings.iter().map(|f| Item {
        ms: f.time.ms(),
        text: finding_text(f),
        missing: matches!(f.kind, FindingKind::Missing | FindingKind::MissingAndExtra),
    });
    let layered = report.pile_ups.iter().map(|u| Item { ms: u.time.ms(), text: format!("Layered, not compared ({} sounds)", u.layers.len()), missing: false });
    let mut all: Vec<Item> = findings.chain(layered).filter(|i| i.ms.is_finite()).collect();
    all.sort_by(|a, b| a.ms.total_cmp(&b.ms));
    all.truncate(MAX);
    all
}

/// A line of the list: a section's heading, or an item by its place in `items`.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Section { name: String, from: f64, to: f64, count: usize },
    Item(usize),
}

/// The items under a heading for each song section that has any. A song without sections is one
/// list without headings.
fn lines(items: &[Item], sections: &[Section]) -> Vec<Line> {
    if sections.is_empty() {
        return (0..items.len()).map(Line::Item).collect();
    }
    let mut out = Vec::with_capacity(items.len() + sections.len());
    let section_of = |ms: f64| sections_ui::section_at(sections, ms).unwrap_or(if ms < sections[0].start { 0 } else { sections.len() - 1 });
    let mut at = 0;
    while at < items.len() {
        let i = section_of(items[at].ms);
        let count = items[at..].iter().take_while(|item| section_of(item.ms) == i).count();
        let s = &sections[i];
        out.push(Line::Section { name: sections_ui::name(s.kind, i), from: s.start, to: s.end, count });
        out.extend((at..at + count).map(Line::Item));
        at += count;
    }
    out
}

/// The list's state: closed or open, the chosen item, and the lines of the last report.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) open: bool,
    /// The chosen difference of a difficulty.
    pub(crate) chosen: Option<(PathBuf, usize)>,
    cache: Option<Cache>,
}

#[derive(Debug)]
struct Cache {
    of: (PathBuf, u64, Vec<Section>),
    items: Vec<Item>,
    lines: Vec<Line>,
}

/// The difference after (`forward`) or before the chosen one, else the first one past the
/// playhead that way; it goes round at the ends.
fn step(items: &[Item], chosen: Option<usize>, playhead: f64, forward: bool) -> Option<usize> {
    let last = items.len().checked_sub(1)?;
    Some(match (chosen.filter(|c| *c <= last), forward) {
        (Some(c), true) => {
            if c == last {
                0
            } else {
                c + 1
            }
        }
        (Some(c), false) => c.checked_sub(1).unwrap_or(last),
        (None, true) => Some(items.partition_point(|i| i.ms < playhead - 1.0)).filter(|i| *i <= last).unwrap_or(0),
        (None, false) => items.partition_point(|i| i.ms < playhead - 1.0).checked_sub(1).unwrap_or(last),
    })
}

/// Draws the list in `rect` for `row`. Returns a jump to a difference.
pub(crate) fn show(ui: &mut egui::Ui, rect: Rect, app: &Application, st: &mut State, sections: &[Section], row: &DiffSummary, playhead: f64) -> Option<Ask> {
    let p = theme::palette();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.panel);
    painter.vline(rect.left() + 0.5, rect.y_range(), Stroke::new(1.0, p.border));
    let integrity = app.mapset_row_integrity(&row.path);
    let report = integrity.report();
    let of = (row.path.clone(), app.mapset_row_integrity_rev(&row.path), sections.to_vec());
    if st.cache.as_ref().is_none_or(|c| c.of != of) {
        let items = report.map(items).unwrap_or_default();
        st.cache = Some(Cache { lines: lines(&items, sections), items, of });
        st.chosen = None;
    }
    let cache = st.cache.as_ref()?;
    let chosen = st.chosen.as_ref().filter(|(path, _)| *path == row.path).map(|(_, i)| *i);
    let mut go = None;
    // The heading: the difficulty, what it is compared with, previous, next and close.
    let right = rect.right() - 12.0;
    let slot = |i: f32| Rect::from_center_size(pos2(right - 12.0 - 28.0 * i, rect.top() + 21.0), vec2(26.0, 26.0));
    let x = Rect::from_center_size(slot(0.0).center(), egui::Vec2::splat(crate::chrome::CLOSE));
    if crate::chrome::close_at(ui, x, egui::Sense::CLICK, "Close the differences", "Close").clicked() {
        st.open = false;
    }
    for (i, name, label, forward) in [(1.0, "ChevronRight", "Next difference", true), (2.0, "ChevronLeft", "Previous difference", false)] {
        let on = !cache.items.is_empty();
        if button::icon(ui, slot(i), egui::Id::unique(("differences-step", forward)), name, label, on, &p).on_hover_text(label).clicked() {
            go = step(&cache.items, chosen, playhead, forward);
        }
    }
    let line = |text: String, font: FontId, color, y: f32, right: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - rect.left() - 16.0).max(16.0));
        let galley = painter.layout_job(job);
        painter.galley(pos2(rect.left() + 16.0, y - galley.size().y * 0.5), galley, color);
    };
    line(format!("Differences in [{}]", row.version), theme::semibold(14.0), p.text, rect.top() + 21.0, slot(2.0).left() - 6.0);
    let main = app.mapset_master().path().map(|m| name_of(&app.mapset_overview().rows, m));
    let words = match (report, main) {
        (Some(report), Some(main)) if app.mapset_master_is_open() => format!("Compared with [{main}]: {}", short(report)),
        (Some(report), Some(main)) => format!("Compared with the saved file of [{main}]: {}", short(report)),
        (_, Some(_)) => "Not compared yet".to_string(),
        (_, None) => "Pick a main difficulty first".to_string(),
    };
    line(words, FontId::proportional(12.0), p.secondary, rect.top() + 44.0, right);
    if let Some(report) = report {
        let words = Rect::from_min_max(pos2(rect.left(), rect.top() + 34.0), pos2(right, rect.top() + TOP_H - 6.0));
        ui.interact(words, egui::Id::unique("differences-summary"), Sense::hover()).on_hover_text(summary(report));
    }
    let body = Rect::from_min_max(pos2(rect.left() + 1.0, rect.top() + TOP_H), rect.max);
    let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("differences").max_rect(body));
    ui.set_clip_rect(body.intersect(ui.clip_rect()));
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
    if let Some(at) = go.and_then(|go| cache.lines.iter().position(|l| *l == Line::Item(go))) {
        // Keep the chosen line in view, with its section's heading above it.
        scroll = scroll.vertical_scroll_offset((at as f32 * LINE_H - body.height() * 0.4).max(0.0));
    }
    scroll.show_rows(&mut ui, LINE_H, cache.lines.len(), |ui, range| {
        for line in &cache.lines[range] {
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), LINE_H), Sense::CLICK);
            let painter = ui.painter_at(rect);
            let y = rect.center().y;
            match line {
                Line::Section { name, from, to, count } => {
                    painter.rect_filled(rect, 0.0, p.chrome);
                    let name = painter.text(pos2(rect.left() + 15.0, y), Align2::LEFT_CENTER, name, theme::semibold(12.0), p.text);
                    let time = format!("{} to {}", paint::minutes(*from), paint::minutes(*to));
                    painter.text(pos2(name.right() + 8.0, y), Align2::LEFT_CENTER, time, FontId::proportional(12.0), p.muted);
                    painter.text(pos2(rect.right() - 14.0, y), Align2::RIGHT_CENTER, count, FontId::proportional(12.0), p.secondary);
                }
                Line::Item(i) => {
                    let item = &cache.items[*i];
                    let label = format!("{} – {}", stamp(item.ms), item.text);
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                    if chosen == Some(*i) {
                        painter.rect_filled(rect, 0.0, p.selected);
                    } else if response.hovered() {
                        painter.rect_filled(rect, 0.0, p.hover);
                    }
                    let ink = if item.missing { missing_ink(&p) } else { p.warning };
                    paint::diamond(&painter, pos2(rect.left() + 20.0, y), 5.0, egui::Color32::TRANSPARENT, Stroke::new(1.5, ink));
                    let time = painter.text(pos2(rect.left() + 34.0, y), Align2::LEFT_CENTER, stamp(item.ms), FontId::monospace(12.0), p.secondary);
                    let mut job = egui::text::LayoutJob::simple_singleline(item.text.clone(), FontId::proportional(12.0), p.text);
                    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - 12.0 - time.right() - 10.0).max(16.0));
                    let galley = painter.layout_job(job);
                    painter.galley(pos2(time.right() + 10.0, y - galley.size().y * 0.5), galley, p.text);
                    if response.on_hover_text(&item.text).clicked() {
                        go = Some(*i);
                    }
                }
            }
        }
    });
    let ms = go.map(|i| cache.items[i].ms);
    if let Some(i) = go {
        st.chosen = Some((row.path.clone(), i));
    }
    ms.map(Ask::ShowTime)
}

/// "6 differences", "2 volume only" or "matches", for the list's heading.
fn short(report: &IntegrityReport) -> String {
    match (report.discrepancies(), report.volume_only) {
        (0, 0) => "matches".into(),
        (0, n) => format!("matches, {n} with another volume"),
        (1, _) => "1 difference".into(),
        (n, _) => format!("{n} differences"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::mapset_overview::sections::SectionKind;

    fn items_at(times: &[f64]) -> Vec<Item> {
        times.iter().map(|&ms| Item { ms, text: String::new(), missing: false }).collect()
    }

    #[test]
    fn items_stand_under_their_section() {
        let s = |start, end, kind| Section { start, end, kind };
        let sections = [s(0.0, 1000.0, SectionKind::Lead), s(1000.0, 2000.0, SectionKind::Kiai), s(2000.0, 3000.0, SectionKind::Bookmark)];
        let items = items_at(&[100.0, 999.0, 2000.0, 3500.0]);
        let heading = |name: &str, from, to, count| Line::Section { name: name.into(), from, to, count };
        assert_eq!(
            lines(&items, &sections),
            vec![heading("Start", 0.0, 1000.0, 2), Line::Item(0), Line::Item(1), heading("Section 3", 2000.0, 3000.0, 2), Line::Item(2), Line::Item(3)],
            "a section without differences has no heading, and a time past the end belongs to the last one"
        );
        assert_eq!(lines(&items, &[]).len(), 4, "no sections: no headings");
        assert!(lines(&[], &sections).is_empty());
    }

    #[test]
    fn previous_and_next_go_from_the_playhead_and_round() {
        let items = items_at(&[1000.0, 2000.0, 3000.0]);
        assert_eq!(step(&items, None, 1500.0, true), Some(1));
        assert_eq!(step(&items, None, 1500.0, false), Some(0));
        assert_eq!(step(&items, Some(1), 0.0, true), Some(2));
        assert_eq!((step(&items, Some(2), 0.0, true), step(&items, Some(0), 0.0, false)), (Some(0), Some(2)));
        assert_eq!((step(&items, None, 9000.0, true), step(&items, None, 0.0, false)), (Some(0), Some(2)));
        assert_eq!(step(&items, Some(9), 0.0, true), Some(0), "a stale choice starts from the playhead");
        assert_eq!(step(&[], None, 0.0, true), None);
    }
}
