//! Export says where it writes before the click and what is still unsaved after it, and Next problem
//! says what is wrong, where, and what to do.

use super::export_review_list::position;
use super::{assert_rect_in_viewport, build_harness, build_harness_with_size, click_menu_item, copy_synthetic_multi_diff, open_copied_map, settle_jobs};
use crate::Native;
use crate::export::smoke::{ONE, export, open_export, ready};
use dawsu_foundation::safe_write::backups;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::path::{Path, PathBuf};

const UNSAVED: &str = "[Hitsounds] still has unsaved edits.";
const SAVE: &str = "Save [Hitsounds]";

#[test]
fn export_explains_how_layered_sounds_count_toward_the_total() {
    let scratch = Scratch::new("export-sounds-and-moments");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, egui::vec2(1280., 720.));
    open_copied_map(&mut h, source);
    let sounds: usize = h.state().scene.as_ref().unwrap().moments.hits_by_time().map(|(_, _, hits)| hits.count()).sum();
    assert!(sounds > 4);
    open_export(&mut h);
    let note = h.get_by_label(&format!("{sounds} sounds · one hit per moment")).rect();
    assert_rect_in_viewport(note, h.ctx.content_rect(), "why there are fewer hits than sounds");
    assert_rect_in_viewport(h.get_by_label(ONE).rect(), h.ctx.content_rect(), "the export button");
}

/// Makes the open difficulty quieter, which is an edit that Export writes and only Save keeps.
fn edit(h: &mut Harness<'_, Native>, volume: i32) {
    let app = &mut h.state_mut().app;
    app.command("selectAll");
    app.selection_volume(volume, false);
    assert!(app.has_dirty_beatmap(), "the difficulty has an unsaved edit");
    h.run_steps(2);
}

fn exported(scratch: &Scratch, size: egui::Vec2) -> (Harness<'static, Native>, PathBuf, PathBuf) {
    let (source, target) = copy_synthetic_multi_diff(scratch);
    let mut h = build_harness_with_size(scratch, size);
    open_copied_map(&mut h, source.clone());
    edit(&mut h, 40);
    open_export(&mut h);
    export(&mut h, ONE);
    settle_jobs(&mut h, "the export and its clean-up");
    h.run_steps(3);
    (h, source, target)
}

fn count(h: &Harness<'_, Native>, file: &Path) -> usize {
    backups(file, &h.state().app.backups_folder()).len()
}

#[test]
fn the_destination_stays_beside_the_button_with_seven_rows() {
    for size in [egui::vec2(1280.0, 720.0), egui::vec2(1600.0, 900.0)] {
        let scratch = Scratch::new("export-clarity-destination");
        let (source, target) = copy_synthetic_multi_diff(&scratch);
        let text = fs::read_to_string(&target).unwrap();
        for name in ["Easy", "Normal", "Light Hard", "Insane", "Extra", "Expert"] {
            let path = target.with_file_name(format!("dawsu! - Journey (Tests) [{name}].osu"));
            fs::write(path, text.replace("Version:Hard", &format!("Version:{name}"))).unwrap();
        }
        let mut h = build_harness_with_size(&scratch, size);
        open_copied_map(&mut h, source);
        edit(&mut h, 40);
        settle_jobs(&mut h, "the open");
        click_menu_item(&mut h, "File", "Export…");
        ready(&mut h, "Export to 7 difficulties");
        let modes = [
            (".osu files", "Export to 7 difficulties", "Changed files are backed up first."),
            (".osz file", "Export .osz…", "The .osz gets its last saved version, so save first."),
            ("Hitsound-only folder", "Export to 7 difficulties", "Your mapset stays as it is."),
        ];
        for (tab, action, says) in modes {
            h.get_by_label(tab).click();
            ready(&mut h, action);
            let place = |h: &Harness<'_, Native>| h.get_by_label_contains(says).rect();
            let (line, button) = (place(&h), h.get_by_label(action).rect());
            assert_rect_in_viewport(line, h.ctx.content_rect(), says);
            assert!(line.bottom() <= button.top() && button.top() - line.bottom() < 120.0, "{tab} at {size}: {line:?} beside {button:?}");
            assert_rect_in_viewport(h.get_by_label(tab).rect(), h.ctx.content_rect(), tab);
            // The list scrolls under it.
            let row = h.get_by_label("Details of Easy").rect().center();
            super::scroll_at(&mut h, row, -200.0);
            h.run_steps(20);
            assert_eq!(place(&h), line, "{tab} at {size} does not scroll away");
            super::scroll_at(&mut h, row, 400.0);
            h.run_steps(20);
        }
        assert!(h.query_by_label("Choose folder…").is_some_and(|b| h.ctx.content_rect().contains_rect(b.rect())));
    }
}

