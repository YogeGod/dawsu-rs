//! Headless `egui_kittest` journeys for UX Polish Wave 3 (Cockpit Simplification):
//! 1. Grouped `File` and `View` recursive submenus (unfolded `1920x1080` + folded `1280x720` / `1024x720`),
//!    preserving Command Palette groups and keeping submenus openable when all children are disabled.
//! 2. Hoisted `PackDialog` & `Rebuild` modals via `Kit ▾` ribbon dropdown and `Ctrl+K` from Hitsounds mode
//!    (with missing-VST3 guard and modal shortcut blocking).
//! 3. `Focus` vs. `Studio` workspace preset, combined first-launch modal, persistence across restart,
//!    and `1024x720` fit with `compact_toolbar` on/off.
//! 4. Interactive Quick Start `"Show me"` actions exiting Overview/Keysounds, opening real panels/tools,
//!    surrendering focus, and seeking/panning (including bundled practice `[Hard].osu` fallback).

use super::{
    CTRL, Scratch, assert_rect_in_viewport, build_harness, build_harness_with_size, click_menu_item, click_submenu_item, copy_fixture_map,
    copy_synthetic_multi_diff, open_copied_map, open_copied_map_to_overview, open_submenu, replace_focused_text, selection_count, total_hits,
};
use crate::{Native, theme, updater};
use dawsu_application::{Application, WorkspacePreset};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::sync::Arc;

struct SilentDrumProcessor;
impl dawsu_application::drum_vst::DrumBlockProcessor for SilentDrumProcessor {
    fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_application::drum_vst::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        left.fill(0.0);
        right.fill(0.0);
        true
    }
}

pub(super) fn install_silent_drum_vst(app: &mut Application, enabled: bool) {
    let (handle, _source) = dawsu_application::drum_vst::DrumVstLiveHandle::new(
        "vst-wave3".into(),
        "GGD P5".into(),
        "GGD P5.vst3".into(),
        None,
        enabled,
        Box::new(SilentDrumProcessor),
    );
    app.install_drum_vst_for_test(handle);
}

