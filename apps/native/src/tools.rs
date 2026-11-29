//! Tools and snap (MAP.md W2-1): the tool pills, Snap with its divisor and mode, and the pointer
//! events the timeline sends to the editor's tools. The tools themselves are the editor's
//! (`Application::pointer_in_view`), the same ones the Tauri canvas drives.

use dawsu_application::{Application, PointerPhase, view::SceneSnapshot};
use dawsu_editor::{
    tempo::SnapMode,
    tools::{PointerButton, PointerInput, PointerSurface, ToolKind},
};
use dawsu_foundation::SongTime;
use eframe::egui;

/// The tools the Tauri tool pills offer, in their order, with their keys in the DAW preset.
const PILLS: [(ToolKind, &str, &str); 4] = [
    (ToolKind::Select, "Select", "1"),
    (ToolKind::Range, "Range", "2"),
    (ToolKind::Draw, "Draw", "3"),
    (ToolKind::Erase, "Erase", "4"),
];

/// Grid divisions the Snap menu offers (1/1 to 1/16).
const DIVISORS: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];

pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>) {
    ui.add_enabled_ui(app.document().is_some(), |ui| {
        let tool = app.tool();
        for (kind, label, key) in PILLS {
            if ui.selectable_label(tool == kind, label).on_hover_text(format!("{label} ({key})")).clicked() {
                app.set_tool(kind);
            }
        }
        ui.separator();
        let Some(scene) = scene else { return };
        let mode = match scene.snap_mode {
            "objects" => SnapMode::Objects,
            "relative" => SnapMode::GridRelative,
            _ => SnapMode::Grid,
        };
        let (mut on, mut divisor, mut objects) = (scene.snap, scene.divisor, mode == SnapMode::Objects);
        ui.checkbox(&mut on, "Snap");
        egui::ComboBox::from_id_salt("snap-divisor")
            .selected_text(format!("1/{divisor}"))
            .width(56.0)
            .show_ui(ui, |ui| {
                for d in DIVISORS {
                    ui.selectable_value(&mut divisor, d, format!("1/{d}"));
                }
            });
        ui.toggle_value(&mut objects, "Objects").on_hover_text("Snap to hit objects instead of the grid");
        let new_mode = if objects { SnapMode::Objects } else if mode == SnapMode::Objects { SnapMode::Grid } else { mode };
        if (on, divisor, new_mode) != (scene.snap, scene.divisor, mode) {
            app.set_snap_options(on, scene.beats.max(1), divisor, new_mode);
        }
    });
}

/// Sends one press, move or release on the lanes to the editor's tools, as the Tauri canvas does.
#[expect(clippy::too_many_arguments, reason = "one argument per field of the Tauri Pointer action it mirrors")]
pub fn pointer(
    app: &mut Application,
    phase: PointerPhase,
    ms: f64,
    row: i32,
    (x, y): (f64, f64),
    right: bool,
    clicks: u32,
    modifiers: egui::Modifiers,
    visible_rows: &[usize],
) {
    let input = PointerInput {
        time: SongTime::from_ms(ms.max(0.0)),
        row,
        row_value: None,
        surface: PointerSurface::Grid,
        button: if right { PointerButton::Right } else { PointerButton::Left },
        mods: crate::input::mods(modifiers),
        click_count: clicks,
        x,
        y,
    };
    app.pointer_in_view(phase, input, None, Some(visible_rows));
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn hits_on(app: &Application, row: usize) -> Vec<f64> {
        crate::timeline::lanes(app).rows.into_iter().find(|r| r.scene_row == row).map(|r| r.hits_ms).unwrap_or_default()
    }

    /// The pointer reaches the editor's own tools: Draw places a hit where the lane is pressed, on
    /// the snap grid, and Erase takes it away again.
    #[test]
    fn draw_places_a_snapped_hit_and_erase_removes_it() {
        let scratch = Scratch::new("native-tools");
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n").unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let row = crate::timeline::lanes(&app).rows[0].scene_row;
        assert_eq!(hits_on(&app, row), [1000.0, 2000.0]);
        app.set_snap_options(true, 1, 4, SnapMode::Grid);
        app.set_tool(ToolKind::Draw);
        let none = egui::Modifiers::NONE;
        // 1490 ms snaps to the 1/4 grid line at 1500 ms (125 ms steps at 120 BPM).
        pointer(&mut app, PointerPhase::Down, 1490.0, row as i32, (0.0, 0.0), false, 1, none, &[row]);
        pointer(&mut app, PointerPhase::Up, 1490.0, row as i32, (0.0, 0.0), false, 1, none, &[row]);
        assert_eq!(hits_on(&app, row), [1000.0, 1500.0, 2000.0]);
        app.set_tool(ToolKind::Erase);
        pointer(&mut app, PointerPhase::Down, 1500.0, row as i32, (0.0, 0.0), false, 1, none, &[row]);
        pointer(&mut app, PointerPhase::Up, 1500.0, row as i32, (0.0, 0.0), false, 1, none, &[row]);
        assert_eq!(hits_on(&app, row), [1000.0, 2000.0]);
    }
}
