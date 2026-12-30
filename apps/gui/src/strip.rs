//! The Base and difficulty strip above the timeline: Base, then a tab per difficulty of the mapset
//! (the open one outlined in the accent; a click opens another), and Base Studio… at the right end.
//! While the Shared Base is on, the tabs show their matched counts and Capture, Apply and Apply all
//! join it. 33 px on `strip_bg()` with a crisp 1 px bottom border.

use dawsu_application::view::SceneSnapshot;
use eframe::egui::{self, Color32, CornerRadius, FontId, Sense, Stroke, vec2};
use std::path::{Path, PathBuf};

pub(crate) mod delete;

pub(crate) const HEIGHT: f32 = 33.;

pub(crate) fn separate_panel_row(ctx: &egui::Context) -> bool {
    (360.0..1000.).contains(&ctx.content_rect().width()) && crate::panel_sizes::compact_visible(ctx, "browser").is_some()
}

/// At single-dock sizes the panel switches belong above the docks themselves.
pub(crate) fn compact(
    ui: &mut egui::Ui,
    app: &mut dawsu_application::Application,
    scene: &SceneSnapshot,
    browser: &mut crate::browser::Browser,
    stamp: Option<&str>,
) -> (Option<Ask>, bool) {
    let p = crate::theme::palette();
    let mut ask = None;
    let mut mixer = false;
    egui::Panel::top("difficulty-panel-row").exact_size(38.).frame(egui::Frame::new().fill(p.strip_bg())).show(ui, |ui| {
        let bar = ui.max_rect();
        let small = bar.width() < 580.;
        let panel_width = if small { 136. } else { 356. };
        let split = bar.right() - panel_width;
        let left = bar.with_max_x(split);
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            ui.shrink_clip_rect(left);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                let name = label(&scene.path);
                let width = left.width().clamp(0., 118.);
                let (r, resp) = ui.allocate_exact_size(vec2(width, 36.), Sense::click());
                let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), crate::theme::semibold(13.), p.text);
                job.wrap = egui::text::TextWrapping::truncate_at_width((width - 36.).max(1.));
                let g = ui.fonts_mut(|f| f.layout_job(job));
                ui.painter().galley(r.left_center() + vec2(12., -g.size().y / 2.), g, p.text);
                crate::chrome::draw(ui, "ChevronDown", r.right_center() - vec2(14., 0.), 14., p.accent_text());
                ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(2., p.accent_text()));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Switch difficulty"));
                egui::Popup::menu(&resp.on_hover_text(name)).show(|ui| {
                    crate::theme::menu(ui);
                    crate::controls::enabled_ui(ui, !app.is_busy(), |ui| {
                        egui::ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                            for path in &scene.difficulties {
                                let active = *path == scene.path;
                                if ui.selectable_label(active, label(path)).clicked() && !active {
                                    ask = Some(Ask::Open(path.clone()));
                                }
                            }
                        });
                        crate::controls::submenu(ui, "Delete difficulty", |ui| {
                            for path in &scene.difficulties {
                                if ui.button(format!("Delete {}…", label(path))).clicked() {
                                    ask = Some(Ask::Delete(path.clone()));
                                }
                            }
                        });
                        ui.separator();
                        if ui.button("Base Studio…").clicked() {
                            ask = Some(Ask::Studio);
                        }
                        if ui.button("Capture").clicked() {
                            ask = Some(Ask::Capture);
                        }
                        if app.shared_base_enabled() {
                            if ui.button("Apply").clicked() {
                                ask = Some(Ask::Apply);
                            }
                            if ui.button("Apply all").clicked() {
                                ask = Some(Ask::ApplyAll);
                            }
                        }
                    });
                });
                if crate::controls::enabled_ui(ui, !app.is_busy(), new_hs_button).inner {
                    ask = Some(Ask::NewHs);
                }
                if ui.ctx().content_rect().width() >= crate::ribbon::STACK_WIDTH {
                    let reserve = if scene.selection.is_some() { 162. } else { 0. };
                    for path in scene.difficulties.iter().filter(|path| **path != scene.path) {
                        let title = label(path);
                        let size = ui.painter().layout_no_wrap(title.clone(), egui::FontId::proportional(11.), p.text).size();
                        if size.x + 26. + reserve > ui.available_width() {
                            break;
                        }
                        let tab = tab(ui, &title, false, false, &title);
                        if !app.is_busy() {
                            tab_asks(&tab, path, false, &mut ask);
                        }
                    }
                    if let Some(sel) = &scene.selection {
                        let pink = p.hit_selection_text(p.panel);
                        let area = left.with_min_x(left.right() - reserve);
                        let time = crate::transport::clock(sel.start);
                        let t = ui.painter().text(area.right_center() - vec2(10., 0.), egui::Align2::RIGHT_CENTER, time, egui::FontId::monospace(12.), p.text);
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            format!("{} {}", sel.count, if sel.count == 1 { "hit" } else { "hits" }),
                            crate::theme::semibold(12.),
                            pink,
                        );
                        job.wrap = egui::text::TextWrapping::truncate_at_width((t.left() - area.left() - 12.).max(1.));
                        let title = ui.fonts_mut(|f| f.layout_job(job));
                        ui.painter().galley(t.left_center() - vec2(title.size().x + 8., title.size().y / 2.), title, pink);
                        if let Some(stamp) = stamp {
                            let resp = ui.interact(area, ui.scope_id().with("strip-copy-selection"), Sense::click());
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Copy selection {stamp}")));
                            if resp.has_focus() {
                                ui.painter().rect_stroke(area.shrink(2.), crate::theme::RADIUS_SMALL, Stroke::new(1., p.focus), egui::StrokeKind::Inside);
                            }
                            if resp.on_hover_text(format!("Copy {stamp}")).clicked() {
                                crate::transport::copy_selection(ui.ctx(), stamp);
                            }
                        }
                    }
                } else if left.width() >= 195.
                    && let Some(text) = dawsu_application::presentation::musical_position_text(app, app.position_ms())
                    && let Some(bpm) = text.split(" · ").nth(1)
                {
                    ui.label(egui::RichText::new(bpm.replace(".0 BPM", " BPM")).size(12.).color(p.secondary));
                }
            });
        });
        let right = bar.with_min_x(split);
        crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::BaseDiffStrip, left);
        crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonPanels, right);
        let shown = crate::panel_sizes::compact_visible(ui.ctx(), "browser") == Some(true);
        let tab = app.preferences().right_zone_tab.as_str();
        let targets = [
            ("Inspector", "Left Inspector", "PanelLeft", crate::panel_sizes::compact_visible(ui.ctx(), "inspector") == Some(true), 96.),
            ("Media", "Side Panel", "AudioWaveform", shown && tab == "media", 82.),
            ("Difficulty", "Difficulty panel", "ChartNoAxesColumn", shown && tab == "difficulty", 97.),
            ("Mixer", "Volume and Mixer", "Sliders", app.preferences().show_controller, 80.),
        ];
        let mut x = split;
        for (index, (title, label, icon, on, w)) in targets.into_iter().enumerate() {
            let w = if small { 34. } else { w };
            let r = egui::Rect::from_center_size(egui::pos2(x + w / 2., bar.center().y), vec2(w - 4., 28.));
            x += w;
            let resp = ui.interact(r, ui.scope_id().with(label), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
            let (fill, edge, lit) = crate::ribbon::active_face(&p);
            if on || resp.hovered() {
                crate::chrome::squircle(ui.painter(), r, crate::theme::CONTROL, if on { fill } else { p.hover }, if on { edge } else { Stroke::NONE });
            }
            let ink = if on { lit } else { p.text };
            crate::chrome::draw(ui, icon, if small { r.center() } else { r.left_center() + vec2(14., 0.) }, 15., ink);
            if !small {
                ui.painter().text(r.center() + vec2(10., 0.), egui::Align2::CENTER_CENTER, title, crate::theme::semibold(12.5), ink);
            }
            let id = resp.id;
            if resp.on_hover_text(title).clicked() {
                match index {
                    0 => {
                        crate::panel_sizes::toggle_compact(ui.ctx(), "inspector", Some(id));
                    }
                    3 => mixer = true,
                    _ => {
                        if !shown || on {
                            crate::panel_sizes::toggle_compact(ui.ctx(), "browser", Some(id));
                        }
                        let target = if index == 1 { "media" } else { "difficulty" };
                        if app.preferences().right_zone_tab != target {
                            if target != "media" {
                                if !browser.window_open {
                                    app.cancel_media_preview();
                                }
                                browser.row_focused = false;
                            }
                            app.update_preferences(|p| p.right_zone_tab = target.into());
                            app.save_preferences();
                        }
                    }
                }
            }
        }
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1., p.strip_border()));
    });
    (ask, mixer)
}

