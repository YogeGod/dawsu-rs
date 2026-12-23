//! The arrow beside Save (owner, 2026-12-22): it opens Silent hitnormals and Also export to my
//! difficulties.

use super::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
use crate::header::SAVE_OPTIONS;
use dawsu_hitsounding::rules::ClientRules;
use dawsu_test_support::Scratch;
use eframe::egui::{self, vec2};
use egui_kittest::kittest::Queryable;

/// The game playback sounds like: two buttons beside Pitch, or in the speed menu of a narrow window.
#[test]
fn playback_switches_between_the_two_games() {
    for size in [vec2(1024.0, 768.0), vec2(1280.0, 720.0)] {
        let scratch = Scratch::new("kittest-listen-as");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness_with_size(&scratch, size);
        open_copied_map(&mut harness, source);
        harness.run_steps(4);
        assert_eq!(harness.state().app.listen_as(), ClientRules::Stable, "the default");
        for (client, name) in [(ClientRules::Lazer, "osu!lazer"), (ClientRules::Stable, "osu!stable")] {
            let label = if size.x < 1080.0 {
                // The interface scale says 100% too. The speed is the one at the bottom.
                let speeds = harness.get_all_by_label("100%").max_by(|a, b| a.rect().bottom().total_cmp(&b.rect().bottom()));
                speeds.expect("the speed menu").click();
                harness.run_steps(3);
                format!("Sound like {name}")
            } else {
                name.to_owned()
            };
            harness.get_by_label(&label).click();
            harness.run_steps(3);
            assert_eq!(harness.state().app.listen_as(), client, "{name} at {size}");
            assert!(harness.state().app.status().contains(name), "at {size}: {}", harness.state().app.status());
            if size.x < 1080.0 {
                harness.key_press(egui::Key::Escape);
                harness.run_steps(3);
            }
        }
        assert!(!harness.state().app.is_dirty(), "the map does not change");
    }
}

#[test]
fn the_arrow_beside_save_opens_its_switches() {
    for size in [vec2(1024.0, 768.0), vec2(1280.0, 720.0), vec2(1920.0, 1080.0)] {
        let scratch = Scratch::new("kittest-save-options");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness_with_size(&scratch, size);
        open_copied_map(&mut harness, source);
        harness.run_steps(4);
        let transport = crate::top_bar::last_transport_rect(&harness.ctx).expect("transport drawn");
        // A narrower window has no room for it in the middle, with or without the arrow (FIX-09).
        assert!(size.x < 1280.0 || (transport.center().x - size.x / 2.0).abs() <= 1.0, "at {size}: {transport}");

        let arrow = harness.get_by_label(SAVE_OPTIONS);
        let (arrow_rect, save_rect) = (arrow.rect(), harness.get_by_label("Save").rect());
        assert!((save_rect.right() - arrow_rect.left()).abs() < 0.5 && arrow_rect.left() > transport.right(), "at {size}");
        arrow.click();
        harness.run_steps(3);
        for on in [false, true] {
            harness.get_by_label("Silent hitnormals").click();
            harness.run_steps(3);
            assert_eq!(harness.state().app.preferences().silent_hitnormals, on, "the menu stays open at {size}");
        }
        assert!(harness.query_by_label_contains("Save also writes [Hard], with your choices in Export.").is_some(), "the menu names the difficulty");
        for on in [true, false] {
            harness.get_by_label("Also export to my difficulties").click();
            harness.run_steps(3);
            assert_eq!(harness.state().app.export_on_save(), on, "at {size}");
        }
        assert!(harness.query_by_label("Remind me to reload osu! after Save").is_some());
        // With the new hitsound difficulty on in Export, a Save writes that one too.
        let app = &mut harness.state_mut().app;
        app.request_export_preview(dawsu_application::ExportOptions { targets: app.export_targets(), base: true, ..Default::default() }).unwrap();
        app.cancel_export_preview();
        harness.run_steps(3);
        assert!(harness.query_by_label_contains("Save also writes [Hard] and [Hitsounds], with").is_some(), "at {size}");
        assert!(!harness.state().app.is_dirty(), "this map has no hit that the switch changes");
    }
}
