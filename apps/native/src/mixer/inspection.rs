use dawsu_application::{Application, Comparison, ComparisonJob, LimiterPass, MixHit};
use eframe::egui::{self, Align2, Color32, FontId, Stroke};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Inspection {
    pub dips: bool,
    pub compare: bool,
    pass: Option<LimiterPass>,
    generation: u64,
    job: Option<ComparisonJob>,
    pub hidden: [bool; 3],
    pub ready: bool,
    pub band: usize,
    focus: usize,
    message: Option<&'static str>,
    #[cfg(test)]
    pub test_pass: Option<LimiterPass>,
}

impl Inspection {
    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application) {
        if !self.dips && !self.compare {
            return;
        }
        if self.generation != app.document_generation() {
            self.generation = app.document_generation();
            self.pass = None;
            self.job = None;
            self.message = None;
        }
        let mut open = true;
        let screen = ctx.content_rect();
        let width = (screen.width() - 48.).clamp(280., 800.);
        egui::Window::new("Mixer inspection")
            .default_width(width)
            .default_height((screen.height() - 180.).clamp(280., 570.))
            .default_pos(egui::pos2((screen.width() - width) * 0.5, screen.height() * 0.13))
            .collapsible(false)
            .vscroll(true)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_min_width(width.min(360.));
                ui.spacing_mut().item_spacing = egui::vec2(8., 7.);
                ui.horizontal(|ui| {
                    if ui.selectable_label(self.dips, "Master limiter").clicked() {
                        self.dips = true;
                        self.compare = false;
                        self.message = None;
                    }
                    if ui.selectable_label(self.compare, "Source comparison").clicked() {
                        self.compare = true;
                        self.dips = false;
                        self.message = None;
                    }
                });
                ui.separator();
                if self.dips {
                    self.dip_list(ui, app);
                } else {
                    self.sources(ui, app);
                }
                if let Some(message) = self.message {
                    ui.label(message);
                }
            });
        if !open {
            *self = Self::default();
        }
    }

    fn freeze(&mut self, app: &Application, hit: MixHit) {
        self.ready = false;
        self.hidden = [false; 3];
        self.message = None;
        self.dips = false;
        self.compare = true;
        self.job = app.compare_mix_hit(hit).inspect_err(|&e| self.message = Some(e)).ok();
    }

    fn measure(&mut self, app: &mut Application) {
        self.message = None;
        self.focus = 0;
        #[cfg(test)]
        if let Some(pass) = self.test_pass.take() {
            self.pass = Some(pass);
            return;
        }
        self.pass = app.measure_limiter_loop().inspect_err(|&e| self.message = Some(e)).ok();
    }

    fn dip_list(&mut self, ui: &mut egui::Ui, app: &mut Application) {
        let pal = crate::theme::palette();
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Gain reduction").font(crate::theme::semibold(18.)));
            ui.monospace(format!("L  {}    R  {}", time(app.locator_left()), time(app.locator_right())));
            if primary(ui, "Measure one loop") {
                self.measure(app);
            }
        });
        if self.pass.is_none() {
            ui.label("Set L and R, then enable Cycle. Playback starts at L.");
        }
        let Some(pass) = self.pass.as_mut() else { return };
        let trace = pass.gain_trace();
        let dips = match pass.ranked() {
            Ok(None) => {
                ui.label("Measuring master gain reduction…");
                ui.ctx().request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(e) => {
                ui.label(e);
                return;
            }
            Ok(Some(d)) => d,
        };
        if dips.is_empty() {
            ui.label("No dips above 0.1 dB in this loop.");
            return;
        }
        let Some(trace) = trace else {
            ui.ctx().request_repaint();
            return;
        };
        let left = app.locator_left();
        let right = app.locator_right();
        if let Some(index) = timeline(ui, &trace, dips, self.focus, left, right) {
            self.focus = index;
            app.seek(dips[index].ms);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Jump to a dip").font(crate::theme::semibold(15.)));
            ui.weak(format!("{} measured   /   deepest first", dips.len()));
            ui.colored_label(pal.kick, format!("Peak  −{:.1} dB", -20. * dips[0].gain.log10()));
        });
        let mut freeze = None;
        egui::ScrollArea::vertical().id_salt("limiter-rows").max_height(190.).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            for (rank, dip) in dips.iter().enumerate() {
                ui.push_id(rank, |ui| {
                    let selected = self.focus == rank;
                    let fill = if selected {
                        pal.accent.gamma_multiply(0.18)
                    } else if rank % 2 == 0 {
                        pal.control
                    } else {
                        pal.chrome
                    };
                    egui::Frame::new().fill(fill).inner_margin(4.).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            let db = -20. * dip.gain.log10();
                            let label = format!("#{}    {:.3} s    −{:.1} dB", rank + 1, dip.ms / 1000., db);
                            let (r, response) = ui.allocate_exact_size(egui::vec2(190., 26.), egui::Sense::click());
                            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &label));
                            if response.hovered() || response.has_focus() {
                                ui.painter().rect_filled(r, crate::theme::CONTROL, pal.hover);
                            }
                            if selected {
                                ui.painter().vline(r.left(), r.y_range(), Stroke::new(3., pal.accent));
                            }
                            ui.painter().text(
                                r.left_center() + egui::vec2(8., 0.),
                                Align2::LEFT_CENTER,
                                format!("{:02}  {}", rank + 1, time(dip.ms)),
                                FontId::monospace(13.),
                                pal.text,
                            );
                            ui.painter().text(
                                r.right_center() - egui::vec2(4., 0.),
                                Align2::RIGHT_CENTER,
                                format!("−{db:.1} dB"),
                                FontId::monospace(13.),
                                pal.kick,
                            );
                            if response.clicked() {
                                self.focus = rank;
                                app.seek(dip.ms);
                            }
                            for hit in app.nearby_mix_hits(dip.ms) {
                                if ui
                                    .add(egui::Button::new(egui::RichText::new(&hit.name).color(pal.accent)).fill(pal.canvas))
                                    .on_hover_text("Compare this hit with the song and other hits")
                                    .clicked()
                                {
                                    freeze = Some(hit);
                                }
                            }
                        });
                    });
                });
            }
        });
        ui.weak("Jump with a timestamp. Select a nearby sound to compare its first 40 ms.");
        if let Some(hit) = freeze {
            self.freeze(app, hit);
        }
    }

    fn sources(&mut self, ui: &mut egui::Ui, app: &Application) {
        ui.horizontal_wrapped(|ui| {
            let hit = app.selected_mix_hit();
            if crate::controls::enabled_ui(ui, hit.is_some(), |ui| primary(ui, "Freeze 40 ms")).inner
                && let Some(h) = hit.clone()
            {
                self.freeze(app, h);
            }
            if let Some(h) = hit {
                ui.label(format!("{}   ·   {:.3} s", h.name, h.ms / 1000.));
            } else {
                ui.label("Select one hit in the editor.");
            }
            if self.job.is_some() && ui.button("Clear").clicked() {
                self.job = None;
                self.message = None;
            }
        });
        ui.weak("Dry stereo at 1×, after bus gains. Live instruments, inserts and master processing unavailable.");
        let Some(job) = self.job.as_mut() else { return };
        let result = match job.poll(app) {
            Ok(None) => {
                ui.label("Preparing sources…");
                ui.ctx().request_repaint_after(Duration::from_millis(20));
                return;
            }
            Err(e) => {
                ui.label(e);
                return;
            }
            Ok(Some(r)) => r,
        };
        if !self.ready {
            self.band = result.bands[0].iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(i, _)| i);
        }
        self.ready = true;
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(&result.hit.name).font(crate::theme::semibold(18.)));
            ui.monospace(format!("{} – {}    /    40 ms", time(result.hit.ms), time(result.hit.ms + 40.)));
        });
        plot(ui, result, &self.hidden, &mut self.band);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 208.).max(75.);
            crate::controls::slider(ui, &mut self.band, 0..=127, |s| s.show_value(false).text("Inspect frequency"));
            ui.add(egui::Label::new(egui::RichText::new(freq(self.band)).monospace().color(crate::theme::palette().clap)).extend());
        });
        let colors = source_colors();
        let pal = crate::theme::palette();
        let w = ((ui.available_width() - 16.) / 3.).max(188.);
        ui.horizontal_wrapped(|ui| {
            for (i, (name, button)) in [("Hit", "Hear hit"), ("Song", "Hear song"), ("Other hits", "Hear other hits")].into_iter().enumerate() {
                let color = colors[i];
                let muted = self.hidden[i];
                egui::Frame::new()
                    .fill(if muted { pal.chrome } else { color.gamma_multiply(0.08) })
                    .stroke(Stroke::new(1., if muted { pal.border } else { color.gamma_multiply(0.55) }))
                    .corner_radius(crate::theme::RADIUS_PANEL)
                    .inner_margin(8.)
                    .show(ui, |ui| {
                        ui.set_width(w - 19.);
                        ui.vertical(|ui| {
                            if i == 1 && !result.has_song {
                                ui.label("Song unavailable");
                                return;
                            }
                            ui.horizontal(|ui| {
                                let mut on = !muted;
                                crate::chrome::switch_text(ui, &mut on, egui::RichText::new(name).color(if muted { pal.muted } else { color }).strong(), true);
                                self.hidden[i] = !on;
                                let db = result.bands[i][self.band];
                                let level = if db <= -119. { "−∞ dB".into() } else { format!("{db:.1} dB") };
                                ui.label(egui::RichText::new(level).monospace().size(11.));
                            });
                            if ui
                                .add_sized([ui.available_width(), 25.], egui::Button::new(egui::RichText::new(button).color(color)).fill(pal.control))
                                .clicked()
                            {
                                self.message = result.audition(app, i).err();
                            }
                        });
                    });
            }
        });
        ui.weak("Drag the pink marker to compare levels. Overlap alone cannot tell you what is audible.");
    }
}