fn new_hs_button(ui: &mut egui::Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(24., 24.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "New HS difficulty"));
    let p = crate::theme::palette();
    if response.hovered() {
        ui.painter().rect_filled(rect, crate::theme::RADIUS_SMALL, p.hover);
    }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "+", FontId::proportional(18.), p.accent_text_on(p.hover));
    response.on_hover_text("Choose a name and starter for a new hitsound difficulty").clicked()
}

pub enum Ask {
    NewHs,
    Open(PathBuf),
    Delete(PathBuf),
    Studio,
    Capture,
    Apply,
    ApplyAll,
}

/// A difficulty's tab label: the version in the file name's brackets (Tauri `diffLabel`).
pub fn label(path: &std::path::Path) -> String {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    dawsu_foundation::path::difficulty_range(&name).map(|version| name[version].to_string()).unwrap_or(name)
}

/// A click opens the difficulty of a tab, a right-click offers to delete it.
fn tab_asks(tab: &egui::Response, path: &Path, current: bool, ask: &mut Option<Ask>) {
    tab.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, tab.enabled(), current, label(path)));
    if tab.clicked() && !current {
        *ask = Some(Ask::Open(path.to_path_buf()));
    }
    tab.context_menu(|ui| {
        if delete::row(ui) {
            *ask = Some(Ask::Delete(path.to_path_buf()));
        }
    });
}