#[test]
fn grouped_file_and_view_menus_preserve_all_items_palette_groups_and_work_folded_and_unfolded() {
    let scratch = Scratch::new("kittest-w3-grouped-menus");
    let (source, _) = copy_synthetic_multi_diff(&scratch);

    // 1. Every original File item is accounted for and Export… stays top-level.
    let file_rows = crate::menus_data::MENUS.iter().find(|(t, _)| *t == "File").expect("File menu").1;
    assert!(file_rows.iter().any(|r| matches!(r, crate::menus_data::Row::Item { id: "export", label: "Export…", .. })), "Export… must stay top-level in File");
    let file_ids: Vec<&str> = crate::menus_data::iter_items(file_rows).into_iter().map(|i| i.id).collect();
    for expected in [
        "openMap",
        "openFromOsu",
        "importOsz",
        "importMidi",
        "importManiaHitsounds",
        "openKeysoundProject",
        "openFolder",
        "save",
        "saveProjectAs",
        "saveKeysoundProject",
        "saveKeysoundsAs",
        "reloadInOsu",
        "export",
        "exportToDifficulties",
        "exportOsz",
        "exportMidi",
        "revert",
        "revertOriginal",
        "undoRevert",
        "startScreen",
        "folders",
        "preferences",
    ] {
        assert!(file_ids.contains(&expected), "File menu missing {expected}");
    }
    assert_eq!(file_ids.len(), 22, "File menu must account for all 22 items verbatim");

    let view_rows = crate::menus_data::MENUS.iter().find(|(t, _)| *t == "View").expect("View menu").1;
    let view_ids: Vec<&str> = crate::menus_data::iter_items(view_rows).into_iter().map(|i| i.id).collect();
    for expected in ["usedOnly", "collapseLayers", "filterLanes", "tallerLanes", "shorterLanes", "editLayout"] {
        assert!(view_ids.contains(&expected), "View menu missing {expected}");
    }

    // 2. Command Palette preserves "File" and "View" categories for items moved into submenus.
    let app = Application::with_data_root(scratch.path("palette-check"));
    let entries = crate::palette::entries(&app);
    for (cmd, expected_group) in [("importOsz", "File"), ("exportOsz", "File"), ("revert", "File"), ("filter", "View"), ("rowsIn", "View"), ("rowsOut", "View")]
    {
        let entry = entries.iter().find(|e| e.id == cmd).unwrap_or_else(|| panic!("palette missing {cmd}"));
        assert_eq!(entry.group, expected_group, "palette entry {cmd} lost menu group");
    }

    // 3. Unfolded (1920x1080) and folded (1280x720, 1024x720): nested submenus open cleanly,
    //    stay inside viewport, and Backups & Revert stays openable on Overview with disabled children.
    for size in [egui::vec2(1920.0, 1080.0), egui::vec2(1280.0, 720.0), egui::vec2(1024.0, 720.0)] {
        let mut harness = build_harness_with_size(&scratch, size);
        open_copied_map_to_overview(&mut harness, source.clone());
        let viewport = harness.ctx.content_rect();

        // Submenu whose children are all disabled on Overview must still open so mappers can hover reasons.
        open_submenu(&mut harness, "File", "Backups & Revert");
        for child in ["Revert to saved…", "Revert mapset to original…", "Undo revert"] {
            let node = harness.get_by_label(child);
            assert!(node.accesskit_node().is_disabled(), "{child} must be disabled on Overview at {size:?}");
            assert_rect_in_viewport(node.rect(), viewport, &format!("{child} at {size:?}"));
        }
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);

        // File -> Import -> Import .osz… works at all three widths (folded & unfolded).
        let before_imports = harness.state().import_osz_dialog_requests;
        click_submenu_item(&mut harness, "File", "Import", "Import .osz…");
        assert_eq!(harness.state().import_osz_dialog_requests, before_imports + 1, "Import .osz… clicked at {size:?}");

        assert!(harness.query_by_label("Focus mode").is_none());
    }
}

