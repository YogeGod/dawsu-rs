//! Headless `egui_kittest` verification for `FIX-06`: with the Draw tool (or the live `Alt` Draw
//! override) over the lanes, the OS cursor hides and one drumstick sprite paints with its bead tip
//! on the pointer, instead of an OS cursor plus an offset drumstick badge (the double-cursor bug).

use super::{DEFAULT_SIZE, build_harness, copy_fixture_map, open_copied_map};
use dawsu_editor::tools::ToolKind;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, Pos2};
use egui_kittest::kittest::Queryable as _;

/// Hovers the lanes (or the keysound roll when `keys`) and returns `(pointer, cursor_icon, sprite_rects)`
/// matching `sprite_name` (`"DrumstickCursor"` in Hitsounds, `"Pencil"` in Keysounds).
fn hover_lanes_with(
    hits_tool: ToolKind,
    keys_tool: Option<crate::tools::KeysoundTool>,
    alt: bool,
    sprite_name: &str,
) -> (Pos2, egui::CursorIcon, Vec<egui::Rect>) {
    let scratch = Scratch::new("fix06-drumstick");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Fix06 (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    if let Some(kt) = keys_tool {
        harness.get_by_label("Keysounds").click();
        harness.run_steps(3);
        let native = harness.state_mut();
        native.roll.run(&mut native.app, crate::roll::Ask::AddTrack);
        native.roll.tool = kt;
        assert!(native.keys_mode && native.roll.track_id().is_some(), "Keysounds mode with a track");
    } else {
        harness.state_mut().app.set_tool(hits_tool);
    }
    harness.run_steps(2);
    let geom = harness.state().view.drop_geom;
    let pt = Pos2::new((geom.time_left + geom.timeline.right()) / 2.0, geom.timeline.top() + geom.timeline.height() * 0.6);
    let mods = if alt { Modifiers::ALT } else { Modifiers::NONE };
    harness.input_mut().events.push(Event::ModifiersChanged(mods));
    harness.input_mut().events.push(Event::PointerMoved(pt));
    harness.run_steps(2);

    let ctx = harness.ctx.clone();
    let sprite_tex = crate::chrome::icon(&ctx, sprite_name).expect("cursor sprite icon").id();
    // Three frames: this raw root's widgets are new to egui on the first, so hover settles after.
    let mut out = egui::FullOutput::default();
    for _ in 0..3 {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, DEFAULT_SIZE)),
            events: vec![Event::ModifiersChanged(mods), Event::PointerMoved(pt)],
            ..Default::default()
        };
        out = ctx.run_ui(raw, |ui| harness.state_mut().draw_ui(ui));
        out.textures_delta.clear();
    }
    // The tool picker's Draw button uses the same icon: keep only sprites near the pointer.
    let sprites = out
        .shapes
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::Shape::Mesh(m) if m.texture_id == sprite_tex => Some(m.calc_bounds()),
            _ => None,
        })
        .filter(|r| r.expand(40.0).contains(pt))
        .collect();
    (pt, out.platform_output.cursor_icon, sprites)
}

/// The drumstick, or the pencil with a `keys_tool`, replaces the OS cursor with its tip on the pointer.
fn assert_single_sprite_at_tip(hits_tool: ToolKind, keys_tool: Option<crate::tools::KeysoundTool>, alt: bool) {
    let (sprite, hotspot) =
        if keys_tool.is_some() { ("Pencil", crate::timeline_ux::PENCIL_HOTSPOT) } else { ("DrumstickCursor", crate::timeline_ux::DRUMSTICK_HOTSPOT) };
    let what = format!("{sprite}, {hits_tool:?} {keys_tool:?} alt={alt}");
    let (pt, cursor, sprites) = hover_lanes_with(hits_tool, keys_tool, alt, sprite);
    assert_eq!(cursor, egui::CursorIcon::None, "{what}: the OS cursor must hide under the sprite");
    // The sprite may paint twice (shadow + ink) but at one place: every copy's tip is on the pointer.
    assert!(!sprites.is_empty(), "{what}: the sprite must paint");
    for r in &sprites {
        let tip = r.min + r.size() * hotspot;
        assert!(tip.distance(pt) <= 1.5, "{what}: tip {tip:?} must sit on the pointer {pt:?} (sprite {r:?})");
    }
}