fn primary(ui: &mut egui::Ui, text: &str) -> bool {
    let p = crate::theme::palette();
    ui.add(egui::Button::new(egui::RichText::new(text).color(p.accent_ink).strong()).fill(p.accent).min_size(egui::vec2(136., 28.))).clicked()
}
fn time(ms: f64) -> String {
    let n = ms.round() as u64;
    format!("{:02}:{:02}.{:03}", n / 60000, (n / 1000) % 60, n % 1000)
}
fn source_colors() -> [Color32; 3] {
    let p = crate::theme::palette();
    [p.cycle, p.teal, p.hat]
}
fn freq(index: usize) -> String {
    let hz = 20. * 1000f32.powf(index as f32 / 127.);
    if hz >= 1000. { format!("{:.2} kHz", hz / 1000.) } else { format!("{hz:.0} Hz") }
}

fn area(p: &egui::Painter, points: Vec<egui::Pos2>, base: f32, color: Color32) {
    let mut mesh = egui::Mesh::default();
    for (i, &point) in points.iter().enumerate() {
        mesh.colored_vertex(point, color.gamma_multiply(0.22));
        mesh.colored_vertex(egui::pos2(point.x, base), color.gamma_multiply(0.045));
        let k = 2 * i as u32;
        if k >= 2 {
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k, k - 1, k + 1);
        }
    }
    p.add(mesh);
    p.add(egui::Shape::line(points, Stroke::new(1.7, color)));
}

