//! Lightweight zero-audio UI workbench for `dawsu-native` (`UI-INFRA-01`).
//!
//! Run with:
//!   `cargo run -p dawsu-ui-workbench`
//! Optional `egui_mcp` inspection server (`127.0.0.1:5719`):
//!   `EGUI_INSPECTION=1 cargo run -p dawsu-ui-workbench --features inspection`

mod fixtures;

use dawsu_native::{Native, schemes, theme};
use eframe::egui;
use fixtures::{FixtureKind, load_fixture};
use std::path::PathBuf;

const VIEWPORTS: [(&str, [f32; 2]); 3] = [
    ("1280×720", [1280.0, 720.0]),
    ("1600×900", [1600.0, 900.0]),
    ("1920×1080", [1920.0, 1080.0]),
];

const ZOOMS: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

fn main() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_title("dawsu! UI Workbench")
        .with_inner_size([1600.0, 900.0]);
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "dawsu! UI Workbench",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            theme::set_palette(&cc.egui_ctx, schemes::native_palette(&schemes::read()));
            cc.egui_ctx.options_mut(|o| o.quit_shortcuts.clear());
            Ok(Box::new(WorkbenchApp::new()))
        }),
    )
}

struct WorkbenchApp {
    root: PathBuf,
    kind: FixtureKind,
    native: Native,
}

impl WorkbenchApp {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("dawsu-ui-workbench-{}", std::process::id()));
        let kind = FixtureKind::SixDiffMapset;
        let native = load_fixture(&root, kind);
        Self { root, kind, native }
    }

    fn switch_fixture(&mut self, kind: FixtureKind) {
        self.kind = kind;
        self.native = load_fixture(&self.root, kind);
    }
}

impl Drop for WorkbenchApp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl eframe::App for WorkbenchApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("ui-workbench-bar")
            .exact_size(28.0)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.strong("Workbench");
                    ui.separator();
                    for kind in FixtureKind::ALL {
                        if ui.selectable_label(self.kind == kind, kind.label()).clicked() {
                            self.switch_fixture(kind);
                        }
                    }
                    ui.separator();
                    for (label, size) in VIEWPORTS {
                        if ui.small_button(label).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                                size[0], size[1],
                            )));
                        }
                    }
                    ui.separator();
                    let cur_zoom = ctx.zoom_factor();
                    for zoom in ZOOMS {
                        let active = (cur_zoom - zoom).abs() < 0.02;
                        if ui.selectable_label(active, format!("{zoom}x")).clicked() {
                            ctx.set_zoom_factor(zoom);
                        }
                    }
                    ui.separator();
                    if ui.small_button("F12 Debug").clicked() {
                        self.native.toggle_debug_drawer();
                    }
                });
            });

        self.native.draw_ui(ui);
    }
}
