use super::*;
use crate::smoke_tests::open_without_window;
use serde_json::json;

/// A 1280x720 window in which Enter goes down.
fn enter_input() -> egui::RawInput {
    let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))), events: vec![enter], ..Default::default() }
}

#[test]
fn output_review_modal_wraps_long_paths_without_overflowing_frame() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx);
    let long_path = format!(
        r"\\?\E:\osu\Songs\1234567_Very_Long_Artist_Name_With_Collaborators_-_Extremely_Long_Song_Title_Extended_Mix\{}_[Hitsounds].osu",
        "Long_Beatmap_File_Segment".repeat(4)
    );
    let review = json!({
        "label": "Generate hitsound difficulty",
        "files": [{ "path": long_path, "replace": true, "changed": 42, "added": 12, "removed": 0, "timing": 3 }],
        "mixes": [r"\\?\E:\osu\Songs\1234567\soft-hitclap101_very_long_mix_sample_name.wav"],
        "createdMixes": [r"\\?\E:\osu\Songs\1234567\soft-hitclap101_very_long_mix_sample_name.wav"],
        "reusedMixes": [],
        "volumeSummary": ["Per-object .osu volumes only: 42 object(s) updated, 0 new timing lines needed."],
        "details": ["All gameplay objects are removed in the generated difficulty."],
        "sampleWarnings": []
    });
    let raw = |w: f32, h: f32| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))), ..Default::default() };
    let mut rect_720 = egui::Rect::NOTHING;
    for _ in 0..2 {
        let mut out = ctx.run_ui(raw(1280.0, 720.0), |ui| {
            rect_720 = draw_output_review(ui.ctx(), &review, Some("Song [Insane].osu"), (&[], &BTreeSet::new())).2;
        });
        out.textures_delta.clear();
    }
    assert!(rect_720.width() <= 682.0, "output review overflowed 720p modal width: {:?}", rect_720);
    assert!(rect_720.height() <= 700.0, "output review overflowed 720p height: {:?}", rect_720);

    let mut rect_600 = egui::Rect::NOTHING;
    for _ in 0..2 {
        let mut out = ctx.run_ui(raw(800.0, 600.0), |ui| {
            rect_600 = draw_output_review(ui.ctx(), &review, Some("Song [Insane].osu"), (&[], &BTreeSet::new())).2;
        });
        out.textures_delta.clear();
    }
    assert!(rect_600.width() <= 682.0, "output review overflowed 600p modal width: {:?}", rect_600);
    assert!(rect_600.height() <= 580.0, "output review overflowed 600p height: {:?}", rect_600);
}

/// Tauri's review test cases.
#[test]
fn the_review_sections_read_as_tauri_s() {
    let volume = "Per-object .osu volumes only: 3 object(s) updated, 0 new timing lines needed.";
    let mixes_line = "Sample mixes: 1 new .wav created, 1 existing .wav reused.";
    let review = json!({ "details": ["Copy from Hard", volume, mixes_line], "mixes": ["soft-hitclap2.wav", "normal-hitwhistle3.wav"],
        "createdMixes": ["normal-hitwhistle3.wav"], "reusedMixes": ["soft-hitclap2.wav"], "volumeSummary": [volume, mixes_line] });
    let (sections, volumes, details) = review_mix_sections(&review);
    assert_eq!(
        sections,
        vec![
            ("New .wav files dawsu! creates", vec![("normal-hitwhistle3.wav".to_string(), Some(1))]),
            ("Existing .wav files reused (left as they are)", vec![("soft-hitclap2.wav".to_string(), Some(0))]),
        ]
    );
    assert_eq!(volumes, vec![volume.to_string(), mixes_line.to_string()]);
    assert_eq!(details, vec!["Copy from Hard".to_string()]);
    assert_eq!(review_mix_sections(&json!({ "details": [], "mixes": [], "createdMixes": [], "reusedMixes": [] })), (vec![], vec![], vec![]));
    let warning = "hot-cymbal.wav reaches +0.5 dBTP (above -0.3 dBTP) — inter-sample clipping risk in lossy decode or playback.";
    assert_eq!(review_sample_warnings(&json!({ "sampleWarnings": [warning] })), vec![warning.to_string()]);
    assert!(review_sample_warnings(&json!({})).is_empty());
    // A warning about a new mix shows once.
    {
        let warning = "hot-cymbal.wav reaches +0.5 dBTP";
        let review = json!({ "details": ["Copy from Hard", warning], "sampleWarnings": [warning] });
        assert_eq!(review_mix_sections(&review).2, ["Copy from Hard"], "the warning has its own line already");
    }
}

