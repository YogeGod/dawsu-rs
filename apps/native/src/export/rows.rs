//! The difficulties in the Export window: one row each, and what an open row shows.

use super::changes::{Sections, compare_drawer};
use super::found::{Found, Kept};
use super::hit_timeline::{self, Asked, Fate, Look, Playing};
use super::own::{self, Chosen};
use super::words::{self, Tone};
use dawsu_application::output::OsuDiffSummary;
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, UiBuilder, pos2, vec2};
use std::path::Path;

pub(crate) const HEAD_H: f32 = 42.0;
const LISTEN_W: f32 = 78.0;
/// Listen and the arrow.
const RIGHT_W: f32 = LISTEN_W + 34.0;
/// An icon and the space after it.
const ICON_W: f32 = 20.0;
/// The time buttons a reason starts with, and how many more each click on "and 9 more" shows.
const FIRST_TIMES: usize = 4;
const MORE_TIMES: usize = 40;

pub(super) struct Row<'a> {
    pub(super) name: &'a str,
    pub(super) path: &'a Path,
    pub(super) on: bool,
    pub(super) open: bool,
    pub(super) listening: bool,
    /// The result shown is not the one of the current choices yet.
    pub(super) checking: bool,
    /// A finished check knows what Export would write.
    pub(super) current: bool,
    pub(super) found: Option<&'a Found>,
    pub(super) changes: Option<&'a OsuDiffSummary>,
    /// The file that the new hitsound difficulty takes the place of is an earlier one.
    pub(super) replaces: bool,
    /// The slider option of the new hitsound difficulty. The others have none.
    pub(super) slider_sounds: Option<bool>,
    /// Why this difficulty cannot be switched on now.
    pub(super) unavailable: Option<&'static str>,
    /// What the mapper chose about the own hitsounds of this difficulty.
    pub(super) chosen: Chosen,
    /// Export writes the mapset itself, or an `.osz` of it, not a folder with hitsounds alone.
    pub(super) into_mapset: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Ask {
    Switch(bool),
    Open(bool),
    Listen,
    /// A click in the small timeline: the view stays.
    Seek(f64),
    /// A time button: the small timeline goes there too.
    Show(f64),
    Command(&'static str),
    SliderSounds(bool),
    Own(own::Ask),
}

impl Row<'_> {
    fn skipped(&self) -> bool {
        self.found.is_some_and(|found| found.skipped.is_some())
    }

    fn status(&self) -> Vec<(Tone, String)> {
        if let Some(why) = self.unavailable {
            return vec![(Tone::Quiet, why.into())];
        }
        if !self.on {
            let text = if self.slider_sounds.is_some() { "off" } else { "off, keeps its own hitsounds" };
            return vec![(Tone::Quiet, text.into())];
        }
        match self.found {
            Some(found) if !self.checking || found.skipped.is_some() => {
                let mut parts = words::status(found);
                if found.skipped.is_none() && found.failed.is_none() {
                    parts.extend(own::status(&found.own, self.chosen, self.into_mapset && found.changes));
                }
                if self.replaces {
                    parts.push((Tone::Quiet, "replaces the one made earlier".into()));
                }
                parts
            }
            _ if self.checking => vec![(Tone::Quiet, "Checking…".into())],
            _ => Vec::new(),
        }
    }
}

pub(super) fn draw(ui: &mut egui::Ui, row: &Row<'_>, look: &mut Look, at: Playing, sections: &mut Sections) -> Option<Ask> {
    let p = crate::theme::palette();
    let (can_open, open) = (row.on && !row.skipped(), row.on && row.open && !row.skipped());
    let failed = row.on && !row.checking && row.found.is_some_and(|found| found.failed.is_some());
    let edge = match (failed, open) {
        (true, _) => p.error,
        (_, true) => p.accent.gamma_multiply(0.55),
        _ => p.border,
    };
    let mut asked = None;
    ui.push_id(row.path, |ui| {
        card(can_open, edge).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            asked = head(ui, row, can_open, open);
            if open {
                egui::Frame::NONE.inner_margin(egui::Margin { left: 12, right: 12, top: 2, bottom: 12 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;
                    asked = body(ui, row, look, at, sections).or(asked.take());
                });
            }
        });
    });
    asked
}

/// The card of one difficulty, lighter when it is on. Export to osu! has the same.
pub(crate) fn card(on: bool, edge: Color32) -> egui::Frame {
    let p = crate::theme::palette();
    egui::Frame::new().fill(if on { p.chrome } else { p.panel }).stroke(Stroke::new(1.0, edge)).corner_radius(crate::theme::RADIUS_PANEL)
}

