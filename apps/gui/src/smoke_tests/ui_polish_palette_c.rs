//! Headless `egui_kittest` verification for the 4-item UI Polish batch:
//! 1. Mockup Palette C mode tabs (flat, no outer glow) + compact `18×18` inline Kit icon inside Drums.
//! 2. Clickable top-left `dawsu!` musical-note logo acting as the Home / Start screen button.
//! 3. Playhead hit lighting on timeline diamonds & piano-roll notes (respecting `reduced_motion`).
//! 4. Reusable zero-click Type-to-Filter & prefix-first sort across long dropdown menus.

use super::{CTRL, Scratch, assert_rect_in_viewport, build_harness, build_harness_with_size, copy_synthetic_multi_diff, open_copied_map, settle_jobs};
use crate::hit_paint::{HitLighting, paint_row_hits};
use crate::timeline_paint::DiamondBatch;
use dawsu_application::{AvailableEffectView, WorkspacePreset};
use eframe::egui::{self, accesskit::Role};
use egui_kittest::kittest::Queryable;

#[test]
fn palette_c_mode_tabs_and_compact_inline_kit_icon_fit_1024px() {
    let scratch = Scratch::new("kittest-palette-c-tabs");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1024.0, 720.0));
    open_copied_map(&mut harness, source);
    let viewport = harness.ctx.content_rect();

    for preset in [WorkspacePreset::Focus, WorkspacePreset::Studio] {
        harness.state_mut().app.set_workspace_preset(preset);
        for compact in [false, true] {
            harness.state_mut().app.set_compact_toolbar(compact);
            harness.run_steps(3);

            // Switch to Hitsounds first; without a Drum VST3, Kit icon stays hidden on Hitsounds.
            harness.get_by_role_and_label(Role::Button, "Hitsounds").click();
            harness.run_steps(3);
            settle_jobs(&mut harness, "Hitsounds mode");
            assert!(
                harness.query_by_role_and_label(Role::Button, "Kit ▾").is_none(),
                "Hitsounds without Drum VST3 hides inline Kit (preset={preset:?}, compact={compact})"
            );

            // Click Drums -> compact <= 20x20 inline Kit button sits between Drums and Keysounds.
            harness.get_by_role_and_label(Role::Button, "Drums").click();
            harness.run_steps(3);
            settle_jobs(&mut harness, "Drums mode");
            assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled));

            let drums_r = harness.get_by_role_and_label(Role::Button, "Drums").rect();
            let kit_btn = harness.get_by_role_and_label(Role::Button, "Kit ▾");
            let kit_r = kit_btn.rect();
            let ks_r = harness.get_by_role_and_label(Role::Button, "Keysounds").rect();

            // The drawing is 18 px. The whole part right of the line takes the click (2026-12-23).
            assert!(kit_r.width() <= 27.0 && kit_r.height() <= 28.0, "Kit icon must stay compact (got {kit_r:?})");
            assert!(kit_r.width() >= 24.0 && kit_r.height() >= 24.0, "Kit must be easy to hit (got {kit_r:?})");
            assert!(kit_r.left() >= drums_r.right() - 1.0, "Kit must sit right of Drums ({kit_r:?} vs {drums_r:?})");
            assert!(kit_r.right() <= ks_r.left() + 1.0, "Kit must stay inside Drums before Keysounds ({kit_r:?} vs {ks_r:?})");
            assert_rect_in_viewport(drums_r, viewport, "Drums mode pill");
            assert_rect_in_viewport(kit_r, viewport, "Inline Kit button");
            assert_rect_in_viewport(ks_r, viewport, "Keysounds mode pill");

            // Clicking inline Kit opens Kit menu cleanly without toggling Drums off.
            kit_btn.click();
            harness.run_steps(2);
            assert!(harness.query_by_label("Drum Map Setup…").is_some(), "inline Kit must open Kit actions menu");
            assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "clicking Kit must keep Drums enabled");
            harness.key_press(egui::Key::Escape);
            harness.run_steps(2);

            // Switch to Keysounds -> inline Kit hides cleanly.
            harness.get_by_role_and_label(Role::Button, "Keysounds").click();
            harness.run_steps(3);
            assert!(harness.state().keys_mode);
            assert!(harness.query_by_role_and_label(Role::Button, "Kit ▾").is_none(), "Keysounds hides inline Kit");

            // Return to Hitsounds before next pass.
            harness.get_by_role_and_label(Role::Button, "Hitsounds").click();
            harness.run_steps(3);
            settle_jobs(&mut harness, "Return to Hitsounds");
        }
    }
}