#[test]
fn after_an_export_the_message_names_the_unsaved_difficulty_and_saves_it() {
    for size in [egui::vec2(1280.0, 720.0), egui::vec2(1600.0, 900.0)] {
        let scratch = Scratch::new("export-clarity-save");
        let (mut h, source, target) = exported(&scratch, size);
        let written = fs::read(&target).unwrap();
        assert!(h.state().app.has_dirty_beatmap(), "Export never saves the difficulty itself");
        assert_eq!((count(&h, &source), count(&h, &target)), (0, 1));
        assert!(h.query_by_label(UNSAVED).is_some(), "the message says what is not saved");
        assert!(h.query_by_label_contains("Save also exports").is_none());
        let before = fs::read(&source).unwrap();

        // Twice in a row is one Save.
        h.get_by_label(SAVE).click();
        h.run_steps(1);
        if let Some(button) = h.query_by_label(SAVE) {
            button.click();
        }
        settle_jobs(&mut h, "Save");
        h.run_steps(3);
        assert_eq!(h.state().app.error(), None);
        assert!(!h.state().app.is_dirty() && fs::read(&source).unwrap() != before);
        assert_eq!((count(&h, &source), count(&h, &target)), (1, 1));
        assert_eq!(fs::read(&target).unwrap(), written);
        assert!(h.query_by_label(UNSAVED).is_none() && h.query_by_label(SAVE).is_none(), "nothing is left to save");
    }
}

/// The message can be right under the pointer that clicked Export. The keys still go to the timeline.
#[test]
fn shortcuts_work_with_the_pointer_over_the_message() {
    let scratch = Scratch::new("export-clarity-pointer");
    let (mut h, ..) = exported(&scratch, egui::vec2(1280.0, 720.0));
    h.state_mut().app.set_output_problems_for_test(&[1000.0]);
    let over = h.get_by_label(UNSAVED).rect().center();
    h.hover_at(over);
    h.run_steps(2);
    h.key_press(egui::Key::F8);
    h.run_steps(3);
    assert_eq!(position(&h), 1000.0);
    assert!(h.query_by_label("Save check · 1 of 1").is_some());
    let (message, details) = (h.get_by_label(SAVE).rect(), h.get_by_label("Save check · 1 of 1").rect());
    assert!(message.bottom() < details.top(), "the message leaves the details free: {message:?} {details:?}");
}

/// With "Also export to my difficulties" on, the message says it, and the Save writes nothing twice.
#[test]
fn the_message_says_when_that_save_also_exports() {
    let scratch = Scratch::new("export-clarity-also-exports");
    let (mut h, source, target) = exported(&scratch, egui::vec2(1600.0, 900.0));
    let written = fs::read(&target).unwrap();
    h.state_mut().app.set_export_on_save(true);
    h.run_steps(3);
    assert!(h.query_by_label_contains("Save also exports").is_some(), "the message follows the setting");
    h.get_by_label(SAVE).click();
    h.run_steps(3);
    super::step_until(&mut h, std::time::Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.exports_after_save() && !n.app.is_dirty());
    settle_jobs(&mut h, "Save and its export");
    assert_eq!(h.state().app.error(), None);
    assert_eq!((count(&h, &source), count(&h, &target)), (1, 1), "the difficulty that is up to date is not written again");
    assert_eq!(fs::read(&target).unwrap(), written);
}

#[test]
fn a_later_edit_takes_the_save_button_away() {
    let scratch = Scratch::new("export-clarity-later-edit");
    let (mut h, source, _) = exported(&scratch, egui::vec2(1600.0, 900.0));
    let before = fs::read(&source).unwrap();
    assert!(h.query_by_label(SAVE).is_some());
    edit(&mut h, 60);
    h.run_steps(3);
    assert!(h.query_by_label(SAVE).is_none() && h.query_by_label(UNSAVED).is_none(), "the message was about the exported state");
    assert_eq!(fs::read(&source).unwrap(), before);
}

#[test]
fn a_saved_difficulty_gets_no_reminder() {
    let scratch = Scratch::new("export-clarity-clean");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    open_export(&mut h);
    export(&mut h, ONE);
    settle_jobs(&mut h, "the export");
    h.run_steps(3);
    assert!(h.query_by_label("Exported to 1 difficulty.").is_some());
    assert!(h.query_by_label_contains("unsaved edits").is_none());
}

#[test]
fn hits_without_an_object_are_explained() {
    let scratch = Scratch::new("export-clarity-no-object");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let shifted = fs::read_to_string(&target).unwrap().replace(",1500,1,0,", ",1506,1,0,");
    fs::write(&target, shifted).unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    open_export(&mut h);
    h.get_by_label("Details of Hard").click();
    h.run_steps(3);
    assert!(h.query_by_label("1 of 4 hits has no object in this difficulty and is not copied. That is normal when it has fewer objects.").is_some());
}