#[test]
fn generate_dialog_enter_is_consumed_and_does_not_auto_confirm_output_review() {
    let scratch = dawsu_test_support::Scratch::new("native-prompts-enter-consume");
    let map = scratch.path("Artist - Song (Me) [Hard].osu");
    std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
    let mut app = Application::with_data_root(scratch.path("data"));
    open_without_window(&mut app, map);
    let ctx = egui::Context::default();
    let mut dlg = GenerateDialog::default();
    dlg.open(&app);
    assert!(dlg.open);

    let mut enter_remaining = true;
    let mut out = ctx.run_ui(enter_input(), |ui| {
        dlg.show(ui.ctx(), &mut app);
        enter_remaining = ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
        // Simulate a synchronous modal queued right after Generate/Bookmark submit.
        app.set_error(Some("Check me".into()));
        show(ui.ctx(), &mut app, &mut PromptCache::default());
    });
    out.textures_delta.clear();
    assert!(!dlg.open, "GenerateDialog should submit on Enter");
    assert!(!enter_remaining, "Key::Enter must be consumed so same-frame prompts::show cannot auto-confirm");
    assert_eq!(app.error(), Some("Check me"), "same-frame prompts::show must not auto-confirm from GenerateDialog's Enter");
    // Without an open map the dialog closes.
    {
        let scratch = dawsu_test_support::Scratch::new("generate-dialog-stale");
        let mut app = Application::with_data_root(scratch.path("data"));
        let ctx = egui::Context::default();
        let mut dialog = GenerateDialog { open: true, source: PathBuf::from("a [Insane].osu") };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| dialog.show(ui.ctx(), &mut app));
        out.textures_delta.clear();
        assert!(!dialog.open);
    }
}

/// Map › Generate hitsound difficulty on a ranked-style difficulty (R-HSDIFF-NO-MIXES).
mod generate_menu_copies_the_source {
    use super::super::GenerateDialog;
    use super::enter_input;
    use crate::smoke_tests::{open_without_window, settle_without_window};
    use dawsu_application::Application;
    use dawsu_test_support::{RANKED_SOURCE, ranked_copy};
    use eframe::egui;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn names(folder: &Path) -> BTreeSet<String> {
        std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }

    fn press_enter(dialog: &mut GenerateDialog, app: &mut Application) {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(enter_input(), |ui| dialog.show(ui.ctx(), app));
        out.textures_delta.clear();
    }

    #[test]
    fn generate_writes_only_the_hitsounds_diff_and_never_from_unsaved_edits() {
        let scratch = dawsu_test_support::Scratch::new("native-generate-no-mixes");
        let folder = ranked_copy(&scratch);
        let source = folder.join(RANKED_SOURCE);
        let source_bytes = std::fs::read(&source).unwrap();
        let before = names(&folder);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open_without_window(&mut app, source.clone());

        let mut dialog = GenerateDialog::default();
        dialog.open(&app);
        press_enter(&mut dialog, &mut app);
        settle_without_window(&mut app);

        assert!(!dialog.open, "Generate closes the dialog");
        assert_eq!(app.error(), None);
        assert!(app.output_review().is_none(), "no review step");
        let added: Vec<String> = names(&folder).difference(&before).cloned().collect();
        assert_eq!(added, vec!["Artist - Song (Mapper) [Hitsounds].osu".to_string()], "only the new .osu, no mixes or samples");
        assert_eq!(std::fs::read(&source).unwrap(), source_bytes, "the source stays byte-identical");
        let opened = app.document().map(|d| d.path.file_name().unwrap().to_string_lossy().into_owned());
        assert_eq!(opened.as_deref(), Some("Artist - Song (Mapper) [Hitsounds].osu"), "the new difficulty opens");
        // Unsaved edits ask to save first.
        {
            let scratch = dawsu_test_support::Scratch::new("native-generate-unsaved");
            let folder = ranked_copy(&scratch);
            let mut app = Application::headless_with_projects(scratch.path("data"));
            open_without_window(&mut app, folder.join(RANKED_SOURCE));
            assert!(app.toggle_step_hit(0, 1250.0), "the edit lands");

            let mut dialog = GenerateDialog::default();
            dialog.open(&app);
            press_enter(&mut dialog, &mut app);
            settle_without_window(&mut app);

            assert!(dialog.open, "the dialog stays open to Generate after the save");
            assert!(!names(&folder).iter().any(|n| n.contains("[Hitsounds]")), "nothing is generated from unsaved edits");
        }
    }
}

/// Copy hitsounds in the real window: the review lists the default sound copy, leaves it out
/// by default, and "Write the copy: <file>" then Write files puts it in the mapset
/// (R-DEFAULT-COPY-COPY-GENERATE).
mod default_copy_journey {
    use crate::export::default_copies::WRITE;
    use crate::export::smoke::map_with_a_default_copy;
    use crate::smoke_tests::step_until;
    use dawsu_hitsounding::copy::CopyOptions;
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;
    use std::time::Duration;

    #[test]
    fn write_the_copy_in_the_copy_review_writes_the_file() {
        let scratch = Scratch::new("kittest-copy-review-default-copy");
        let (mut harness, mapset, target) = map_with_a_default_copy(&scratch);

        let target = target.canonicalize().unwrap();
        harness.state_mut().app.copy_hitsounds(vec![target], CopyOptions { leniency: 5.0, ..CopyOptions::default() });
        step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_some());
        harness.run_steps(3);
        // Build 3 finding 90: the review names the copy's source and target, not only the open map.
        assert!(harness.query_by_label("Copy from Hitsounds to Hard").is_some(), "the review header names the target difficulty");
        let name = harness.state().app.output_default_copies().0[0].file_name.clone();
        assert!(harness.state().app.output_default_copies().1.is_empty(), "Leave it out by default");

        let button = format!("{WRITE}: {name}");
        harness.get_by_label(&button).scroll_to_me();
        harness.run_steps(10);
        harness.get_by_label(&button).click();
        harness.run_steps(2);
        assert!(harness.state().app.output_default_copies().1.contains(&name), "the click chose Write the copy");

        harness.get_by_label("Write files").click();
        step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_none());
        assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
        assert!(mapset.join(&name).is_file(), "the chosen copy is written into the mapset");
    }
}
