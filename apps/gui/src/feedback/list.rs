use super::*;
use crate::{chrome, theme};
use dawsu_application::local_notes::Row;
use egui::{Align2, FontId, Rect, RichText, vec2};

fn state(row: &Row) -> (&'static str, egui::Color32) {
    let p = theme::palette();
    match row.decision {
        Decision::Fixed => ("Fixed", crate::schemes::text_on(p.play, p.panel)),
        Decision::Intentional => ("Intentional", p.accent_text()),
        Decision::Open if row.stamp.is_none() && row.target.is_none() => ("Unlinked", p.kick),
        Decision::Open => ("Open", p.secondary),
    }
}

fn scores(ui: &mut egui::Ui, r: &Review, action: &mut Option<Action>) {
    let Some(first) = r.scores.first().filter(|_| r.total > 0) else { return };
    let p = theme::palette();
    let tie = r.scores.get(1).is_some_and(|s| s.matched.len() == first.matched.len());
    let summary = if first.matched.is_empty() {
        "No matching timestamps".to_owned()
    } else if tie {
        "Tie · choose a difficulty".to_owned()
    } else {
        format!("Likely match · {}", first.diff)
    };
    ui.label(RichText::new(summary).font(theme::semibold(14.)).color(if tie { p.kick } else { p.text }));
    for score in &r.scores {
        ui.horizontal_wrapped(|ui| {
            let active = r.revision.path.file_name() == Some(std::ffi::OsStr::new(&score.diff));
            let label = format!("{}  {}/{}", score.diff, score.matched.len(), r.total);
            if ui.selectable_label(active, RichText::new(label).color(if active { p.accent_text() } else { p.secondary })).clicked() && !active {
                *action = Some(Action::Switch(score.diff.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(57., 5.), egui::Sense::hover());
            ui.painter().rect_filled(rect, theme::RADIUS_MARK, p.major);
            let fill = Rect::from_min_size(rect.min, vec2(rect.width() * score.matched.len() as f32 / r.total as f32, rect.height()));
            ui.painter().rect_filled(fill, theme::RADIUS_MARK, if active { p.accent_mark() } else { p.muted });
            for (ms, combos) in &score.matched {
                let stamp = dawsu_application::presentation::modding_timestamp(*ms as f64, combos);
                ui.label(RichText::new(stamp.trim_end_matches(" -")).monospace().size(11.).color(p.secondary));
            }
        });
    }
    if r.skipped > 0 {
        ui.label(format!("{} difficulties could not be checked.", r.skipped));
    }
}

const CARD_HEIGHT: f32 = 70.0;
const PREVIEW_CHARS: usize = 384;

fn comment(ui: &mut egui::Ui, n: usize, row: &Row, text: &str, chosen: bool, fixed_height: bool) -> bool {
    let p = theme::palette();
    let (status, color) = state(row);
    let stamp = row.stamp.as_ref().map(|(ms, _)| clock(*ms as f64)).unwrap_or_else(|| "Needs a target".into());
    let width = ui.available_width();
    let mut chars = text.chars();
    let mut preview: String = chars.by_ref().take(PREVIEW_CHARS).collect();
    if chars.next().is_some() {
        preview.push('…');
    } else {
        preview.truncate(preview.trim_end().len());
    }
    // Each combo needs at least a digit and separator. Skip formatting a
    // prefix that cannot fit, and only hide a complete prefix for this row.
    if let Some((ms, combos)) = &row.stamp
        && combos.len() <= PREVIEW_CHARS / 2
    {
        let prefix = format!("{} ", dawsu_application::presentation::modding_timestamp(*ms as f64, combos));
        if let Some((before, after)) = preview.split_once(&prefix)
            && (before.is_empty() || before.ends_with(": "))
            && !after.trim().is_empty()
        {
            preview = format!("{before}{after}");
        }
    }
    let label = format!("Comment {n} · {stamp} · {status} · {preview}");
    let mut job = egui::text::LayoutJob::simple(preview, FontId::proportional(13.), p.text, (width - 26.).max(40.));
    job.wrap.max_rows = if fixed_height { 2 } else { 4 };
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let height = if fixed_height { CARD_HEIGHT } else { galley.size().y + 38. };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), chosen, label.as_str()));
    let paint = ui.painter();
    paint.rect_filled(rect, 0., if response.hovered() { p.hover } else { p.panel });
    if chosen {
        paint.rect_filled(rect, 0., p.accent_mark().gamma_multiply(0.16));
        paint.rect_filled(Rect::from_min_size(rect.min, vec2(3., rect.height())), 0., p.accent_mark());
    }
    paint.text(rect.min + vec2(12., 7.), Align2::LEFT_TOP, stamp, FontId::monospace(12.), if chosen { p.focus_text() } else { p.secondary });
    paint.text(rect.right_top() + vec2(-12., 7.), Align2::RIGHT_TOP, status, theme::semibold(12.), color);
    paint.galley(rect.min + vec2(12., 25.), galley, p.text);
    crate::controls::focus_ring(ui, rect, &response);
    response.clicked()
}

