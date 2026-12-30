//! The gallery's mockups. Add one: a `pub(crate) const` [`Mockup`] here plus a
//! `render_mockup_<name>` test in `mod.rs` (`docs/MOCKUPS.md`).

use super::harness::{data_root_path, open_practice};
use super::{Mockup, lanterns, songs};
use crate::Native;
use crate::overview_screen::Screen;
use crate::smoke_tests::{copy_synthetic_multi_diff, open_copied_map_to_overview, step_until};
use crate::theme;
use dawsu_hitsounding::volume_envelope::CurveKind;
use dawsu_hitsounding::volume_group::CurveEdit;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::path::PathBuf;
use std::time::Duration;

const SIZE: egui::Vec2 = egui::vec2(1600.0, 900.0);

/// (a) The Mapset Overview as it is, on the bundled practice mapset.
pub(crate) const OVERVIEW: Mockup = Mockup { name: "overview", size: SIZE, setup: overview, overlay: None };

/// (b) The cross-difficulty integrity UI on the Overview (count badges, missing and extra markers).
pub(crate) const OVERVIEW_INTEGRITY: Mockup = Mockup { name: "overview-integrity", size: SIZE, setup: overview_integrity, overlay: None };

/// (c) The Overview of a full song (`lanterns`), at rest.
pub(crate) const OVERVIEW_SONG: Mockup = Mockup { name: "overview-song", size: SIZE, setup: |h| lanterns_overview(h), overlay: None };

/// (d) The same with a difficulty's differences listed.
pub(crate) const OVERVIEW_DIFFERENCES: Mockup = Mockup { name: "overview-differences", size: SIZE, setup: overview_differences, overlay: None };

/// (e) The same zoomed in, with the volume curves.
pub(crate) const OVERVIEW_VOLUME: Mockup = Mockup { name: "overview-volume", size: SIZE, setup: overview_volume, overlay: None };

/// (f) The same in the smallest window.
pub(crate) const OVERVIEW_SMALL: Mockup = Mockup { name: "overview-small", size: egui::vec2(1024.0, 640.0), setup: overview_differences, overlay: None };

/// (g) The song list with the last opened song unfolded.
pub(crate) const SONGS: Mockup = Mockup { name: "songs", size: SIZE, setup: |h| song_list(h, None), overlay: None };

/// (h) The same with a song without hitsounds unfolded: the empty Hitsounds row.
pub(crate) const SONGS_STARTERS: Mockup = Mockup { name: "songs-starters", size: SIZE, setup: |h| song_list(h, Some("Song: Glass Orchard")), overlay: None };

/// (i) The song list in the smallest window.
pub(crate) const SONGS_SMALL: Mockup = Mockup { name: "songs-small", size: egui::vec2(1024.0, 640.0), setup: |h| song_list(h, None), overlay: None };

/// (j) The first start: nothing to list yet.
pub(crate) const SONGS_EMPTY: Mockup = Mockup { name: "songs-empty", size: SIZE, setup: |h| h.run_steps(5), overlay: None };

/// The song list on the `songs` folder, with a click on `unfold`.
fn song_list(h: &mut Harness<'static, Native>, unfold: Option<&str>) {
    let (folder, all) = songs::write(&data_root_path());
    let is_unfolded = |map: &PathBuf| unfold.is_some_and(|label| map.to_string_lossy().contains(label.trim_start_matches("Song: ")));
    let recent = all.iter().enumerate().filter(|(i, map)| *i == 0 || if unfold.is_some() { is_unfolded(map) } else { *i < 4 });
    let recent = recent.map(|(_, map)| map.clone()).collect();
    h.state_mut().app.update_preferences(|p| {
        p.songs_folder = folder;
        p.recent = recent;
    });
    let ready = |n: &Native| n.start.is_settled(&n.app);
    step_until(h, Duration::from_secs(60), ready);
    if let Some(label) = unfold {
        // The song is under Recent and in the list.
        h.get_all_by_label(label).next().expect("the song").click();
        h.run_steps(5);
        step_until(h, Duration::from_secs(60), ready);
    }
    h.run_steps(30);
}

/// The zoom from the list into the Overview, halfway.
pub(crate) const SONGS_ZOOM: Mockup = Mockup { name: "songs-zoom", size: SIZE, setup: songs_zoom, overlay: None };

/// The zoom from the Overview into the editor, halfway.
pub(crate) const EDITOR_ZOOM: Mockup = Mockup { name: "editor-zoom", size: SIZE, setup: editor_zoom, overlay: None };

/// Leaves the harness a few frames into the zoom; rendering adds 10 more.
fn songs_zoom(h: &mut Harness<'static, Native>) {
    song_list(h, None);
    h.ctx.all_styles_mut(|style| style.animation_time = 0.1);
    h.get_by_label(crate::start::OPEN).click();
    step_until(h, Duration::from_secs(30), |n| n.zoom.as_ref().is_some_and(crate::zoom::Zoom::covers_list));
    h.run_steps(4);
}