#[test]
fn draw_uses_a_single_untinted_stick_at_native_size_including_alt() {
    let scratch = Scratch::new("draw-stick-edges");
    let (_, mut h) = super::zoom_sliders::opened(&scratch);
    h.set_render_cursor(false); // The harness otherwise adds its own arrow over the real sprite.
    for (scale, tool, mods, shot) in [
        (1., ToolKind::Draw, Modifiers::NONE, "stick"),
        (1., ToolKind::Select, Modifiers::ALT, "stick-alt"),
        (1.25, ToolKind::Draw, Modifiers::NONE, "stick-125"),
        (1.5, ToolKind::Draw, Modifiers::NONE, "stick-150"),
        (2., ToolKind::Draw, Modifiers::NONE, "stick-2x"),
    ] {
        h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
        h.step();
        h.set_size(DEFAULT_SIZE);
        h.run_steps(3);
        let pt = ((h.state().view.header_rects[0].1.right_center().to_vec2() + egui::vec2(100., 0.)) * scale).round().to_pos2() / scale;
        h.state_mut().app.set_tool(tool);
        h.input_mut().events.extend([Event::ModifiersChanged(mods), Event::PointerMoved(pt)]);
        h.run_steps(2);
        super::project_file::shoot(&mut h, shot);
        let tex = crate::chrome::icon(&h.ctx, if scale > 1. { "DrumstickCursor2x" } else { "DrumstickCursor" }).unwrap();
        assert_eq!(tex.size(), [if scale > 1. { 44 } else { 22 }; 2]);
        let sticks: Vec<_> = h
            .output()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == tex.id() => Some(mesh),
                _ => None,
            })
            .collect();
        assert_eq!(sticks.len(), 1, "the ink and the dark edge belong to one cursor");
        let rect = sticks[0].calc_bounds();
        assert!((rect.size() * scale - egui::Vec2::splat((22. * scale).round())).length() < 0.001, "{shot}: {rect:?}");
        assert!(((pt - rect.min) * scale - egui::Vec2::splat((5. * scale).round())).length() < 0.001, "{shot}: {rect:?}");
        assert!(sticks[0].vertices.iter().all(|v| v.color == egui::Color32::WHITE));
    }
}

/// At 100% display scale the cursor hotspot is five device pixels along each axis.
fn bead(h: &egui_kittest::Harness<'_, crate::Native>) -> Pos2 {
    let tex = crate::chrome::icon(&h.ctx, "DrumstickCursor").unwrap();
    let sprite = super::color_schemes::shapes(h)
        .find_map(|s| match s {
            egui::Shape::Mesh(m) if m.texture_id == tex.id() => Some(m.calc_bounds()),
            _ => None,
        })
        .expect("editor zoom keeps the native cursor");
    sprite.min + egui::Vec2::splat(5. / h.ctx.pixels_per_point())
}

