//! Before/after shots for the owner's redesign hand-test fixes (2026-12-12), on a copy of a real
//! showcase map. Off by default: runs only with `DAWSU_SHOTS=1`, `DAWSU_SHOTS_MAP` (an `.osu` file
//! whose folder is copied to a scratch folder first; the original is never opened),
//! `DAWSU_SHOTS_DIR` (output folder) and `DAWSU_SHOTS_PREFIX` (file name prefix, e.g. `rd2-after_`).
//!
//! `cargo test -p dawsu-native --lib render_redesign_fix_shots -- --nocapture`
//!
//! Every shot is driven by state (preferences, app calls, a window close request), so the same
//! test renders the before and after sets.

use super::*;
use std::path::Path;

fn copy_map(scratch: &Scratch, map: &Path) -> PathBuf {
    let dst = scratch.path("mapset");
    fs::create_dir_all(&dst).unwrap();
    for entry in fs::read_dir(map.parent().unwrap()).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_file() {
            fs::copy(entry.path(), dst.join(entry.file_name())).unwrap();
        }
    }
    dst.join(map.file_name().unwrap())
}

/// The first slider of the open map at least 250 ms long: `(object, start_ms, end_ms)`.
fn first_slider(n: &Native) -> (usize, f64, f64) {
    n.song.gameplay_spans.iter().find(|s| s.0 == "slider" && s.2 - s.1 >= 250.0).map(|s| (s.3, s.1, s.2)).expect("the map has a slider")
}

#[test]
fn render_redesign_fix_shots() {
    if std::env::var("DAWSU_SHOTS").ok().as_deref() != Some("1") {
        return;
    }
    let map = PathBuf::from(std::env::var("DAWSU_SHOTS_MAP").expect("DAWSU_SHOTS_MAP"));
    let dir = PathBuf::from(std::env::var("DAWSU_SHOTS_DIR").expect("DAWSU_SHOTS_DIR"));
    let prefix = std::env::var("DAWSU_SHOTS_PREFIX").expect("DAWSU_SHOTS_PREFIX");
    fs::create_dir_all(&dir).unwrap();
    let _guard = warp_snapshot_guard();
    let _lock = palette_lock();
    let shoot = |name: &str, size: egui::Vec2, setup: &dyn Fn(&mut Harness<'_, Native>)| -> image::RgbaImage {
        eprintln!("Rendering {name}");
        let scratch = Scratch::new("redesign-fix-shots");
        let path = copy_map(&scratch, &map);
        let mut h = build_harness_with_size(&scratch, size + egui::vec2(16., 16.));
        h.state_mut().start.home = false;
        open_copied_map(&mut h, path);
        settle_jobs(&mut h, name);
        // Show the first slider a second in.
        let (_, start, _) = first_slider(h.state());
        h.state_mut().view.start_ms = start - 1000.0;
        h.run_steps(3);
        setup(&mut h);
        settle_jobs(&mut h, name);
        h.event(egui::Event::PointerGone);
        h.run_steps(8);
        let img = h.render().expect("wgpu render");
        let out = dir.join(format!("{prefix}{name}.png"));
        let img = image::imageops::crop_imm(&img, 8, 8, size.x as u32, size.y as u32).to_image();
        img.save(&out).unwrap();
        eprintln!("saved {}", out.display());
        img
    };
    // A 2x close-up of `(x, y, w, h)` of a shot, so 1 px dots and 3 px corners can be seen.
    let zoom = |name: &str, img: &image::RgbaImage, (x, y, w, h): (u32, u32, u32, u32)| {
        let part = image::imageops::crop_imm(img, x, y, w, h).to_image();
        let big = image::imageops::resize(&part, w * 2, h * 2, image::imageops::FilterType::Nearest);
        let out = dir.join(format!("{prefix}{name}.png"));
        big.save(&out).unwrap();
        eprintln!("saved {}", out.display());
    };
    let full = egui::vec2(1600., 900.);
    shoot("editor", full, &|_| {});
    shoot("slider-selection", full, &|h| {
        let (object, _, _) = first_slider(h.state());
        h.state_mut().app.select_song_object(object, false);
        h.run_steps(3);
    });
    shoot("slider-samples", full, &|h| {
        h.state_mut().app.set_slider_samples_drawer_open(true);
        h.run_steps(3);
    });
    shoot("slider-samples-selected", full, &|h| {
        h.state_mut().app.set_slider_samples_drawer_open(true);
        let (object, _, _) = first_slider(h.state());
        h.state_mut().app.select_song_object(object, false);
        h.run_steps(3);
    });
    shoot("topbar-focus", full, &|h| h.state_mut().app.set_workspace_preset(dawsu_application::WorkspacePreset::Focus));
    shoot("topbar-studio", full, &|h| h.state_mut().app.set_workspace_preset(dawsu_application::WorkspacePreset::Studio));
    shoot("topbar-1024", egui::vec2(1024., 640.), &|_| {});
    // Request B: Tools and Audition dragged narrow (icons only); every group shows its dotted grip.
    let groups = shoot("toolbar-groups", full, &|h| {
        h.state_mut().app.set_workspace_preset(dawsu_application::WorkspacePreset::Studio);
        for key in ["tools", "audition"] {
            crate::toolbar_groups::set_narrow_for_tests(&h.ctx, key);
        }
        h.run_steps(6);
    });
    zoom("toolbar-groups-zoom", &groups, (0, 52, 800, 43));
    zoom("toolbar-groups-zoom-right", &groups, (800, 52, 800, 43));
    // Request A: one corner radius on controls (3 px) and panels and popovers (4 px).
    let editor = shoot("radius-lane-options", full, &|h| {
        let corner = crate::timeline::corner::LANE_OPTIONS;
        h.query_all_by_label_contains(corner).find(|n| n.rect().top() > 95.0).expect("the ruler corner's Lane options").click();
        h.run_steps(4);
    });
    zoom("radius-zoom-topbar", &editor, (0, 0, 800, 95));
    zoom("radius-zoom-popover", &editor, (0, 90, 520, 300));
    // The transport stopped (Stop lit) and playing (Play lit): the same rects, flush in the well.
    for (name, playing) in [("transport-stopped", false), ("transport-playing", true)] {
        let img = shoot(name, full, &|h| {
            h.state_mut().app.set_simulated_playing_for_tests(Some(playing));
            h.run_steps(3);
        });
        zoom(&format!("{name}-zoom"), &img, (500, 0, 600, 56));
    }
    shoot("quit-dialog", full, &|h| {
        h.state_mut().app.reset_fresh_open_for_tests();
        let lanes = h.state().scene.as_ref().unwrap().lanes.len();
        let (_, start, _) = first_slider(h.state());
        assert!((0..lanes).any(|row| h.state_mut().app.toggle_step_hit(row, start - 500.0)));
        h.run_steps(3);
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.run_steps(3);
    });
}
