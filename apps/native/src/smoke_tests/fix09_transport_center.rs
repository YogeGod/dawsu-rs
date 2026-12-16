//! FIX-09 / P2-01b: the top bar's transport sits on the window's centre line at every common
//! width (the six menus fold into one button when they would stop it), and nothing overlaps.

use super::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;

fn transport_rect(harness: &egui_kittest::Harness<'_, crate::Native>) -> egui::Rect {
    crate::top_bar::last_transport_rect(&harness.ctx).expect("transport drawn")
}

/// Centred on the window to 1 px at 1920, 1600 and 1280 px, menus folded or not.
#[test]
fn transport_centered_at_1280_and_1920() {
    for width in [1920.0, 1600.0, 1280.0] {
        let scratch = Scratch::new(&format!("kittest-fix09-center-{width}"));
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness_with_size(&scratch, egui::vec2(width, 900.0));
        open_copied_map(&mut harness, source);
        harness.run_steps(3);
        let transport = transport_rect(&harness);
        let window_center = harness.ctx.content_rect().center().x;
        let chip = harness.get_by_role_and_label(egui::accesskit::Role::Label, "Journey").rect();
        assert!(harness.query_by_label_contains("[Hitsounds]").is_none(), "{width} px: no difficulty dropdown in top bar");
        assert!(chip.right() <= transport.left(), "{width} px: map name {chip:?} overlaps transport {transport:?}");
        assert!(
            (transport.center().x - window_center).abs() <= 1.0,
            "{width} px window: transport centre {} vs window centre {window_center}",
            transport.center().x
        );
        let export = harness.get_by_label("Export…").rect();
        assert!(transport.right() <= export.left(), "{width} px: transport overlaps Export…");
        let menus_end = harness.query_by_label("Menus").or_else(|| harness.query_by_label("Help")).expect("menus drawn").rect().right();
        assert!(menus_end <= chip.left(), "{width} px: menus overlap the map name");
    }
}

#[test]
fn long_diff_name_truncates_without_overlap() {
    let scratch = Scratch::new("kittest-fix09-long-name");
    let name = "An Extremely Long Song Title Name That Keeps Going On And On";
    assert_eq!(name.chars().count(), 60);
    let map = scratch.path("Artist - Song (Me) [Hard].osu");
    std::fs::write(&map, format!(
        "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:{name}\nArtist:Artist\nCreator:Me\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
    )).unwrap();
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1920.0, 900.0));
    open_copied_map(&mut harness, map);
    harness.run_steps(3);
    let transport = transport_rect(&harness);
    let chip = harness.get_by_role_and_label(egui::accesskit::Role::Label, name).rect();
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, name).is_none(), "map chip is read-only (no dropdown button)");
    assert!(chip.width() <= 290.0, "map name truncated to the chip's cap, got {}", chip.width());
    assert!(chip.right() <= transport.left(), "map name {chip:?} overlaps transport {transport:?}");
    let export = harness.get_by_label("Export…").rect();
    assert!(transport.right() <= export.left(), "transport overlaps Export…");
}

/// P2-01b: on a narrow window the six menus fold into one "Menus" button whose popup holds the
/// same menus as submenus; on a wide window the six menus show as before.
#[test]
fn narrow_window_menus_fold_into_one_button() {
    let scratch = Scratch::new("kittest-p2-01b-fold");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1280.0, 900.0));
    open_copied_map(&mut harness, source.clone());
    harness.run_steps(3);
    assert!(harness.query_by_label("File").is_none(), "1280 px: File is not a top-level menu");
    harness.get_by_label("Menus").click();
    harness.run_steps(2);
    harness.get_by_label("File").hover();
    harness.run_steps(2);
    harness.get_by_label("File").click();
    harness.run_steps(2);
    assert!(harness.query_all_by_label_contains("Open map").next().is_some(), "File > Open map… is reachable from the folded menu");

    let scratch = Scratch::new("kittest-p2-01b-wide");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1920.0, 900.0));
    open_copied_map(&mut harness, source);
    harness.run_steps(3);
    assert!(harness.query_by_label("Menus").is_none(), "1920 px: no fold button");
    for menu in ["File", "Edit", "Playback", "Map", "View", "Help"] {
        assert!(harness.query_all_by_label(menu).next().is_some(), "1920 px: {menu} menu shows");
    }
}