fn tab(ui: &mut egui::Ui, text: &str, active: bool, dot: bool, tip: &str) -> egui::Response {
    let p = crate::theme::palette();
    let ink = if active { p.text } else { p.secondary };
    let font = if active || dot { crate::theme::semibold(11.0) } else { FontId::proportional(11.0) };
    let g = ui.painter().layout_no_wrap(text.to_string(), font, ink);
    let lead = if dot { 15.0 } else { 9.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(lead + g.size().x + 9.0, 28.0), Sense::click());
    let fill = if active {
        crate::ribbon::active_face(&p).0
    } else if response.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill, Stroke::NONE, egui::StrokeKind::Inside);
    if active {
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(2., p.accent_text()));
    }
    if dot {
        ui.painter().circle_filled(egui::pos2(rect.left() + 12.0, rect.center().y), 3.0, p.secondary);
    }
    ui.painter().galley(egui::pos2(rect.left() + lead + if dot { 3.0 } else { 0.0 }, rect.center().y - g.size().y / 2.0), g, ink);
    response.on_hover_text(tip)
}

pub(crate) fn matched_counts(diffs: &[dawsu_application::DiffProjectionTab]) -> std::collections::HashMap<PathBuf, usize> {
    diffs.iter().filter(|d| !d.loading).map(|d| (PathBuf::from(&d.path), d.matched)).collect()
}

pub fn show(ui: &mut egui::Ui, scene: &SceneSnapshot, busy: bool, base_on: bool, matched: &std::collections::HashMap<PathBuf, usize>) -> Option<Ask> {
    let p = crate::theme::palette();
    let mut ask = None;
    let frame_resp = egui::Frame::new().fill(p.strip_bg()).inner_margin(egui::Margin { left: 10, right: 10, top: 2, bottom: 3 }).show(ui, |ui| {
        ui.set_height(HEIGHT - 5.);
        crate::controls::enabled_ui(ui, !busy, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if tab(ui, "Base", false, true, "Open Shared Base Studio").clicked() {
                    ask = Some(Ask::Studio);
                }
                ui.add_space(2.0);
                let (sep, _) = ui.allocate_exact_size(vec2(1.0, 14.0), Sense::hover());
                ui.painter().rect_filled(sep, 0.0, p.border);
                ui.add_space(2.0);
                if new_hs_button(ui) {
                    ask = Some(Ask::NewHs);
                }
                let buttons_w = if base_on { 286.0 } else { 176.0 };
                let tabs_w = (ui.available_width() - buttons_w).max(60.0);
                ui.allocate_ui_with_layout(vec2(tabs_w, 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    egui::ScrollArea::horizontal().id_salt("diff-strip-tabs").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(
                        ui,
                        |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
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
                                    tab_asks(&tab(ui, &display, current, false, &tip), path, current, &mut ask);
                                }
                            });
                        },
                    );
                });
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
        use dawsu_application::{Application, DiffProjectionTab, view::snapshot_scene};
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
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.is_busy() {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let scene = snapshot_scene(&app, true).expect("scene snapshot");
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
