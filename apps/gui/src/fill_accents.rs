use crate::{chrome, controls, theme, transport::clock};
use dawsu_application::{
    Application,
    drum_view::DrumView,
    fill_accents::{Draft, Gesture},
};
use eframe::egui::{self, Key};

#[derive(Default)]
pub(crate) struct Panel {
    request: Option<Gesture>,
    draft: Option<Draft>,
    error: Option<String>,
    page: usize,
    first: usize,
}
const KEYS: [Key; 4] = [Key::A, Key::S, Key::D, Key::F];

impl Panel {
    pub fn actions(&mut self, ui: &mut egui::Ui, app: &mut Application, busy: bool, drums: bool, single: bool) {
        ui.horizontal_wrapped(|ui| {
            let stopped = !busy && !app.is_playing() && !app.tap_recording_armed() && !app.midi_recorder_armed();
            use crate::inspector::button;
            if drums && button(ui, stopped, "Play a fill").on_disabled_hover_text("Stop playback and recording first.").clicked() {
                self.request = Some(Gesture::Fill);
            }
            if button(ui, stopped, "Rotate accents").on_disabled_hover_text("Stop playback and recording first.").clicked() {
                self.request = Some(Gesture::Accents);
            }
            crate::hit_tail::rules_button(ui, app, busy);
            if single
                && button(ui, stopped && app.hit_tail().is_none() && app.cutoff_draft().is_none(), "Shorten hit…").clicked()
                && let Err(error) = app.open_hit_tail()
            {
                app.set_error(Some(error));
            }
        });
    }

    pub fn open(&self) -> bool {
        self.draft.is_some()
    }
    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application, drums: &DrumView, blocked: bool) {
        if let Some(gesture) = self.request.take() {
            *self = Self::default();
            match Draft::start(app, drums, gesture) {
                Ok(draft) => self.draft = Some(draft),
                Err(message) => {
                    app.set_error(Some(message));
                    return;
                }
            }
        }
        let Some(draft) = self.draft.as_mut() else { return };
        if blocked {
            return;
        }
        let fill = draft.gesture() == Gesture::Fill;
        let (title, action) = if fill { ("Play a fill", "Apply fill") } else { ("Rotate accents", "Apply accents") };
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        if fill && !ctx.text_edit_focused() && !egui::Popup::is_any_open(ctx) && ctx.input(|i| i.focused) {
            let mut keys = vec![];
            ctx.input_mut(|input| {
                input.events.retain(|e| {
                    if let egui::Event::Key { key, pressed: true, modifiers, repeat, .. } = e
                        && modifiers.is_none()
                        && (*key == Key::Space || KEYS.contains(key))
                    {
                        if !repeat {
                            keys.push(*key);
                        }
                        return false;
                    }
                    true
                })
            });
            for key in keys {
                if draft.progress() < draft.times().len() {
                    let pad = KEYS.iter().position(|k| *k == key).map(|p| self.page * 4 + p);
                    self.error = draft.choose(app, drums, pad).err();
                }
            }
        }
        chrome::modal_frame(ctx, chrome::ModalSpec::new("selection-performance", title, 828.), &mut open, |dialog| {
            dialog.body(|ui| {
                let max_h = (ctx.content_rect().height() - 162.).max(105.);
                egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                    strip(ui, draft, self.page, &mut self.first);
                    ui.add_space(4.);
                    if fill {
                        if let Some(index) = pads(ui, draft, &mut self.page) {
                            self.error = draft.choose(app, drums, index).err();
                        }
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong("Rotate volumes");
                            if chrome::secondary_button(ui, "Earlier", true).clicked() {
                                draft.turn(-1);
                            }
                            if chrome::secondary_button(ui, "Later", true).clicked() {
                                draft.turn(1);
                            }
                            ui.colored_label(theme::palette().teal, egui::RichText::new(format!("{:+}", draft.offset())).monospace().strong());
                            if chrome::secondary_button(ui, "Original", draft.offset() != 0).clicked() {
                                draft.reset();
                            }
                        });
                    }
                    if let Some(message) = draft.ready(app, drums).err().or_else(|| self.error.clone()) {
                        ui.colored_label(theme::palette().warning, message);
                    } else if !fill {
                        ui.weak("Pin a number to keep its volume. The other volumes wrap around.");
                    } else if draft.progress() < draft.times().len() {
                        ui.weak("Choose a pad for the outlined hit. Space keeps its sound.");
                    } else {
                        ui.colored_label(theme::palette().teal, "Ready to apply. Times and volumes stay the same.");
                    }
                });
            });
            dialog.footer(|ui| {
                if fill && chrome::secondary_button(ui, "Back", draft.progress() > 0).clicked() {
                    draft.back();
                    self.error = None;
                }
                if fill && ui.available_width() > 365. && chrome::secondary_button(ui, "Start over", draft.progress() > 0).clicked() {
                    draft.reset();
                    self.error = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    apply = chrome::primary_button(ui, action, draft.ready(app, drums) == Ok(true)).clicked();
                    cancel = chrome::secondary_button(ui, "Cancel", true).clicked();
                });
            });
        });
        if apply && open && !cancel {
            self.error = draft.apply(app, drums).err();
            open = self.error.is_some();
        }
        if !open || cancel {
            *self = Self::default();
            if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
        }
    }
}

