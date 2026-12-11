//! The gallery's mockups. Add one: a `pub(crate) const` [`Mockup`] here plus a
//! `render_mockup_<name>` test in `mod.rs` (`docs/MOCKUPS.md`).

use super::Mockup;
use super::harness::{data_root_path, open_practice};
use crate::Native;
use crate::overview_screen::Screen;
use crate::smoke_tests::{copy_synthetic_multi_diff, open_copied_map_to_overview, step_until};
use crate::theme;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::time::Duration;

const SIZE: egui::Vec2 = egui::vec2(1600.0, 900.0);

/// (a) The Mapset Overview as it is, on the bundled practice mapset.
pub(crate) const OVERVIEW: Mockup = Mockup { name: "overview", size: SIZE, setup: overview, overlay: None };

/// (b) The cross-difficulty integrity UI on the Overview (count badges, missing and extra
/// markers). P3-03 S6 has shipped, so this is the real UI, not an overlay.
pub(crate) const OVERVIEW_INTEGRITY: Mockup = Mockup { name: "overview-integrity", size: SIZE, setup: overview_integrity, overlay: None };

/// Every gallery mockup; `DAWSU_MOCKUP` names are checked against this list.
pub(crate) const ALL: &[&Mockup] = &[&OVERVIEW, &OVERVIEW_INTEGRITY];

fn overview(h: &mut Harness<'static, Native>) {
    open_practice(h);
    assert_eq!(h.state().overview.screen, Screen::Overview, "the practice map lands on the Overview");
}

/// A `[Hitsounds]` master, a `[Hard]` without additions and an `[Insane]` copy of the master,
/// copied under the neutral data folder so no user path renders.
fn overview_integrity(h: &mut Harness<'static, Native>) {
    let scratch = dawsu_test_support::Scratch::new("mockup-integrity");
    let (master, _) = copy_synthetic_multi_diff(&scratch);
    let folder = data_root_path().join("mockup-mapset");
    std::fs::create_dir_all(&folder).expect("create the mockup mapset folder");
    for entry in std::fs::read_dir(master.parent().expect("mapset folder")).expect("read the scratch mapset") {
        let from = entry.expect("scratch entry").path();
        std::fs::copy(&from, folder.join(from.file_name().expect("file name"))).expect("copy into the mockup mapset");
    }
    let master = folder.join(master.file_name().expect("master file name"));
    let text = std::fs::read_to_string(&master).expect("read the master");
    let insane = master.with_file_name("dawsu! - Journey (Tests) [Insane].osu");
    std::fs::write(&insane, text.replace("Version:Hitsounds", "Version:Insane")).expect("write [Insane]");
    open_copied_map_to_overview(h, master);
    // Wait for every row's report, so no badge renders faded as "checking".
    step_until(h, Duration::from_secs(20), |n| {
        let rows = &n.app.mapset_overview().rows;
        rows.len() == 3 && rows.iter().filter(|r| r.version != "Hitsounds").all(|r| n.app.mapset_row_integrity(&r.path).report().is_some())
    });
    step_until(h, Duration::from_secs(20), |n| !n.app.mapset_overview_in_flight() && !n.app.mapset_integrity_stale());
    h.run_steps(3);
    assert_eq!(h.state().overview.screen, Screen::Overview);
    // The real badges are on screen: a count on [Hard], a clean mark on [Insane].
    assert!(h.query_by_label_contains("Integrity Hard: 4 differences from the master").is_some(), "the [Hard] count badge");
    assert!(h.query_by_label("Integrity Insane: Matches the master").is_some(), "the [Insane] clean badge");
}

/// Draws `add` in a foreground area at `rect`, given in PNG pixels (the harness margin that the
/// render crops is added here), filled and outlined with the real palette: the place for a
/// not-yet-built panel or a mark inside an existing one.
pub(crate) fn overlay_area(ui: &egui::Ui, id: &str, rect: egui::Rect, add: impl FnOnce(&mut egui::Ui)) {
    let p = theme::palette();
    let at = rect.min + egui::Vec2::splat(super::harness::MARGIN as f32);
    egui::Area::new(egui::Id::unique(("mockup-overlay", id))).order(egui::Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
        egui::Frame::new().fill(p.panel).stroke(egui::Stroke::new(1.0, p.border)).inner_margin(6.0).show(ui, |ui| {
            ui.set_min_size(rect.size() - egui::vec2(12.0, 12.0));
            add(ui);
        });
    });
}