fn head(ui: &mut egui::Ui, row: &Row<'_>, can_open: bool, open: bool) -> Option<Ask> {
    let p = crate::theme::palette();
    let stacked = can_open && ui.available_width() < RIGHT_W + 204.;
    let height = if stacked { HEAD_H * 2. } else { HEAD_H };
    let (rect, click) = ui.allocate_exact_size(vec2(ui.available_width(), height), if can_open { Sense::click() } else { Sense::hover() });
    if can_open {
        click.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, format!("Details of {}", row.name)));
        if click.hovered() && !open {
            ui.painter().rect_filled(rect, crate::theme::RADIUS_PANEL, p.hover.gamma_multiply(0.45));
        }
    }
    let mut asked = click.clicked().then_some(Ask::Open(!open));
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let (left, right) =
        if stacked { inner.split_top_bottom_at_y(inner.center().y) } else { inner.split_left_right_at_x(inner.right() - if can_open { RIGHT_W } else { 0.0 }) };

    let mut ui_left = ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::left_to_right(Align::Center)));
    let can_switch = !row.skipped() && row.unavailable.is_none();
    if switch_name_status(&mut ui_left, row.name, &super::name_of(row.path), row.on && !row.skipped(), can_switch, row.status()) {
        asked = Some(Ask::Switch(!row.on));
    }

    if can_open {
        let mut ui_right = ui.new_child(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)));
        chevron(ui_right.painter(), pos2(right.right() - 7.0, right.center().y), open, if click.hovered() { p.text } else { p.secondary });
        ui_right.add_space(26.0);
        let (text, tip) = if row.listening { ("■ Stop", "Stop") } else { ("▶ Listen", "Hear this difficulty as Export would write it") };
        let listen = crate::controls::enabled_ui(&mut ui_right, row.listening || row.current, |ui| small_button(ui, text, row.listening, LISTEN_W)).inner;
        if listen.on_hover_text(tip).clicked() {
            asked = Some(Ask::Listen);
        }
    }
    asked
}

/// What a card starts with. Answers whether the switch was clicked.
pub(crate) fn switch_name_status(ui: &mut egui::Ui, name: &str, file: &str, on: bool, can_switch: bool, parts: Vec<(Tone, String)>) -> bool {
    let p = crate::theme::palette();
    ui.spacing_mut().item_spacing.x = 0.0;
    let switch = crate::controls::enabled_ui(ui, can_switch, |ui| crate::chrome::switch(ui, on)).inner;
    // A near miss would open the card instead: 44 × 32 px take the click.
    let sense = if can_switch { Sense::CLICK } else { Sense::hover() };
    let beside = ui.interact(switch.rect.expand2(vec2(8.0, 8.0)), switch.id.with("beside"), sense);
    switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, can_switch, on, format!("Include {name}")));
    ui.add_space(12.0);
    let mut status = egui::text::LayoutJob::default();
    let mut say = |text: &str, tone: Tone| status.append(text, 0.0, egui::TextFormat::simple(egui::FontId::proportional(12.5), tone.ink()));
    for (i, (tone, text)) in parts.into_iter().enumerate() {
        if i > 0 {
            say(" · ", Tone::Quiet);
        }
        say(&text, tone);
    }
    status.wrap = egui::text::TextWrapping::truncate_at_width((ui.available_width() - 90.0).max(60.0));
    let status = ui.painter().layout_job(status);
    let mut name = egui::text::LayoutJob::simple_singleline(name.into(), crate::theme::semibold(14.0), if on { p.text } else { p.muted });
    name.wrap = egui::text::TextWrapping::truncate_at_width((ui.available_width() - status.size().x - 12.0).max(60.0));
    let name = ui.painter().layout_job(name);
    ui.label(name).on_hover_text(file);
    ui.add_space(12.0);
    if !status.is_empty() {
        ui.label(status);
    }
    switch.clicked() || beside.clicked()
}

/// Points down on a closed row and up on an open one.
fn chevron(painter: &egui::Painter, center: egui::Pos2, up: bool, ink: Color32) {
    if up {
        for side in [-4.0, 4.0] {
            painter.line_segment([center + vec2(side, 2.0), center - vec2(0.0, 2.0)], Stroke::new(1.4, ink));
        }
    } else {
        crate::chrome::chevron(painter, center, true, ink);
    }
}

pub(crate) fn small_button(ui: &mut egui::Ui, label: &str, active: bool, min_width: f32) -> egui::Response {
    icon_button(ui, None, label, active, min_width)
}

