//! Kiai follows the active difficulty, independently of grid snap and bookmarks.
use super::color_schemes::{Restore, shapes};
use super::project_file::{click, shoot};
use super::{build_harness, copy_synthetic_multi_diff, finish_opening, open_copied_map, right_click};
use crate::tour_targets::{self, TourTarget};
use crate::{Native, theme};
use dawsu_editor::tempo::SnapMode;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Rect, Shape, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::{fs, path::PathBuf};

const START: f64 = 750.25;
const END: f64 = 1827.75;

fn opened(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf) {
    let (source, other) = copy_synthetic_multi_diff(scratch);
    // Two Kiai sections. The first includes a bookmark and a redundant effect point.
    // The second starts at a bar with simultaneous timing points and runs to song end.
    let osu = fs::read_to_string(&source).unwrap().replace("[Metadata]", "[Editor]\nBookmarks: 1250\n\n[Metadata]").replace(
        "2000,-100,4,2,1,80,0,0",
        &format!("{START},-100,4,2,0,70,0,1\n1000,-100,4,2,0,70,0,9\n{END},-100,4,2,0,70,0,0\n2000,500,4,2,0,70,1,0\n2000,-100,4,2,1,80,0,1"),
    );
    fs::write(&source, osu).unwrap();
    let mut h = build_harness(scratch);
    open_copied_map(&mut h, source);
    finish_opening(&mut h);
    h.state_mut().app.set_snap_options(true, 1, 4, SnapMode::Grid);
    h.state_mut().view.start_ms = 0.;
    h.state_mut().view.ms_per_px = 4.;
    h.run_steps(3);
    (h, other)
}

fn bands(h: &Harness<'_, Native>) -> Vec<Rect> {
    shapes(h)
        .filter_map(|s| match s {
            Shape::Rect(r) if r.fill == crate::overview_screen::rows::KIAI => Some(r.rect),
            _ => None,
        })
        .collect()
}

fn ruler(h: &Harness<'_, Native>, ms: f64) -> egui::Pos2 {
    let view = &h.state().view;
    pos2(view.drop_geom.time_left + view.x_of(ms), view.drop_geom.timeline.top() + 20.)
}

#[test]
fn kittest_kiai_ruler_and_objects_strip_follow_each_mode_and_difficulty() {
    let scratch = Scratch::new("editor-kiai-modes");
    let (mut h, other) = opened(&scratch);
    for (mode, shot) in [("Hitsounds", "hitsounds"), ("Drums", "drums"), ("Keysounds", "keysounds")] {
        if mode != "Hitsounds" {
            click(&mut h, mode);
        }
        shoot(&mut h, shot);
        let g = h.state().view.drop_geom;
        let top = g.timeline.top();
        let bottom = tour_targets::get(&h.ctx, TourTarget::OverviewAndStatus).unwrap().top();
        let spans = bands(&h);
        assert_eq!(spans.len(), 4, "{mode} should have two bands on the ruler and two on the full song strip, got {spans:?}");
        let [a, b, mini_a, mini_b] = spans[..] else { unreachable!() };
        for r in [a, b] {
            assert!(r.top() >= top + crate::cycle_ruler::CYCLE_BAND_H && r.bottom() <= top + crate::timeline::RULER_H, "{mode} {r:?}");
        }
        assert!((a.left() - ruler(&h, START).x).abs() <= 1. && (a.right() - ruler(&h, END).x).abs() <= 1.);
        assert!((b.left() - ruler(&h, 2000.).x).abs() <= 1.);
        assert!(mini_a.top() >= bottom && mini_b.top() >= bottom);
        let mini_width = g.timeline.right() - crate::zoom_sliders::STRIP_W - 8. - g.time_left;
        let overview_x = |ms| g.time_left + (ms / h.state().song.duration_ms) as f32 * mini_width;
        assert!((mini_a.left() - overview_x(START)).abs() <= 1. && (mini_a.right() - overview_x(END)).abs() <= 1.);
        assert!((mini_b.right() - overview_x(h.state().app.duration_ms())).abs() <= 1.);
        for label in ["Kiai 1", "Kiai 2"] {
            assert!(shapes(&h).any(|s| matches!(s, Shape::Text(t) if t.galley.text() == label)), "{mode} missing {label}");
        }
    }
    click(&mut h, "Hitsounds");
    h.state_mut().app.switch_difficulty(other.clone(), 0., 0.25);
    finish_opening(&mut h);
    h.run_steps(3);
    assert_eq!(h.state().app.document().unwrap().path, super::overview_screen::canonical(&other));
    assert!(bands(&h).is_empty(), "the previous difficulty's Kiai must disappear");
    shoot(&mut h, "other-difficulty");
}

