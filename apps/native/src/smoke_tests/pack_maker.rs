//! "Make hitsound pack from kit": clicks above Drum Map Setup, group edits in the Sample Editor, Escape.

use super::{drum_map_setup::harness_with_a_drum_vst_kit, settle_jobs};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};

/// "Make hitsound pack from kit" must render above Drum Map Setup's modal backdrop so real pointer
/// clicks reach its controls and Cancel/Escape close only the pack dialog.
#[test]
fn vst3_pack_dialog_opens_above_drum_map_setup_and_accepts_clicks() {
    let scratch = Scratch::new("kittest-vst3-pack-modal-zorder");
    let mut harness = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Pack ZOrder (Tests) [Test].osu");
    settle_jobs(&mut harness, "before opening pack dialog");

    harness.get_by_label("Save samples as preset…").click_accesskit();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_some(), "pack dialog opens");

    // Real pointer click on Cancel must hit the pack dialog, not Drum Map Setup's backdrop behind it.
    harness.query_all_by_label("Cancel").last().expect("Cancel button in pack dialog").click();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_none(), "clicking Cancel closes the pack dialog");
    assert!(harness.state().drum_ui.setup, "Drum Map Setup stays open after cancelling pack dialog");

    // Re-open, change Kick's sound via real pointer click, and close with Escape.
    harness.get_by_label("Save samples as preset…").click_accesskit();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_some());
    harness
        .query_all_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("drum-hitnormal"))
        .last()
        .expect("Kick sound ComboBox in pack dialog")
        .click();
    harness.run_steps(2);
    harness.query_all_by_label("soft-hitclap").last().expect("soft-hitclap option").click();
    harness.run_steps(2);
    assert_eq!(
        harness.state().drum_ui.pack.as_ref().unwrap().rows[0].target,
        Some(dawsu_foundation::SampleIdentity::Standard {
            set: dawsu_foundation::SampleSet::Soft,
            sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap),
            index: dawsu_foundation::CustomIndex::new(1),
        }),
        "pointer click changes the pack row's target sound"
    );

    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_none(), "Escape closes only the pack dialog");
    assert!(harness.state().drum_ui.setup, "Drum Map Setup stays open on Escape");
}

/// The pack maker with the Sample Editor inside: a group edit reaches every sound, Cancel hands
/// the Sample Editor back, and the map is never touched.
#[test]
fn vst3_pack_dialog_group_edits_in_the_sample_editor() {
    use dawsu_application::bounce_plan::vst3_pack::PackNormalizeMode;
    let scratch = Scratch::new("kittest-vst3-pack-sample-editor");
    let mut harness = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Pack Editor (Tests) [Test].osu");
    settle_jobs(&mut harness, "before opening pack dialog");
    let version = harness.state().app.document().unwrap().composer.history.version();
    let lanes = harness.state().app.document().unwrap().composer.lanes.len();
    let mine = dawsu_application::sample_editor::SampleEditRecipe { fade_in_ms: 5.0, ..Default::default() };
    let app = &mut harness.state_mut().app;
    assert!((0..lanes).any(|lane| app.open_sample_editor_for_lane(lane).is_ok()), "a lane with a sample");
    app.sample_editor_set_recipe(mine.clone(), true);
    let lane = app.sample_editor_target_lane().cloned();

    harness.get_by_label("Save samples as preset…").click_accesskit();
    harness.run_steps(3);
    let pack = harness.state_mut().drum_ui.pack.as_mut().expect("pack dialog opens");
    let files = pack.live_plan();
    assert!(files.len() >= 2, "at least two output files in kit plan");
    for file in &files {
        let tone = (0..22_050).flat_map(|i| [0.5 * (i as f32 * 0.02).sin() * (1.0 - i as f32 / 22_050.0); 2]).collect::<Vec<f32>>();
        pack.seed_preview_cache(&file.file_name, file.render_signature(), file.layers.iter().map(|_| tone.clone()).collect());
    }
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run_steps(4);
    assert!(harness.state().app.sample_editor_is_kit_sound());
    harness.query_all_by_role_and_label(egui::accesskit::Role::Tab, "Fades & Trim").last().expect("Fades & Trim tab").click();
    harness.run_steps(3);
    harness.query_all_by_label("Reverse").last().expect("Reverse checkbox").click();
    harness.run_steps(3);
    let plan = harness.state().drum_ui.pack.as_ref().unwrap().live_plan();
    assert!(plan.iter().all(|f| f.recipe.reverse), "every selected file is reversed");

    harness
        .query_all_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("Per-sample + Gain"))
        .last()
        .expect("Normalize ComboBox")
        .click();
    harness.run_steps(2);
    harness.query_all_by_label("Off").last().expect("Off normalize option").click();
    harness.run_steps(2);
    assert_eq!(harness.state().drum_ui.pack.as_ref().unwrap().export_settings.normalize_mode, PackNormalizeMode::Off);
    assert!(harness.query_by_label("Ceiling").is_none(), "Ceiling hides when Normalize is Off");

    harness.query_all_by_label("Cancel").last().expect("Cancel button").click();
    harness.run_steps(3);
    let app = &harness.state().app;
    assert!(harness.state().drum_ui.pack.is_none() && !app.sample_editor_is_kit_sound());
    assert_eq!(app.sample_editor_target_lane().cloned(), lane, "the lane's Sample Editor is back");
    assert_eq!(app.sample_editor_snapshot().expect("open again").recipe, mine, "with its unsaved edits");
    assert_eq!(app.document().unwrap().composer.history.version(), version, "the map is untouched");
}