fn editor_zoom(h: &mut Harness<'static, Native>) {
    songs_zoom(h);
    step_until(h, Duration::from_secs(30), |n| n.zoom.is_none() && n.app.document().is_some() && !n.app.is_busy());
    h.run_steps(20);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
}

/// (k) Drum lanes that unfold: Hats open with a lane for each sound, Ride folded.
pub(crate) const DRUM_PIECES: Mockup = Mockup { name: "drum-pieces", size: SIZE, setup: drum_pieces, overlay: None };

/// Every gallery mockup; `DAWSU_MOCKUP` names are checked against this list.
pub(crate) const ALL: &[&Mockup] = &[
    &OVERVIEW,
    &OVERVIEW_INTEGRITY,
    &OVERVIEW_SONG,
    &OVERVIEW_DIFFERENCES,
    &OVERVIEW_VOLUME,
    &OVERVIEW_SMALL,
    &SONGS,
    &SONGS_STARTERS,
    &SONGS_SMALL,
    &SONGS_EMPTY,
    &SONGS_ZOOM,
    &EDITOR_ZOOM,
    &DRUM_PIECES,
];

/// Opens the `lanterns` mapset and waits until every part of the Overview is there.
fn lanterns_overview(h: &mut Harness<'static, Native>) {
    let main = lanterns::write(&data_root_path().join("mockup-mapset"));
    open_copied_map_to_overview(h, main);
    let rows = lanterns::STARS.len() + 1;
    step_until(h, Duration::from_secs(30), |n| {
        let ov = n.app.mapset_overview();
        let compared = ov.rows.iter().filter(|r| n.app.mapset_row_integrity(&r.path).report().is_some()).count();
        ov.rows.len() == rows && compared == rows - 1 && !n.app.active_waveform().is_empty()
    });
    let ov = h.state().app.mapset_overview();
    let stars = lanterns::STARS.iter().filter_map(|(v, s)| Some((ov.rows.iter().find(|r| r.version == *v)?.path.clone(), *s))).collect();
    h.state_mut().app.set_mapset_overview_stars(stars);
    step_until(h, Duration::from_secs(30), |n| !n.app.mapset_overview_in_flight() && !n.app.mapset_integrity_stale());
    h.run_steps(20);
}

fn select(h: &mut Harness<'static, Native>, version: &str) {
    h.state_mut().overview.selected = h.state().app.mapset_overview().rows.iter().find(|r| r.version == version).map(|r| r.path.clone());
    h.run_steps(5);
}

fn overview_differences(h: &mut Harness<'static, Native>) {
    lanterns_overview(h);
    select(h, "Insane");
    h.state_mut().overview.differences.open = true;
    h.run_steps(5);
}

fn overview_volume(h: &mut Harness<'static, Native>) {
    lanterns_overview(h);
    select(h, "Insane");
    h.state_mut().overview.vol.on = true;
    h.state_mut().overview.view.set_zoom(3.0);
    h.run_steps(5);
    let path = h.state().overview.selected.clone().expect("the selected row");
    for (time_ms, volume, curve) in [
        (72_000, 52, CurveKind::Linear),
        (92_000, 66, CurveKind::Linear),
        (108_965, 86, CurveKind::Step),
        (125_517, 20, CurveKind::Linear),
        (134_000, 60, CurveKind::Linear),
    ] {
        assert!(h.state_mut().app.volume_curve_edit(&path, CurveEdit::Add { time_ms, volume, curve }), "the curve takes a point");
    }
    h.run_steps(5);
}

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
    assert!(h.query_by_label_contains("Integrity Hard: 4 differences from the main difficulty").is_some(), "the [Hard] count badge");
    assert!(h.query_by_label("Integrity Insane: Matches the main difficulty").is_some(), "the [Insane] clean badge");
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
    // The hats go to the top and the ride under them, so both are in the picture.
    let pieces = ["Hats", "Ride"].map(|piece| {
        for (row, velocity) in rows_named(native, piece).into_iter().zip([80, 30, 118]) {
            native.drums.set_row_dynamics(&mut native.app, &path, row, Some(velocity), None).expect("set the velocity");
        }
        let top = if piece == "Hats" { 0 } else { 3 };
        let moves = rows_named(native, piece).into_iter().zip(top..).collect();
        native.drums.apply_action_and_sync(&mut native.app, &path, DrumMapAction::MoveRows { moves }).expect("move the drum up");
        let rows = rows_named(native, piece);
        native.drums.apply_action_and_sync(&mut native.app, &path, DrumMapAction::GroupRows { rows }).expect("group the sounds");
        native.drums.active_map(&native.app).expect("the kit").rows[top].piece.clone().expect("a group has a name")
    });
    let fold = |native: &mut Native, folded: &[String]| {
        let mut layout = native.app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
        layout.collapsed_families = folded.iter().map(|piece| dawsu_application::drum_view::piece_fold_key(piece)).collect();
        native.app.set_lane_layout(layout).expect("fold the lanes");
    };
    fold(native, &[]);
    h.run_steps(3);
    // Draw a pattern on every sound, as the step toggle does. Then fold the ride.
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