#[test]
fn kittest_kiai_menu_loops_the_whole_section_from_a_clipped_view_without_snapping() {
    let scratch = Scratch::new("editor-kiai-menu");
    let (mut h, _) = opened(&scratch);
    let source = h.state().app.document().unwrap().path.clone();
    let bytes = fs::read(&source).unwrap();
    h.state_mut().view.start_ms = 1000.;
    h.state_mut().view.ms_per_px = 1.5;
    h.run_steps(2);
    let at = ruler(&h, 1400.);
    assert!(ruler(&h, START).x < h.state().view.drop_geom.time_left);
    let before = super::overview_screen::history_version(&h);
    let playhead = h.state().app.position_ms();
    h.hover_at(at);
    h.run_steps(4);
    shoot(&mut h, "hover");
    assert!(shapes(&h).any(|s| matches!(s, Shape::Text(t) if t.galley.text().contains("00:00.75025 – 00:01.82775"))));
    right_click(&mut h, at);
    shoot(&mut h, "menu");
    h.get_by_label("Loop this Kiai").click();
    h.run_steps(3);
    let app = &h.state().app;
    assert_eq!((app.locator_left(), app.locator_right(), app.cycle_enabled()), (START, END, true));
    assert_eq!(app.position_ms(), playhead);
    assert_eq!(super::overview_screen::history_version(&h), before);
    assert_eq!(fs::read(&source).unwrap(), bytes);
    h.state_mut().view.start_ms = 0.;
    h.state_mut().view.ms_per_px = 4.;
    h.run_steps(3);
    shoot(&mut h, "loop");
    let gap = ruler(&h, 1900.);
    right_click(&mut h, gap);
    assert!(h.query_by_label("Seek here").is_some());
    assert!(h.query_by_label("Loop this Kiai").is_none());
}

#[test]
fn kittest_kiai_clamps_pickups_to_the_song_and_keeps_millisecond_flashes_out_of_cycle() {
    let scratch = Scratch::new("editor-kiai-flashes");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let osu = fs::read_to_string(&source)
        .unwrap()
        .replace("0,500,4,2,0,70,1,0\n2000,-100,4,2,1,80,0,0", "-500,500,4,2,0,70,1,1\n1000,-100,4,2,0,70,0,0\n1100,-100,4,2,0,70,0,1\n1105,-100,4,2,0,70,0,0");
    fs::write(&source, osu).unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    finish_opening(&mut h);
    h.state_mut().view.start_ms = 900.;
    h.state_mut().view.ms_per_px = 0.5;
    h.run_steps(2);
    let tiny = ruler(&h, 1102.);
    right_click(&mut h, tiny);
    assert!(h.query_by_label("Loop this Kiai").is_none());
    h.get_by_label("Seek here").click();
    h.run_steps(3);
    let pickup = ruler(&h, 950.);
    right_click(&mut h, pickup);
    h.get_by_label("Loop this Kiai").click();
    h.run_steps(3);
    let app = &h.state().app;
    assert_eq!((app.locator_left(), app.locator_right(), app.cycle_enabled()), (0., 1000., true));
}

#[test]
fn kittest_kiai_hover_leaves_bookmark_pins_and_plain_seek_alone() {
    let scratch = Scratch::new("editor-kiai-hover");
    let (mut h, _) = opened(&scratch);
    let tick = ruler(&h, 1410.) + egui::vec2(0., 10.);
    h.hover_at(tick);
    h.run_steps(4);
    assert!(shapes(&h).any(|s| matches!(s, Shape::Text(t) if t.galley.text().contains("Right-click to loop this Kiai"))));
    super::click_at(&mut h, tick, 1);
    assert_eq!(h.state().app.position_ms(), 1375.);
    let pin = ruler(&h, 1250.) + egui::vec2(0., 10.);
    h.hover_at(pin);
    h.run_steps(4);
    shoot(&mut h, "bookmark");
    assert!(shapes(&h).any(|s| matches!(s, Shape::Text(t) if t.galley.text().contains("Bookmark 00:01:250"))));
    assert!(!shapes(&h).any(|s| matches!(s, Shape::Text(t) if t.galley.text().contains("Right-click to loop this Kiai"))));
    super::click_at(&mut h, pin, 1);
    assert_eq!(h.state().app.position_ms(), 1250.);
    assert!(!h.state().app.cycle_enabled());
}