/// Every warning is one click away, and the list says that it has no times.
#[test]
fn the_first_warning_links_to_all_of_them() {
    let scratch = Scratch::new("export-clarity-warnings");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let folder = target.parent().unwrap();
    // A map near the size limit, and volume curves of a newer dawsu!: two warnings.
    fs::File::create(folder.join("video.mp4")).unwrap().set_len(150 * 1024 * 1024).unwrap();
    let record = dawsu_application::export_manifest::manifest_path(&scratch.path("data"), folder);
    let curves = scratch.path("data").join("projects").join(record.file_name().unwrap().to_string_lossy().replace("manifest-", "volume-curves-"));
    fs::create_dir_all(curves.parent().unwrap()).unwrap();
    fs::write(&curves, br#"{"version":2,"curves":{}}"#).unwrap();
    let mut h = build_harness_with_size(&scratch, egui::vec2(1280.0, 720.0));
    open_copied_map(&mut h, source);
    let mut options = h.state().app.document().unwrap().export_choices().cloned().unwrap_or_default().options(h.state().app.export_targets());
    options.apply_volume_envelope = true;
    h.state_mut().app.request_export_preview(options).unwrap();
    open_export(&mut h);
    super::step_until(&mut h, std::time::Duration::from_secs(10), |n| n.app.export_status().preview.is_some_and(|p| !p.plan.volume_notes.is_empty()));
    h.run_steps(30);
    assert!(h.query_by_label_contains("The map will be").is_none(), "only the first warning shows at once");
    let link = h.get_by_label("See all 2 warnings");
    assert_rect_in_viewport(link.rect(), h.ctx.content_rect(), "the link");
    link.click();
    h.run_steps(60);
    let second = h.get_by_label_contains("The map will be").rect();
    assert_rect_in_viewport(second, h.ctx.content_rect(), "the second warning");
    assert!(second.bottom() < h.get_by_label(".osu files").rect().top(), "it is not under the part that stays");
    assert!(h.query_by_label("Warnings (2). They are about files or the whole map, so they have no time to go to.").is_some());
}

#[test]
fn next_problem_says_what_where_and_what_to_do() {
    let scratch = Scratch::new("export-clarity-problems");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, egui::vec2(1280.0, 720.0));
    open_copied_map(&mut h, source);
    h.state_mut().app.set_output_problems_for_test(&[1000.0, 2000.0]);
    h.run_steps(2);
    assert!(h.query_by_label("⚠ Save check · 2 issues to review").is_some(), "the count says which check it is from");
    assert!(h.query_by_label_contains("Save check · 1 of 2").is_none());

    h.key_press(egui::Key::F8);
    h.run_steps(3);
    for text in ["Save check · 1 of 2", "[Hitsounds] · 00:01.000", "Problem at 1000 ms"] {
        assert_rect_in_viewport(h.get_by_label(text).rect(), h.ctx.content_rect(), text);
    }
    assert!(h.query_by_label_contains("What to do: ").is_some());
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F8);
    h.run_steps(3);
    assert_eq!(position(&h), 2000.0);
    assert!(h.query_by_label("Save check · 2 of 2").is_some() && h.query_by_label("[Hitsounds] · 00:02.000").is_some());
    h.get_by_label("‹ Previous").click();
    h.run_steps(3);
    assert_eq!(position(&h), 1000.0);
    assert!(h.query_by_label("Save check · 1 of 2").is_some());

    // An edit makes the check out of date, and what it said goes with it.
    edit(&mut h, 40);
    h.run_steps(3);
    assert!(h.query_by_label_contains("Save check · ").is_none());
}

#[test]
fn a_problem_without_a_time_leaves_the_playhead_alone() {
    let scratch = Scratch::new("export-clarity-untimed");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.set_output_problems_for_test(&[f64::NAN]);
    h.state_mut().app.seek(1500.0);
    h.run_steps(2);
    h.key_press(egui::Key::F8);
    h.run_steps(3);
    assert_eq!(position(&h), 1500.0);
    assert!(h.query_by_label("[Hitsounds] · no time in the song").is_some());
}

/// The comparison beside the overview strip counts objects, and Export counts hits.
#[test]
fn the_diffs_list_says_what_it_counts() {
    let scratch = Scratch::new("export-clarity-diffs");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.run_steps(3);
    let button = h.get_by_label("Diffs (1)");
    assert!(!button.accesskit_node().is_disabled());
    button.click();
    h.run_steps(5);
    assert!(h.query_by_label("Objects with a hit of this difficulty within 5 ms").is_some());
    assert!(h.query_by_label("1 of 1 other difficulties. Export counts your hits instead, in every difficulty it writes.").is_some());
}