#[test]
fn top_left_logo_brand_returns_to_start_screen_without_losing_edits() {
    let scratch = Scratch::new("kittest-logo-home");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    // Dirty the open map so we prove Home keeps unsaved edits intact.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    harness.key_press(egui::Key::Delete);
    harness.run_steps(2);
    assert!(harness.state().app.is_dirty(), "deleting selected hits must mark map dirty");

    // Click the top-left musical-note dawsu! logo button -> lands on Start screen safely.
    harness.get_by_role_and_label(Role::Button, "Home: Start screen").click();
    harness.run_steps(3);
    assert!(harness.state().start.home, "top-left logo click must open Start screen");
    assert!(harness.state().app.document().is_some(), "open map must remain loaded");
    assert!(harness.state().app.is_dirty(), "unsaved edits must remain intact on Start screen");

    // Resume editing returns straight to the edited map.
    harness.get_by_role_and_label(Role::Button, "Resume editing").click();
    harness.run_steps(3);
    assert!(!harness.state().start.home);
    assert!(harness.state().app.is_dirty());
}

#[test]
fn drum_editor_diamond_zoom_matches_measured_lanes_in_both_editors() {
    let scratch = Scratch::new("diamonds-zoom");
    let path = super::fix04_follow_and_snap::write_tempo_shift_map(&scratch, 500);
    let map = std::fs::read_to_string(&path).unwrap();
    let (header, _) = map.split_once("[HitObjects]").unwrap();
    let notes: String = [500, 1000, 1500].iter().map(|ms| format!("256,192,{ms},1,8,2:2:0:75:\n")).collect();
    std::fs::write(&path, format!("{header}[HitObjects]\n{notes}")).unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, path);
    h.state_mut().app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
    let mut differences = Vec::new();
    for mode in ["Hitsounds", "Drums"] {
        if mode == "Drums" {
            h.get_by_label("Drums").click();
            h.run_steps(3);
            settle_jobs(&mut h, "entering Drums");
        }
        // Cubase 16, 100% Windows scale. Measure the black tips inclusively.
        for (height, beat_px, expected) in [
            (40, 16., 21),
            (40, 113.5, 21),
            (40, 503., 21),
            (30, 113.5, 21),
            (24, 113.5, 21),
            (23, 113.5, 19),
            (22, 113.5, 19),
            (21, 113.5, 17),
            (20, 113.5, 17),
        ] {
            h.state_mut().app.set_row_height(height as f32);
            h.state_mut().view.start_ms = 0.;
            h.state_mut().view.ms_per_px = 500. / beat_px;
            h.run_steps(3);
            let view = &h.state().view;
            let x = view.drop_geom.time_left + view.x_of(500.);
            let size = super::color_schemes::shapes(&h).find_map(|s| {
                let egui::Shape::Mesh(mesh) = s else { return None };
                mesh.vertices.windows(4).find_map(|v| {
                    let [top, right, bottom, left] = [v[0].pos, v[1].pos, v[2].pos, v[3].pos];
                    ((top.x - x).abs() <= 0.51
                        && v.iter().all(|v| v.color == egui::Color32::BLACK)
                        && top.x == bottom.x
                        && right.x > top.x
                        && left.x < top.x
                        && bottom.y > top.y)
                        .then_some(((right.x - left.x) as i32 + 1, (bottom.y - top.y) as i32 + 1))
                })
            });
            if size != Some((expected, expected)) {
                differences.push((mode, height, beat_px, expected, size));
            }
            if mode == "Drums" || height == 30 {
                super::project_file::shoot(&mut h, &format!("hits-{mode}-{height}-{beat_px}"));
            }
        }
    }
    assert!(differences.is_empty(), "mode, lane, beat, expected extent, got: {differences:?}");
}

#[test]
fn resting_hit_diamonds_keep_their_fill_and_have_a_darker_edge() {
    let scratch = Scratch::new("diamond-edge");
    let path = super::fix04_follow_and_snap::write_tempo_shift_map(&scratch, 1000);
    let mut map = std::fs::read_to_string(&path).unwrap();
    // At 5 ms/px these overlap like a fast roll. At 1 ms/px the diamonds separate.
    let roll: String = (0..10).map(|i| format!("256,192,{},1,2,2:2:0:75:\n", 2320 + i * 40)).collect();
    map = map.replace("256,192,4400,", &format!("{roll}256,192,4400,"));
    std::fs::write(&path, map).unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, path);
    h.state_mut().view.start_ms = 2000.;
    for (height, zoom) in [(20., 5.), (40., 3.2), (65., 1.)] {
        h.state_mut().app.set_row_height(height);
        h.state_mut().view.ms_per_px = zoom;
        h.run_steps(3);
        super::project_file::shoot(&mut h, &format!("diamond-{height}"));
        // The soft normal at 2160 ms has 75% volume in this map.
        let view = &h.state().view;
        let x = view.drop_geom.time_left + view.x_of(2160.);
        let y = view.header_rects[0].1.top() + height / 2.;
        let tip = egui::pos2(x + crate::timeline_paint::hit_diamond_radius(height), y);
        let fill = crate::theme::volume_colour(75);
        let colors: Vec<_> = super::color_schemes::shapes(&h)
            .filter_map(|s| match s {
                egui::Shape::Mesh(mesh) => Some(mesh),
                _ => None,
            })
            .flat_map(|mesh| &mesh.vertices)
            .filter(|v| v.pos.distance(tip) < 3. && v.color.a() == 255)
            .map(|v| v.color)
            .collect();
        assert!(colors.contains(&fill), "missing original fill at {tip:?} on {height} px lanes: {colors:?}");
        assert_eq!(colors.last(), Some(&fill), "draw the edge before its fill so it cannot stripe the next overlapping hit");
        assert!(colors.contains(&egui::Color32::BLACK), "one black diagonal at {tip:?} on {height} px lanes: {colors:?}");
    }
}

