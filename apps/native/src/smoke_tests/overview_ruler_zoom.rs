//! P3-02b SCR-1b: the Overview ruler, zoom, hover, follow and info strip. The ruler and follow are
//! the editor's own since R-OVX-SHARED-RULER.

use super::overview_screen::{
    HARNESS_MARGIN, click_at, four_diff_mapset, history_version, names_w, osu_bytes, row_labels, row_rect, set_stars, settle_overview,
};
use super::*;
use crate::overview_screen::row::{hover_text, info_text};
use crate::overview_screen::{LEGEND, Screen, marks, ruler, view};
use dawsu_application::mapset_overview::sections::SectionKind;
use dawsu_editor::{FollowMode, FollowStyle};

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

/// The hit marks drawn over `rect`: the inner corners (4 vertices) of each diamond in an
/// `overview_colour` band, and of each grey dot after the last hitsound.
fn marks_in(harness: &Harness<'_, Native>, rect: egui::Rect) -> Vec<egui::Rect> {
    let bands: Vec<_> = LEGEND.iter().map(|(v, ..)| crate::timeline::overview_colour(*v)).chain([theme::palette().muted]).collect();
    shapes(harness)
        .iter()
        .filter_map(|s| match s {
            // An icon is a mesh with a picture of its own.
            egui::Shape::Mesh(mesh) if mesh.texture_id == egui::TextureId::default() && rect.contains(mesh.calc_bounds().center()) => Some(mesh.clone()),
            _ => None,
        })
        .flat_map(|mesh| {
            mesh.vertices
                .chunks(4)
                .filter(|v| bands.contains(&v[0].color))
                .map(|v| egui::Rect::from_points(&v.iter().map(|v| v.pos).collect::<Vec<_>>()))
                .collect::<Vec<_>>()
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
    egui::Rect::from_min_max(egui::pos2(rect.left() + names_w(harness), rect.top()), rect.max)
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
    // A dot after the last hitsound has no lane.
    let dot = |ms: f64| row.sounds.last_hitsound_ms.is_none_or(|last| ms > last);
    row.hits.iter().map(|h| (h.0, if dot(h.0) { 1 } else { marks::mark_rows(h, row.lane_count()).len() })).collect()
}

/// The row's hits, sorted by time.
fn hits_of(harness: &Harness<'_, Native>, version: &str) -> Vec<(f64, u8)> {
    let mut hits: Vec<(f64, u8)> =
        harness.state().app.mapset_overview().rows.iter().find(|r| r.version == version).unwrap().hits.iter().map(|h| (h.0, h.1)).collect();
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
    assert_eq!(LEGEND.map(|(v, ..)| v), [20, 60, 100]);
    let ruler_top = harness.get_by_label(ruler::LABEL).rect().top();
    let swatches: Vec<egui::Color32> = shapes(&harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Path(path) if path.points.len() == 4 && path.points[0].y < ruler_top => Some(path.fill),
            _ => None,
        })
        .collect();
    for (volume, text, _) in LEGEND {
        assert!(swatches.contains(&crate::timeline::overview_colour(volume)), "{text} diamond is overview_colour({volume}): {swatches:?}");
        assert!(harness.query_by_label(text).is_some(), "legend text {text}");
    }
    for text in ["Missing", "Different", "Object"] {
        assert!(harness.query_by_label(text).is_some(), "legend text {text}");
    }
}

/// At every zoom each row is one mesh holding one mark per visible hit per lane row, the mark's
/// centre on the hit's time (snapped to the pixel).
#[test]
fn zoom_draws_one_mesh_per_row_with_the_visible_hits() {
    let scratch = Scratch::new("overview-zoom-quads");
    let (mut harness, _) = open(&scratch);
    let versions = ["Hitsounds", "Hard", "Normal", "Easy"];
    for zoom in [1.0, 2.0, 4.0, 8.0] {
        set_view(&mut harness, zoom, 900.0);
        for v in versions {
            let lane = lane(&harness, v);
            let meshes = shapes(&harness).into_iter().filter(|s| matches!(s, egui::Shape::Mesh(mesh) if lane.contains(mesh.calc_bounds().center()))).count();
            assert_eq!(meshes, 1, "one mesh in the {v} row at {zoom}x");
        }
        let view = harness.state().overview.view;
        let lane_rect = lane(&harness, "Hard");
        let m = view.mapping(lane_rect.left(), lane_rect.width(), duration(&harness));
        let (start, end) = m.window();
        // One mark per visible hit per lane row it sounds on (the fixture's hits are far apart).
        let expected: usize =
            versions.iter().map(|v| marks_of(&harness, v).iter().filter(|(ms, _)| start <= *ms && *ms <= end).map(|(_, rows)| rows).sum::<usize>()).sum();
        let drawn: usize = versions.iter().map(|v| marks_in(&harness, row_rect(&harness, v)).len()).sum();
        assert_eq!(drawn, expected, "visible marks at {zoom}x");
        assert_eq!(harness.state().overview.drawn_hits, expected);
        assert!(expected > 0, "the view at {zoom}x shows hits");
        let ppp = harness.ctx.pixels_per_point();
        let centres: Vec<f32> = marks_in(&harness, row_rect(&harness, "Hard")).iter().map(|r| r.center().x).collect();
        for (ms, _) in hits_of(&harness, "Hard").into_iter().filter(|(ms, _)| start <= *ms && *ms <= end) {
            let x = (m.x_of(ms) * ppp).round() / ppp;
            assert!(centres.iter().any(|l| (l - x).abs() < 1e-3), "diamond of {ms} ms is centred at its time ({x}) at {zoom}x: {centres:?}");
        }
    }
}

#[test]
fn zoom_8x_keeps_hits_within_2px_of_their_time() {
    let scratch = Scratch::new("overview-zoom-8x");
    // A window whose lanes are 1024 px wide beside the names.
    let (mut harness, _) = open_with(&scratch, egui::vec2(1442.0 + 2.0 * HARNESS_MARGIN, DEFAULT_SIZE.y), |t| t);
    let lane_rect = lane(&harness, "Hard");
    assert!((lane_rect.width() - 1024.0).abs() < 0.5, "lane is 1024 px: {lane_rect:?}");
    set_view(&mut harness, 8.0, 950.0);
    let d = duration(&harness);
    let scroll = harness.state().overview.view.scroll;
    let marks: Vec<f32> = marks_in(&harness, row_rect(&harness, "Hard")).iter().map(|r| r.center().x).collect();
    let mut checked = 0;
    for (ms, _) in hits_of(&harness, "Hard") {
        let x = lane_rect.left() as f64 + (ms / d - scroll) * 8.0 * f64::from(lane_rect.width());
        if !(lane_rect.left() as f64..=lane_rect.right() as f64).contains(&x) {
            continue;
        }
        checked += 1;
        let nearest = marks.iter().map(|l| (f64::from(*l) - x).abs()).fold(f64::MAX, f64::min);
        assert!(nearest <= 2.0, "diamond of {ms} ms is centred {nearest} px from its time");
    }
    assert!(checked >= 2, "the 8x view shows at least two hits ({checked})");
}

#[test]
fn ruler_draws_the_editors_bar_numbers_at_every_zoom() {
    let scratch = Scratch::new("overview-ruler-labels");
    // Several red lines: a fast 7/4 part and a 3/4 part.
    let (mut harness, _) =
        open_with(&scratch, DEFAULT_SIZE, |t| t.replace("0,500,4,1,0,100,1,0", "0,500,4,1,0,100,1,0\n1200,150,7,1,0,100,1,0\n2600,300,3,1,0,100,1,0"));
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let lane_left = ruler_rect.left() + names_w(&harness);
    let lane_w = ruler_rect.width() - names_w(&harness);
    assert_eq!(ruler::sections(&harness.state().app).len(), 3);
    let spec = crate::grid::Spec::of(harness.state().app.document().unwrap());
    for tenth in [10, 15, 20, 30, 40, 55, 70, 80] {
        let zoom = tenth as f32 / 10.0;
        for start in [0.0, 1000.0, 2000.0, 4000.0] {
            set_view(&mut harness, zoom, start);
            // The editor's View the ruler draws with is the Overview's window.
            let proxy = harness.state().overview.editor_view.clone();
            let m = harness.state().overview.view.mapping(lane_left, lane_w, duration(&harness));
            assert!((lane_left + proxy.x_of(2000.0) - m.x_of(2000.0)).abs() < 0.01, "zoom {zoom} at {start}");
            // The editor's ruler marks for that window: bar numbers at mark x + 5, as the editor draws them.
            let expected: Vec<(f32, String)> = crate::grid::marks(&spec, proxy.start_ms, proxy.ms_of(lane_w), 1.0 / proxy.ms_per_px, true)
                .into_iter()
                .filter_map(|mark| mark.label.map(|n| (lane_left + mark.x + 5.0, n.to_string())))
                .collect();
            let drawn: Vec<(f32, String)> = texts_in(&harness, ruler_rect).into_iter().filter(|(_, t)| t.parse::<i64>().is_ok()).collect();
            assert!(!drawn.is_empty(), "bar numbers at {zoom}x from {start}");
            for (x, text) in &drawn {
                assert!(expected.iter().any(|(ex, et)| et == text && (ex - x).abs() < 0.5), "{text} at {x} is an editor ruler label: {expected:?}");
            }
            for (x, text) in expected.iter().filter(|(x, _)| *x < ruler_rect.right() - 40.0) {
                assert!(drawn.iter().any(|(dx, dt)| dt == text && (dx - x).abs() < 0.5), "editor label {text} at {x} drawn: {drawn:?}");
            }
            // The drawn bar numbers never overlap each other.
            let mut boxes: Vec<(egui::Rect, String)> = shapes(&harness)
                .iter()
                .filter_map(|s| match s {
                    egui::Shape::Text(t) if ruler_rect.contains(t.visual_bounding_rect().center()) && t.galley.text().parse::<i64>().is_ok() => {
                        Some((t.visual_bounding_rect(), t.galley.text().to_string()))
                    }
                    _ => None,
                })
                .collect();
            boxes.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
            for w in boxes.windows(2) {
                assert!(
                    !w[0].0.shrink(0.5).intersects(w[1].0.shrink(0.5)),
                    "bar numbers {} and {} overlap at {zoom}x from {start}: {:?} {:?}",
                    w[0].1,
                    w[1].1,
                    w[0].0,
                    w[1].0
                );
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
    let lane_left = ruler_rect.left() + names_w(&harness);
    let lane_w = ruler_rect.width() - names_w(&harness);
    let d = duration(&harness);
    // The editor's playhead band, under the cycle strip and above the bookmark pins.
    let at = |f: f32| egui::pos2(lane_left + lane_w * f, ruler_rect.top() + 20.0);
    // The editor snaps a ruler seek to its grid.
    let near = |harness: &Harness<'_, Native>, f: f64| {
        let app = &harness.state().app;
        (app.position_ms() - app.snap_playhead_ms(d * f, false)).abs() <= 2.0 * d / f64::from(lane_w)
    };

    click_at(&mut harness, at(0.5), 1);
    assert!(near(&harness, 0.5), "click seeks to the middle: {}", harness.state().app.position_ms());
    // A drag seeks along.
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: at(0.25),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    for f in [0.4, 0.6, 0.75] {
        harness.input_mut().events.push(egui::Event::PointerMoved(at(f)));
        harness.step();
    }
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: at(0.75),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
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
    let m = view.mapping(ruler_rect.left() + names_w(&harness), ruler_rect.width() - names_w(&harness), duration(&harness));
    let bands: Vec<egui::Rect> = shapes(&harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r)
                if r.fill == crate::overview_screen::rows::KIAI && ruler_rect.contains(r.rect.center()) && r.rect.top() < ruler_rect.top() + 1.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .collect();
    assert_eq!(bands.len(), 1, "{bands:?}");
    assert!(
        (bands[0].left() - m.x_of(kiai[0].start)).abs() < 1.0 && (bands[0].right() - m.x_of(kiai[0].end)).abs() < 1.0,
        "band {:?} spans {:?}",
        bands[0],
        kiai[0]
    );
    assert!((bands[0].height() - crate::timeline::RULER_H).abs() < 1.0, "the band fills the editor's ruler: {:?}", bands[0]);
    assert!(pin_xs(&harness, ruler_rect).iter().any(|x| (x - m.x_of(3000.0)).abs() < 1.0), "the bookmark's editor pin");
}

/// The x of each editor bookmark pin (`bookmark_pins::paint_pins`) drawn on the ruler.
fn pin_xs(harness: &Harness<'_, Native>, ruler_rect: egui::Rect) -> Vec<f32> {
    let accent = theme::palette().accent;
    shapes(harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Path(path) if path.fill == accent && path.points.len() == 5 && ruler_rect.contains(path.points[3]) => Some(path.points[3].x),
            _ => None,
        })
        .collect()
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
    let expected = hover_text((ms, volume));
    assert!(
        expected.contains(&crate::transport::clock(ms))
            && expected.contains(&format!("Volume {volume}%"))
            && expected.contains("Double-click to open at this time")
    );
    assert!(harness.query_by_label_contains(&format!("{} · Volume {volume}%", crate::transport::clock(ms))).is_some(), "the tooltip names {expected:?}");
    // Far from every hit: no hit readout.
    harness.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(lane_rect.right() - 5.0, lane_rect.center().y)));
    harness.run_steps(2);
    // (The info strip also says "Volume at playhead"; the hit readout starts with a time.)
    let readouts = harness
        .query_all_by_label_contains("· Volume")
        .filter(|n| !n.accesskit_node().label().or_else(|| n.accesskit_node().value()).unwrap_or_default().contains("Average volume"))
        .count();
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
    let text = format!("Hard: {} moments · Average volume {average}% · Volume at playhead {at_playhead}%", hits.len());
    let row = harness.state().app.mapset_overview().rows.iter().find(|r| r.version == "Hard").unwrap().clone();
    assert_eq!(info_text(&row, &hits, 1700.0), text);
    assert!(harness.query_by_label(&text).is_some(), "the strip shows {text:?}");
    let strip = harness.get_by_label(&text).rect();
    assert!(strip.bottom() <= DEFAULT_SIZE.y && strip.top() > hard.bottom(), "at the bottom: {strip:?}");
}