#[test]
fn kittest_kiai_at_song_zoom_keeps_bar_numbers_and_short_flashes_readable() {
    let _palette = super::palette_lock();
    let scratch = Scratch::new("editor-kiai-song-zoom");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut osu = fs::read_to_string(&source).unwrap().replace(
        "2000,-100,4,2,1,80,0,0",
        "16000,-100,4,2,0,70,0,1\n48000,-100,4,2,0,70,0,0\n64000,-100,4,2,0,70,0,1\n64500,-100,4,2,0,70,0,0\n80000,-100,4,2,0,70,0,1\n112000,-100,4,2,0,70,0,0",
    );
    for i in 3..127 {
        let sound = if i % 4 == 0 {
            4
        } else if i % 2 == 0 {
            8
        } else {
            2
        };
        osu.push_str(&format!("256,192,{},1,{sound},2:2:0:75:\n", i * 1000));
    }
    fs::write(&source, osu).unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    finish_opening(&mut h);
    let _restore = Restore(h.ctx.clone(), theme::palette());
    h.get_by_label("Fit").click();
    h.run_steps(3);
    for light in [false, true] {
        if light {
            let mut cfg = crate::schemes::ColorConfig::default();
            cfg.rows.insert("rulerBg".into(), crate::schemes::hex_to_hsb("#efefef"));
            theme::set_palette(&h.ctx, crate::schemes::native_palette(&cfg));
            h.run_steps(3);
        }
        shoot(&mut h, if light { "whole-song-light" } else { "whole-song" });
        let spans = bands(&h);
        assert_eq!(spans.len(), 6, "a short flash still has a band on both timelines");
        assert!(spans[1].width() < 10.);
        let printed: Vec<_> = shapes(&h)
            .filter_map(|s| match s {
                Shape::Text(t) if (t.pos.y - ruler(&h, 0.).y).abs() < 10. => Some((t.galley.text(), Rect::from_min_size(t.pos, t.galley.size()))),
                _ => None,
            })
            .collect();
        let names: Vec<_> = printed.iter().filter(|(s, _)| s.starts_with("Kiai")).map(|(s, _)| *s).collect();
        assert_eq!(names, ["Kiai 1", "Kiai 3"], "{printed:?}");
        for (name, rect) in printed.iter().filter(|(s, _)| s.starts_with("Kiai")) {
            assert!(printed.iter().all(|(s, other)| s.parse::<u32>().is_err() || !rect.expand(2.).intersects(*other)), "{name} over a bar number");
        }
    }
}

#[test]
fn kiai_cycle_export_shows_the_same_fractional_bounds_as_the_ruler() {
    let scratch = Scratch::new("editor-kiai-export");
    let (mut h, _) = opened(&scratch);
    let at = ruler(&h, 1400.);
    right_click(&mut h, at);
    h.get_by_label("Loop this Kiai").click();
    h.run_steps(3);
    crate::export::smoke::open_export(&mut h);
    h.get_by_label("Cycle range only").click();
    crate::export::smoke::ready(&mut h, crate::export::smoke::ONE);
    shoot(&mut h, "fractional-export");
    assert!(h.query_by_label("00:00.75025 to 00:01.82775").is_some());
}

#[test]
fn hovering_the_ruler_explains_where_to_draw_a_cycle() {
    let scratch = Scratch::new("cycle-strip-hint");
    let (mut h, _) = opened(&scratch);
    h.hover_at(ruler(&h, 400.));
    h.run_steps(3);
    shoot(&mut h, "ruler-hint");
    assert!(h.query_by_label("Drag top strip").is_some());
    h.hover_at(h.state().view.drop_geom.outer.center());
    h.run_steps(3);
    assert!(h.query_by_label("Drag top strip").is_none());
}
