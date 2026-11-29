//! dawsu-native: dawsu! with a native egui UI, built beside the Tauri app until it covers every
//! feature (rust/DECISIONS.md ADR-002, ADR-003; rust/MAP.md). W0-1: open a map, see its hitsound
//! lanes, play it.
//!
//! `dawsu-native [path/to/map.osu]`

mod lanes;
mod theme;
mod timeline;
mod transport;

use dawsu_application::Application;
use eframe::egui;
use std::path::PathBuf;
use std::time::Duration;

fn main() -> eframe::Result {
    let mut app = Application::new();
    if let Some(map) = std::env::args_os().nth(1) {
        app.request_open(PathBuf::from(map));
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("dawsu!").with_inner_size([1600.0, 900.0]),
        ..Default::default()
    };
    eframe::run_native("dawsu!", options, Box::new(|cc| {
        theme::apply(&cc.egui_ctx);
        Ok(Box::new(Native { app, view: timeline::View::default(), lanes: timeline::Lanes::default(), song: timeline::Song::default(), rows_for: None, transport: transport::Transport::default(), last_playhead: 0.0 }))
    }))
}

struct Native {
    app: Application,
    view: timeline::View,
    /// The lanes and song row of the open map, rebuilt when another map opens.
    lanes: timeline::Lanes,
    song: timeline::Song,
    rows_for: Option<PathBuf>,
    transport: transport::Transport,
    last_playhead: f64,
}

impl eframe::App for Native {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.app.poll();
        let path = self.app.document().map(|d| d.path.clone());
        if path != self.rows_for {
            self.lanes = timeline::lanes(&self.app);
            self.song = timeline::song(&self.app);
            self.rows_for = path;
            // Open where the hits start, not at 0:00 (Pan's first object is at 0:29.582).
            let first = self.lanes.rows.iter().filter_map(|r| r.hits_ms.first().copied()).fold(f64::INFINITY, f64::min);
            self.view = timeline::View { start_ms: if first.is_finite() { first - 1000.0 } else { 0.0 }, ..timeline::View::default() };
        }
        // The waveform arrives after the map opens: refresh the song row when it does.
        if self.song.peaks.len() != self.app.active_waveform().len() {
            self.song = timeline::song(&self.app);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) && self.app.document().is_some() && !transport::typing(&self.transport) {
            self.app.command("play");
        }

        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Open…").clicked() {
                        ui.close();
                        if let Some(map) = rfd::FileDialog::new().add_filter("osu! difficulty", &["osu"]).pick_file() {
                            self.app.request_open(map);
                        }
                    }
                });
                ui.separator();
                let title = self.app.document().map(|d| d.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                ui.label(title.unwrap_or_else(|| "No map open".into()));
            });
        });
        egui::Panel::top("transport").show(ui, |ui| {
            transport::show(ui, &mut self.app, &mut self.transport);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(self.app.error().unwrap_or(self.app.status()));
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let playhead = self.app.position_ms();
            // Follow the playhead while playing, and after a jump (go to time, first, last): page when
            // it leaves the visible part.
            let jumped = (playhead - self.last_playhead).abs() > 1.0;
            self.last_playhead = playhead;
            if self.app.is_playing() || jumped {
                let width = f64::from(ui.available_width() - 180.0) * self.view.ms_per_px;
                if playhead > self.view.start_ms + width * 0.9 || playhead < self.view.start_ms {
                    self.view.start_ms = playhead - width * 0.1;
                }
            }
            match timeline::show(ui, &self.app, &self.lanes, &self.song, &mut self.view, playhead) {
                Some(timeline::Action::Seek(ms)) => self.app.seek(ms),
                // Mute and solo toggle the lane as the Tauri lane headers do, then the rows show it.
                Some(timeline::Action::Mute(key)) => {
                    if let Ok(lane) = dawsu_application::presentation::lane_by_key(&self.app, &key) {
                        self.app.mute(lane);
                        self.lanes = timeline::lanes(&self.app);
                    }
                }
                Some(timeline::Action::Solo(key)) => {
                    if let Ok(lane) = dawsu_application::presentation::lane_by_key(&self.app, &key) {
                        self.app.solo(lane);
                        self.lanes = timeline::lanes(&self.app);
                    }
                }
                None => {}
            }
        });

        if self.app.is_playing() || self.app.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}
