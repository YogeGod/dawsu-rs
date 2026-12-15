//! The Base and difficulty strip above the timeline (Tauri `BaseDiffStrip.svelte`): Base, then a
//! tab per difficulty of the mapset (the open one outlined in the accent; a click opens another),
//! and Capture, Apply and Apply all (while the Shared Base is on) and Base Studio… at the right
//! end. 33 px on `strip_bg()` with a crisp 1 px bottom border.
//!
//! Not here yet: the per-difficulty matched counts on the tabs, which read the Base file.

use dawsu_application::view::SceneSnapshot;
use eframe::egui::{self, Color32, CornerRadius, FontId, Sense, Stroke, vec2};
use std::path::PathBuf;

pub enum Ask {
    Open(PathBuf),
    Studio,
    Capture,
    Apply,
    ApplyAll,
}

/// A difficulty's tab label: the version in the file name's brackets (Tauri `diffLabel`).
pub fn label(path: &std::path::Path) -> String {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    match (name.rfind('['), name.rfind(']')) {
        (Some(a), Some(b)) if b > a => name[a + 1..b].to_string(),
        _ => name,
    }
}

fn tab(ui: &mut egui::Ui, text: &str, active: bool, dot: bool, tip: &str) -> bool {
    let p = crate::theme::palette();
    let ink = if active { p.text } else { p.secondary };
    // Tauri's active tab and Base are semibold.
    let font = if active || dot { crate::theme::semibold(11.0) } else { FontId::proportional(11.0) };
    let g = ui.painter().layout_no_wrap(text.to_string(), font, ink);
    let lead = if dot { 15.0 } else { 9.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(lead + g.size().x + 9.0, 28.0), Sense::click());
    let fill = if active {
        Color32::from_rgba_unmultiplied(88, 166, 255, 36)
    } else if response.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(crate::theme::RADIUS_SMALL),
        fill,
        Stroke::new(1.0, if active { p.accent } else { Color32::TRANSPARENT }),
        egui::StrokeKind::Inside,
    );
    if dot {
        ui.painter().circle_filled(egui::pos2(rect.left() + 12.0, rect.center().y), 3.0, p.secondary);
    }
    ui.painter().galley(egui::pos2(rect.left() + lead + if dot { 3.0 } else { 0.0 }, rect.center().y - g.size().y / 2.0), g, ink);
    response.on_hover_text(tip).clicked()
}

pub(crate) fn matched_counts(diffs: &[dawsu_application::DiffProjectionTab]) -> std::collections::HashMap<PathBuf, usize> {
    diffs.iter().filter(|d| !d.loading).map(|d| (PathBuf::from(&d.path), d.matched)).collect()
}

