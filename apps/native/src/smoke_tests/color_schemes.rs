//! Look round, part 2: the colors. In each of the six color schemes you can see what is on, what is
//! off and what is greyed out, and the Mixer, Media and the drum tables take their colors from it.

use super::media_browser::write_wav;
use super::*;
use crate::schemes::{ColorConfig, Hsb, SCHEMES, contrast32, native_palette};
use crate::theme::Palette;
use eframe::egui::{Color32, Pos2, Rect, Shape};

/// Puts the palette in use back, also when a test fails.
struct Restore(egui::Context, Palette);

impl Drop for Restore {
    fn drop(&mut self) {
        theme::set_palette(&self.0, self.1);
    }
}

/// The palette of each scheme, and of Slate with an orange accent of the user's own.
fn schemes() -> Vec<(String, Palette)> {
    let mut all: Vec<_> =
        SCHEMES.iter().map(|(id, _, _)| (id.to_string(), native_palette(&ColorConfig { scheme: (*id).into(), ..Default::default() }))).collect();
    let mut own = ColorConfig { scheme: "slate".into(), ..Default::default() };
    own.rows.insert("accent".into(), Hsb { h: 30.0, s: 0.9, b: 0.9 });
    all.push(("slate with an orange accent".into(), native_palette(&own)));
    all
}

fn open(scratch: &Scratch) -> Harness<'static, Native> {
    fs::create_dir_all(scratch.path("mapset")).unwrap();
    write_wav(&scratch.path("mapset/soft-hitclap.wav"), 44_100, 1, 16, 6_000);
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let mut harness = build_harness_with_size(scratch, egui::vec2(1936.0, 1048.0));
    open_copied_map(&mut harness, source);
    harness.run_steps(3);
    harness
}

fn shapes<'a>(harness: &'a Harness<'_, Native>) -> impl Iterator<Item = &'a Shape> {
    fn flat<'a>(shape: &'a Shape, out: &mut Vec<&'a Shape>) {
        match shape {
            Shape::Vec(all) => all.iter().for_each(|s| flat(s, out)),
            other => out.push(other),
        }
    }
    let mut out = Vec::new();
    harness.output().shapes.iter().for_each(|c| flat(&c.shape, &mut out));
    out.into_iter()
}

/// The fill of the button painted last under `at`, and the color of its icon.
fn face_and_icon(harness: &Harness<'_, Native>, at: Pos2) -> (Color32, Color32) {
    let (mut face, mut icon) = (None, None);
    for shape in shapes(harness) {
        match shape {
            Shape::Mesh(m) if m.texture_id != egui::TextureId::default() && m.calc_bounds().contains(at) => icon = Some(m.vertices[0].color),
            Shape::Rect(r) if r.brush.is_none() && r.fill.a() == 255 && r.rect.contains(at) => face = Some(r.fill),
            Shape::Path(path) if path.fill.a() == 255 && Rect::from_points(&path.points).contains(at) => face = Some(path.fill),
            _ => {}
        }
    }
    (face.expect("a painted button"), icon.expect("a painted icon"))
}

#[test]
fn a_lit_icon_is_easy_to_see_in_every_scheme() {
    let _palette = palette_lock();
    let scratch = Scratch::new("colors-lit");
    let mut harness = open(&scratch);
    let _restore = Restore(harness.ctx.clone(), theme::palette());
    for (scheme, p) in schemes() {
        theme::set_palette(&harness.ctx, p);
        harness.run_steps(3);
        for label in ["Show or hide the song waveform", "Left Inspector"] {
            let (face, icon) = face_and_icon(&harness, harness.get_by_label(label).rect().center());
            assert!(contrast32(icon, face) >= 4.5, "{scheme}: {label} has {icon:?} on {face:?}, {:.1}:1", contrast32(icon, face));
            assert!(![p.control, p.hover, p.chrome, p.panel, p.selected].contains(&face), "{scheme}: {label} has a wash of the accent");
        }
    }
}

/// The outline of the box in front of a menu row.
fn box_outline(harness: &Harness<'_, Native>, row: Rect) -> Color32 {
    let found = shapes(harness).filter_map(|s| match s {
        Shape::Rect(r) if r.stroke.width > 0.0 && (r.rect.width() - r.rect.height()).abs() < 0.5 && row.contains(r.rect.center()) => Some(r.stroke.color),
        _ => None,
    });
    found.last().expect("a box in front of the row")
}

#[test]
fn an_empty_box_and_an_unchosen_circle_have_an_outline_you_can_see() {
    let _palette = palette_lock();
    let scratch = Scratch::new("colors-box");
    let mut harness = open(&scratch);
    let _restore = Restore(harness.ctx.clone(), theme::palette());
    open_menu(&mut harness, "View");
    for (scheme, p) in schemes() {
        theme::set_palette(&harness.ctx, p);
        harness.run_steps(3);
        let row = harness.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Compact toolbar").rect();
        for (at, back) in [(Pos2::ZERO, p.panel), (row.center(), p.hover)] {
            harness.hover_at(at);
            harness.run_steps(2);
            let line = box_outline(&harness, row);
            assert!(contrast32(line, back) >= 3.0, "{scheme}: {line:?} on {back:?}, {:.1}:1", contrast32(line, back));
        }
        // The round button, in a menu where buttons have no edge at all.
        let round = Harness::new_ui(|ui| {
            theme::menu(ui);
            crate::chrome::radio(ui, false, "Lane color");
        });
        let line = round.output().shapes.iter().find_map(|c| match &c.shape {
            Shape::Circle(c) if c.stroke.width > 0.0 => Some(c.stroke.color),
            _ => None,
        });
        assert_eq!(line, Some(p.outline), "{scheme}: an unchosen round button");
    }
    // Buttons keep their thin edge: only the box and the circle get the stronger outline.
    let visuals = &harness.ctx.global_style().visuals.widgets;
    assert_eq!(visuals.inactive.bg_stroke.color, theme::palette().major);
}

