//! FIX-09: the top bar's transport sits on the window's centre line where the menus leave room,
//! the map name shrinks to make that room, and nothing overlaps.

use super::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;

fn transport_rect(harness: &egui_kittest::Harness<'_, crate::Native>) -> egui::Rect {
    crate::top_bar::last_transport_rect(&harness.ctx).expect("transport drawn")
}

/// 1920 px: centred on the window to 1 px. 1600 and 1280 px: the menus stop the transport short
/// of the centre, so the map name shrinks to its 120 px floor and the transport sits right after it.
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
        let chip = harness.get_by_label_contains("[Hitsounds]").rect();
        assert!(chip.right() <= transport.left(), "{width} px: map name {chip:?} overlaps transport {transport:?}");
        if width >= 1920.0 {
            assert!(
                (transport.center().x - window_center).abs() <= 1.0,
                "{width} px window: transport centre {} vs window centre {window_center}",
                transport.center().x
            );
            let export = harness.get_by_label("Export…").rect();
            assert!(transport.right() <= export.left(), "{width} px: transport overlaps Export…");
        } else {
            assert!(chip.width() <= 121.0, "{width} px: map name shrinks to make room, got {}", chip.width());
            assert!(transport.center().x > window_center, "{width} px: transport sits right of centre, nearest the menus allow");
        }
    }
}

#[test]
fn long_diff_name_truncates_without_overlap() {
    let scratch = Scratch::new("kittest-fix09-long-name");
    let name = "An Extremely Long Difficulty Name That Keeps Going On And On";
    assert_eq!(name.chars().count(), 60);
    let map = scratch.path(&format!("Artist - Song (Me) [{name}].osu"));
    std::fs::write(&map, format!(
        "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:Song\nArtist:Artist\nCreator:Me\nVersion:{name}\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
    )).unwrap();
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1920.0, 900.0));
    open_copied_map(&mut harness, map);
    harness.run_steps(3);
    let transport = transport_rect(&harness);
    let chip = harness.get_by_label(&format!("Song [{name}]")).rect();
    assert!(chip.width() <= 290.0, "map name truncated to the chip's cap, got {}", chip.width());
    assert!(chip.right() <= transport.left(), "map name {chip:?} overlaps transport {transport:?}");
    let export = harness.get_by_label("Export…").rect();
    assert!(transport.right() <= export.left(), "transport overlaps Export…");
}
