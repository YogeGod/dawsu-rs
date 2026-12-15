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
        "saveKeysoundProject",
        "reloadInOsu",
        "export",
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
    assert_eq!(file_ids.len(), 19, "File menu must account for all 19 items verbatim");

    let view_rows = crate::menus_data::MENUS.iter().find(|(t, _)| *t == "View").expect("View menu").1;
    let view_ids: Vec<&str> = crate::menus_data::iter_items(view_rows).into_iter().map(|i| i.id).collect();
    for expected in ["usedOnly", "collapseLayers", "filterLanes", "tallerLanes", "shorterLanes", "workspaceFocus", "workspaceStudio", "editLayout"] {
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

        // View -> Workspace -> Focus mode / Studio mode switches preset cleanly and closes all menus.
        click_submenu_item(&mut harness, "View", "Workspace", "Focus mode");
        assert_eq!(harness.state().app.preferences().workspace_preset, WorkspacePreset::Focus, "Focus mode via View > Workspace at {size:?}");
        assert!(!egui::Popup::is_any_open(&harness.ctx), "nested submenu pick must close ancestor menus at {size:?}");
        click_submenu_item(&mut harness, "View", "Workspace", "Studio mode");
        assert_eq!(harness.state().app.preferences().workspace_preset, WorkspacePreset::Studio, "Studio mode via View > Workspace at {size:?}");
        assert!(!egui::Popup::is_any_open(&harness.ctx), "nested submenu pick must close ancestor menus at {size:?}");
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
fn first_launch_modal_and_focus_studio_preset_persist_and_fit_1024px() {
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
    assert!(first_harness.query_by_role_and_label(egui::accesskit::Role::Button, "Focus mode").is_some());
    assert!(first_harness.query_by_role_and_label(egui::accesskit::Role::Button, "Studio mode").is_some());

    // Picking DAW-like and Focus mode does not dismiss until Continue is clicked.
    first_harness.get_by_role_and_label(egui::accesskit::Role::Button, "DAW-like").click();
    first_harness.run_steps(2);
    assert!(first_harness.state().app.first_launch(), "picking key preset alone must not clear first_launch");
    first_harness.get_by_role_and_label(egui::accesskit::Role::Button, "Focus mode").click();
    first_harness.run_steps(2);
    assert!(first_harness.state().app.first_launch(), "picking workspace mode alone must not clear first_launch");

    first_harness.get_by_role_and_label(egui::accesskit::Role::Button, "Continue").click();
    first_harness.run_steps(3);
    assert!(!first_harness.state().app.first_launch(), "Continue atomically clears first_launch");
    assert_eq!(first_harness.state().app.preferences().key_preset, "DAW");
    assert_eq!(first_harness.state().app.preferences().workspace_preset, WorkspacePreset::Focus);
    drop(first_harness);

    // 2. Restart from the same persistent data root: Focus mode persists and fits 1024x720 cleanly
    //    with both compact_toolbar = false and compact_toolbar = true.
    let reloaded = Application::headless_persistent(data_root.clone());
    assert_eq!(reloaded.preferences().workspace_preset, WorkspacePreset::Focus);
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

        // Hitsounds tab in Focus mode hides Event Color, Object lines, Playhead controls, and Drum VST3 slot.
        for hidden in ["Event Color", "Object lines", "Follow", "Center", "Return on stop", "Kit ▾"] {
            assert!(harness.query_by_label(hidden).is_none(), "Focus Hitsounds (compact={compact}) must hide {hidden}");
        }
        // Essential controls + the Focus | Studio toggle stay visible inside 1024x720 with zero overlap.
        // The toggle is in the top bar (owner, 2026-12-12); the toolbar row ends at Compact toolbar.
        let focus_rect = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Focus").rect();
        let studio_rect = focus_rect.union(harness.get_by_role_and_label(egui::accesskit::Role::Button, "Studio").rect());
        assert_rect_in_viewport(studio_rect, viewport, &format!("Focus | Studio (compact={compact})"));
        let compact_rect = harness.get_by_label("Compact toolbar").rect();
        assert!(studio_rect.bottom() <= compact_rect.top() + 0.5, "Focus | Studio sits in the top bar, above the toolbar row");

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

    // Switching to Drums tab in Focus mode shows the Drum VST3 instrument slot & Kit ▾.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Drums").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Kit ▾").is_some(), "Focus Drums tab must show Drum VST3 slot & Kit ▾");

    // Switching to Keysounds tab in Focus mode shows Ghosts & Typing.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Ghosts").is_some());
    assert!(harness.query_by_label("Typing").is_some());
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Hitsounds").click();
    harness.run_steps(3);

    // Clicking Studio switches immediately back to Studio mode; the toggle stays to go back.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Studio").click();
    harness.run_steps(3);
    assert_eq!(harness.state().app.preferences().workspace_preset, WorkspacePreset::Studio);
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Focus").is_some());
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

    // Switching via Preferences › Editor view works too and persists to disk.
    click_menu_item(&mut harness, "File", "Preferences…");
    harness.run_steps(2);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Editor view").click();
    harness.run_steps(2);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Focus mode").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.preferences().workspace_preset, WorkspacePreset::Focus);
    let persisted = Application::headless_persistent(data_root);
    assert_eq!(persisted.preferences().workspace_preset, WorkspacePreset::Focus);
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
fn render_guided_tour_shots() {
    let (Ok(repo_root), Ok(map_dir)) = (std::env::var("DAWSU_TOUR_REPO"), std::env::var("DAWSU_TOUR_MAP")) else {
        return;
    };
    let _guard = super::warp_snapshot_guard();
    let repo = std::path::PathBuf::from(repo_root);
    let scratch = Scratch::new("guided-tour-shots");
    let copy = scratch.path("mapset");
    std::fs::create_dir_all(&copy).expect("scratch mapset");
    let mut osu = None;
    for entry in std::fs::read_dir(&map_dir).expect("read mapset").flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let dst = copy.join(entry.file_name());
        std::fs::copy(entry.path(), &dst).expect("copy mapset file");
        if dst.extension().is_some_and(|e| e == "osu") && osu.is_none() {
            osu = Some(dst);
        }
    }
    let osu_path = osu.expect("an .osu in the mapset");
    let packs_opt = std::env::var("DAWSU_TOUR_PACKS").ok().map(std::path::PathBuf::from).filter(|p| p.is_dir());
    let at_ms = std::env::var("DAWSU_TOUR_AT_MS").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(120_000.0);

    let readme_dir = repo.join("docs/screenshots/readme");
    std::fs::create_dir_all(&readme_dir).expect("readme shots dir");
    {
        let mut h_start = build_harness_with_size(&scratch, egui::vec2(1600.0, 900.0));
        h_start.run_steps(6);
        h_start.render().expect("render start screen").save(readme_dir.join("start-screen.png")).expect("save start-screen.png");
    }

    let mut harness = build_harness_with_size(&scratch, egui::vec2(1440.0, 810.0));
    if let Some(p) = packs_opt.clone() {
        harness.state_mut().app.update_preferences(|pr| pr.hitsound_library = Some(p));
    }
    open_copied_map(&mut harness, osu_path.clone());
    super::step_until(&mut harness, std::time::Duration::from_secs(60), |n| !n.app.active_waveform().is_empty());
    harness.state_mut().view.start_ms = at_ms;
    harness.run_steps(6);

    // Guided Tour (24 steps) -> docs/tour/ + docs/wiki/Guided-Tour.md
    let guided_dir = repo.join("docs/tour");
    std::fs::create_dir_all(&guided_dir).expect("docs/tour");
    let guided = crate::tour_catalog::guided_steps(Some("3"));
    let mut gdoc = String::from("# Guided Tour — Every Button & Mode in dawsu!\n\n");
    gdoc.push_str("This 24-step walkthrough matches the exact in-app **Guided Tour** shown on your first map (covering Hitsounds, Drums, and Keysounds; re-openable anytime via **Help → Quick start tour**).\n\n");
    gdoc.push_str("Want the full deep dive across every screen, tab, and workflow? See the **[32-Step Extended Deep-Dive Tour](Extended-Tour.md)**.\n\n");
    gdoc.push_str(
        "[← Back to README](../../README.md) · [Extended Tour (32 Steps)](Extended-Tour.md) · [First Project](First-Project.md) · [FAQ](FAQ.md)\n\n---\n\n",
    );
    for (idx, step_def) in guided.iter().enumerate() {
        let n = idx + 1;
        harness.state_mut().quick.jump_for_test(crate::tour_catalog::TourKind::Guided, n, true);
        harness.state_mut().view.start_ms = at_ms;
        harness.run_steps(6);
        let filename = format!("step-{n:02}-{}.png", step_def.slug);
        harness.render().expect("render guided step").save(guided_dir.join(&filename)).expect("save guided png");
        gdoc.push_str(&format!("## {n}. {}\n\n", step_def.title));
        gdoc.push_str(&format!("![Step {n}: {}](../tour/{filename})\n\n", step_def.title));
        gdoc.push_str(&format!("{}\n\n", step_def.body));
    }
    std::fs::write(repo.join("docs/wiki/Guided-Tour.md"), gdoc).expect("write Guided-Tour.md");

    // Extended Deep-Dive Tour (32 steps) -> docs/tour-extended/ + docs/wiki/Extended-Tour.md
    let ext_dir = repo.join("docs/tour-extended");
    std::fs::create_dir_all(&ext_dir).expect("docs/tour-extended");
    let extended = crate::tour_catalog::extended_steps(Some("3"));
    let mut edoc = String::from("# Extended Deep-Dive Tour — Every Screen & Feature in dawsu!\n\n");
    edoc.push_str("This 32-step tutorial mirrors the skippable **Extended deep-dive tour** (**Help → Extended deep-dive tour**), organized into 8 chapters covering Mapset Overview, Hitsounds, Shared Base, Inspector, Sample Editor, Volume & Mixer, Sample Browser, Drums, and Keysounds.\n\n");
    edoc.push_str(
        "[← Back to README](../../README.md) · [Guided Tour (24 Steps)](Guided-Tour.md) · [First Project](First-Project.md) · [FAQ](FAQ.md)\n\n---\n\n",
    );
    let mut last_chapter = "";
    for (idx, step_def) in extended.iter().enumerate() {
        let n = idx + 1;
        if step_def.chapter != last_chapter {
            last_chapter = step_def.chapter;
            edoc.push_str(&format!("## Chapter {}\n\n", step_def.chapter));
        }
        harness.state_mut().quick.jump_for_test(crate::tour_catalog::TourKind::Extended, n, false);
        harness.state_mut().view.start_ms = at_ms;
        harness.run_steps(6);
        let filename = format!("step-{n:02}-{}.png", step_def.slug);
        harness.render().expect("render extended step").save(ext_dir.join(&filename)).expect("save extended png");
        edoc.push_str(&format!("### {n}. {}\n\n", step_def.title));
        edoc.push_str(&format!("![Step {n}: {}](../tour-extended/{filename})\n\n", step_def.title));
        edoc.push_str(&format!("{}\n\n", step_def.body));
    }
    std::fs::write(repo.join("docs/wiki/Extended-Tour.md"), edoc).expect("write Extended-Tour.md");

    // High-resolution 1600x900 README.md screenshots on Periphery - Reptile.
    let mut h = build_harness_with_size(&scratch, egui::vec2(1600.0, 900.0));
    if let Some(p) = packs_opt {
        h.state_mut().app.update_preferences(|pr| pr.hitsound_library = Some(p));
    }
    open_copied_map(&mut h, osu_path);
    super::step_until(&mut h, std::time::Duration::from_secs(60), |n| !n.app.active_waveform().is_empty());
    h.state_mut().view.start_ms = at_ms;
    h.state_mut().app.set_workspace_preset(WorkspacePreset::Studio);

    {
        let n = h.state_mut();
        n.overview.screen = crate::overview_screen::Screen::Editor;
        n.keys_mode = false;
        crate::drums::set_view(&mut n.app, &mut n.drums, true);
        n.app.update_preferences(|p| {
            p.show_inspector = true;
            p.show_controller = true;
            p.show_browser = false;
        });
        n.mixer.open = true;
    }
    h.run_steps(8);
    h.render().expect("render drums-mixer").save(readme_dir.join("drums-mixer.png")).expect("save drums-mixer.png");

    h.state_mut().drum_ui.setup = true;
    h.run_steps(6);
    h.render().expect("render drum-map-setup").save(readme_dir.join("drum-map-setup.png")).expect("save drum-map-setup.png");

    h.get_by_label("Drum sound defaults…").click_accesskit();
    h.run_steps(6);
    h.render().expect("render drum-sound-defaults").save(readme_dir.join("drum-sound-defaults.png")).expect("save drum-sound-defaults.png");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    h.state_mut().drum_ui.setup = false;
    h.run_steps(3);

    {
        let n = h.state_mut();
        crate::drums::set_view(&mut n.app, &mut n.drums, false);
        n.mixer.open = false;
        n.keys_mode = true;
        n.roll.refresh(&mut n.app);
        n.app.update_preferences(|p| {
            p.show_inspector = true;
            p.show_controller = false;
            p.show_browser = false;
        });
    }
    h.run_steps(8);
    h.render().expect("render keysounds-roll").save(readme_dir.join("keysounds-roll.png")).expect("save keysounds-roll.png");

    {
        let n = h.state_mut();
        n.keys_mode = false;
        n.app.update_preferences(|p| {
            p.show_inspector = true;
            p.show_controller = true;
            p.show_browser = false;
        });
        n.shared_base.show_window();
    }
    h.run_steps(6);
    h.render().expect("render shared-base").save(readme_dir.join("shared-base.png")).expect("save shared-base.png");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);

    h.state_mut().export.open = true;
    super::step_until(&mut h, std::time::Duration::from_secs(5), |n| n.export.open && !n.app.is_busy());
    h.run_steps(6);
    h.render().expect("render export-review").save(readme_dir.join("export-review.png")).expect("save export-review.png");
    h.state_mut().export.open = false;
    h.run_steps(3);

    h.state_mut().overview.screen = crate::overview_screen::Screen::Overview;
    h.run_steps(8);
    h.render().expect("render overview").save(readme_dir.join("overview.png")).expect("save overview.png");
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