pub fn show(ui: &mut egui::Ui, scene: &SceneSnapshot, busy: bool, base_on: bool, matched: &std::collections::HashMap<PathBuf, usize>) -> Option<Ask> {
    let p = crate::theme::palette();
    let mut ask = None;
    let frame_resp = egui::Frame::new().fill(p.strip_bg()).inner_margin(egui::Margin { left: 10, right: 10, top: 2, bottom: 3 }).show(ui, |ui| {
        ui.set_height(28.0);
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if tab(ui, "Base", false, true, "Open Shared Base Studio") {
                    ask = Some(Ask::Studio);
                }
                ui.add_space(2.0);
                let (sep, _) = ui.allocate_exact_size(vec2(1.0, 14.0), Sense::hover());
                ui.painter().rect_filled(sep, 0.0, p.border);
                ui.add_space(2.0);
                for path in &scene.difficulties {
                    let current = *path == scene.path;
                    let name = label(path);
                    let display = match matched.get(path) {
                        Some(&count) if base_on => format!("{name} ({count})"),
                        _ => name.clone(),
                    };
                    let tip = match matched.get(path) {
                        Some(&1) if base_on => format!("{name} · 1 object matches the Shared Base"),
                        Some(&count) if base_on => format!("{name} · {count} objects match the Shared Base"),
                        _ => name,
                    };
                    if tab(ui, &display, current, false, &tip) && !current {
                        ask = Some(Ask::Open(path.clone()));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = |text: &str| {
                        egui::Button::new(egui::RichText::new(text).size(11.0).color(p.text))
                            .fill(p.toolbar_bg())
                            .stroke(Stroke::new(1.0, p.bar_divider()))
                            .corner_radius(crate::theme::RADIUS_SMALL)
                            .min_size(vec2(0.0, 28.0))
                    };
                    if ui.add(button("Base Studio…")).on_hover_text("Open Shared Base rules, overrides & volume curve").clicked() {
                        ask = Some(Ask::Studio);
                    }
                    if base_on {
                        if ui.add(button("Apply all")).on_hover_text("Apply Shared Base to every difficulty in the mapset").clicked() {
                            ask = Some(Ask::ApplyAll);
                        }
                        if ui.add(button("Apply")).on_hover_text("Apply Shared Base to the open difficulty").clicked() {
                            ask = Some(Ask::Apply);
                        }
                    }
                    if ui.add(button("Capture")).on_hover_text("Capture this difficulty's hitsounds into the Shared Base").clicked() {
                        ask = Some(Ask::Capture);
                    }
                });
            });
        });
    });
    let sr = frame_resp.response.rect;
    crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::BaseDiffStrip, sr);
    let y = sr.bottom() - 0.5;
    ui.painter().line_segment([egui::pos2(sr.left(), y), egui::pos2(sr.right(), y)], Stroke::new(1.0, p.strip_border()));
    ask
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tab_is_named_by_the_difficulty() {
        assert_eq!(super::label(std::path::Path::new("E:/S/Plini - Pan (Stravez0r) [Dignity].osu")), "Dignity");
        assert_eq!(super::label(std::path::Path::new("E:/S/odd.osu")), "odd");
    }

    #[test]
    fn loading_diffs_omitted_from_matched_map_do_not_show_zero_badge() {
        use dawsu_application::{Application, DiffProjectionTab, view::snapshot_view};
        use dawsu_test_support::Scratch;
        use std::path::PathBuf;
        use std::time::{Duration, Instant};

        let scratch = Scratch::new("strip-loading-badges");
        let dir = scratch.path("mapset");
        std::fs::create_dir_all(&dir).unwrap();
        let minimal = "osu file format v14\n\n[General]\nMode: 0\nSampleSet: Normal\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:V\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        let insane = dir.join("Song [Insane].osu");
        let hard = dir.join("Song [Hard].osu");
        let easy = dir.join("Song [Easy].osu");
        for p in [&insane, &hard, &easy] {
            std::fs::write(p, minimal).unwrap();
        }

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(insane.clone());
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.is_busy() {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let scene = snapshot_view(&app, true).scene.expect("scene snapshot");
        let find_diff = |ver: &str| {
            scene.difficulties.iter().find(|p| super::label(p) == ver).cloned().unwrap_or_else(|| panic!("missing {ver} in {:?}", scene.difficulties))
        };
        let insane = find_diff("Insane");
        let hard = find_diff("Hard");
        let easy = find_diff("Easy");

        let tab = |path: &PathBuf, version: &str, matched: usize, loading: bool| DiffProjectionTab {
            file: path.file_name().unwrap().to_string_lossy().into_owned(),
            path: path.to_string_lossy().into_owned(),
            version: version.into(),
            matched,
            empty: 0,
            orphaned: 0,
            rule_count: 0,
            is_active: version == "Insane",
            has_volume_envelope: false,
            loading,
        };
        let tabs = vec![tab(&insane, "Insane", 4, false), tab(&hard, "Hard", 0, true), tab(&easy, "Easy", 0, false)];
        let matched = super::matched_counts(&tabs);
        assert_eq!(matched.get(&insane), Some(&4));
        assert_eq!(matched.get(&hard), None, "loading diff must be omitted from matched map");
        assert_eq!(matched.get(&easy), Some(&0), "settled diff with 0 matches stays in matched map");

        let ctx = super::egui::Context::default();
        crate::theme::apply(&ctx);
        let raw = super::egui::RawInput {
            screen_rect: Some(super::egui::Rect::from_min_size(super::egui::Pos2::ZERO, super::egui::vec2(1200.0, 64.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            super::show(ui, &scene, false, true, &matched);
        });
        out.textures_delta.clear();

        fn collect_texts(shape: &super::egui::Shape, out: &mut Vec<String>) {
            match shape {
                super::egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                super::egui::Shape::Vec(list) => {
                    for s in list {
                        collect_texts(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for clipped in &out.shapes {
            collect_texts(&clipped.shape, &mut texts);
        }
        assert!(texts.iter().any(|t| t == "Insane (4)"), "expected 'Insane (4)' in {texts:?}");
        assert!(texts.iter().any(|t| t == "Hard"), "expected 'Hard' without count in {texts:?}");
        assert!(!texts.iter().any(|t| t == "Hard (0)"), "loading diff must not show '(0)' in {texts:?}");
        assert!(texts.iter().any(|t| t == "Easy (0)"), "settled zero-match diff shows '(0)' in {texts:?}");
    }
}
