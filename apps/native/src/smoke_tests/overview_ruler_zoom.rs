//! P3-02b SCR-1b: the Overview ruler, zoom, hover, follow and info strip.

use super::overview_screen::{click_at, four_diff_mapset, history_version, osu_bytes, row_labels, row_rect, set_stars, settle_overview};
use super::*;
use crate::overview_screen::{HEADER_W, LEGEND, MASTER, Screen, info_text, ruler, view};
use dawsu_application::mapset_overview::sections::SectionKind;

/// Every shape of the last frame, with nested lists flattened.
fn shapes(harness: &Harness<'_, Native>) -> Vec<egui::Shape> {
    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }
    let mut out = Vec::new();
    for clipped in &harness.output().shapes {
        flatten(&clipped.shape, &mut out);
    }
    out
}

/// Painted texts inside `rect`: `(left x, text)`.
fn texts_in(harness: &Harness<'_, Native>, rect: egui::Rect) -> Vec<(f32, String)> {
    shapes(harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) if rect.contains(t.visual_bounding_rect().center()) => Some((t.pos.x, t.galley.text().to_string())),
            _ => None,
        })
        .collect()
}

/// The hit diamonds drawn over `rect` (4-point polygons in an `overview_colour` band): centre x.
fn diamonds_in(harness: &Harness<'_, Native>, rect: egui::Rect) -> Vec<f32> {
    let bands: Vec<_> = LEGEND.iter().map(|(v, _)| crate::timeline::overview_colour(*v)).collect();
    shapes(harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Path(path) if path.points.len() == 4 && bands.contains(&path.fill) => {
                let bounds = egui::Rect::from_points(&path.points);
                rect.contains(bounds.center()).then_some(bounds.center().x)
            }
            _ => None,
        })
        .collect()
}

/// The 4-difficulty mapset; `edit` changes the `[Hard]` (anchor) text before it opens.
fn open_with(scratch: &Scratch, size: egui::Vec2, edit: impl FnOnce(String) -> String) -> (Harness<'static, Native>, PathBuf) {
    let (_, hard) = four_diff_mapset(scratch);
    let text = fs::read_to_string(&hard).unwrap();
    fs::write(&hard, edit(text)).unwrap();
    let mut harness = build_harness_with_size(scratch, size);
    open_copied_map_to_overview(&mut harness, hard.clone());
    settle_overview(&mut harness);
    assert_eq!(harness.state().overview.screen, Screen::Overview);
    (harness, hard)
}

fn open(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf) {
    open_with(scratch, DEFAULT_SIZE, |t| t)
}

/// A row's lane (right of the header column).
fn lane(harness: &Harness<'_, Native>, version: &str) -> egui::Rect {
    let rect = row_rect(harness, version);
    egui::Rect::from_min_max(egui::pos2(rect.left() + HEADER_W, rect.top()), rect.max)
}

fn duration(harness: &Harness<'_, Native>) -> f64 {
    harness.state().app.duration_ms()
}

/// Sets the zoom and the first visible time.
fn set_view(harness: &mut Harness<'_, Native>, zoom: f32, start_ms: f64) {
    let d = duration(harness);
    let v = &mut harness.state_mut().overview.view;
    v.set_zoom(zoom);
    v.scroll = (start_ms / d).clamp(0.0, 1.0 - v.span());
    harness.run_steps(2);
}

/// Each hit of the row with the number of lane rows it draws on.
fn marks_of(harness: &Harness<'_, Native>, version: &str) -> Vec<(f64, usize)> {
    let row = harness.state().app.mapset_overview().rows.iter().find(|r| r.version == version).unwrap().clone();
    row.hits.iter().map(|h| (h.0, crate::overview_screen::rows::mark_rows(h, row.lane_count()).len())).collect()
}

/// The row's hits, sorted by time.
fn hits_of(harness: &Harness<'_, Native>, version: &str) -> Vec<(f64, u8)> {
    let mut hits: Vec<(f64, u8)> = harness.state().app.mapset_overview().rows.iter().find(|r| r.version == version).unwrap().hits.iter().map(|h| (h.0, h.1)).collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits
}

fn shift_wheel(harness: &mut Harness<'_, Native>, at: egui::Pos2, delta_y: f32) {
    harness.input_mut().events.push(egui::Event::PointerMoved(at));
    harness.step();
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, delta_y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::SHIFT,
    });
    harness.step();
}

#[test]
fn legend_bands_match_overview_colour() {
    let scratch = Scratch::new("overview-legend");
    let (harness, _) = open(&scratch);
    assert_eq!(LEGEND.map(|(v, _)| v), [20, 60, 100]);
    let ruler_top = harness.get_by_label(ruler::LABEL).rect().top();
    let swatches: Vec<egui::Color32> = shapes(&harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if r.rect.top() < ruler_top && (r.rect.width() - 10.0).abs() < 0.5 && (r.rect.height() - 10.0).abs() < 0.5 => Some(r.fill),
            _ => None,
        })
        .collect();
    for (volume, text) in LEGEND {
        assert!(swatches.contains(&crate::timeline::overview_colour(volume)), "{text} swatch is overview_colour({volume}): {swatches:?}");
        assert!(harness.query_by_label(text).is_some(), "legend text {text}");
    }
    assert!(swatches.contains(&crate::overview_screen::rows::KIAI), "kiai swatch in the ruler's kiai colour");
}

