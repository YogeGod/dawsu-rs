//! The selected working copy is the only destination the footer describes.
use super::{Results, Row};
use crate::theme;
use dawsu_foundation::display_path;
use eframe::egui::{self, Align2, Color32, FontId, RichText, Stroke, pos2, vec2};
use std::path::Path;

#[derive(Default)]
pub(super) struct List {
    selected: usize,
    page: usize,
    hide_names: bool,
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
fn compact(path: &Path) -> String {
    let parent = path.parent().map(name).unwrap_or_default();
    if parent.is_empty() { name(path) } else { format!("{parent} / {}", name(path)) }
}
fn clock(ms: f64) -> String {
    let ms = ms.round() as u64;
    format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}
fn primary(text: &str) -> egui::Button<'static> {
    let p = theme::palette();
    egui::Button::new(RichText::new(text).strong().color(p.accent_ink)).fill(p.accent).min_size(vec2(76., 29.))
}
fn waveform(ui: &mut egui::Ui, peaks: &[f32]) {
    let p = theme::palette();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), egui::Sense::hover());
    let paint = ui.painter();
    paint.rect_filled(rect, theme::RADIUS_SMALL, p.canvas);
    paint.rect_stroke(rect, theme::RADIUS_SMALL, Stroke::new(1., p.border), egui::StrokeKind::Inside);
    let wave = rect.shrink(8.);
    let mid = wave.center().y;
    if peaks.is_empty() {
        paint.text(wave.center(), Align2::CENTER_CENTER, "No waveform preview", FontId::proportional(12.), p.muted);
        return;
    }
    let step = wave.width() / peaks.len() as f32;
    paint.hline(wave.x_range(), mid, Stroke::new(1., p.kick.gamma_multiply(0.55)));
    for (i, amp) in peaks.iter().enumerate() {
        let x = wave.left() + step * (i as f32 + 0.5);
        let half = (amp.clamp(0., 1.) * wave.height() * 0.5).max(0.6);
        paint.vline(x, mid - half..=mid + half, Stroke::new((step * 0.78).max(1.), p.kick));
    }
    response.on_hover_text("Sample waveform · first 480,000 frames at most");
}
fn reason(row: &Row, source: &Path) -> (&'static str, Color32) {
    let p = theme::palette();
    if let Some((kind, file)) = &row.first_use {
        if kind.starts_with("Layer") {
            return ("Layer · exact", p.play);
        }
        if kind.starts_with("Storyboard") {
            return ("Storyboard · exact", p.play);
        }
        if kind.contains("staged") {
            return ("Staged · exact", p.play);
        }
        if !Path::new(file).file_name().is_some_and(|n| source.file_name().is_some_and(|s| s.eq_ignore_ascii_case(n))) {
            return ("Renamed · exact", p.play);
        }
        return ("Exact match", p.play);
    }
    if row.exact_file {
        ("Unused here", p.secondary)
    } else if row.details.starts_with("Different") {
        ("Different audio", p.kick)
    } else if row.details.starts_with("Exported") {
        ("Exported only", p.kick)
    } else {
        ("Unverified", p.warning)
    }
}
fn line(ui: &mut egui::Ui, row: &Row, sample: Option<&Path>, selected: bool, index: usize) -> egui::Response {
    let p = theme::palette();
    let filename = name(&row.path);
    let (title, detail, right, sub, color) = if let Some(source) = sample {
        let (reason, ink) = reason(row, source);
        let file = row.first_use.as_ref().map(|(_, n)| n.clone()).unwrap_or_else(|| row.details.lines().next().unwrap_or_default().to_owned());
        (format!("{}  ·  {}", row.title, row.difficulty), file, row.first_ms.map(clock).unwrap_or_else(|| "—".into()), reason.to_owned(), ink)
    } else {
        let date = row
            .modified
            .map(|m| crate::crash::format_utc_timestamp(m).chars().take(16).collect::<String>().replace('T', " ") + " UTC")
            .unwrap_or_else(|| "Date unknown".into());
        let folder = row.path.parent().map(name).unwrap_or_default();
        (filename.clone(), format!("{folder}   /   {}", row.title), row.difficulty.clone(), date, p.secondary)
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 53.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, if sample.is_some() { format!("{title} · {detail} · {right} · {sub}") } else { filename.clone() })
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let paint = ui.painter();
    if selected {
        paint.rect_filled(rect, 0., p.accent_mark().gamma_multiply(0.18));
        paint.rect_filled(egui::Rect::from_min_size(rect.min, vec2(3., rect.height())), 0., p.accent_mark());
    } else if response.hovered() {
        paint.rect_filled(rect, 0., p.hover);
    }
    if response.has_focus() {
        paint.rect_stroke(rect, theme::RADIUS_MARK, Stroke::new(1., p.focus), egui::StrokeKind::Inside);
    }
    let narrow = rect.width() < 520.;
    let right_x = rect.right() - 12.;
    let split = right_x
        - if sample.is_some() {
            122.
        } else if narrow {
            106.
        } else {
            160.
        };
    let mut left = rect.left() + 12.;
    if sample.is_none() {
        let c = pos2(left + 5., rect.center().y);
        let ink = if dawsu_application::project_file::is_project_file(&row.path) { [p.hat, p.accent_mark(), p.clap][index % 3] } else { p.teal };
        paint.add(egui::Shape::convex_polygon(vec![c + vec2(-5., 0.), c + vec2(0., -5.), c + vec2(5., 0.), c + vec2(0., 5.)], ink, Stroke::NONE));
        left += 20.;
    }
    let side = paint.with_clip_rect(rect.intersect(egui::Rect::from_min_max(pos2(split, rect.top()), rect.max)));
    let body = paint.with_clip_rect(rect.intersect(egui::Rect::from_min_max(rect.min, pos2(split - 6., rect.bottom()))));
    body.text(pos2(left, rect.top() + 17.), Align2::LEFT_CENTER, title, FontId::proportional(14.), p.text);
    body.text(pos2(left, rect.top() + 36.), Align2::LEFT_CENTER, detail, FontId::proportional(12.), p.secondary);
    side.text(
        pos2(right_x, rect.top() + 17.),
        Align2::RIGHT_CENTER,
        right,
        if sample.is_some() { FontId::monospace(14.) } else { FontId::proportional(13.) },
        p.text,
    );
    if !narrow || sample.is_some() {
        side.text(pos2(right_x, rect.top() + 36.), Align2::RIGHT_CENTER, sub, FontId::proportional(11.), color);
    }
    response.on_hover_text(display_path(&row.path))
}