/// A small button with `icon` before its label.
pub(super) fn icon_button(ui: &mut egui::Ui, icon: Option<&str>, label: &str, active: bool, min_width: f32) -> egui::Response {
    let p = crate::theme::palette();
    let ink = if active { p.accent_ink } else { p.text };
    let text = ui.painter().layout_no_wrap(label.to_string(), crate::theme::semibold(12.0), ink);
    let width = text.size().x + if icon.is_some() { ICON_W } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(vec2((width + 20.0).max(min_width), 26.0), Sense::click());
    let fill = match (active, response.hovered()) {
        (true, _) => p.accent,
        (_, true) => p.hover,
        _ => p.control,
    };
    let edge = if active || response.hovered() || response.has_focus() { p.accent } else { p.border };
    ui.painter().rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    if let Some(texture) = icon.and_then(|name| crate::chrome::icon(ui.ctx(), name)) {
        let at = egui::Rect::from_center_size(pos2(rect.center().x - width / 2.0 + 7.0, rect.center().y), vec2(14.0, 14.0));
        ui.painter().image(texture.id(), at, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ink);
    }
    let right = rect.center() + vec2(width / 2.0, 0.0);
    ui.painter().galley(right - vec2(text.size().x, text.size().y / 2.0), text, ink);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), active, label));
    response
}

fn body(ui: &mut egui::Ui, row: &Row<'_>, look: &mut Look, at: Playing, sections: &mut Sections) -> Option<Ask> {
    let p = crate::theme::palette();
    let mut asked = None;
    match row.found {
        Some(found) => {
            // While a new check runs the old picture stays, dimmed, so the list does not jump.
            ui.scope(|ui| {
                if row.checking {
                    ui.set_opacity(0.5);
                }
                asked = result(ui, row, found, look, at);
            });
        }
        None => {
            let text = if row.checking { "Checking…" } else { "The check did not finish. The reason is below." };
            ui.label(RichText::new(text).size(12.0).color(p.muted));
        }
    }
    if let Some(mut on) = row.slider_sounds
        && crate::chrome::switch_row(ui, &mut on, crate::hs_labels::EXPORT_SLIDER_AUDIO, true).changed()
    {
        asked = Some(Ask::SliderSounds(on));
    }
    if let Some(diff) = row.changes.filter(|_| !row.checking) {
        file_changes(ui, row.path, diff, sections);
    }
    asked
}

fn result(ui: &mut egui::Ui, row: &Row<'_>, found: &Found, look: &mut Look, at: Playing) -> Option<Ask> {
    let p = crate::theme::palette();
    let mut asked = None;
    if let Some(failed) = &found.failed {
        bar(ui, p.error, |ui| {
            let text = format!("{failed} Switch this difficulty off to export the others.");
            ui.add(egui::Label::new(RichText::new(text).size(12.0).color(on_bar(p.error))).wrap_mode(egui::TextWrapMode::Wrap));
        });
    }
    if !found.timeline.is_empty() {
        asked = hit_timeline::draw(ui, row.name, &found.timeline, look, at).map(|asked| match asked {
            Asked::Seek(ms) => Ask::Seek(ms),
            Asked::Command(command) => Ask::Command(command),
        });
        legend(ui, found);
    }
    if let Some(text) = words::no_object(&found.hits) {
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(p.secondary)).wrap_mode(egui::TextWrapMode::Wrap));
    }
    asked = crate::controls::enabled_ui(ui, row.current, |ui| own::draw(ui, &found.own, row.chosen, found.changes, row.into_mapset))
        .inner
        .map(|asked| match asked {
            own::Ask::Show(ms) => Ask::Show(ms),
            asked => Ask::Own(asked),
        })
        .or(asked);
    for kept in &found.kept {
        asked = kept_bar(ui, kept).map(Ask::Show).or(asked);
    }
    if let Some(extras) = &found.extras {
        ui.add(egui::Label::new(RichText::new(extras).size(12.0).color(p.muted)).wrap_mode(egui::TextWrapMode::Wrap));
    }
    asked
}

/// What the marks mean, for the marks this difficulty has.
fn legend(ui: &mut egui::Ui, found: &Found) {
    let meanings =
        [(Fate::Copied, "copied"), (Fate::Yours, "yours, stays"), (Fate::DoesNotFit, "keeps the sound the map has now"), (Fate::NoObject, "no object here")];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (fate, text) in meanings.into_iter().filter(|(fate, _)| found.timeline.has(*fate)) {
            let (rect, _) = ui.allocate_exact_size(vec2(20.0, 18.0), Sense::hover());
            hit_timeline::paint_mark(ui.painter(), pos2(rect.left() + 8.0, rect.center().y), fate);
            ui.label(RichText::new(text).size(12.0).color(crate::theme::palette().secondary));
            ui.add_space(16.0);
        }
    });
}