#[test]
fn zoom_draws_one_textured_quad_per_row_plus_visible_hits_above_2x() {
    let scratch = Scratch::new("overview-zoom-quads");
    let (mut harness, _) = open(&scratch);
    let versions = ["Hitsounds", "Hard", "Normal", "Easy"];
    for zoom in [1.0, 2.0, 4.0, 8.0] {
        set_view(&mut harness, zoom, 900.0);
        let ids = crate::overview_screen::rows::state(&harness.ctx).lock().unwrap().textures.ids();
        assert_eq!(ids.len(), 4, "4 difficulties");
        let meshes: Vec<_> = shapes(&harness).into_iter().filter_map(|s| match s {
            egui::Shape::Mesh(mesh) if ids.contains(&mesh.texture_id) => Some(mesh),
            _ => None,
        }).collect();
        assert_eq!(meshes.len(), 4, "one textured quad per row at {zoom}x");
        let view = harness.state().overview.view;
        for mesh in &meshes {
            let u = mesh.vertices.iter().map(|v| v.uv.x);
            let (lo, hi) = (u.clone().fold(f32::MAX, f32::min), u.fold(f32::MIN, f32::max));
            assert!((lo - view.scroll as f32).abs() < 1e-4 && (hi - lo - 1.0 / zoom).abs() < 1e-4, "UV sub-rectangle at {zoom}x: {lo}..{hi}");
        }
        let lane_rect = lane(&harness, "Hard");
        let m = view.mapping(lane_rect.left(), lane_rect.width(), duration(&harness));
        let (start, end) = m.window();
        let expected: usize = if zoom > view::SHAPES_ABOVE {
            // One diamond per visible hit per lane row it sounds on.
            versions.iter().map(|v| marks_of(&harness, v).iter().filter(|(ms, _)| start <= *ms && *ms <= end).map(|(_, rows)| rows).sum::<usize>()).sum()
        } else {
            0
        };
        let drawn: usize = versions.iter().map(|v| diamonds_in(&harness, row_rect(&harness, v)).len()).sum();
        assert_eq!(drawn, expected, "visible-hit shapes at {zoom}x");
        assert_eq!(harness.state().overview.drawn_hits, expected);
        if zoom > view::SHAPES_ABOVE {
            assert!(expected > 0, "the view at {zoom}x shows hits");
        }
    }
}

#[test]
fn zoom_8x_keeps_hits_within_2px_of_their_time() {
    let scratch = Scratch::new("overview-zoom-8x");
    // A fixed 1024 px lane: measure the window margin first.
    let margin = {
        let (harness, _) = open(&Scratch::new("overview-zoom-8x-measure"));
        DEFAULT_SIZE.x - lane(&harness, "Hard").width()
    };
    let (mut harness, _) = open_with(&scratch, egui::vec2(1024.0 + margin, DEFAULT_SIZE.y), |t| t);
    let lane_rect = lane(&harness, "Hard");
    assert!((lane_rect.width() - 1024.0).abs() < 0.5, "lane is 1024 px: {lane_rect:?}");
    set_view(&mut harness, 8.0, 950.0);
    let d = duration(&harness);
    let scroll = harness.state().overview.view.scroll;
    let tex_w = crate::overview_screen::rows::tex_w(&harness.ctx) as f64;
    let diamonds = diamonds_in(&harness, row_rect(&harness, "Hard"));
    let mut checked = 0;
    for (ms, _) in hits_of(&harness, "Hard") {
        let x = lane_rect.left() as f64 + (ms / d - scroll) * 8.0 * 1024.0;
        if !(lane_rect.left() as f64..=lane_rect.right() as f64).contains(&x) {
            continue;
        }
        checked += 1;
        let nearest = diamonds.iter().map(|c| (f64::from(*c) - x).abs()).fold(f64::MAX, f64::min);
        assert!(nearest <= 2.0, "diamond of {ms} ms is {nearest} px from its time");
        // The baked column under the quad: its centre is on screen within 2 px too.
        let column = ((ms / d) * tex_w).floor();
        let centre = lane_rect.left() as f64 + ((column + 0.5) / tex_w - scroll) * 8.0 * 1024.0;
        assert!((centre - x).abs() <= 2.0, "texture column of {ms} ms is {} px off", (centre - x).abs());
    }
    assert!(checked >= 2, "the 8x view shows at least two hits ({checked})");
}