#[test]
fn follow_is_the_editors_and_a_manual_scroll_suspends_it() {
    let scratch = Scratch::new("overview-follow");
    let (mut harness, _) = open(&scratch);
    set_view(&mut harness, 8.0, 0.0);
    let d = duration(&harness);
    let shows = |harness: &Harness<'_, Native>, ms: f64| {
        let v = harness.state().overview.view;
        let f = ms / d;
        v.scroll <= f && f <= v.scroll + v.span()
    };
    // A ruler seek (no navigation reveal, as in the editor).
    harness.state_mut().app.seek_timeline(4000.0);
    harness.run_steps(2);
    // The editor's follow is off by default: playing leaves the view alone.
    harness.state_mut().app.set_simulated_playing_for_tests(Some(true));
    harness.run_steps(2);
    assert!(!shows(&harness, 4000.0), "follow off: the view stays");
    harness.state_mut().app.set_simulated_playing_for_tests(None);
    harness.run_steps(2);
    harness.state_mut().app.update_preferences(|p| p.follow = true);
    harness.state_mut().app.set_simulated_playing_for_tests(Some(true));
    harness.run_steps(2);
    assert!(shows(&harness, 4000.0), "follow on: the view follows the playhead");
    assert_eq!(harness.state().follow.mode, FollowMode::Active(FollowStyle::PageScroll));
    // A manual scroll (Shift + wheel) suspends the editor's follow, as a pan does in the editor.
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    shift_wheel(&mut harness, ruler_rect.center(), 100_000.0);
    assert_eq!(harness.state().overview.view.scroll, 0.0, "Shift + wheel scrolls to the start");
    harness.run_steps(140);
    assert!(!shows(&harness, 4000.0), "held after the manual scroll");
    assert_eq!(harness.state().follow.mode, FollowMode::Suspended);
    harness.state_mut().app.set_simulated_playing_for_tests(None);
}

