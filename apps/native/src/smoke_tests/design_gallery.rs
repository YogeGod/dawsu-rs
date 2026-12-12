//! Opt-in visual inventory. DAWSU_GALLERY is an output directory, DAWSU_STAGE is before/after.
use super::*;
use crate::{
    menus_data::{MENUS, Row},
    workspace_zones::RightZoneTab,
};
use egui::pos2;

#[test]
fn render_design_gallery() {
    let Some(dir) = std::env::var_os("DAWSU_GALLERY") else { return };
    let stage = std::env::var("DAWSU_STAGE").unwrap();
    assert!(matches!(stage.as_str(), "before" | "after"));
    let _guard = warp_snapshot_guard();
    let _lock = palette_lock();
    let shoot = |name: &str, setup: &dyn Fn(&mut Harness<'_, Native>)| {
        let slug = name.to_ascii_lowercase().replace([' ', '&'], "-");
        let out = PathBuf::from(&dir).join(format!("{stage}_{slug}.png"));
        if out.exists() && std::env::var_os("DAWSU_RESUME").is_some() {
            return;
        }
        eprintln!("Rendering {slug}");
        let scratch = Scratch::new("design-gallery");
        let mut h = build_harness_with_size(&scratch, egui::vec2(1616., 916.));
        if name == "welcome" {
            h.state_mut().app = Application::headless_first_launch(scratch.path("welcome"));
        } else if name == "songs" {
            let songs = super::start_songs_height::songs_folder(&scratch, 9);
            h.state_mut().app.update_preferences(|p| p.songs_folder = songs);
        } else if name.starts_with("practice") {
            crate::mockups::harness::open_practice(&mut h);
            crate::mockups::harness::to_editor(&mut h);
        } else if name != "start" {
            let path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "Studio [Hitsounds].osu");
            let wav =
                dawsu_application::sample_checks::encode_pcm16_wav(&(0..44100).map(|i| (i as f32 * 0.06).sin() * 0.5).collect::<Vec<_>>(), 44100, 1).unwrap();
            if name == "tick" {
                let text = fs::read_to_string(&path).unwrap().replace(",3,100,", ",3,350,");
                fs::write(&path, text).unwrap();
            }
            fs::write(path.with_file_name("normal-hitclap.wav"), wav).unwrap();
            h.state_mut().start.home = false;
            if name == "overview" { open_copied_map_to_overview(&mut h, path) } else { open_copied_map(&mut h, path) }
        }
        settle_jobs(&mut h, name);
        setup(&mut h);
        settle_jobs(&mut h, name);
        h.run_steps(8);
        let img = h.render().expect("wgpu render");
        image::imageops::crop_imm(&img, 8, 8, 1600, 900).to_image().save(out).unwrap();
    };
    for area in ["start", "welcome", "overview", "editor"] {
        shoot(area, &|_| {});
    }
    for tab in RightZoneTab::ALL {
        shoot(tab.id(), &|h| {
            h.state_mut().app.update_preferences(|p| {
                p.show_browser = true;
                p.right_zone_tab = tab.id().into();
            })
        });
    }
    for (id, _) in crate::prefs::TABS {
        shoot(&format!("settings-{id}"), &|h| h.state_mut().prefs.show_tab(id));
    }
    for (menu, rows) in MENUS {
        shoot(&format!("menu-{menu}"), &|h| {
            open_menu(h, menu);
        });
        for row in rows {
            if let Row::Submenu { label, .. } = row {
                shoot(&format!("menu-{menu}-{label}"), &|h| {
                    open_submenu(h, menu, label);
                });
            }
        }
    }
    for area in ["kit", "pack", "rebuild"] {
        shoot(area, &|h| {
            super::ux_wave3::install_silent_drum_vst(&mut h.state_mut().app, false);
            h.run_steps(3);
            match area {
                "kit" => h.get_by_label("Kit ▾").click(),
                _ => h.state_mut().open_vst3_kit_modal(true, area == "pack"),
            }
        });
    }
    shoot("stem-menu", &|h| h.get_by_label("Drum stem options").click());
    shoot("selection", &|h| h.key_press_modifiers(CTRL, egui::Key::A));
    shoot("jump", &|h| h.key_press_modifiers(CTRL, egui::Key::G));
    shoot("slider-lanes", &|h| h.state_mut().app.update_preferences(|p| p.slider_samples_drawer_open = true));
    shoot("line", &|h| h.state_mut().app.update_preferences(|p| p.volume_lane_line_mode = true));
    shoot("drum-defaults", &|h| {
        h.state_mut().drum_ui.setup = true;
        settle_jobs(h, "drum setup");
        h.get_by_label("Drum sound defaults…").click_accesskit();
    });
    for (name, init) in WINDOWS {
        shoot(name, &|h| init(h.state_mut()));
    }
    for area in ["lane-menu", "lane-colour", "lane-rename", "lane-delete"] {
        shoot(area, &|h| {
            let n = h.state_mut();
            let row = &n.lanes.rows[0];
            let target = crate::lane_menu::Target { map: n.scene.as_ref().unwrap().path.clone(), source_key: row.source_key.clone() };
            match area {
                "lane-menu" => n.lane_menu.open = Some((target, pos2(430., 310.))),
                "lane-colour" => n.lane_menu.colour = Some((target.map, vec![row.colour_key.clone()], "#5ac8fa".into())),
                "lane-rename" => n.lane_menu.rename = Some((target, row.name.clone(), row.name.clone(), String::new())),
                _ => n.lane_menu.delete = Some((target, row.name.clone(), row.hit_count)),
            }
        });
    }
    shoot("event-colour", &|h| {
        let ctx = h.ctx.clone();
        h.state_mut().color_popover.open_at(&ctx, pos2(540., 150.), crate::color_popover::ColorTarget::HitsoundEvents { count: 1, current: None });
    });
    shoot("slider", &|h| {
        let ctx = h.ctx.clone();
        let n = h.state_mut();
        let index = (0..100).find(|&i| n.app.slider_body_info(i).is_some()).unwrap();
        n.slider_popover.open_at(&ctx, index, pos2(580., 260.), n.app.document_generation());
    });
    for label in ["Quantize…", "Repeat…", "Scale by volume…"] {
        shoot(label.trim_end_matches('…'), &|h| {
            h.key_press_modifiers(CTRL, egui::Key::A);
            h.run_steps(3);
            click_menu_item(h, "Edit", label);
        });
    }
    shoot("practice-keys", &|h| {
        h.state_mut().open_keysounds_mode();
        h.run_steps(5);
        {
            let s = h.state_mut();
            s.roll.send(&mut s.app, serde_json::json!({ "kind": "add_track", "name": "Melody" }));
            let tid = s.roll.summary.as_ref().expect("roll summary after add_track").tracks[0].id;
            s.roll.send(&mut s.app, serde_json::json!({ "kind": "select_track", "trackId": tid }));
            for (i, pitch) in [60, 64, 67, 72, 67, 64, 65, 69, 72].into_iter().enumerate() {
                let t = 1000.0 + 500.0 * i as f64;
                s.roll.send(
                    &mut s.app,
                    serde_json::json!({ "kind": "add_note", "trackId": tid, "startMs": t, "endMs": t + 400.0, "pitch": pitch, "velocity": 70 + 6 * i }),
                );
            }
        }
        h.run_steps(5);
    });
    shoot("songs", &|h| {
        for _ in 0..80 {
            h.step();
            if h.query_all_by_label_contains("Height Probe").next().is_some() {
                break;
            }
        }
    });
    shoot("practice", &|_| {});
    shoot("practice-studio", &|h| h.state_mut().app.update_preferences(|p| p.show_browser = true));
    shoot("close", &|h| {
        h.state_mut().app.reset_fresh_open_for_tests();
        h.state_mut().app.toggle_step_hit(0, 1000.);
        h.run_steps(3);
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    });
    shoot("filter-lanes", &|h| h.key_press_modifiers(CTRL, egui::Key::F));
    shoot("map-preview", &|h| h.get_by_role_and_label(egui::accesskit::Role::Button, "Map Preview").click());
    shoot("routing", &|h| h.get_by_role_and_label(egui::accesskit::Role::Button, "Sample & Routing").click());
    shoot("settings-map", &|h| {
        h.state_mut().prefs.show();
        h.run_steps(4);
        h.get_by_label("This map").click();
    });
    for (tab, label) in [("bookmarks", "Add bookmark"), ("media", "Filters")] {
        shoot(&format!("{tab}-options"), &|h| {
            h.state_mut().app.update_preferences(|p| {
                p.show_browser = true;
                p.right_zone_tab = tab.into()
            });
            h.run_steps(4);
            h.get_by_label(label).click();
        });
    }
    shoot("mixer-fx", &|h| {
        h.state_mut().mixer.open();
        h.run_steps(5);
        h.get_by_label("FX inserts for Song").click();
    });
    shoot("tick", &|h| {
        let frame = h.ctx.cumulative_frame_nr();
        let n = h.state_mut();
        n.app.update_preferences(|p| p.slider_samples_drawer_open = true);
        let info = n.app.slider_body_info(0).unwrap();
        n.view.slider_lanes.tick_popover = Some((info.index, info.tick_times_ms[0], pos2(630., 250.), frame, n.app.document_generation()));
    });
    shoot("edit-range", &|h| {
        use dawsu_application::PointerPhase;
        let app = &mut h.state_mut().app;
        app.set_tool(dawsu_editor::tools::ToolKind::Range);
        for (phase, ms) in [(PointerPhase::Down, 500.), (PointerPhase::Move, 2500.), (PointerPhase::Up, 2500.)] {
            crate::tools::pointer(app, phase, ms, 0, (ms, 300.), false, 1, egui::Modifiers::NONE, (&[], &[]), None);
        }
        h.run_steps(3);
        click_menu_item(h, "Edit", "Edit range…");
    });
    shoot("more-tools", &|h| h.get_by_label("▾").click());
    shoot("grid", &|h| h.get_by_label("Grid options").click());
    shoot("insert-volume", &|h| h.get_by_label("Insert volume presets").click());
    shoot("focus", &|h| h.state_mut().app.update_preferences(|p| p.workspace_preset = dawsu_application::WorkspacePreset::Focus));
    shoot("practice-overview", &|h| h.state_mut().overview.screen = crate::overview_screen::Screen::Overview);
    shoot("sample-editor", &|h| {
        let n = h.state_mut();
        let path = n.scene.as_ref().unwrap().path.with_file_name("normal-hitclap.wav");
        n.app.open_sample_editor_for_file(&path).unwrap();
    });
}