/// Escape while typing leaves the field; the edits stay. A second Escape closes the window.
#[test]
fn escape_while_typing_keeps_the_pack_maker_open() {
    let scratch = Scratch::new("kittest-vst3-pack-escape");
    let mut harness = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Pack Escape (Tests) [Test].osu");
    settle_jobs(&mut harness, "before opening pack dialog");
    harness.get_by_label("Save samples as preset…").click_accesskit();
    harness.run_steps(3);
    harness.query_all_by_role(egui::accesskit::Role::TextInput).find(|n| n.accesskit_node().value().as_deref() == Some("GGD P5")).expect("Preset name").click();
    harness.run_steps(2);
    assert!(harness.ctx.egui_wants_keyboard_input());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_some(), "Escape only leaves the text field");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_none());
}

/// Renders the pack maker to `target/mockups/pack-maker*.png` when `DAWSU_MOCKUP=pack-maker`.
#[test]
fn pack_maker_picture() {
    if !crate::mockups::wanted(crate::mockups::selector().as_deref(), "pack-maker") {
        return;
    }
    let scratch = Scratch::new("kittest-pack-maker-picture");
    for (size, name) in [(egui::vec2(1600.0, 940.0), "pack-maker"), (egui::vec2(1024.0, 700.0), "pack-maker-small")] {
        let mut harness = harness_with_a_drum_vst_kit(&scratch, &format!("dawsu! - {name} (Tests) [Test].osu"));
        harness.set_size(size);
        harness.get_by_label("Save samples as preset…").click_accesskit();
        harness.run_steps(3);
        let pack = harness.state_mut().drum_ui.pack.as_mut().expect("pack dialog opens");
        for file in pack.live_plan() {
            let tone = (0..44_100).flat_map(|i| [0.6 * (i as f32 * 0.05).sin() * (-(i as f32) / 9_000.0).exp(); 2]).collect::<Vec<f32>>();
            pack.seed_preview_cache(&file.file_name, file.render_signature(), file.layers.iter().map(|_| tone.clone()).collect());
        }
        pack.selected = (0..4).collect();
        pack.edits
            .insert(pack.live_plan()[0].file_name.clone(), dawsu_application::sample_editor::SampleEditRecipe { comp_enabled: true, ..Default::default() });
        harness.get_by_label("Show extra lanes of Snare").click();
        harness.run_steps(2);
        harness.query_all_by_label("Ghost note").last().expect("Ghost note").click();
        harness.run_steps(2);
        harness
            .query_all_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("soft-hitclap2"))
            .last()
            .expect("the ghost note's file")
            .click();
        for _ in 0..20 {
            harness.run_steps(2);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let dir = crate::mockups::gallery_dir();
        std::fs::create_dir_all(&dir).unwrap();
        harness.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    }
}