/// The editor's Follow button sits in the Overview header: a click flips the shared preference,
/// a manual scroll while playing turns it amber (suspended), and a click resumes following.
#[test]
fn overview_header_has_the_editors_follow_toggle() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-follow-toggle");
    let (mut harness, _) = open(&scratch);
    set_view(&mut harness, 8.0, 0.0);
    let d = duration(&harness);
    let shows = |harness: &Harness<'_, Native>, ms: f64| {
        let v = harness.state().overview.view;
        let f = ms / d;
        v.scroll <= f && f <= v.scroll + v.span()
    };
    let follow_pref = |harness: &Harness<'_, Native>| harness.state().app.preferences().follow;
    let click_follow = |harness: &mut Harness<'_, Native>| {
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "Follow").click();
        harness.run_steps(2);
    };
    assert!(!follow_pref(&harness), "follow starts off");
    click_follow(&mut harness);
    assert!(follow_pref(&harness), "a click switches follow on (the editor's preference)");
    click_follow(&mut harness);
    assert!(!follow_pref(&harness), "and off again");
    click_follow(&mut harness);
    assert!(follow_pref(&harness));
    harness.state_mut().app.seek_timeline(4000.0);
    harness.state_mut().app.set_simulated_playing_for_tests(Some(true));
    harness.run_steps(2);
    assert!(shows(&harness, 4000.0), "following the playhead");
    // A manual scroll suspends follow: the button turns amber, as in the editor.
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    shift_wheel(&mut harness, ruler_rect.center(), 100_000.0);
    harness.run_steps(2);
    assert_eq!(harness.state().follow.mode, FollowMode::Suspended);
    assert!(!shows(&harness, 4000.0), "held after the manual scroll");
    let button = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Follow").rect();
    let warning = theme::palette().warning;
    let amber = shapes(&harness).iter().any(|s| match s {
        egui::Shape::Rect(r) => r.fill == warning && button.contains(r.rect.center()),
        egui::Shape::Path(p) => p.fill == warning && button.contains(p.visual_bounding_rect().center()),
        _ => false,
    });
    assert!(amber, "the suspended Follow button is amber");
    assert!(follow_pref(&harness), "suspending keeps the preference");
    // A click resumes following and the playhead comes back into view.
    click_follow(&mut harness);
    assert_eq!(harness.state().follow.mode, FollowMode::Active(FollowStyle::PageScroll));
    assert!(shows(&harness, 4000.0), "resumed: the playhead is in view again");
    harness.state_mut().app.set_simulated_playing_for_tests(None);
}