#[test]
fn ruler_bar_labels_never_overlap_at_any_zoom() {
    let scratch = Scratch::new("overview-ruler-labels");
    // Several red lines: a fast 7/4 part and a 3/4 part.
    let (mut harness, _) = open_with(&scratch, DEFAULT_SIZE, |t| t.replace("0,500,4,1,0,100,1,0", "0,500,4,1,0,100,1,0\n1200,150,7,1,0,100,1,0\n2600,300,3,1,0,100,1,0"));
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let lane_left = ruler_rect.left() + HEADER_W;
    let lane_w = ruler_rect.width() - HEADER_W;
    let tempo = ruler::sections(&harness.state().app);
    assert_eq!(tempo.len(), 3);
    for tenth in 10..=80 {
        let zoom = tenth as f32 / 10.0;
        for start in [0.0, 1000.0, 2000.0, 4000.0] {
            set_view(&mut harness, zoom, start);
            let view = harness.state().overview.view;
            let (_, labels) = ruler::marks(&tempo, &view.mapping(lane_left, lane_w, duration(&harness)));
            assert!(labels.windows(2).all(|w| w[1].0 - w[0].0 >= view::LABEL_GAP), "zoom {zoom} at {start}: {labels:?}");
            if tenth % 10 == 0 && start == 0.0 {
                // The drawn labels: numbers inside the ruler, 48 px apart and not overlapping.
                let mut drawn: Vec<(f32, String)> = texts_in(&harness, ruler_rect).into_iter().filter(|(_, t)| t.parse::<i64>().is_ok()).collect();
                drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
                assert!(!drawn.is_empty(), "bar numbers at {zoom}x");
                assert!(drawn.windows(2).all(|w| w[1].0 - w[0].0 >= view::LABEL_GAP), "drawn at {zoom}x: {drawn:?}");
            }
        }
    }
}

#[test]
fn ruler_click_seeks_without_editing() {
    let scratch = Scratch::new("overview-ruler-seek");
    let (mut harness, hard) = open(&scratch);
    let bytes = osu_bytes(&hard);
    let version = history_version(&harness);
    let app = &harness.state().app;
    let cycle = (app.locator_left(), app.locator_right(), app.cycle_enabled());
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let lane_left = ruler_rect.left() + HEADER_W;
    let lane_w = ruler_rect.width() - HEADER_W;
    let d = duration(&harness);
    let at = |f: f32| egui::pos2(lane_left + lane_w * f, ruler_rect.center().y);
    let near = |harness: &Harness<'_, Native>, f: f64| (harness.state().app.position_ms() - d * f).abs() <= 2.0 * d / f64::from(lane_w);

    click_at(&mut harness, at(0.5), 1);
    assert!(near(&harness, 0.5), "click seeks to the middle: {}", harness.state().app.position_ms());
    // A drag seeks along.
    harness.input_mut().events.push(egui::Event::PointerButton { pos: at(0.25), button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    harness.step();
    for f in [0.4, 0.6, 0.75] {
        harness.input_mut().events.push(egui::Event::PointerMoved(at(f)));
        harness.step();
    }
    harness.input_mut().events.push(egui::Event::PointerButton { pos: at(0.75), button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    harness.run_steps(2);
    assert!(near(&harness, 0.75), "drag seeks: {}", harness.state().app.position_ms());
    // Hover names bar:beat.
    harness.input_mut().events.push(egui::Event::PointerMoved(at(0.0) + egui::vec2(1.0, 0.0)));
    harness.run_steps(2);
    assert!(harness.query_by_label("1:1").is_some(), "bar:beat on the ruler");

    let app = &harness.state().app;
    assert_eq!((app.locator_left(), app.locator_right(), app.cycle_enabled()), cycle, "the cycle region never changes");
    assert_eq!(history_version(&harness), version, "no edit");
    assert_eq!(osu_bytes(&hard), bytes, "no file changes");
    assert_eq!(harness.state().overview.screen, Screen::Overview);
}

#[test]
fn kiai_band_spans_kiai_section() {
    let scratch = Scratch::new("overview-kiai");
    let (harness, _) = open_with(&scratch, DEFAULT_SIZE, |t| {
        t.replace("0,500,4,1,0,100,1,0", "0,500,4,1,0,100,1,0\n1000,-100,4,1,0,100,0,1\n2000,-100,4,1,0,100,0,0")
            .replace("[Metadata]", "[Editor]\nBookmarks: 3000\n\n[Metadata]")
    });
    let sections = harness.state().app.overview_sections();
    let kiai: Vec<_> = sections.iter().filter(|s| s.kind == SectionKind::Kiai).collect();
    assert_eq!(kiai.len(), 1, "{sections:?}");
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let view = harness.state().overview.view;
    let m = view.mapping(ruler_rect.left() + HEADER_W, ruler_rect.width() - HEADER_W, duration(&harness));
    let bands: Vec<egui::Rect> = shapes(&harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if r.fill == crate::overview_screen::rows::KIAI && ruler_rect.contains(r.rect.center()) => Some(r.rect),
            _ => None,
        })
        .collect();
    assert_eq!(bands.len(), 1, "{bands:?}");
    assert!((bands[0].left() - m.x_of(kiai[0].start)).abs() < 1.0 && (bands[0].right() - m.x_of(kiai[0].end)).abs() < 1.0, "band {:?} spans {:?}", bands[0], kiai[0]);
    assert!((bands[0].height() - ruler_rect.height()).abs() < 1.0);
    let texts = texts_in(&harness, ruler_rect);
    let bookmark = texts.iter().find(|(_, t)| t == "Bookmark 1").expect("bookmark divider label");
    assert!((bookmark.0 - m.x_of(3000.0)).abs() < 5.0, "{bookmark:?}");
}

#[test]
fn hover_shows_nearest_hit_time_and_volume() {
    let scratch = Scratch::new("overview-hover");
    let (mut harness, _) = open(&scratch);
    let lane_rect = lane(&harness, "Hard");
    let m = harness.state().overview.view.mapping(lane_rect.left(), lane_rect.width(), duration(&harness));
    let (ms, volume) = hits_of(&harness, "Hard")[0];
    harness.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(m.x_of(ms) + 4.0, lane_rect.center().y)));
    harness.run_steps(2);
    let expected = crate::overview_screen::hover_text((ms, volume));
    assert!(expected.contains(&crate::transport::clock(ms)) && expected.contains(&format!("Volume {volume}%")) && expected.contains("Double-click to open at this time"));
    assert!(harness.query_by_label_contains(&format!("{} · Volume {volume}%", crate::transport::clock(ms))).is_some(), "the tooltip names {expected:?}");
    // Far from every hit: no hit readout.
    harness.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(lane_rect.right() - 5.0, lane_rect.center().y)));
    harness.run_steps(2);
    // (The info strip also says "Volume at playhead"; the hit readout starts with a time.)
    let readouts = harness.query_all_by_label_contains("· Volume").filter(|n| !n.accesskit_node().label().or_else(|| n.accesskit_node().value()).unwrap_or_default().contains("Average volume")).count();
    assert_eq!(readouts, 0, "no hit within 6 px");
}

