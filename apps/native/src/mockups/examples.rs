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

/// (c) Drum lanes that unfold: Snare open with a lane for each sound, Hats folded.
pub(crate) const DRUM_PIECES: Mockup = Mockup { name: "drum-pieces", size: SIZE, setup: drum_pieces, overlay: None };

/// Every gallery mockup; `DAWSU_MOCKUP` names are checked against this list.
pub(crate) const ALL: &[&Mockup] = &[&OVERVIEW, &OVERVIEW_INTEGRITY, &DRUM_PIECES];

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

/// The real Drums view of a Garstka kit on a copied map, with hits drawn by the editor's own tools.
fn drum_pieces(h: &mut Harness<'static, Native>) {
    use dawsu_application::drum_view::DrumMapAction;
    let folder = data_root_path().join("mockup-drums");
    std::fs::create_dir_all(&folder).expect("create the mockup mapset folder");
    let map = folder.join("dawsu! - Unfolding Drums (Tests) [Hitsounds].osu");
    std::fs::write(&map, dawsu_test_support::save_pack_bytes("synthetic/custom-samples-and-edges.osu")).expect("copy the map");
    crate::smoke_tests::open_copied_map(h, map);
    h.get_by_label("Drums").click();
    h.run_steps(3);
    crate::smoke_tests::build_silent_kit(h.state_mut(), "GGD Matt Garstka");
    h.run_steps(3);
    let native = h.state_mut();
    native.drum_ui.setup = false;
    native.app.reset_fresh_open_for_tests();
    let path = native.app.document().expect("a map is open").path.clone();
    let rows_named = |native: &Native, name: &str| -> Vec<usize> {
        let map = native.drums.active_map(&native.app).expect("the kit");
        (0..map.rows.len()).filter(|&i| map.rows[i].name.starts_with(name)).take(3).collect()
    };
    let pieces = [("Snare", [118, 80, 30]), ("Hats", [80, 30, 118])].map(|(piece, velocities)| {
        for (row, velocity) in rows_named(native, piece).into_iter().zip(velocities) {
            native.drums.set_row_dynamics(&mut native.app, &path, row, Some(velocity), None).expect("set the velocity");
        }
        let rows = rows_named(native, piece);
        let main = rows[0];
        native.drums.apply_action_and_sync(&mut native.app, &path, DrumMapAction::GroupRows { rows }).expect("group the sounds");
        native.drums.active_map(&native.app).expect("the kit").rows[main].piece.clone().expect("a group has a name")
    });
    let snare = native.drums.active_map(&native.app).expect("the kit").rows.iter().position(|r| r.name == "Snare").expect("the snare's own row");
    native.drums.apply_action_and_sync(&mut native.app, &path, DrumMapAction::MakeMainRow { row_index: snare }).expect("the plain hit is the main sound");
    let fold = |native: &mut Native, folded: &[String]| {
        let mut layout = native.app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
        layout.collapsed_families = folded.iter().map(|piece| dawsu_application::drum_view::piece_fold_key(piece)).collect();
        native.app.set_lane_layout(layout).expect("fold the lanes");
    };
    fold(native, &[]);
    h.run_steps(3);
    // Draw a pattern on every sound, as the step toggle does. Then fold the hats.
    let native = h.state_mut();
    let lanes: Vec<(String, usize)> = native.lanes.rows.iter().map(|r| (r.name.clone(), r.scene_row)).collect();
    for (at, (name, row)) in lanes.iter().enumerate().take(12) {
        for step in (0..32).filter(|step| (step * 5 + at * 3) % (4 + at % 5) == 0) {
            assert!(native.app.toggle_step_hit(*row, 500.0 + f64::from(step as u32) * 250.0), "a hit on {name}");
        }
    }
    fold(native, &pieces[1..]);
    h.run_steps(5);
    let arrow = |label: String| h.query_by_label(&label).is_some();
    assert!(arrow(format!("Hide the sounds of {}", pieces[0])) && arrow(format!("Show the sounds of {}", pieces[1])), "{pieces:?}");
}