impl List {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, results: &Results, sample: Option<&Path>, enabled: bool) -> Option<Row> {
        let p = theme::palette();
        if sample.is_some() {
            waveform(ui, &results.peaks);
            ui.horizontal_wrapped(|ui| {
                let count = results.confirmed;
                ui.colored_label(p.secondary, format!("{count} confirmed  ·  {} checked  ·  {} skipped", results.checked, results.skipped.len()));
                let mut names = !self.hide_names;
                if crate::chrome::switch_row(ui, &mut names, "Show name matches", true).changed() {
                    self.hide_names = !names;
                    self.page = 0;
                    self.selected = 0;
                }
            });
        }
        let count = if self.hide_names { results.exact } else { results.rows.len() };
        ui.horizontal_wrapped(|ui| {
            ui.strong(if sample.is_some() { "Where this sound appears" } else { "Working copies" });
            if sample.is_none() {
                ui.weak(format!("{} checked   ·   {} skipped", results.checked, results.skipped.len()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{count} {}", if count == 1 { "result" } else { "results" })).monospace().color(p.accent_text()));
            });
        });
        if !results.skipped.is_empty() {
            ui.collapsing("Skipped files", |ui| {
                egui::ScrollArea::vertical().id_salt("skips").max_height(90.).show(ui, |ui| {
                    for message in results.skipped.iter().take(100) {
                        ui.label(message);
                    }
                });
            });
        }
        if count == 0 {
            ui.weak("No matches in these locations.");
            return None;
        }
        let items = &results.rows[(self.page * 40).min(count)..((self.page + 1) * 40).min(count)];
        if items.is_empty() {
            self.page = 0;
            return None;
        }
        self.selected = self.selected.min(items.len() - 1);
        let height = (ui.ctx().content_rect().height() - if sample.is_some() { 445. } else { 345. }).clamp(100., 300.);
        let mut open = false;
        egui::Frame::new().fill(p.panel).stroke(Stroke::new(1., p.border)).corner_radius(theme::RADIUS_PANEL).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                for (i, row) in items.iter().enumerate() {
                    let response = ui.push_id((self.page, i), |ui| line(ui, row, sample, self.selected == i, i)).inner;
                    if response.clicked() {
                        self.selected = i;
                    }
                    if response.double_clicked() {
                        open = true
                    }
                }
            });
        });
        if count > 40 {
            ui.horizontal(|ui| {
                if crate::controls::add_enabled(ui, self.page > 0, egui::Button::new("Previous")).clicked() {
                    self.page -= 1;
                    self.selected = 0;
                }
                ui.label(format!("Page {} of {}", self.page + 1, count.div_ceil(40)));
                if crate::controls::add_enabled(ui, (self.page + 1) * 40 < count, egui::Button::new("Next")).clicked() {
                    self.page += 1;
                    self.selected = 0;
                }
            });
        }
        let row = &items[self.selected];
        egui::Frame::new().fill(p.panel).stroke(Stroke::new(1., p.border)).corner_radius(theme::RADIUS_PANEL).inner_margin(12.).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong(if sample.is_some() { "Selected copy" } else { "Ctrl+S writes here" });
                ui.label(RichText::new(compact(&row.path)).monospace().color(p.secondary)).on_hover_text(display_path(&row.path));
                if ui.small_button("Copy full path").on_hover_text(display_path(&row.path)).clicked() {
                    ui.ctx().copy_text(display_path(&row.path))
                }
            });
            if let Some(source) = sample {
                let (why, color) = reason(row, source);
                ui.colored_label(color, why);
                ui.label(&row.details);
            } else if dawsu_application::project_file::is_project_file(&row.path) {
                ui.colored_label(p.accent_text(), "This project only");
                ui.weak("Export to osu! has a separate destination.");
            } else {
                ui.weak("Saves this difficulty in the mapset folder.");
            }
            let label = row.first_ms.map_or_else(|| "Open this copy".to_owned(), |ms| format!("Jump to {}", clock(ms)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::controls::add_enabled(ui, enabled, primary(&label)).clicked() {
                    open = true
                }
            });
        });
        (enabled && open).then(|| row.clone())
    }
}
pub(super) fn search(ui: &mut egui::Ui) -> bool {
    ui.add(primary("Search")).clicked()
}
