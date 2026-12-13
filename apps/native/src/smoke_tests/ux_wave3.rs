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
fn interactive_quick_start_show_me_exits_overview_and_keysounds_and_seeks_with_practice_fallback() {
    let scratch = Scratch::new("kittest-w3-quick-start");
    let hard_path =
        dawsu_application::practice::materialize_practice_mapset_in(&scratch.path("practice"), None, dawsu_application::practice::PRACTICE_SESSION_MAX_AGE)
            .expect("materialize practice mapset");

    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hard_path);
    assert!(!harness.state().overview.is_editor(), "starts on Overview");

    // Open Quick Start tour via Help menu.
    click_menu_item(&mut harness, "Help", "Quick start tour");
    harness.run_steps(2);
    assert_eq!(harness.state().quick.step, 1);

    // Step 1: Show me exits Overview and opens Side Panel on Media tab.
    harness.get_by_label("Show me").click();
    harness.run_steps(3);
    assert!(harness.state().overview.is_editor(), "Step 1 Show me must exit Overview");
    assert!(harness.state().app.preferences().show_browser, "Step 1 Show me opens Side Panel");
    assert_eq!(harness.state().app.preferences().right_zone_tab, "media");

    // Step 2: Enter Keysounds mode first, advance to Step 2, click Show me -> exits Keysounds,
    // selects Draw tool, seeks to first object (1000 ms), pans into view, and surrenders focus.
    harness.state_mut().keys_mode = true;
    harness.run_steps(2);
    harness.get_by_label("Next").click();
    harness.run_steps(2);
    assert_eq!(harness.state().quick.step, 2);
    harness.state_mut().app.seek(5500.0);
    harness.state_mut().view.start_ms = 4000.0;
    harness.run_steps(2);

    harness.get_by_label("Show me").click();
    harness.run_steps(3);
    assert!(!harness.state().keys_mode, "Step 2 Show me must exit Keysounds");
    assert_eq!(harness.state().app.tool(), dawsu_editor::tools::ToolKind::Draw);
    assert!((harness.state().app.position_ms() - 1000.0).abs() < 1.0, "Step 2 seeks to 1000 ms, got {}", harness.state().app.position_ms());
    assert!(harness.state().view.start_ms <= 1000.0, "Step 2 pans 1000 ms into view (start_ms={})", harness.state().view.start_ms);
    // Focus must be surrendered (no widget holds keyboard focus after Show me click).
    assert!(!harness.ctx.egui_wants_keyboard_input(), "Show me must surrender focus so Space plays");

    // Step 3: Show me opens Volume and Mixer.
    harness.get_by_label("Next").click();
    harness.run_steps(2);
    assert_eq!(harness.state().quick.step, 3);
    harness.state_mut().mixer.open = false;
    harness.get_by_label("Show me").click();
    harness.run_steps(3);
    assert!(harness.state().mixer.open && harness.state().app.preferences().show_controller, "Step 3 opens Volume and Mixer");

    // Step 4: Practice [Hard].osu has 0 empty moments -> Show me opens Difficulty tab and falls
    // back cleanly to the first slider tail (3500 ms) instead of doing nothing.
    harness.get_by_label("Next").click();
    harness.run_steps(2);
    assert_eq!(harness.state().quick.step, 4);
    harness.state_mut().app.seek(0.0);
    harness.get_by_label("Show me").click();
    harness.run_steps(3);
    assert!(harness.state().app.preferences().show_browser);
    assert_eq!(harness.state().app.preferences().right_zone_tab, "difficulty");
    assert!(
        (harness.state().app.position_ms() - 3500.0).abs() < 2.0,
        "Step 4 on practice [Hard].osu should fall back to first slider tail (~3500 ms), got {}",
        harness.state().app.position_ms()
    );

    // Step 5: Show me opens Export dialog above Quick Start and accepts clicks cleanly.
    harness.get_by_label("Next").click();
    harness.run_steps(2);
    assert_eq!(harness.state().quick.step, 5);
    assert!(!harness.state().export.open);
    harness.get_by_label("Show me").click();
    super::step_until(&mut harness, std::time::Duration::from_secs(5), |n| n.export.open && !n.app.is_busy());
    harness.run_steps(3);
    assert!(harness.state().export.open, "Step 5 Show me opens Export dialog");
    let close_btn = harness
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Close")
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("Export footer Close button");
    let close_rect = close_btn.rect();
    assert_eq!(
        harness.ctx.layer_id_at(close_rect.center()),
        Some(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("export-window"))),
        "Export modal must render on Foreground layer above Quick Start"
    );
    close_btn.click();
    harness.run_steps(3);
    assert!(!harness.state().export.open, "Export dialog must sit above Quick Start and accept pointer clicks");

    // Also verify Step 4 on a map WITH an empty object seeks straight to that empty object.
    let map_with_empty = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Empty Check (Tests) [Hard].osu");
    open_copied_map(&mut harness, map_with_empty);
    harness.state_mut().app.command("selectAll");
    harness.state_mut().app.command("delete");
    harness.run_steps(2);
    let first_obj_ms = crate::quick_start::first_object_target_ms(&harness.state().song).expect("object");
    let empty_target = crate::quick_start::difficulty_target_ms(&harness.state().app, harness.state().scene.as_ref(), &harness.state().song);
    assert_eq!(empty_target, Some(first_obj_ms.max(0.0)), "Step 4 seeks directly to the first empty object when one exists");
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