#[test]
fn kit_dropdown_and_ctrl_k_open_hoisted_pack_and_rebuild_modals_and_guard_missing_vst3() {
    let scratch = Scratch::new("kittest-w3-kit-and-palette");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    // 1. Without a Drum VST3 loaded, Ctrl+K Pack & Rebuild refuse cleanly with status/toast.
    assert!(harness.state().app.drum_vst().is_none());
    for query in ["Make hitsound pack", "Rebuild drum map"] {
        harness.key_press_modifiers(CTRL, egui::Key::K);
        harness.run_steps(3);
        assert!(harness.state().palette.is_open());
        replace_focused_text(&mut harness, query);
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        harness.run_steps(3);
        assert!(harness.state().drum_ui.pack.is_none(), "pack must not open without VST3");
        assert!(!harness.state().drum_ui.rebuild.is_open(), "rebuild must not open without VST3");
        assert!(
            harness.state().app.status().contains("Load a Drum VST3 instrument first"),
            "expected missing-VST3 status for {query}, got {:?}",
            harness.state().app.status()
        );
        assert!(harness.state().app.error().is_none());
    }

    // 2. Install a Drum VST3 while staying in Hitsounds mode (Drums view NEVER opened).
    //    Even when bypassed (`enabled = false`), `Kit ▾` appears and `Ctrl+K` opens hoisted modals.
    install_silent_drum_vst(&mut harness.state_mut().app, false);
    harness.run_steps(3);
    assert!(!harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "Drums view stays off");
    assert!(harness.query_by_label("Kit ▾").is_some(), "Kit ▾ must appear whenever a Drum VST3 is loaded, even bypassed");

    // Open hoisted PackDialog via Ctrl+K from Hitsounds mode.
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(3);
    replace_focused_text(&mut harness, "Make hitsound pack");
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(4);
    assert!(harness.state().drum_ui.pack.is_some(), "hoisted PackDialog must stay open across frames from Ctrl+K");
    assert!(harness.state().drum_ui.modal(), "PackDialog must report modal() == true");
    assert!(!harness.state().drum_ui.setup, "Drum Map Setup stays closed");

    // Timeline shortcuts must be blocked while hoisted PackDialog is open.
    let hits_before = total_hits(harness.state());
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.key_press(egui::Key::Delete);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before, "PackDialog must block timeline shortcuts");
    assert_eq!(selection_count(harness.state()), 0, "PackDialog must block Ctrl+A");

    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_none(), "Escape closes hoisted PackDialog");

    // Open hoisted RebuildDialog via Ctrl+K from Hitsounds mode.
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(3);
    replace_focused_text(&mut harness, "Rebuild drum map");
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(4);
    assert!(harness.state().drum_ui.rebuild.is_open(), "RebuildDialog must open via Ctrl+K in Hitsounds mode");
    assert!(harness.state().drum_ui.modal(), "RebuildDialog must report modal() == true");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().drum_ui.rebuild.is_open());

    // 3. Kit ▾ dropdown opens Make hitsound pack, Rebuild, and Drum Map Setup directly.
    harness.get_by_label("Kit ▾").click();
    harness.run_steps(2);
    harness.get_by_label("Drum Map Setup…").click();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.setup, "Kit ▾ -> Drum Map Setup… opens Drum Map Setup");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().drum_ui.setup);
    super::settle_jobs(&mut harness, "Drum Map Setup preset refresh");

    harness.get_by_label("Kit ▾").click();
    harness.run_steps(2);
    harness.get_by_label("Rebuild from instrument…").click();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.rebuild.is_open(), "Kit ▾ -> Rebuild from instrument… opens RebuildDialog");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().drum_ui.rebuild.is_open());

    harness.get_by_label("Kit ▾").click();
    harness.run_steps(2);
    harness.get_by_label("Make hitsound pack from kit…").click();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_some(), "Kit ▾ -> Make hitsound pack opens PackDialog");

    // Opening another map clears hoisted PackDialog cleanly.
    open_copied_map(&mut harness, target);
    assert!(harness.state().drum_ui.pack.is_none(), "changing maps must clear hoisted PackDialog");
    assert!(harness.state().app.error().is_none());
}