#[test]
fn info_strip_shows_selected_row_stats() {
    let scratch = Scratch::new("overview-info");
    let (mut harness, _) = open(&scratch);
    let hard = row_rect(&harness, "Hard");
    click_at(&mut harness, egui::pos2(hard.left() + 120.0, hard.center().y), 1);
    harness.state_mut().app.seek(1700.0);
    harness.run_steps(2);
    let hits = hits_of(&harness, "Hard");
    let average = (hits.iter().map(|h| f64::from(h.1)).sum::<f64>() / hits.len() as f64).round();
    let at_playhead = hits.iter().rev().find(|h| h.0 <= 1700.0).unwrap().1;
    let text = format!("Hard: {} hits · Average volume {average}% · Volume at playhead {at_playhead}%", hits.len());
    let row = harness.state().app.mapset_overview().rows.iter().find(|r| r.version == "Hard").unwrap().clone();
    assert_eq!(info_text(&row, &hits, 1700.0), text);
    assert!(harness.query_by_label(&text).is_some(), "the strip shows {text:?}");
    let strip = harness.get_by_label(&text).rect();
    assert!(strip.bottom() <= DEFAULT_SIZE.y && strip.top() > hard.bottom(), "at the bottom: {strip:?}");
}

#[test]
fn follow_keeps_playhead_visible_unless_user_scrolled() {
    let scratch = Scratch::new("overview-follow");
    let (mut harness, _) = open(&scratch);
    set_view(&mut harness, 8.0, 0.0);
    let d = duration(&harness);
    let shows = |harness: &Harness<'_, Native>, ms: f64| {
        let v = harness.state().overview.view;
        let f = ms / d;
        v.scroll <= f && f <= v.scroll + v.span()
    };
    harness.state_mut().app.seek(4000.0);
    harness.run_steps(2);
    assert!(!shows(&harness, 4000.0), "stopped: the view stays");
    harness.state_mut().app.set_simulated_playing_for_tests(Some(true));
    harness.run_steps(2);
    assert!(shows(&harness, 4000.0), "playing: the view follows the playhead");
    // A manual scroll (Shift + wheel) holds the view for 2 s.
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    shift_wheel(&mut harness, ruler_rect.center(), 100_000.0);
    assert_eq!(harness.state().overview.view.scroll, 0.0, "Shift + wheel scrolls to the start");
    harness.run_steps(60);
    assert!(!shows(&harness, 4000.0), "held after the manual scroll");
    harness.run_steps(80);
    assert!(shows(&harness, 4000.0), "follows again 2 s after the scroll");
    harness.state_mut().app.set_simulated_playing_for_tests(None);
}

#[test]
fn master_row_has_amber_border_and_badge() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-master");
    let (harness, _) = open(&scratch);
    let p = theme::palette();
    let all = shapes(&harness);
    for version in ["Hitsounds", "Hard", "Normal", "Easy"] {
        let rect = row_rect(&harness, version);
        let border = all.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == p.warning && (r.rect.width() - 3.0).abs() < 0.1 && (r.rect.left() - rect.left()).abs() < 0.1 && rect.contains(r.rect.center())));
        let badge = texts_in(&harness, rect).iter().any(|(_, t)| t == MASTER);
        let master = version == "Hitsounds";
        assert_eq!(border, master, "{version}: 3 px amber border");
        assert_eq!(badge, master, "{version}: Master badge");
    }
}