/// The rows with the gold edge of the main difficulty.
fn gold_rows(harness: &Harness<'_, Native>) -> Vec<String> {
    let gold = theme::palette().warning;
    let all = shapes(harness);
    let edge = |rect: egui::Rect| {
        all.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == gold && r.rect.width() < 6.0 && (r.rect.left() - rect.left()).abs() < 0.1 && rect.contains(r.rect.center())))
    };
    row_labels(harness).into_iter().filter(|version| edge(row_rect(harness, version))).collect()
}

/// The main difficulty has a gold edge and rim, a gold diamond in place of the rating, and says
/// what it is for.
#[test]
fn main_row_is_gold_and_says_what_it_is_for() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-master");
    let (harness, _) = open(&scratch);
    let gold = theme::palette().warning;
    assert_eq!(gold_rows(&harness), ["Hitsounds"]);
    let all = shapes(&harness);
    for version in ["Hitsounds", "Hard", "Normal", "Easy"] {
        let rect = row_rect(&harness, version);
        let main = version == "Hitsounds";
        let rim = all.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.stroke.color == gold && r.stroke.width == 2.0 && rect.contains(r.rect.center())));
        let diamond = all.iter().any(|s| matches!(s, egui::Shape::Path(path) if path.points.len() == 4 && path.fill == gold && rect.contains(path.points[0])));
        let says = texts_in(&harness, rect).iter().any(|(_, t)| t.contains("the others copy from this one"));
        assert_eq!((rim, diamond, says), (main, main, main), "{version}: rim, diamond, words");
    }
}

