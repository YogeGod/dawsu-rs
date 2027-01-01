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

/// Makes the open difficulty quieter, which is an edit that Export writes and only Save keeps.
fn edit(h: &mut Harness<'_, Native>, volume: i32) {
    let app = &mut h.state_mut().app;
    app.command("selectAll");
    app.selection_volume(volume, false);
    assert!(app.has_dirty_beatmap(), "the difficulty has an unsaved edit");
    h.run_steps(2);
}

/// After an Export whose own Save was refused, because the file changed on disk for a moment.
fn exported(scratch: &Scratch, size: egui::Vec2) -> (Harness<'static, Native>, PathBuf, PathBuf) {
    let (source, target) = copy_synthetic_multi_diff(scratch);
    let mut h = build_harness_with_size(scratch, size);
    open_copied_map(&mut h, source.clone());
    edit(&mut h, 40);
    open_export(&mut h);
    let saved = fs::read(&source).unwrap();
    h.get_by_label(ONE).click();
    super::step_until(&mut h, std::time::Duration::from_secs(10), |n| !n.export.open);
    fs::write(&source, [saved.as_slice(), b"\n"].concat()).unwrap();
    super::step_until(&mut h, std::time::Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.saves_after_export());
    fs::write(&source, saved).unwrap();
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
            ("My difficulties", "Export to 7 difficulties", "Changed files are backed up first."),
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
            assert!(h.get_by_label(tab).rect().bottom() < row.y, "{tab} at {size} is above the list");
            super::scroll_at(&mut h, row, -200.0);
            h.run_steps(20);
            assert_eq!(place(&h), line, "{tab} at {size} does not scroll away");
            super::scroll_at(&mut h, row, 400.0);
            h.run_steps(20);
        }
        assert!(h.query_by_label("Choose folder…").is_some_and(|b| h.ctx.content_rect().contains_rect(b.rect())));
    }
}

/// With "Also export to my difficulties" on, the message says it, and the Save writes nothing twice.
#[test]
fn after_an_export_the_message_names_the_unsaved_difficulty_and_saves_it() {
    for (size, also_exports) in [(egui::vec2(1280.0, 720.0), false), (egui::vec2(1600.0, 900.0), false), (egui::vec2(1600.0, 900.0), true)] {
        let scratch = Scratch::new("export-clarity-save");
        let (mut h, source, target) = exported(&scratch, size);
        let written = fs::read(&target).unwrap();
        assert!(h.state().app.has_dirty_beatmap(), "the Save after the Export did not go through");
        assert_eq!((count(&h, &source), count(&h, &target)), (0, 1));
        assert!(h.query_by_label(UNSAVED).is_some(), "the message says what is not saved");
        assert!(h.query_by_label_contains("Save also exports").is_none());
        let before = fs::read(&source).unwrap();
        if also_exports {
            h.state_mut().app.set_export_on_save(true);
            h.run_steps(3);
            assert!(h.query_by_label_contains("Save also exports").is_some(), "the message follows the setting");
        }

        // Twice in a row is one Save.
        h.get_by_label(SAVE).click();
        h.run_steps(1);
        if let Some(button) = h.query_by_label(SAVE) {
            button.click();
        }
        h.run_steps(3);
        super::step_until(&mut h, std::time::Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.exports_after_save() && !n.app.is_dirty());
        settle_jobs(&mut h, "Save and its export");
        h.run_steps(3);
        assert_eq!(h.state().app.error(), None);
        assert!(!h.state().app.is_dirty() && fs::read(&source).unwrap() != before);
        assert_eq!((count(&h, &source), count(&h, &target)), (1, 1), "the difficulty that is up to date is not written again");
        assert_eq!(fs::read(&target).unwrap(), written);
        assert!(h.query_by_label(UNSAVED).is_none() && h.query_by_label(SAVE).is_none(), "nothing is left to save");
    }
}

#[test]
fn one_click_on_export_saves_the_open_difficulty_too() {
    let scratch = Scratch::new("export-clarity-one-click");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, egui::vec2(1280.0, 720.0));
    open_copied_map(&mut h, source.clone());
    edit(&mut h, 40);
    open_export(&mut h);
    assert!(h.query_by_label("[Hitsounds] has unsaved edits. Export uses them, and saves [Hitsounds] too.").is_some());
    export(&mut h, ONE);
    super::step_until(&mut h, std::time::Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.saves_after_export());
    settle_jobs(&mut h, "the export and the Save");
    h.run_steps(3);
    assert_eq!((h.state().app.error(), h.state().app.is_dirty()), (None, false));
    assert_eq!((count(&h, &source), count(&h, &target)), (1, 1));
    assert_eq!(h.query_all_by_label_contains("Exported to 1 difficulty. Saved [Hitsounds].").count(), 1, "one message: {}", h.state().app.status());
    assert!(h.query_by_label(UNSAVED).is_none() && h.query_by_label("Saved").is_none(), "nothing is left to save");
}

/// The message can be right under the pointer that clicked Export. The keys still go to the timeline.
#[test]
fn the_message_after_an_export_leaves_the_keys_alone_and_goes_with_the_next_edit() {
    let scratch = Scratch::new("export-clarity-pointer");
    let (mut h, source, _) = exported(&scratch, egui::vec2(1280.0, 720.0));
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

    let before = fs::read(&source).unwrap();
    edit(&mut h, 60);
    h.run_steps(3);
    assert!(h.query_by_label(SAVE).is_none() && h.query_by_label(UNSAVED).is_none(), "the message was about the exported state");
    assert_eq!(fs::read(&source).unwrap(), before);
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
    assert!(second.bottom() < h.get_by_label("Hits from").rect().top(), "it is not under the part that stays");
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

    h.state_mut().app.set_output_problems_for_test(&[f64::NAN]);
    h.state_mut().app.seek(1500.0);
    h.run_steps(2);
    h.key_press(egui::Key::F8);
    h.run_steps(3);
    assert_eq!(position(&h), 1500.0, "a problem without a time leaves the playhead alone");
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