use crate::map_scene::paint::diamond;
use egui::{Align2, Color32, FontId, Rect, Stroke, StrokeKind, pos2, vec2};

fn colour(i: usize) -> Color32 {
    let p = theme::palette();
    [p.kick, p.percussion, p.teal, p.hat, p.error, p.accent, p.clap][i % 7]
}

fn pads(ui: &mut egui::Ui, draft: &Draft, page: &mut usize) -> Option<Option<usize>> {
    let mut picked = None;
    let count = draft.times().len();
    let next = draft.progress();
    let pages = draft.pads().len().div_ceil(4);
    let p = theme::palette();
    ui.horizontal_wrapped(|ui| {
        ui.strong("Play through selection");
        if next < count {
            ui.colored_label(p.clap, format!("Hit {} of {count}", next + 1));
            ui.monospace(clock(draft.times()[next]));
            ui.label(format!("{}%", draft.level(next)));
        } else {
            ui.colored_label(p.teal, format!("All {count} hits chosen"));
        }
        if pages > 1 {
            if controls::add_enabled(ui, *page > 0, egui::Button::new("‹")).clicked() {
                *page -= 1;
            }
            ui.label(format!("Rows {} / {pages}", *page + 1));
            if controls::add_enabled(ui, *page + 1 < pages, egui::Button::new("›")).clicked() {
                *page += 1;
            }
        }
        if controls::add_enabled(ui, next < count, egui::Button::new("Skip  ·  Space")).clicked() {
            picked = Some(None);
        }
    });
    if pages == 0 {
        ui.label("Assign samples in Drum Map Setup to choose sounds.");
    }
    let columns = if ui.available_width() < 520. { 2 } else { 4 };
    let width = (ui.available_width() - ui.spacing().item_spacing.x * (columns - 1) as f32) / columns as f32;
    ui.horizontal_wrapped(|ui| {
        for (i, pad) in draft.pads().iter().skip(*page * 4).take(4).enumerate() {
            let index = *page * 4 + i;
            let ink = if pad.reason().is_none() { colour(index) } else { p.muted };
            let key = KEYS[i].name();
            let button = egui::Button::new("").min_size(vec2(width, 44.)).fill(p.control).stroke(Stroke::new(1., p.border));
            let response = controls::add_enabled(ui, next < count && pad.reason().is_none(), button);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), format!("{key}   {}", pad.name)));
            let r = response.rect;
            let painter = ui.painter().with_clip_rect(r.shrink(1.));
            if response.hovered() || response.has_focus() {
                painter.rect_stroke(r.shrink(1.), theme::RADIUS_SMALL, Stroke::new(1., ink), StrokeKind::Inside);
            }
            let badge = Rect::from_center_size(pos2(r.left() + 19., r.center().y), vec2(23., 23.));
            painter.rect_filled(badge, theme::RADIUS_SMALL, p.panel);
            painter.text(badge.center(), Align2::CENTER_CENTER, key, FontId::monospace(13.), ink);
            diamond(&painter, pos2(r.left() + 44., r.center().y), 6., ink, Stroke::new(1., p.canvas));
            let y = r.center().y;
            let text = painter.layout_no_wrap(pad.name.clone(), theme::semibold(13.), p.text);
            let area = Rect::from_min_max(pos2(r.left() + 56., r.top()), pos2(r.right() - 4., r.bottom()));
            painter.with_clip_rect(area).galley(pos2(area.left(), y - text.size().y * 0.5 - if pad.reason().is_some() { 8. } else { 0. }), text, p.text);
            if let Some(reason) = pad.reason() {
                painter.text(pos2(area.left(), y + 8.), Align2::LEFT_CENTER, reason, FontId::proportional(11.), p.muted);
            }
            if response.clicked() {
                picked = Some(Some(index));
            }
            response.on_hover_text(format!("{} · {}", pad.name, pad.reason().unwrap_or("Choose and preview")));
        }
    });
    picked
}