#[test]
fn unrated_row_shows_dash_and_sorts_by_hits() {
    let scratch = Scratch::new("overview-unrated");
    let (mut harness, _) = open(&scratch);
    assert_eq!(row_labels(&harness), ["Hitsounds", "Hard", "Normal", "Easy"], "unrated: by hit count (4, 3, 2)");
    let dash = |harness: &Harness<'_, Native>, version: &str| texts_in(harness, row_rect(harness, version)).iter().any(|(_, t)| t == "–");
    for version in ["Hitsounds", "Hard", "Normal", "Easy"] {
        assert!(dash(&harness, version), "{version} shows –");
    }
    set_stars(&mut harness, &[("Easy", 2.0)]);
    assert_eq!(row_labels(&harness), ["Hitsounds", "Easy", "Hard", "Normal"], "rated first, the unrated rest by hits");
    assert!(!dash(&harness, "Easy"));
    assert!(dash(&harness, "Hard") && dash(&harness, "Normal"));
}

#[test]
fn header_with_zoom_fits_at_1024x640() {
    let scratch = Scratch::new("overview-header-cramped");
    let (harness, _) = open_with(&scratch, CRAMPED_SIZE, |t| t);
    let viewport = harness.ctx.content_rect();
    assert_label_in_viewport(&harness, "Open in editor", "Overview header at 1024x640");
    let zoom = harness.query_all_by_label_contains("Zoom").next().expect("zoom slider").rect();
    assert_rect_in_viewport(zoom, viewport, "zoom slider at 1024x640");
    let info = harness.query_by_label_contains("Hard: 4 hits").expect("info strip for the anchor row").rect();
    assert_rect_in_viewport(info, viewport, "info strip at 1024x640");
}

#[test]
fn bookmark_at_or_inside_kiai_keeps_its_divider() {
    let scratch = Scratch::new("overview-kiai-bookmark");
    // Bookmark 1 at the kiai start, Bookmark 2 inside the kiai.
    let (harness, _) = open_with(&scratch, DEFAULT_SIZE, |t| {
        t.replace("0,500,4,1,0,100,1,0", "0,500,4,1,0,100,1,0\n1000,-100,4,1,0,100,0,1\n2000,-100,4,1,0,100,0,0")
            .replace("[Metadata]", "[Editor]\nBookmarks: 1000,1500\n\n[Metadata]")
    });
    let sections = harness.state().app.overview_sections();
    let starts: Vec<_> = sections.iter().filter(|s| s.start == 1000.0 || s.start == 1500.0).collect();
    assert!(starts.len() == 2 && starts.iter().all(|s| s.kind == SectionKind::Kiai), "both bookmarks start kiai sections: {sections:?}");
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let m = harness.state().overview.view.mapping(ruler_rect.left() + HEADER_W, ruler_rect.width() - HEADER_W, duration(&harness));
    let texts = texts_in(&harness, ruler_rect);
    let all = shapes(&harness);
    let accent = theme::palette().accent;
    for (label, ms) in [("Bookmark 1", 1000.0), ("Bookmark 2", 1500.0)] {
        let x = m.x_of(ms);
        let found = texts.iter().find(|(_, t)| t == label).unwrap_or_else(|| panic!("{label} divider label: {texts:?}"));
        assert!((found.0 - x).abs() < 5.0, "{label} at {ms} ms: {found:?}");
        let divider = all.iter().any(|s| matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == accent && (points[0].x - x).abs() < 0.5 && (points[1].x - x).abs() < 0.5));
        assert!(divider, "{label} divider line at x {x}");
    }
}

#[test]
fn zoom_keys_change_the_zoom() {
    let scratch = Scratch::new("overview-zoom-keys");
    let (mut harness, _) = open(&scratch);
    let zoom = |harness: &Harness<'_, Native>| harness.state().overview.view.zoom;
    assert_eq!(zoom(&harness), view::MIN_ZOOM);
    let editor_zoom = harness.state().app.zoom();
    // The editor's zoom keys: zoomIn (H) and zoomOut (G).
    harness.key_press(egui::Key::H);
    harness.run_steps(2);
    assert!((zoom(&harness) - view::ZOOM_STEP).abs() < 1e-4, "zoom in: {}", zoom(&harness));
    for _ in 0..20 {
        harness.key_press(egui::Key::H);
    }
    harness.run_steps(2);
    assert_eq!(zoom(&harness), view::MAX_ZOOM, "zoom in stops at the maximum");
    for _ in 0..20 {
        harness.key_press(egui::Key::G);
    }
    harness.run_steps(2);
    assert_eq!(zoom(&harness), view::MIN_ZOOM, "zoom out stops at the minimum");
    assert_eq!(harness.state().app.zoom(), editor_zoom, "the editor's own zoom never changes");
    assert_eq!(harness.state().overview.screen, Screen::Overview);
}