fn tag(p: &egui::Painter, center: egui::Pos2, text: String, color: Color32, bright: bool) {
    let pal = crate::theme::palette();
    let r = egui::Rect::from_center_size(center, egui::vec2(12. + 7. * text.len() as f32, 21.));
    p.rect_filled(r, crate::theme::CONTROL, if bright { color } else { pal.chrome });
    p.rect_stroke(r, crate::theme::CONTROL, Stroke::new(1., color), egui::StrokeKind::Inside);
    p.text(center, Align2::CENTER_CENTER, text, FontId::monospace(12.), if bright { pal.accent_ink } else { color });
}

fn timeline(ui: &mut egui::Ui, trace: &[f32], dips: &[dawsu_application::LimiterDip], focus: usize, left: f64, right: f64) -> Option<usize> {
    let pal = crate::theme::palette();
    let (r, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 188.), egui::Sense::click());
    let p = ui.painter();
    p.rect_filled(r, crate::theme::RADIUS_PANEL, pal.canvas);
    let g = egui::Rect::from_min_max(r.min + egui::vec2(42., 14.), r.max - egui::vec2(28., 38.));
    let depth = (-20. * dips[0].gain.log10() * 1.25).ceil().max(1.);
    let x = |ms: f64| g.left() + g.width() * ((ms - left) / (right - left).max(0.001)) as f32;
    let y = |gain: f32| g.top() + g.height() * (-20. * gain.log10() / depth).clamp(0., 1.);
    for k in 0..=4 {
        let f = k as f32 / 4.;
        let v = g.top() + g.height() * f;
        p.hline(g.x_range(), v, Stroke::new(1., pal.major));
        p.text(
            egui::pos2(g.left() - 6., v),
            Align2::RIGHT_CENTER,
            if k == 0 { "dB".into() } else { format!("−{:.1}", depth * f) },
            FontId::monospace(11.),
            pal.secondary,
        );
        if g.width() > 400. || k % 2 == 0 {
            let at = left + (right - left) * f as f64;
            p.text(egui::pos2(x(at), r.bottom() - 13.), Align2::CENTER_CENTER, format!("{:.3}s", at / 1000.), FontId::monospace(11.), pal.secondary);
        }
    }
    let points = trace.iter().enumerate().map(|(i, &gain)| egui::pos2(g.left() + g.width() * i as f32 / (trace.len() - 1) as f32, y(gain))).collect();
    area(p, points, g.top(), pal.kick);
    let mut labels = Vec::new();
    for (rank, dip) in dips.iter().enumerate() {
        let cx = x(dip.ms);
        let active = rank == focus;
        if active {
            p.vline(cx, g.y_range(), Stroke::new(1.3, pal.clap));
        }
        p.circle_filled(egui::pos2(cx, y(dip.gain)), 3., pal.kick);
        if labels.iter().all(|other: &f32| (*other - cx).abs() > 60.) {
            labels.push(cx);
            tag(p, egui::pos2(cx, y(dip.gain) + 14.), format!("−{:.1}", -20. * dip.gain.log10()), pal.kick, active);
        }
    }
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        return dips.iter().enumerate().min_by(|a, b| (x(a.1.ms) - pos.x).abs().total_cmp(&(x(b.1.ms) - pos.x).abs())).map(|(i, _)| i);
    }
    None
}