#[test]
fn first_launch_keyboard_and_studio_toolbar_persist_and_fit_1024px() {
    let scratch = Scratch::new("kittest-w3-focus-studio");
    let data_root = scratch.path("persistent-data");
    std::fs::create_dir_all(&data_root).unwrap();
    let (source, _) = copy_synthetic_multi_diff(&scratch);

    // 1. Fresh install (`Application::headless_first_launch` with no preferences.json) triggers combined first-launch modal.
    let fresh_app = Application::headless_first_launch(data_root.clone());
    assert!(fresh_app.first_launch(), "empty data root must trigger first_launch");
    let mut first_harness = Harness::builder()
        .with_size(egui::vec2(1024.0, 720.0))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        })
        .build_ui_state(
            |ui, native: &mut Native| {
                native.draw_ui(ui);
            },
            Native::new(fresh_app, Arc::new(updater::StagedUpdate::default()), 1.0),
        );
    first_harness.run_steps(3);
    assert!(first_harness.query_by_label("Welcome to dawsu!").is_some(), "combined first-launch modal renders");
    assert!(first_harness.query_by_role_and_label(egui::accesskit::Role::Button, "DAW-like").is_some());
    assert!(first_harness.query_by_role_and_label(egui::accesskit::Role::Button, "osu! Editor").is_some());

    // Picking DAW-like does not dismiss until Continue is clicked.
    first_harness.get_by_role_and_label(egui::accesskit::Role::Button, "DAW-like").click();
    first_harness.run_steps(2);
    assert!(first_harness.state().app.first_launch(), "picking key preset alone must not clear first_launch");
    first_harness.get_by_role_and_label(egui::accesskit::Role::Button, "Continue").click();
    first_harness.run_steps(3);
    assert!(!first_harness.state().app.first_launch(), "Continue atomically clears first_launch");
    assert_eq!(first_harness.state().app.preferences().key_preset, "DAW");
    assert_eq!(first_harness.state().app.preferences().workspace_preset, WorkspacePreset::Studio);
    drop(first_harness);

    // 2. Restart from the same persistent data root: Studio persists and fits 1024x720 cleanly
    //    with both compact_toolbar = false and compact_toolbar = true.
    let reloaded = Application::headless_persistent(data_root.clone());
    assert_eq!(reloaded.preferences().workspace_preset, WorkspacePreset::Studio);
    assert_eq!(reloaded.preferences().key_preset, "DAW");
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1024.0, 720.0))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        })
        .build_ui_state(
            |ui, native: &mut Native| {
                native.draw_ui(ui);
            },
            Native::new(reloaded, Arc::new(updater::StagedUpdate::default()), 1.0),
        );
    open_copied_map(&mut harness, source);
    install_silent_drum_vst(&mut harness.state_mut().app, true);
    harness.run_steps(3);

    let viewport = harness.ctx.content_rect();
    for compact in [false, true] {
        harness.state_mut().app.set_compact_toolbar(compact);
        harness.run_steps(3);

        let compact_rect = harness.get_by_label("Compact toolbar").rect();

        let visible_without_scroll: &[&str] = if compact {
            &["Hitsounds", "Drums", "Keysounds", "Select", "Draw", "Erase", "Insert volume presets", "Audition"]
        } else {
            &["Hitsounds", "Drums", "Keysounds", "Select", "Draw", "Erase", "Insert volume presets"]
        };
        for required in visible_without_scroll {
            let r = harness.get_by_role_and_label(egui::accesskit::Role::Button, required).rect();
            assert_rect_in_viewport(r, viewport, &format!("{required} in Focus (compact={compact})"));
            assert!(r.right() <= compact_rect.left() + 0.5, "{required} ({r:?}) must not collide with Compact toolbar ({compact_rect:?}) (compact={compact})");
        }
        assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Audition").is_some(), "Audition present in Focus");
        if compact {
            let snap_btn = harness
                .query_by_role_and_label(egui::accesskit::Role::Button, "Grid")
                .or_else(|| harness.query_by_role_and_label(egui::accesskit::Role::Button, "Objects"))
                .expect("Snap Grid/Objects button in Focus compact");
            assert!(
                snap_btn.rect().right() <= compact_rect.left() + 0.5,
                "Focus compact at 1024px must fit Snap ({:?}) strictly left of Compact toolbar ({compact_rect:?}) with zero scroll",
                snap_btn.rect()
            );
        }
    }

    // Switching to Drums tab in Studio shows the Drum VST3 instrument slot & Kit ▾.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Drums").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Kit ▾").is_some(), "Focus Drums tab must show Drum VST3 slot & Kit ▾");

    // Switching to Keysounds tab in Studio shows Ghosts & Typing.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Ghosts").is_some());
    assert!(harness.query_by_label("Typing").is_some());
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Hitsounds").click();
    harness.run_steps(3);

    // At 1024 px with the Drum VST3 slot, Studio's extras sit in the toolbar's `…` menu
    // (R-TOOLBAR-COLLAPSE); they are still there, one click away. The new preset's toolbar takes a
    // few frames to find its step.
    harness.run_steps(6);
    if harness.query_by_label("Follow").is_none() {
        harness.get_by_role_and_label(egui::accesskit::Role::Button, crate::ribbon::MORE_TOOLBAR).click();
        harness.run_steps(2);
    }
    assert!(harness.query_by_label("Event Color").is_some());
    assert!(harness.query_by_label("Object lines").is_some());
    assert!(harness.query_by_label("Follow").is_some());
    if harness.query_by_label(crate::ribbon::MORE_TOOLBAR).is_some() {
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
    }

    let persisted = Application::headless_persistent(data_root);
    assert_eq!(persisted.preferences().workspace_preset, WorkspacePreset::Studio);
}