/// Every flat color painted inside `area`, with how often.
fn colors_in(harness: &Harness<'_, Native>, area: Rect) -> std::collections::BTreeMap<[u8; 4], usize> {
    let mut seen = std::collections::BTreeMap::new();
    let mut add = |c: Color32| {
        if c.a() > 0 {
            *seen.entry(c.to_array()).or_default() += 1;
        }
    };
    for shape in shapes(harness) {
        if !area.contains_rect(shape.visual_bounding_rect()) {
            continue;
        }
        match shape {
            Shape::Rect(r) => {
                add(r.fill);
                add(r.stroke.color);
            }
            Shape::LineSegment { stroke, .. } => add(stroke.color),
            Shape::Text(t) => t.galley.job.sections.iter().for_each(|s| add(s.format.color)),
            _ => {}
        }
    }
    seen
}

/// The blue-black, the light blue and the yellow the Mixer had of its own before it followed the scheme.
const OLD: [u32; 15] =
    [0x66d3ff, 0xebedf4, 0xb6b9c5, 0x141519, 0x1a1b20, 0x1d1e24, 0x191a1f, 0x192d38, 0x203643, 0x202126, 0x222329, 0x313239, 0x363940, 0x373a43, 0x494b53];

#[test]
fn the_mixer_takes_its_colors_from_the_scheme() {
    let _palette = palette_lock();
    let scratch = Scratch::new("colors-mixer");
    let mut harness = open(&scratch);
    harness.state_mut().open_mixer();
    harness.state_mut().app.update_preferences(|p| p.song_muted = true);
    harness.state_mut().app.set_song_solo(true);
    harness.run_steps(3);
    let _restore = Restore(harness.ctx.clone(), theme::palette());
    for (scheme, p) in schemes() {
        theme::set_palette(&harness.ctx, p);
        harness.run_steps(3);
        let mixer = harness.state().mixer_rect.unwrap();
        let seen = colors_in(&harness, mixer.expand(1.0));
        for old in OLD {
            let [_, r, g, b] = old.to_be_bytes();
            assert!(!seen.contains_key(&[r, g, b, 255]), "{scheme}: the Mixer still paints #{old:06x}");
        }
        for (what, color) in [("back", p.panel), ("strips", p.chrome), ("a lit M", p.accent), ("a lit S", p.warning)] {
            assert!(seen.contains_key(&color.to_array()), "{scheme}: {what} is {color:?}");
        }
        // Each word in the Mixer reads on what is behind it. The name of a strip you don't hear is dim.
        let dim = crate::mixer::Mixer::dim_ink();
        for shape in shapes(&harness) {
            let Shape::Text(t) = shape else { continue };
            let at = shape.visual_bounding_rect();
            if !mixer.contains_rect(at) || t.galley.job.text.trim().is_empty() {
                continue;
            }
            let back = shapes(&harness).take_while(|s| !std::ptr::eq(*s, shape)).filter_map(|s| match s {
                Shape::Rect(r) if r.brush.is_none() && r.fill.a() == 255 && r.rect.contains(at.center()) => Some(r.fill),
                _ => None,
            });
            let (ink, back) = (t.galley.job.sections[0].format.color, back.last().unwrap());
            // Letters on the accent itself keep the ink each scheme was tuned with (4.4:1 in Grey).
            let least = if ink == dim {
                3.0
            } else if back == p.accent {
                4.3
            } else {
                4.5
            };
            assert!(contrast32(ink, back) >= least, "{scheme}: {:?} has {ink:?} on {back:?}, {:.1}:1", t.galley.job.text, contrast32(ink, back));
        }
    }
}

#[test]
fn a_picked_sample_in_media_takes_the_color_of_the_scheme() {
    let _palette = palette_lock();
    let scratch = Scratch::new("colors-media");
    let mut harness = open(&scratch);
    harness.state_mut().app.update_preferences(|p| p.show_browser = true);
    step_until(&mut harness, Duration::from_secs(5), |n| n.browser.cached_row_count() > 0);
    harness.run_steps(3);
    harness.get_by_label("soft-hitclap.wav").click();
    harness.run_steps(3);
    let _restore = Restore(harness.ctx.clone(), theme::palette());
    for (scheme, p) in schemes() {
        theme::set_palette(&harness.ctx, p);
        harness.run_steps(3);
        let seen = colors_in(&harness, harness.ctx.content_rect());
        for old in [[22, 54, 68], [27, 43, 53], [101, 205, 252], [24, 54, 68], [34, 35, 41]] {
            assert!(!seen.contains_key(&[old[0], old[1], old[2], 255]), "{scheme}: Media still paints {old:?}");
        }
    }
}