fn plot(ui: &mut egui::Ui, c: &Comparison, hidden: &[bool; 3], band: &mut usize) {
    let (r, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 230.), egui::Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Inspect spectrum"));
    let p = ui.painter();
    let pal = crate::theme::palette();
    p.rect_filled(r, crate::theme::RADIUS_PANEL, pal.canvas);
    let g = egui::Rect::from_min_max(r.min + egui::vec2(46., 18.), r.max - egui::vec2(30., 28.));
    let y = |db: f32| g.top() + g.height() * (-db / 90.).clamp(0., 1.);
    for db in [0, -15, -30, -45, -60, -75, -90] {
        p.hline(g.x_range(), y(db as f32), Stroke::new(1., pal.major));
        p.text(
            egui::pos2(g.left() - 6., y(db as f32)),
            Align2::RIGHT_CENTER,
            if db == 0 { "dBFS".into() } else { db.to_string() },
            FontId::monospace(11.),
            pal.secondary,
        );
    }
    for (i, (hz, name)) in
        [(20_f32, "20 Hz"), (70., "70"), (250., "250"), (1000., "1k"), (2500., "2.5k"), (6000., "6k"), (20000., "20k")].into_iter().enumerate()
    {
        if g.width() < 400. && i % 2 != 0 {
            continue;
        }
        let x = g.left() + g.width() * (hz / 20.).log10() / 3.;
        p.vline(x, g.y_range(), Stroke::new(1., pal.major));
        p.text(egui::pos2(x, g.bottom() + 6.), Align2::CENTER_TOP, name, FontId::monospace(12.), pal.secondary);
    }
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        *band = (127. * ((pos.x - g.left()) / g.width()).clamp(0., 1.)).round() as usize;
    }
    let x = |k: usize| g.left() + g.width() * k as f32 / 127.;
    let colors = source_colors();
    for i in [2, 1, 0] {
        if hidden[i] || (i == 1 && !c.has_song) {
            continue;
        }
        let points = c.bands[i].iter().enumerate().map(|(k, &v)| egui::pos2(x(k), y(v))).collect();
        area(p, points, g.bottom(), colors[i]);
    }
    let cx = x(*band);
    p.vline(cx, g.y_range(), Stroke::new(1.3, pal.clap));
    for i in 0..3 {
        if !hidden[i] && c.bands[i][*band] > -90. {
            let at = egui::pos2(cx, y(c.bands[i][*band]));
            p.circle_filled(at, 5., pal.canvas);
            p.circle_filled(at, 3.5, colors[i]);
        }
    }
    tag(p, egui::pos2(cx.clamp(r.left() + 45., r.right() - 45.), g.top() + 4.), freq(*band), pal.clap, true);
}