#[test]
fn guided_tour_is_unskippable_on_first_run_closable_from_help_and_spotlights_all_24_steps() {
    let scratch = Scratch::new("kittest-w3-quick-start");
    let hard_path =
        dawsu_application::practice::materialize_practice_mapset_in(&scratch.path("practice"), None, dawsu_application::practice::PRACTICE_SESSION_MAX_AGE)
            .expect("materialize practice mapset");

    let mut harness = build_harness_with_size(&scratch, egui::vec2(1440.0, 810.0));
    open_copied_map_to_overview(&mut harness, hard_path);
    assert!(!harness.state().overview.is_editor(), "starts on Overview");

    // 1. Mandatory first-run tour cannot be skipped or dismissed with Esc, stages panels per step,
    //    spotlights every target across all 24 steps, and restores layout on Finish tour.
    harness.state_mut().quick.open_mandatory();
    harness.run_steps(4);
    assert_eq!(harness.state().quick.step, 1);
    assert!(harness.state().quick.mandatory);
    assert!(harness.state().overview.is_editor(), "Tour must enter the Editor from Overview");
    assert!(harness.query_by_label("Skip tour").is_none(), "Mandatory tour must not show Skip tour");
    assert!(harness.query_by_label("Close tour").is_none(), "Mandatory tour must not show Close tour");

    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert_eq!(harness.state().quick.step, 1, "Esc must not dismiss mandatory first-run tour");

    let guided = crate::tour_catalog::guided_steps(Some("3"));
    assert_eq!(guided.len(), crate::quick_start::GUIDED_STEP_COUNT);
    for (idx, step_def) in guided.iter().enumerate() {
        let n = idx + 1;
        assert_eq!(harness.state().quick.step, n);
        assert!(
            crate::tour_targets::get(&harness.ctx, step_def.target).is_some(),
            "Guided step {n} ({}) must resolve a live spotlight target rect",
            step_def.title
        );
        match step_def.stage.mode {
            crate::tour_catalog::TourMode::Drums => {
                assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "Step {n} must enable Drums view");
            }
            crate::tour_catalog::TourMode::Keysounds => {
                assert!(harness.state().keys_mode, "Step {n} must enter Keysounds mode");
            }
            _ => {}
        }
        let btn_label = if n == guided.len() { "Finish tour" } else { "Next" };
        if n == guided.len() {
            assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Extended tour").is_some(), "Final Guided card offers Extended tour");
        }
        harness.get_by_role_and_label(egui::accesskit::Role::Button, btn_label).click();
        harness.run_steps(4);
    }
    assert_eq!(harness.state().quick.step, 0, "Finish tour closes the mandatory tour");
    assert!(scratch.path("data").join("quick-start-done").is_file(), "Finish tour writes quick-start-done marker");

    // 2. Re-opening from Help › Quick start tour is non-mandatory and allows closing early.
    click_menu_item(&mut harness, "Help", "Quick start tour");
    harness.run_steps(3);
    assert_eq!(harness.state().quick.kind, crate::tour_catalog::TourKind::Guided);
    assert_eq!(harness.state().quick.step, 1);
    assert!(!harness.state().quick.mandatory, "Help menu tour must be non-mandatory");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Close tour").click();
    harness.run_steps(2);
    assert_eq!(harness.state().quick.step, 0, "Close tour must dismiss non-mandatory Help tour");

    // 3. Separate 32-step Extended Deep-Dive Tour from Help is ALWAYS skippable and covers Overview,
    //    Hitsounds, Mixer, Drums, and Keysounds cleanly.
    click_menu_item(&mut harness, "Help", "Extended deep-dive tour");
    harness.run_steps(4);
    assert_eq!(harness.state().quick.kind, crate::tour_catalog::TourKind::Extended);
    assert_eq!(harness.state().quick.step, 1);
    assert!(!harness.state().overview.is_editor(), "Extended step 1 opens Mapset Overview");
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Skip tour").is_some(), "Extended tour must be skippable");
    for target_step in [2, 21, 26, 29] {
        harness.state_mut().quick.jump_for_test(crate::tour_catalog::TourKind::Extended, target_step, false);
        harness.run_steps(4);
        let step_def = &crate::tour_catalog::extended_steps(Some("3"))[target_step - 1];
        assert!(crate::tour_targets::get(&harness.ctx, step_def.target).is_some(), "Extended step {target_step} must resolve spotlight target");
    }
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Skip tour").click();
    harness.run_steps(3);
    assert_eq!(harness.state().quick.step, 0, "Skip tour closes Extended tour cleanly");

    // 3. Also verify target-timestamp helpers on a map with an empty object.
    let map_with_empty = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Empty Check (Tests) [Hard].osu");
    open_copied_map(&mut harness, map_with_empty);
    harness.state_mut().app.command("selectAll");
    harness.state_mut().app.command("delete");
    harness.run_steps(2);
    let first_obj_ms = crate::quick_start::first_object_target_ms(&harness.state().song).expect("object");
    let empty_target = crate::quick_start::difficulty_target_ms(&harness.state().app, harness.state().scene.as_ref(), &harness.state().song);
    assert_eq!(empty_target, Some(first_obj_ms.max(0.0)), "difficulty_target_ms seeks directly to the first empty object");
    assert!(harness.state().app.error().is_none());
}