#[test]
fn unrated_row_shows_dash_and_sorts_by_hits() {
    let scratch = Scratch::new("overview-unrated");
    let (mut harness, _) = open(&scratch);
    assert_eq!(row_labels(&harness), ["Hitsounds", "Hard", "Normal", "Easy"], "unrated: by hit count (4, 3, 2)");
    let dash = |harness: &Harness<'_, Native>, version: &str| texts_in(harness, row_rect(harness, version)).iter().any(|(_, t)| t == "–");
    for version in ["Hard", "Normal", "Easy"] {
        assert!(dash(&harness, version), "{version} shows –");
    }
    assert!(!dash(&harness, "Hitsounds"), "the main difficulty has its gold diamond there");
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
    for label in ["Songs", "Zoom out", "Zoom in", "Follow", crate::overview_screen::volume_header::WRITE] {
        assert_rect_in_viewport(harness.get_by_label(label).rect(), viewport, label);
    }
    let info = harness.query_by_label_contains("Hard: 4 moments").expect("info strip for the anchor row").rect();
    assert_rect_in_viewport(info, viewport, "info strip at 1024x640");
}

#[test]
fn bookmark_at_or_inside_kiai_keeps_its_pin_and_divider() {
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
    let m = harness.state().overview.view.mapping(ruler_rect.left() + names_w(&harness), ruler_rect.width() - names_w(&harness), duration(&harness));
    let pins = pin_xs(&harness, ruler_rect);
    let lane_top = ruler_rect.top() + crate::timeline::RULER_H;
    let secondary = theme::palette().secondary;
    let all = shapes(&harness);
    for ms in [1000.0, 1500.0] {
        let x = m.x_of(ms);
        assert!(pins.iter().any(|p| (p - x).abs() < 1.0), "pin at {ms} ms: {pins:?}");
        let divider = all.iter().any(|s| matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == secondary && (points[0].x - x).abs() < 0.5 && points[0].y >= lane_top - 0.5));
        assert!(divider, "section divider at {ms} ms in the sections lane");
    }
}

/// The sections lane shows each section on its own: neighbours in different shades, a divider
/// at each start and the name where it fits.
#[test]
fn sections_lane_shows_separate_named_sections() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-sections-look");
    let (harness, _) = open_with(&scratch, DEFAULT_SIZE, |t| t.replace("[Metadata]", "[Editor]\nBookmarks: 1000,2000,3000\n\n[Metadata]"));
    let sections = harness.state().app.overview_sections();
    assert!(sections.len() >= 3, "{sections:?}");
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let lane = egui::Rect::from_min_max(egui::pos2(ruler_rect.left() + names_w(&harness), ruler_rect.top() + crate::timeline::RULER_H), ruler_rect.max);
    let m = harness.state().overview.view.mapping(lane.left(), lane.width(), duration(&harness));
    let p = theme::palette();
    let all = shapes(&harness);
    let fill_at = |ms: f64| {
        let x = m.x_of(ms);
        all.iter().rev().find_map(|s| match s {
            egui::Shape::Rect(r) if lane.contains(r.rect.center()) && r.rect.left() <= x && x <= r.rect.right() && r.fill != p.canvas => Some(r.fill),
            _ => None,
        })
    };
    for w in sections.windows(2).filter(|w| w.iter().all(|s| s.kind != SectionKind::Kiai && m.x_of(s.end) - m.x_of(s.start) >= 4.0)) {
        let (a, b) = (fill_at((w[0].start + w[0].end) / 2.0), fill_at((w[1].start + w[1].end) / 2.0));
        assert!(a.is_some() && a != b, "neighbour sections {:?} and {:?} differ: {a:?} {b:?}", w[0], w[1]);
        let x = m.x_of(w[1].start);
        let divider = all.iter().any(|s| matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == p.secondary && (points[0].x - x).abs() < 0.5 && points[0].y >= lane.top() - 0.5));
        assert!(divider, "divider at {} ms", w[1].start);
    }
    let names = texts_in(&harness, lane);
    for (i, s) in sections.iter().enumerate().filter(|(_, s)| m.x_of(s.end) - m.x_of(s.start) >= 80.0) {
        let name = crate::overview_screen::sections_ui::name(s.kind, i);
        assert!(names.iter().any(|(x, t)| *t == name && *x >= m.x_of(s.start)), "{name} drawn in its section: {names:?}");
    }
    assert!(!names.is_empty(), "wide sections are named");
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
    let at = egui::pos2(ruler_rect.left() + names_w(&harness) + 40.0, ruler_rect.center().y);
    click_at(&mut harness, at, 1);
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