fn bar(painter: &egui::Painter, x: f32, bottom: f32, height: f32, level: i32, ink: Color32) {
    let h = ((height - 21.) * level as f32 / 100.).max(1.);
    painter.rect_filled(Rect::from_min_size(pos2(x - 5., bottom - h), vec2(10., h)), theme::RADIUS_MARK, ink);
    painter.text(pos2(x, bottom - h - 2.), Align2::CENTER_BOTTOM, level.to_string(), FontId::monospace(11.), theme::palette().text);
}

fn strip(ui: &mut egui::Ui, draft: &mut Draft, page: usize, first: &mut usize) {
    let p = theme::palette();
    let fill = draft.gesture() == Gesture::Fill;
    let count = draft.times().len();
    let width = ui.available_width();
    let labels = (width * 0.19).clamp(82., 142.);
    let capacity = (((width - labels) / 42.) as usize).max(1);
    let focus = draft.progress().min(count - 1);
    if fill {
        *first = focus.saturating_sub(capacity / 2).min(count.saturating_sub(capacity));
    }
    *first = (*first).min(count.saturating_sub(capacity));
    if count > capacity && !fill {
        ui.horizontal(|ui| {
            if controls::add_enabled(ui, *first > 0, egui::Button::new("‹")).clicked() {
                *first = first.saturating_sub(capacity);
            }
            ui.label(format!("Hits {}–{} of {count}", *first + 1, (*first + capacity).min(count)));
            if controls::add_enabled(ui, *first + capacity < count, egui::Button::new("›")).clicked() {
                *first = (*first + capacity).min(count - capacity);
            }
        });
    }
    let range = *first..(*first + capacity).min(count);
    let mut rows: Vec<_> = if fill { (page * 4..(page * 4 + 4).min(draft.pads().len())).collect() } else { vec![draft.source_row(0)] };
    if fill {
        for i in range.clone() {
            for row in std::iter::once(draft.target_row(i)).chain(draft.neighbours(i).iter().copied()) {
                if !rows.contains(&row) {
                    rows.push(row);
                }
            }
        }
    }
    let compact = ui.ctx().content_rect().height() < 650.;
    let rh = if compact { 24. } else { 32. };
    let vh = if compact { 59. } else { 86. };
    let height = 24. + rh * rows.len() as f32 + if fill { vh } else { 2. * vh + 38. };
    let (r, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    let painter = ui.painter().clone();
    let left = r.left() + labels;
    let top = r.top() + 24.;
    let bottom = top + rh * rows.len() as f32;
    painter.rect_filled(r, theme::RADIUS_PANEL, p.canvas);
    let label = |y: f32, name: &str| {
        let clip = Rect::from_min_max(r.min, pos2(left - 6., r.bottom()));
        painter.with_clip_rect(clip).text(pos2(r.left() + 12., y), Align2::LEFT_CENTER, name, theme::semibold(12.), p.secondary);
    };
    label(r.top() + 12., "Hit");
    for (j, &row) in rows.iter().enumerate() {
        let y = top + j as f32 * rh;
        let tint = if fill { colour(row) } else { p.teal };
        painter.rect_filled(Rect::from_min_size(pos2(r.left(), y), vec2(width, rh)), 0., tint.gamma_multiply(0.13));
        painter.rect_filled(Rect::from_min_size(pos2(r.left(), y), vec2(3., rh)), 0., tint);
        painter.hline(r.x_range(), y, Stroke::new(1., p.border));
        label(y + rh * 0.5, draft.row_name(row).trim_end_matches(".wav"));
    }
    painter.rect_filled(Rect::from_min_size(pos2(left, bottom), vec2(width - labels, vh)), 0., p.control);
    label(bottom + vh * 0.5, if fill { "Volume %" } else { "Original %" });
    if !fill {
        painter.rect_filled(Rect::from_min_size(pos2(left, bottom + vh), vec2(width - labels, vh)), 0., p.teal.gamma_multiply(0.12));
        label(bottom + 1.5 * vh, "Preview %");
        label(r.bottom() - 19., "Pin hits");
    }
    painter.vline(left, r.y_range(), Stroke::new(1., p.major));
    let span = draft.times()[range.end - 1] - draft.times()[range.start];
    let room = width - labels;
    let inset = (room / range.len() as f32 * 0.5).min(42.);
    let mut toggle = None;
    for (j, i) in range.clone().enumerate() {
        let fraction = if range.len() == 1 { 0.5 } else { j as f32 / (range.len() - 1) as f32 };
        let position = if span > 0. && fill {
            let time = ((draft.times()[i] - draft.times()[range.start]) / span) as f32;
            let min_space = (32. * (range.len() - 1) as f32 / (room - 2. * inset)).clamp(0., 1.);
            fraction * min_space + time * (1. - min_space)
        } else {
            fraction
        };
        let x = left + inset + position * (room - 2. * inset);
        let current = fill && i == draft.progress();
        let pinned = !fill && draft.pinned(i);
        if current || pinned {
            let tint = if current { p.clap } else { p.kick };
            let col = Rect::from_center_size(pos2(x, r.center().y), vec2(32., r.height()));
            painter.rect_filled(col, theme::RADIUS_MARK, tint.gamma_multiply(0.12));
            painter.rect_stroke(col, theme::RADIUS_MARK, Stroke::new(1., tint.gamma_multiply(0.6)), StrokeKind::Inside);
        }
        painter.vline(x, top..=r.bottom(), Stroke::new(1., p.major));
        painter.text(
            pos2(x, r.top() + 12.),
            Align2::CENTER_CENTER,
            (i + 1).to_string(),
            FontId::monospace(12.),
            if current || pinned { p.kick } else { p.secondary },
        );
        let target = draft.target_row(i);
        for (j, &row) in rows.iter().enumerate() {
            if row != target && !draft.neighbours(i).contains(&row) {
                continue;
            }
            let point = pos2(x, top + (j as f32 + 0.5) * rh);
            let ink = if fill { colour(row) } else { p.teal };
            if current && row == target {
                diamond(&painter, point, 11., p.canvas, Stroke::new(2., p.clap));
            }
            diamond(&painter, point, 7.5, ink, Stroke::new(1.5, p.canvas));
        }
        bar(&painter, x, bottom + vh, vh, draft.level(i), if fill { colour(target) } else { p.muted });
        if !fill {
            bar(&painter, x, bottom + 2. * vh, vh, draft.projected(i), p.teal);
            let pin = Rect::from_center_size(pos2(x, r.bottom() - 19.), vec2(28., 24.));
            let response = ui.interact(pin, ui.scope_id().with(("pin", i)), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Pin {}", i + 1)));
            let bg = if pinned {
                p.kick
            } else if response.hovered() {
                p.hover
            } else {
                p.control
            };
            painter.rect_filled(pin, theme::RADIUS_SMALL, bg);
            painter.rect_stroke(pin, theme::RADIUS_SMALL, Stroke::new(1., if response.has_focus() { p.focus } else { p.major }), StrokeKind::Inside);
            painter.text(pin.center(), Align2::CENTER_CENTER, (i + 1).to_string(), theme::semibold(12.), if pinned { p.accent_ink } else { p.text });
            if response.clicked() {
                toggle = Some(i);
            }
            response.on_hover_text(format!("{} · {}%", clock(draft.times()[i]), draft.level(i)));
        }
    }
    painter.rect_stroke(r, theme::RADIUS_PANEL, Stroke::new(1., p.border), StrokeKind::Inside);
    if let Some(i) = toggle {
        draft.toggle(i);
    }
}