#[test]
fn tab_never_focuses_the_ruler() {
    let scratch = Scratch::new("overview-ruler-focus");
    let (mut harness, _) = open(&scratch);
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    // Not focusable at all: egui offers the Focus action only for focusable senses.
    assert!(!harness.get_by_label(ruler::LABEL).accesskit_node().data().supports_action(egui::accesskit::Action::Focus), "the ruler is not focusable");
    click_at(&mut harness, egui::pos2(ruler_rect.left() + HEADER_W + 40.0, ruler_rect.center().y), 1);
    for _ in 0..40 {
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        assert!(!harness.get_by_label(ruler::LABEL).is_focused(), "the ruler took keyboard focus");
    }
}

/// Presses `button` at `from`, moves to `to` in four steps and releases.
fn drag(harness: &mut Harness<'_, Native>, button: egui::PointerButton, from: egui::Pos2, to: egui::Pos2) {
    harness.input_mut().events.push(egui::Event::PointerMoved(from));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton { pos: from, button, pressed: true, modifiers: egui::Modifiers::NONE });
    harness.step();
    for f in [0.25, 0.5, 0.75, 1.0] {
        harness.input_mut().events.push(egui::Event::PointerMoved(from + (to - from) * f));
        harness.step();
    }
    harness.input_mut().events.push(egui::Event::PointerButton { pos: to, button, pressed: false, modifiers: egui::Modifiers::NONE });
    harness.run_steps(2);
}

#[test]
fn middle_drag_on_ruler_scrolls_and_holds_follow() {
    let scratch = Scratch::new("overview-ruler-middle");
    let (mut harness, _) = open(&scratch);
    set_view(&mut harness, 8.0, 0.0);
    let position = harness.state().app.position_ms();
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let lane_w = ruler_rect.width() - HEADER_W;
    let from = egui::pos2(ruler_rect.left() + HEADER_W + lane_w * 0.75, ruler_rect.center().y);
    drag(&mut harness, egui::PointerButton::Middle, from, from - egui::vec2(200.0, 0.0));
    let v = harness.state().overview.view;
    let moved = v.scroll * f64::from(lane_w) * 8.0;
    assert!(moved > 150.0 && moved <= 200.5, "dragging 200 px left scrolls about 200 px later: {moved}");
    assert!(v.user_at.is_some(), "the drag holds the follow");
    assert_eq!(harness.state().app.position_ms(), position, "middle-drag never seeks");
    // While playing, the held view does not jump to the playhead at once.
    harness.state_mut().app.set_simulated_playing_for_tests(Some(true));
    harness.run_steps(2);
    assert_eq!(harness.state().overview.view.scroll, v.scroll, "held after the middle-drag");
    harness.state_mut().app.set_simulated_playing_for_tests(None);
}

#[test]
fn dragging_zoom_slider_zooms_and_keeps_screen_keys() {
    let scratch = Scratch::new("overview-zoom-slider");
    let (mut harness, _) = open_with(&scratch, CRAMPED_SIZE, |t| t);
    let slider = harness.get_by_role_and_label(egui::accesskit::Role::Slider, "Zoom").rect();
    let kiai = harness.get_by_label("Kiai").rect();
    assert!(!slider.intersects(kiai), "the slider {slider:?} never covers the Kiai legend {kiai:?}");
    drag(&mut harness, egui::PointerButton::Primary, egui::pos2(slider.left() + 1.0, slider.center().y), egui::pos2(slider.right() - 1.0, slider.center().y));
    let zoom = harness.state().overview.view.zoom;
    assert!(zoom > 7.0, "dragging to the right end zooms in: {zoom}");
    assert!(harness.query_by_label(&format!("{zoom:.1}×")).is_some(), "the value label shows {zoom:.1}×");
    // The screen keys still work after the drag: Space plays, Down selects a row, Enter opens it.
    harness.state_mut().app.set_simulated_playing_for_tests(Some(false));
    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(harness.state().app.is_playing(), "Space plays after the slider drag");
    harness.state_mut().app.set_simulated_playing_for_tests(None);
    let before = harness.state().overview.selected.clone();
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(2);
    let selected = harness.state().overview.selected.clone();
    assert!(selected.is_some() && selected != before, "Down moves the selection after the slider drag: {selected:?}");
    let path = selected.unwrap();
    harness.key_press(egui::Key::Enter);
    step_until(&mut harness, Duration::from_secs(10), |n| n.overview.screen == Screen::Editor && n.app.document().is_some_and(|d| d.path == path) && !n.app.is_busy());
    assert_eq!(harness.state().overview.screen, Screen::Editor, "Enter opens the selected row");
}

// R-OVX-REGIONS: the pinned hitsound row's divider, the Master hit count, bookmark labels.