pub(super) fn checklist(ui: &mut egui::Ui, notes: &mut Notes, r: &Review, action: &mut Option<Action>, dirty: &mut bool, selected: &mut usize) {
    let p = theme::palette();
    scores(ui, r, action);
    ui.add_space(6.);
    let count = notes.comments.iter().map(|g| g.rows.len()).sum::<usize>();
    *selected = (*selected).min(count.saturating_sub(1));
    egui::Frame::new().stroke(egui::Stroke::new(1., p.major)).corner_radius(theme::RADIUS_SMALL).fill(p.panel).inner_margin(5).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Feedback").font(theme::semibold(15.)));
            ui.weak(format!("{count} targets"));
        });
        ui.separator();
        let scroll = egui::ScrollArea::vertical().id_salt("private-comments").max_height(280.).auto_shrink([false, true]);
        // Keep short conversations at their natural height. For longer ones skip
        // whole groups before touching their text, even when one has many targets.
        let fixed_height = count > 4;
        let mut cards = |ui: &mut egui::Ui, range: std::ops::Range<usize>| {
            let mut start = 0;
            for group in &notes.comments {
                if start >= range.end {
                    break;
                }
                let end = start + group.rows.len();
                for index in start.max(range.start)..end.min(range.end) {
                    if comment(ui, index + 1, &group.rows[index - start], &group.text, index == *selected, fixed_height) {
                        *selected = index;
                    }
                }
                start = end;
            }
        };
        if fixed_height {
            scroll.show_rows(ui, CARD_HEIGHT, count, cards);
        } else {
            scroll.show(ui, |ui| cards(ui, 0..count));
        }
    });
    ui.collapsing("Original conversation", |ui| {
        for group in &notes.comments {
            ui.add(egui::Label::new(&group.text).wrap().selectable(true));
        }
    });
    let Some(row) = notes.comments.iter_mut().flat_map(|g| &mut g.rows).nth(*selected) else { return };
    ui.add_space(6.);
    egui::Frame::new().fill(p.panel).stroke(egui::Stroke::new(1., p.major)).corner_radius(theme::RADIUS_SMALL).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("Comment {}", *selected + 1)).font(theme::semibold(14.)));
            if let Some((ms, _)) = &row.stamp {
                ui.label(RichText::new(clock(*ms as f64)).monospace().color(p.focus_text()));
            }
        });
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            if let Some((ms, combos)) = &row.stamp {
                let choices =
                    r.choices.iter().filter(|c| c.hit.anchor.ms == *ms && (combos.is_empty() || combos.contains(&c.hit.anchor.combo))).collect::<Vec<_>>();
                if let [c] = choices.as_slice()
                    && row.target.is_none()
                {
                    if ui.button(format!("Link {}", c.hit.label)).clicked() {
                        row.target = Some(c.hit.clone());
                        *dirty = true;
                    }
                } else if !choices.is_empty() {
                    crate::controls::combo(("matching-hits", *selected))
                        .selected_text(row.target.as_ref().map_or_else(|| "Choose hit".into(), target_label))
                        .show_ui(ui, |ui| {
                            for candidate in choices {
                                let t = &candidate.hit;
                                if crate::controls::add_enabled(ui, r.resolve(t).is_some(), egui::Button::new(target_label(t))).clicked() {
                                    row.target = Some(t.clone());
                                    row.decision = Decision::Open;
                                    *dirty = true;
                                }
                            }
                        });
                } else {
                    ui.weak("No hit at this time");
                }
            }
            if let Some(t) = r.selected() {
                if ui.button("Relink to selection").clicked() {
                    row.target = Some(t.clone());
                    row.decision = Decision::Open;
                    *dirty = true;
                }
            } else if row.stamp.is_none() {
                ui.weak("Select a hit in the timeline to link this text.");
            }
            if let Some(t) = &row.target
                && chrome::primary_button(ui, "Jump to hit", true).clicked()
            {
                *action = Some(Action::Jump(t.clone()));
            }
        });
        let current = row.target.as_ref().and_then(|t| r.resolve(t)).map(|c| &c.hit);
        if let Some(t) = &row.target
            && row.decision != Decision::Intentional
        {
            if r.revision.path.file_name() != Some(std::ffi::OsStr::new(&t.diff)) {
                ui.weak("Jump to check this difficulty");
            } else if current.is_none() {
                ui.colored_label(p.kick, "Missing or ambiguous hit · Relink");
            } else if current != Some(t) || t.audio.is_none() {
                ui.colored_label(p.kick, "Listen again · Sound changed or unavailable");
            }
        }
        ui.add_space(5.);
        ui.horizontal_wrapped(|ui| {
            for (decision, label) in [(Decision::Open, "Open"), (Decision::Fixed, "Fixed"), (Decision::Intentional, "Intentional")] {
                let on = decision == row.decision;
                let enabled = decision != Decision::Fixed || current.is_some_and(|t| t.audio.is_some());
                let response = crate::controls::add_enabled(
                    ui,
                    enabled,
                    egui::Button::new(RichText::new(label).color(if on { p.accent_text() } else { p.secondary })).selected(on),
                );
                if response.clicked() {
                    if decision == Decision::Fixed {
                        row.target = current.cloned();
                    }
                    row.decision = decision;
                    *dirty = true;
                }
            }
            if row.decision == Decision::Intentional {
                ui.weak("Kept on purpose");
            }
        });
    });
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/feedback/list/tests.rs"]
mod tests;