/// `ink` as text inside its own `bar` on a card.
pub(crate) fn on_bar(ink: Color32) -> Color32 {
    let card = crate::theme::palette().chrome;
    crate::schemes::text_on(ink, card.lerp_to_gamma(ink, 0.1))
}

/// A tinted band with a coloured edge on the left.
pub(crate) fn bar(ui: &mut egui::Ui, ink: Color32, add: impl FnOnce(&mut egui::Ui)) {
    let frame = egui::Frame::new().fill(ink.gamma_multiply(0.1)).inner_margin(egui::Margin { left: 14, right: 8, top: 6, bottom: 6 });
    let rect = frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        })
        .response
        .rect;
    ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())), crate::theme::RADIUS_MARK, ink);
}

/// One reason, with a button for each time. Answers with the time that was clicked.
fn kept_bar(ui: &mut egui::Ui, kept: &Kept) -> Option<f64> {
    let p = crate::theme::palette();
    let mut picked = None;
    let id = ui.scope_id().with(&kept.text);
    let most = ui.data(|data| data.get_temp(id)).unwrap_or(FIRST_TIMES);
    let more = kept.times.len().saturating_sub(most);
    let mut times = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        for ms in kept.times.iter().take(most) {
            if time_button(ui, *ms) {
                picked = Some(*ms);
            }
        }
        if more > 0 && ui.link(RichText::new(format!("and {more} more")).size(12.0).color(p.secondary)).clicked() {
            ui.data_mut(|data| data.insert_temp(id, most + MORE_TIMES));
        }
    };
    bar(ui, p.warning, |ui| {
        let text = ui.painter().layout_no_wrap(kept.text.clone(), egui::FontId::proportional(12.5), p.text);
        let buttons = kept.times.len().min(most) as f32 * 102.0 + if more > 0 { 80.0 } else { 0.0 };
        if text.size().x + buttons + 12.0 <= ui.available_width() {
            ui.horizontal(|ui| {
                ui.set_min_height(26.0);
                ui.label(text);
                let room = ui.available_width() - buttons;
                ui.add_space(room.max(0.0));
                times(ui);
            });
        } else {
            ui.add(egui::Label::new(RichText::new(&kept.text).size(12.5)).wrap_mode(egui::TextWrapMode::Wrap));
            ui.horizontal_wrapped(times);
        }
    });
    picked
}

pub(super) fn time_button(ui: &mut egui::Ui, ms: f64) -> bool {
    let p = crate::theme::palette();
    let at = words::time(ms);
    let button = egui::Button::new(RichText::new(format!("{at} ›")).monospace().size(11.5).color(p.focus)).min_size(vec2(96.0, 26.0));
    let response = ui.add(button);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Go to {at}")));
    response.on_hover_text("Move the playhead there").clicked()
}

/// "Show file changes (+41 −12)" and, when open, the changed lines.
fn file_changes(ui: &mut egui::Ui, path: &Path, diff: &OsuDiffSummary, sections: &mut Sections) {
    let p = crate::theme::palette();
    if diff.is_empty() {
        let text = if diff.byte_identical { "This file already is as Export would write it." } else { "Only the line endings of this file change." };
        ui.label(RichText::new(text).size(12.0).color(p.muted));
        return;
    }
    let open = sections.is_open(path);
    let text = format!("{} file changes (+{} −{})", if open { "Hide" } else { "Show" }, diff.added, diff.removed);
    if ui.link(RichText::new(text).size(12.0).color(p.accent_text_on(p.chrome))).clicked() {
        sections.toggle(path);
    }
    if open {
        compare_drawer(ui, path, diff, sections);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    /// Every time of a reason can be reached, a part at a time.
    #[test]
    fn and_more_shows_the_other_times() {
        let kept = Kept { text: "60 other objects keep their sound.".into(), times: (0..60).map(|i| f64::from(i) * 1000.0).collect() };
        let theme = |ctx: &egui::Context| crate::theme::apply(ctx);
        let mut harness = Harness::builder().with_size(vec2(760.0, 900.0)).with_context_setup(theme).build_ui(move |ui| _ = kept_bar(ui, &kept));
        harness.run();
        for (shown, more) in [(4, Some("and 56 more")), (44, Some("and 16 more")), (60, None)] {
            assert_eq!(harness.query_all_by_label_contains("Go to ").count(), shown);
            let Some(more) = more else { break };
            harness.get_by_label(more).click();
            harness.run();
        }
        assert!(harness.query_by_label_contains(" more").is_none());
    }
}