type WindowSetup = (&'static str, fn(&mut Native));
const WINDOWS: &[WindowSetup] = &[
    ("mixer", |n| {
        n.app.update_preferences(|p| p.show_controller = true);
        n.mixer.open();
    }),
    ("tools", |n| n.tool_picker = Some(pos2(630., 330.))),
    ("commands", |n| n.palette.open()),
    ("quick-start", |n| n.quick.open()),
    ("debug", |n| n.debug_drawer.open = true),
    ("shared-base", |n| n.shared_base.show_window()),
    ("export", |n| n.export.open = true),
    ("export-osz", |n| {
        n.app.reset_fresh_open_for_tests();
        n.app.toggle_step_hit(0, 1000.);
        n.export_osz.open(&mut n.app)
    }),
    ("generate", |n| n.generate.open(&n.app)),
    ("midi-import", |n| {
        let file = n.scene.as_ref().unwrap().path.with_file_name("Practice.mid");
        fs::write(&file, b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x24\x60\x60\x80\x24\0\0\xff\x2f\0").unwrap();
        n.midi_import.open_file(&n.app, &n.drums, file);
    }),
    ("copy", |n| n.copy = crate::copy_dialog::CopyDialog::start(n.scene.as_ref().unwrap())),
    ("add-lane", |n| n.add_lane.open(&mut n.app)),
    ("time-signatures", |n| n.time_sig.open(&n.app)),
    ("merge", |n| n.inspector.open_merge_settings(&n.app)),
    ("difficulty-new", |n| n.inspector.open_new_difficulty(&n.app)),
    ("revert", |n| n.revert.ask(&mut n.app)),
    ("stems", |n| n.stem_window.show()),
    ("sound-set-place", |n| n.sound_sets.open_place(&n.app)),
    ("sound-set-save", |n| n.sound_sets.open_save()),
    ("sound-set-placement", |n| n.sound_sets.open_placement(&n.app, n.scene.as_ref())),
    ("drums", |n| {
        let path = n.scene.as_ref().unwrap().path.clone();
        n.drums.open_or_toggle_and_sync(&mut n.app, &path, None, true).unwrap();
    }),
    ("drum-setup", |n| n.drum_ui.setup = true),
    ("drum-vst", |n| n.drum_vst.show()),
    ("drum-bounce", |n| n.kit_bounce.show()),
    ("keysounds", |n| n.keys_mode = true),
    ("keys-bounce", |n| {
        n.keys_mode = true;
        n.key_bounce.show();
    }),
    ("piano", |n| {
        n.keys_mode = true;
        n.roll.typing.enabled = true;
    }),
];