/// A zoom drag whose release frame also moves the pointer down (press, then move and release in
/// one step, with and without moves before) zooms in and keeps the time under the press point.
#[test]
fn zoom_drag_released_while_moving_keeps_its_anchor() {
    let scratch = Scratch::new("overview-zoom-release");
    let (mut harness, _) = open(&scratch);
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let lane_left = ruler_rect.left() + names_w(&harness);
    let lane_w = ruler_rect.width() - names_w(&harness);
    let d = duration(&harness);
    for moves_before in [0, 2] {
        set_view(&mut harness, 1.0, 0.0);
        let from = egui::pos2(lane_left + lane_w * 0.4, ruler_rect.top() + 20.0);
        let anchor_ms = harness.state().overview.view.mapping(lane_left, lane_w, d).ms_at(from.x);
        harness.input_mut().events.push(egui::Event::PointerMoved(from));
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        let mut to = from;
        for _ in 0..moves_before {
            to += egui::vec2(0.0, 20.0);
            harness.input_mut().events.push(egui::Event::PointerMoved(to));
            harness.step();
        }
        to += egui::vec2(0.0, 40.0);
        harness.input_mut().events.push(egui::Event::PointerMoved(to));
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(2);
        let v = harness.state().overview.view;
        assert!(v.zoom > 1.0, "a down drag zooms in ({moves_before} moves before the release): {}", v.zoom);
        let x = v.mapping(lane_left, lane_w, d).x_of(anchor_ms);
        assert!((x - from.x).abs() <= 2.0, "the press point keeps its time ({moves_before} moves before): {x} vs {}", from.x);
    }
}

#[test]
fn middle_drag_on_ruler_scrolls_and_holds_follow() {
    let scratch = Scratch::new("overview-ruler-middle");
    let (mut harness, _) = open(&scratch);
    set_view(&mut harness, 8.0, 0.0);
    harness.state_mut().app.update_preferences(|p| p.follow = true);
    harness.state_mut().app.set_simulated_playing_for_tests(Some(true));
    harness.run_steps(2);
    let position = harness.state().app.position_ms();
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let lane_w = ruler_rect.width() - names_w(&harness);
    let from = egui::pos2(ruler_rect.left() + names_w(&harness) + lane_w * 0.75, ruler_rect.center().y);
    drag(&mut harness, egui::PointerButton::Middle, from, from - egui::vec2(200.0, 0.0));
    let v = harness.state().overview.view;
    let moved = v.scroll * f64::from(lane_w) * 8.0;
    assert!(moved > 150.0 && moved <= 200.5, "dragging 200 px left scrolls about 200 px later: {moved}");
    assert_eq!(harness.state().follow.mode, FollowMode::Suspended, "the drag suspends the editor's follow");
    assert_eq!(harness.state().app.position_ms(), position, "middle-drag never seeks");
    // While playing, the held view does not jump to the playhead.
    harness.run_steps(2);
    assert_eq!(harness.state().overview.view.scroll, v.scroll, "held after the middle-drag");
    harness.state_mut().app.set_simulated_playing_for_tests(None);
}