/// The full-width divider rects (`DIVIDER_H` tall, in the border color) of the last frame.
fn dividers(harness: &Harness<'_, Native>) -> Vec<egui::Rect> {
    let border = theme::palette().border;
    shapes(harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if r.fill == border && (r.rect.height() - crate::overview_screen::DIVIDER_H).abs() < 0.1 => Some(r.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn hitsound_row_gets_a_divider_from_the_top_bar() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-divider");
    let (harness, _) = open(&scratch);
    let master = row_rect(&harness, "Hitsounds");
    let first = ["Hard", "Normal", "Easy"].map(|v| row_rect(&harness, v)).into_iter().min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let found = dividers(&harness);
    assert_eq!(found.len(), 1, "one divider: {found:?}");
    let divider = found[0];
    assert!(divider.top() >= master.bottom() - 0.5 && divider.bottom() <= first.top() + 0.5, "between the Master row {master:?} and {first:?}: {divider:?}");
    // It runs the full width, header column included, like the ruler (the top bar) above it.
    assert!((divider.left() - ruler_rect.left()).abs() < 0.5 && (divider.right() - ruler_rect.right()).abs() < 0.5, "{divider:?} vs ruler {ruler_rect:?}");
    // The Master row sits right under the ruler, so the top bar runs on into it.
    assert!((master.top() - ruler_rect.bottom()).abs() < 0.5, "Master row {master:?} under the ruler {ruler_rect:?}");
}

#[test]
fn no_hitsound_row_no_divider() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-no-divider");
    let (_, hard) = four_diff_mapset(&scratch);
    let hs = hard.with_file_name("dawsu! - Journey (Tests) [Hitsounds].osu");
    let text = fs::read_to_string(&hs).unwrap().replace("Version:Hitsounds", "Version:Insane");
    fs::write(hs.with_file_name("dawsu! - Journey (Tests) [Insane].osu"), text).unwrap();
    fs::remove_file(&hs).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hard);
    settle_overview(&mut harness);
    assert!(harness.state().app.mapset_overview().rows.iter().all(|r| !r.is_hs), "no hitsound row");
    assert!(dividers(&harness).is_empty(), "no divider without a hitsound row");
}

#[test]
fn master_header_shows_its_hit_count() {
    let scratch = Scratch::new("overview-master-hits");
    let (harness, _) = open(&scratch);
    let rect = row_rect(&harness, "Hitsounds");
    let count = harness.state().app.mapset_overview().rows.iter().find(|r| r.is_hs).unwrap().hits.len();
    let wanted = format!("{count} hits");
    let tag = shapes(&harness)
        .iter()
        .find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == MASTER && rect.contains(t.visual_bounding_rect().center()) => Some(t.visual_bounding_rect()),
            _ => None,
        })
        .expect("Master tag");
    // The text and the clip it draws under: the hit count must be inside the clip, not under the tag.
    let shown = harness.output().shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text().contains(&wanted) && rect.contains(t.visual_bounding_rect().center()) => Some((t.pos.x, t.galley.text().to_string(), c.clip_rect)),
        _ => None,
    });
    let (left, text, clip) = shown.unwrap_or_else(|| panic!("the Master header names {wanted}"));
    assert!(text.starts_with(&wanted), "the count comes first: {text:?}");
    let font = egui::FontId::proportional(11.0);
    let width = harness.ctx.fonts_mut(|f| f.layout_no_wrap(wanted.clone(), font, egui::Color32::WHITE).size().x);
    let count_rect = egui::Rect::from_min_size(egui::pos2(left, rect.bottom() - 20.0), egui::vec2(width, 12.0));
    assert!(clip.contains_rect(egui::Rect::from_x_y_ranges(count_rect.x_range(), clip.y_range())), "{wanted} {count_rect:?} inside its clip {clip:?}");
    assert!(count_rect.right() <= rect.left() + HEADER_W && !count_rect.intersects(tag), "{wanted} {count_rect:?} beside the Master tag {tag:?}");
}

#[test]
fn bookmark_labels_never_overlap_at_1x() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-bookmark-labels");
    // Four bookmarks, three of them a few pixels apart at 1x.
    let (harness, _) = open_with(&scratch, DEFAULT_SIZE, |t| t.replace("[Metadata]", "[Editor]\nBookmarks: 1000,1050,1100,2500\n\n[Metadata]"));
    assert_eq!(harness.state().overview.view.zoom, 1.0);
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let labels: Vec<egui::Rect> = shapes(&harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text().starts_with("Bookmark") && ruler_rect.contains(t.visual_bounding_rect().center()) => Some(t.visual_bounding_rect()),
            _ => None,
        })
        .collect();
    assert!(labels.len() >= 2, "the first and last bookmark keep their labels: {labels:?}");
    for (i, a) in labels.iter().enumerate() {
        for b in &labels[i + 1..] {
            assert!(!a.intersects(*b), "labels overlap: {a:?} {b:?}");
        }
    }
    // Every bookmark still draws its divider line.
    let accent = theme::palette().accent;
    let m = harness.state().overview.view.mapping(ruler_rect.left() + HEADER_W, ruler_rect.width() - HEADER_W, duration(&harness));
    let all = shapes(&harness);
    for ms in [1000.0, 1050.0, 1100.0, 2500.0] {
        let x = m.x_of(ms);
        let line = all.iter().any(|s| matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == accent && (points[0].x - x).abs() < 0.5 && ruler_rect.contains(points[0])));
        assert!(line, "divider line at {ms} ms");
    }
}

