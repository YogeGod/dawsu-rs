//! Headless `egui_kittest` verification for `FIX-06`: with the Draw tool (or the live `Alt` Draw
//! override) over the lanes, the OS cursor hides and one drumstick sprite paints with its bead tip
//! on the pointer, instead of an OS cursor plus an offset drumstick badge (the double-cursor bug).

use super::{DEFAULT_SIZE, build_harness, copy_fixture_map, open_copied_map};
use dawsu_editor::tools::ToolKind;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, Pos2};
use egui_kittest::kittest::Queryable as _;

/// Hovers the lanes (or the keysound roll when `keys`) and returns `(pointer, cursor_icon, sprite_rects)`
/// matching `sprite_name` (`"Drumstick"` in Hitsounds, `"Pencil"` in Keysounds).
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
        if keys_tool.is_some() { ("Pencil", crate::timeline_ux::PENCIL_HOTSPOT) } else { ("Drumstick", crate::timeline_ux::DRUMSTICK_HOTSPOT) };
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
fn draw_tool_hides_os_cursor_and_paints_one_drumstick_at_the_tip() {
    assert_single_sprite_at_tip(ToolKind::Draw, None, false);
}

#[test]
fn alt_draw_override_hides_os_cursor_and_paints_one_drumstick_at_the_tip() {
    assert_single_sprite_at_tip(ToolKind::Select, None, true);
}

#[test]
fn select_tool_keeps_the_os_cursor() {
    let (_, cursor, sprites) = hover_lanes_with(ToolKind::Select, None, false, "Drumstick");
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
        let (_, _, sticks) = hover_lanes_with(ToolKind::Select, Some(kt), false, "Drumstick");
        assert!(sticks.is_empty(), "Keysounds {kt:?} never shows Drumstick");
    }
}