#[test]
fn playhead_hit_lighting_lights_unmuted_diamonds_only_when_playing() {
    let scratch = Scratch::new("kittest-hit-lighting");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let mut row = harness.state().lanes.rows.iter().find(|r| !r.hits_ms.is_empty() && !r.muted).expect("unmuted lane with hits").clone();
    let hit_ms = row.hits_ms[0];
    row.hits_ms = vec![hit_ms];
    row.volumes = vec![Some(80)];
    row.selected = vec![false];
    row.hit_colors = vec![None];
    let view = crate::timeline::View { start_ms: hit_ms - 100.0, ms_per_px: 1.0, ..Default::default() };
    let empty = std::collections::HashSet::new();

    let painted_radius = |row: &crate::timeline::Row, playing: bool| {
        let mut batch = DiamondBatch::with_capacity(2);
        paint_row_hits(
            &mut batch,
            &mut Vec::new(),
            &mut Vec::new(),
            row,
            &view,
            200.0,
            1000.0,
            100.0,
            85.0,
            30.0,
            &empty,
            None,
            HitLighting { playhead_ms: hit_ms, playing, reduced_motion: false },
        );
        let corners = batch.fill_positions();
        (corners[2].y - corners[0].y) / 2.
    };
    let radius = crate::timeline_paint::hit_diamond_radius(30.);
    assert_eq!(painted_radius(&row, false), radius, "the resting edge stays inside the diamond");
    assert!(painted_radius(&row, true) > radius, "active playback hit adds subtle outer halo behind diamond");
    row.muted = true;
    assert_eq!(painted_radius(&row, true), radius, "muted lane does not light up during playback");
}

#[test]
fn mixer_add_effect_type_to_filter_sorts_prefix_first_and_blocks_timeline_shortcuts() {
    let scratch = Scratch::new("kittest-fx-type-filter");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().open_mixer();
    harness.run_steps(3);

    // Populate a representative FX plugin list on the Mixer snapshot.
    {
        let fx = harness.state_mut().mixer.fx.as_mut().expect("mixer fx snapshot");
        fx.available_effects = ["Compressor", "FabFilter Pro-Q 3", "Parametric EQ", "Pitch Shifter", "Reverb"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| AvailableEffectView {
                name: name.to_string(),
                vendor: String::new(),
                uid: None,
                path: format!("C:/VST3/Mock{i}.vst3").into(),
                category: "Fx".into(),
            })
            .collect();
    }
    harness.run_steps(2);

    // Open Song FX -> Add effect without clicking the filter TextEdit.
    harness.get_by_role_and_label(Role::Button, "FX inserts for Song").click();
    harness.run_steps(2);
    harness.get_by_label("Add effect").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Reverb").is_some(), "all effects visible initially");

    // Press 'P' -> jumps prefix matches ("Parametric EQ", "Pitch Shifter") to the top ahead of "FabFilter Pro-Q 3".
    let initial_tool = harness.state().app.tool();
    harness.key_press(egui::Key::P);
    harness.run_steps(2);

    assert!(harness.query_by_label("Reverb").is_none(), "non-matching 'Reverb' must filter out");
    let param_y = harness.get_by_label("Parametric EQ").rect().top();
    let pitch_y = harness.get_by_label("Pitch Shifter").rect().top();
    let fab_y = harness.get_by_label("FabFilter Pro-Q 3").rect().top();
    assert!(param_y < pitch_y && pitch_y < fab_y, "prefix matches must sort ahead of substring match ({param_y} < {pitch_y} < {fab_y})");

    // Press 'E' -> timeline 'E' (Erase) shortcut must NOT trigger while typing into the list filter.
    harness.key_press(egui::Key::E);
    harness.run_steps(2);
    assert_eq!(harness.state().app.tool(), initial_tool, "typing 'e' in FX list must never switch timeline tool");

    // First Escape clears the filter and keeps the Add effect list open with all items visible again.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(harness.query_by_label("Reverb").is_some(), "Escape must clear list filter without closing Add effect menu");
    assert_eq!(harness.state().app.tool(), initial_tool);
}