#[test]
fn zoom_buttons_zoom_and_keep_the_screen_keys() {
    let scratch = Scratch::new("overview-zoom-buttons");
    let (mut harness, _) = open_with(&scratch, CRAMPED_SIZE, |t| t);
    let click = |harness: &mut Harness<'_, Native>, label: &str| {
        let at = harness.get_by_label(label).rect().center();
        click_at(harness, at, 1);
    };
    const FIT: &str = "Fit: show the whole song • Ctrl+wheel zooms at the pointer";
    assert!(harness.get_by_label("Zoom out").accesskit_node().is_disabled(), "the whole song shows: no zoom out");
    assert!(harness.get_by_label(FIT).accesskit_node().is_disabled(), "the whole song shows: nothing to fit");
    click(&mut harness, "Zoom in");
    let zoom = harness.state().overview.view.zoom;
    assert!(zoom > 1.0, "+ zooms in: {zoom}");
    // The same three buttons as the timeline: no number between them (owner, 2026-12-23).
    assert!(harness.query_by_label(&format!("{zoom:.1}×")).is_none(), "no number");
    assert!(!harness.get_by_label(FIT).accesskit_node().is_disabled(), "Fit works while zoomed in");
    assert!(harness.query_by_label(crate::overview_screen::strip::LABEL).is_some(), "the whole-song strip shows while zoomed in");
    click(&mut harness, "Zoom out");
    assert_eq!(harness.state().overview.view.zoom, view::MIN_ZOOM);
    for _ in 0..8 {
        click(&mut harness, "Zoom in");
    }
    assert_eq!(harness.state().overview.view.zoom, view::MAX_ZOOM);
    assert!(harness.get_by_label("Zoom in").accesskit_node().is_disabled());
    // Fit goes back to the whole song.
    click(&mut harness, FIT);
    assert_eq!(harness.state().overview.view, view::View::default());
    assert!(harness.query_by_label(crate::overview_screen::strip::LABEL).is_none(), "the strip goes away with the zoom");
    // Nor does a zoom button ever take the keyboard from the rows.
    harness.get_by_label("Zoom in").focus();
    harness.run_steps(2);
    assert_eq!(harness.ctx.memory(|m| m.focused()), None, "a zoom button takes no focus");
    // The screen keys still work after the clicks: Space plays, Down selects a row, Enter opens it.
    harness.state_mut().app.set_simulated_playing_for_tests(Some(false));
    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(harness.state().app.is_playing(), "Space plays after a zoom button");
    harness.state_mut().app.set_simulated_playing_for_tests(None);
    let before = harness.state().overview.selected.clone();
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(2);
    let selected = harness.state().overview.selected.clone();
    assert!(selected.is_some() && selected != before, "Down moves the selection after a zoom button: {selected:?}");
    let path = selected.unwrap();
    harness.key_press(egui::Key::Enter);
    step_until(&mut harness, Duration::from_secs(60), |n| {
        n.overview.screen == Screen::Editor && n.app.document().is_some_and(|d| d.path == path) && !n.app.is_busy()
    });
    assert_eq!(harness.state().overview.screen, Screen::Editor, "Enter opens the selected row");
}

/// The frame on the whole-song strip moves along the song, and never edits.
#[test]
fn whole_song_strip_moves_the_view() {
    let scratch = Scratch::new("overview-strip");
    let (mut harness, hard) = open(&scratch);
    let bytes = osu_bytes(&hard);
    let position = harness.state().app.position_ms();
    set_view(&mut harness, 4.0, 0.0);
    let strip = harness.get_by_label(crate::overview_screen::strip::LABEL).rect();
    let from = egui::pos2(strip.left() + strip.width() * 0.125, strip.center().y);
    drag(&mut harness, egui::PointerButton::Primary, from, from + egui::vec2(strip.width() * 0.5, 0.0));
    let v = harness.state().overview.view;
    assert!(v.zoom == 4.0 && (v.scroll - 0.5).abs() < 0.01, "half the song later, the same zoom: {v:?}");
    // A click beside the frame jumps there.
    click_at(&mut harness, egui::pos2(strip.left() + strip.width() * 0.2, strip.center().y), 1);
    let v = harness.state().overview.view;
    assert!((v.scroll + v.span() / 2.0 - 0.2).abs() < 0.01, "the view stands around the click: {v:?}");
    assert_eq!(harness.state().app.position_ms(), position, "the playhead stays");
    assert_eq!(osu_bytes(&hard), bytes, "no file changes");
}

#[test]
fn main_row_stands_right_under_the_song() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-main-on-top");
    let (harness, _) = open(&scratch);
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let song = harness.get_by_label(crate::overview_screen::screen::SONG).rect();
    let main = row_rect(&harness, "Hitsounds");
    let first = ["Hard", "Normal", "Easy"].map(|v| row_rect(&harness, v).top()).into_iter().fold(f32::INFINITY, f32::min);
    assert!((song.top() - ruler_rect.bottom()).abs() < 0.5 && (main.top() - song.bottom()).abs() < 0.5, "{ruler_rect:?} {song:?} {main:?}");
    assert!((first - main.bottom()).abs() < 0.5, "the others follow without a gap: {first} under {main:?}");
}

#[test]
fn no_main_difficulty_no_gold_row() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-no-main");
    let (_, hard) = four_diff_mapset(&scratch);
    let hs = hard.with_file_name("dawsu! - Journey (Tests) [Hitsounds].osu");
    let text = fs::read_to_string(&hs).unwrap().replace("Version:Hitsounds", "Version:Insane");
    fs::write(hs.with_file_name("dawsu! - Journey (Tests) [Insane].osu"), text).unwrap();
    fs::remove_file(&hs).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hard);
    settle_overview(&mut harness);
    assert!(harness.state().app.mapset_overview().rows.iter().all(|r| !r.is_hs), "no hitsound row");
    assert!(gold_rows(&harness).is_empty(), "no gold row without a main difficulty");
}