/// Writes a CPU preview of the Overview rows at 1x (ruler band, the pinned Master row, its
/// divider, each row's tier-colored region and its baked lane texture) to the PNG path in
/// `DAWSU_OVERVIEW_PREVIEW`, for the owner's visual QA. Not a wgpu render: no text, nearest-texel
/// sampling. Run: `cargo test -p dawsu-native overview_preview_png -- --ignored`.
#[test]
#[ignore = "writes a preview PNG for visual QA"]
fn overview_preview_png() {
    let Ok(out) = std::env::var("DAWSU_OVERVIEW_PREVIEW") else { return };
    let scratch = Scratch::new("overview-preview");
    let (harness, _) = open(&scratch);
    let p = theme::palette();
    let ov = harness.state().app.mapset_overview().clone();
    let d = duration(&harness);
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let last = ov.rows.iter().map(|r| row_rect(&harness, &r.version).bottom()).fold(0.0, f32::max);
    let (w, h) = (ruler_rect.width() as u32, (last - ruler_rect.top() + 4.0) as u32);
    let top = ruler_rect.top();
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba(p.canvas.to_array()));
    let blend = |img: &mut image::RgbaImage, x: u32, y: u32, c: egui::Color32| {
        if x < w && y < h {
            let [r, g, b, a] = c.to_srgba_unmultiplied();
            let px = img.get_pixel_mut(x, y);
            let k = f32::from(a) / 255.0;
            for (dst, src) in px.0.iter_mut().zip([r, g, b]) {
                *dst = (f32::from(*dst) * (1.0 - k) + f32::from(src) * k).round() as u8;
            }
        }
    };
    let fill = |img: &mut image::RgbaImage, r: egui::Rect, c: egui::Color32| {
        for y in (r.top() - top).max(0.0) as u32..(r.bottom() - top).max(0.0) as u32 {
            for x in (r.left() - ruler_rect.left()).max(0.0) as u32..(r.right() - ruler_rect.left()).max(0.0) as u32 {
                blend(img, x, y, c);
            }
        }
    };
    fill(&mut img, ruler_rect, p.ruler);
    for (start, end) in &ov.song.kiai {
        let lane = lane(&harness, "Hard");
        let m = harness.state().overview.view.mapping(lane.left(), lane.width(), d);
        fill(&mut img, egui::Rect::from_x_y_ranges(m.x_of(*start)..=m.x_of(*end), ruler_rect.y_range()), crate::overview_screen::rows::KIAI);
    }
    for r in dividers(&harness) {
        fill(&mut img, r, p.border);
    }
    let width = crate::overview_screen::rows::TEX_W;
    for row in &ov.rows {
        let rect = row_rect(&harness, &row.version);
        let lane = lane(&harness, &row.version);
        if row.is_hs {
            fill(&mut img, rect, p.ruler);
            fill(&mut img, egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())), p.warning);
        }
        let stars = dawsu_application::mapset_overview::rounded_stars(ov.stars.get(&row.path).copied().flatten());
        let (tier, _) = crate::overview_screen::rows::tier_colors(dawsu_application::mapset_overview::sr_tier(stars));
        let color = if row.is_hs { p.warning } else { tier };
        fill(&mut img, egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.center().y - 10.0), egui::vec2(46.0, 20.0)), tier);
        let region = lane.shrink2(egui::vec2(0.0, 3.0));
        fill(&mut img, region, color.gamma_multiply(0.3));
        for x in [region.left(), region.right() - 1.0] {
            fill(&mut img, egui::Rect::from_min_size(egui::pos2(x, region.top()), egui::vec2(1.0, region.height())), color);
        }
        for y in [region.top(), region.bottom() - 1.0] {
            fill(&mut img, egui::Rect::from_min_size(egui::pos2(region.left(), y), egui::vec2(region.width(), 1.0)), color);
        }
        let tex = crate::overview_screen::rows::rasterize_row(&row.hits, d, width);
        let inside = region.shrink2(egui::vec2(0.0, 1.0));
        for py in 0..inside.height() as u32 {
            let ty = (py as usize * crate::overview_screen::rows::ROW_TEX_H) / inside.height() as usize;
            for px in 0..inside.width() as u32 {
                // Max over the columns under this pixel, as a mipmapped GPU sample would keep marks.
                let a = px as usize * width / inside.width() as usize;
                let b = ((px as usize + 1) * width / inside.width() as usize).max(a + 1);
                let c = (a..b).map(|x| tex[(x, ty)]).max_by_key(|c| c.a()).unwrap_or_default();
                blend(&mut img, (inside.left() - ruler_rect.left()) as u32 + px, (inside.top() - top) as u32 + py, c);
            }
        }
    }
    img.save(&out).expect("write the preview PNG");
}