#[test]
fn first_launch_fits_scaled_viewport_keyboard_enter_picks_card_and_start_screen_guards_kit_modals() {
    let scratch = Scratch::new("kittest-w3-audit-regressions");
    let data_root = scratch.path("first-launch-scaled");
    std::fs::create_dir_all(&data_root).unwrap();

    // 1. Short/scaled viewport (1280x720 at 150% UI scale => 853x480 logical): Continue button
    //    must stay inside viewport rather than overflowing off-screen.
    let fresh_app = Application::headless_first_launch(data_root);
    let mut scaled = Harness::builder()
        .with_size(egui::vec2(853.0, 480.0))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        })
        .build_ui_state(
            |ui, native: &mut Native| {
                native.draw_ui(ui);
            },
            Native::new(fresh_app, Arc::new(updater::StagedUpdate::default()), 1.0),
        );
    scaled.run_steps(3);
    let viewport = scaled.ctx.content_rect();
    let continue_rect = scaled.get_by_role_and_label(egui::accesskit::Role::Button, "Continue").rect();
    assert_rect_in_viewport(continue_rect, viewport, "First-launch Continue button at 853x480");

    // 2. Keyboard activation (Enter on focused choice card) selects that card without prematurely
    //    dismissing the first-launch modal before the user picks section 2.
    for _ in 0..8 {
        if scaled.get_by_role_and_label(egui::accesskit::Role::Button, "DAW-like").is_focused() {
            break;
        }
        scaled.key_press(egui::Key::Tab);
        scaled.run_steps(1);
    }
    assert!(scaled.get_by_role_and_label(egui::accesskit::Role::Button, "DAW-like").is_focused(), "Tab must reach DAW-like card");
    scaled.key_press(egui::Key::Enter);
    scaled.run_steps(2);
    assert!(scaled.state().app.first_launch(), "Enter on focused choice card must not prematurely dismiss first-launch modal");
    // Unfocused Enter (or clicking Continue) commits the modal with DAW-like selected.
    scaled.get_by_role_and_label(egui::accesskit::Role::Button, "Continue").click();
    scaled.run_steps(2);
    assert!(!scaled.state().app.first_launch());
    assert_eq!(scaled.state().app.preferences().key_preset, "DAW");
    drop(scaled);

    // 3. Start screen with a background map + Drum VST3 must refuse Ctrl+K VST3 kit modals.
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    install_silent_drum_vst(&mut harness.state_mut().app, true);
    harness.run_steps(2);
    click_menu_item(&mut harness, "File", "Start screen");
    assert!(harness.state().start.home, "on Start screen");
    harness.state_mut().app.command("makeHitsoundPack");
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_none(), "Start screen must refuse makeHitsoundPack");
    harness.state_mut().app.command("rebuildFromInstrument");
    harness.run_steps(3);
    assert!(!harness.state().drum_ui.rebuild.is_open(), "Start screen must refuse rebuildFromInstrument");
}