#[test]
fn draw_click_places_the_hit_at_the_bead_even_with_editor_zoom() {
    let scratch = Scratch::new("stick-placement");
    let (_, mut h) = super::zoom_sliders::opened(&scratch);
    h.state_mut().app.set_tool(ToolKind::Draw);
    h.state_mut().app.set_snap_options(false, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
    h.ctx.set_zoom_factor(1.25);
    h.run_steps(3);
    let (row, header) = h.state().view.header_rects[0];
    let at = header.right_center() + egui::vec2(103., 0.);
    h.hover_at(at);
    h.run_steps(2);
    let tip = bead(&h);
    let view = &h.state().view;
    let expected = view.ms_of(tip.x - view.drop_geom.time_left);
    let tolerance = 0.5 + view.ms_per_px * 0.5 / f64::from(h.ctx.pixels_per_point());
    let count = super::total_hits(h.state());
    super::zoom_sliders::click(&mut h, at);
    assert_eq!(super::total_hits(h.state()), count + 1);
    assert!(h.state().lanes.rows[row].hits_ms.iter().any(|ms| (*ms - expected).abs() <= tolerance), "expected a hit at {expected} ms");
}

#[test]
fn drum_editor_tip_and_grid_snap_agree_on_the_new_hit() {
    let scratch = Scratch::new("stick-drums-snap");
    let mut h = super::harness_with_a_drum_vst_kit(&scratch, "dawsu! - Draw (Tests) [Test].osu");
    h.set_render_cursor(false);
    h.state_mut().drum_ui.setup = false;
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().app.set_normal_protection(false);
    h.state_mut().app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
    h.state_mut().app.set_tool(ToolKind::Draw);
    h.state_mut().app.set_row_height(40.);
    h.state_mut().view.start_ms = 0.;
    h.state_mut().view.ms_per_px = 3.2;
    h.run_steps(3);
    let at = super::drums_copy_paste::grid_point(&h, 625., 0.);
    h.hover_at(at);
    h.run_steps(2);
    let tip = bead(&h);
    assert!(at.distance(tip) <= 0.71);
    let view = &h.state().view;
    let expected = h.state().app.snap_playhead_ms(view.ms_of(tip.x - view.drop_geom.time_left), false);
    let count = super::total_hits(h.state());
    super::project_file::shoot(&mut h, "drums-before");
    super::zoom_sliders::click(&mut h, at);
    h.run_steps(3);
    assert_eq!(super::total_hits(h.state()), count + 1);
    assert!(h.state().lanes.rows[0].hits_ms.iter().any(|ms| (*ms - expected).abs() <= 0.5), "grid target {expected} ms");
    super::project_file::shoot(&mut h, "drums-on-hit");
    h.hover_at(at + egui::vec2(68., 40.));
    h.run_steps(3);
    super::project_file::shoot(&mut h, "drums-after");
}

#[test]
fn draw_tool_hides_os_cursor_and_paints_one_drumstick_at_the_tip() {
    assert_single_sprite_at_tip(ToolKind::Draw, None, false);
}

#[test]
fn alt_draw_override_hides_os_cursor_and_paints_one_drumstick_at_the_tip() {
    assert_single_sprite_at_tip(ToolKind::Select, None, true);
}

#[test]
fn select_tool_keeps_the_os_cursor() {
    let (_, cursor, sprites) = hover_lanes_with(ToolKind::Select, None, false, "DrumstickCursor");
    assert_eq!(cursor, egui::CursorIcon::Default);
    assert!(sprites.is_empty(), "Select shows no drumstick");
}

#[test]
fn keysound_roll_draw_and_alt_hide_os_cursor_and_paint_one_pencil_at_the_tip() {
    assert_single_sprite_at_tip(ToolKind::Select, Some(crate::tools::KeysoundTool::Draw), false);
    assert_single_sprite_at_tip(ToolKind::Select, Some(crate::tools::KeysoundTool::Select), true);
}

#[test]
fn keysound_roll_scissor_and_erase_keep_crosshair_without_pencil_or_drumstick() {
    for kt in [crate::tools::KeysoundTool::Split, crate::tools::KeysoundTool::Erase] {
        let (_, cursor, pencils) = hover_lanes_with(ToolKind::Select, Some(kt), false, "Pencil");
        assert_eq!(cursor, egui::CursorIcon::Crosshair);
        assert!(pencils.is_empty(), "{kt:?} shows no Pencil");
        let (_, _, sticks) = hover_lanes_with(ToolKind::Select, Some(kt), false, "DrumstickCursor");
        assert!(sticks.is_empty(), "Keysounds {kt:?} never shows Drumstick");
    }
}