#[test]
fn main_row_shows_its_moment_count() {
    let scratch = Scratch::new("overview-master-hits");
    let (harness, _) = open(&scratch);
    let rect = row_rect(&harness, "Hitsounds");
    let count = harness.state().app.mapset_overview().rows.iter().find(|r| r.is_hs).unwrap().hits.len();
    let wanted = format!("{count} moments");
    // One meaning of "moments": the open difficulty's Overview row counts what the status bar and Export count.
    let app = &harness.state().app;
    let open_path = app.document().expect("a map is open").path.clone();
    let open_row = app.mapset_overview().rows.iter().find(|r| r.path == open_path).expect("the open difficulty's row");
    assert_eq!(open_row.hits.len(), crate::status::moment_count(app), "Overview and the status bar count the same moments");
    // The count comes first and is drawn whole, in the names column.
    let names = egui::Rect::from_min_max(rect.min, egui::pos2(rect.left() + names_w(&harness), rect.bottom()));
    let shown = harness.output().shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text().contains(&wanted) && names.contains_rect(t.visual_bounding_rect()) => {
            Some((t.galley.text().to_string(), t.galley.elided, t.visual_bounding_rect(), c.clip_rect))
        }
        _ => None,
    });
    let (text, elided, drawn, clip) = shown.unwrap_or_else(|| panic!("the main row names {wanted}"));
    assert!(text.starts_with(&wanted) && !elided, "the count comes first: {text:?}");
    assert!(clip.contains_rect(drawn), "{drawn:?} inside its clip {clip:?}");
}

#[test]
fn bookmarks_are_the_editors_pins_without_labels() {
    let _palette = palette_lock();
    let scratch = Scratch::new("overview-bookmark-labels");
    // Four bookmarks, three of them a few pixels apart at 1x.
    let (harness, _) = open_with(&scratch, DEFAULT_SIZE, |t| t.replace("[Metadata]", "[Editor]\nBookmarks: 1000,1050,1100,2500\n\n[Metadata]"));
    assert_eq!(harness.state().overview.view.zoom, 1.0);
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    // No "Bookmark n" text can overlap the bar numbers: the ruler has none.
    assert!(texts_in(&harness, ruler_rect).iter().all(|(_, t)| !t.starts_with("Bookmark")), "no bookmark labels on the ruler");
    let m = harness.state().overview.view.mapping(ruler_rect.left() + names_w(&harness), ruler_rect.width() - names_w(&harness), duration(&harness));
    let pins = pin_xs(&harness, ruler_rect);
    for ms in [1000.0, 1050.0, 1100.0, 2500.0] {
        let x = m.x_of(ms).round() + 0.5;
        assert!(pins.iter().any(|p| (p - x).abs() < 0.01), "pin at {ms} ms: {pins:?}");
    }
}

#[test]
fn overview_edit_primary_contrast_in_every_scheme() {
    use crate::schemes::{ColorConfig, SCHEMES, contrast32, native_palette};
    struct Restore(egui::Context, crate::theme::Palette);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::theme::set_palette(&self.0, self.1);
        }
    }

    let _lock = palette_lock();
    let scratch = Scratch::new("overview-edit-contrast");
    let (mut harness, _) = open_with(&scratch, egui::vec2(960.0, 932.0), |t| t);
    let _restore = Restore(harness.ctx.clone(), crate::theme::palette());
    for (scheme, _, _) in SCHEMES {
        let p = native_palette(&ColorConfig { scheme: scheme.into(), ..Default::default() });
        crate::theme::set_palette(&harness.ctx, p);
        let button = harness.get_by_label_contains("Open [").rect();
        for (pointer, fill) in [(egui::Pos2::ZERO, p.accent), (button.center(), p.focus)] {
            harness.input_mut().events.push(egui::Event::PointerMoved(pointer));
            harness.run_steps(2);
            let painted = shapes(&harness);
            assert!(
                painted.iter().any(|s| matches!(s, egui::Shape::Path(path)
                if path.fill == fill && egui::Rect::from_points(&path.points).contains(button.center()))),
                "{scheme}: primary fill {fill:?}"
            );
            let ink = painted
                .iter()
                .find_map(|s| match s {
                    egui::Shape::Text(t) if t.galley.text().starts_with("Open [") && button.contains(t.pos) => {
                        Some(t.override_text_color.unwrap_or(t.galley.job.sections[0].format.color))
                    }
                    _ => None,
                })
                .expect("painted editor action");
            assert!(contrast32(ink, fill) >= 4.5, "{scheme}: {ink:?} on {fill:?}");
        }
    }
}
