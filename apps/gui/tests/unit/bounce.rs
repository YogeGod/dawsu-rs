use super::*;

#[test]
fn the_bounce_helpers_equal_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../src/cases/bounce.json")).unwrap();
    let f = |v: &Value| v.as_f64().unwrap();
    for x in c["mb"].as_array().unwrap() {
        assert_eq!(format_megabytes(f(&x[0])), x[1].as_str().unwrap(), "{x}");
    }
    for x in c["tone"].as_array().unwrap() {
        assert_eq!(budget_tone(f(&x[0]), OSZ_LIMIT_BYTES), x[1].as_str().unwrap(), "{x}");
        assert_eq!(budget_tone(f(&x[0]), 1000.0), x[2].as_str().unwrap(), "{x}");
    }
    for x in c["dedup"].as_array().unwrap() {
        assert_eq!(dedup_percent(f(&x[0]), f(&x[1])) as f64, f(&x[2]), "{x}");
    }
    let toast = generated_text(&json!({ "fileName": "a [Keysounds].osu", "syncedCount": 1, "unsyncedCount": 2 }));
    assert_eq!(toast.as_deref(), Some("[Keysounds] generated: wrote a [Keysounds].osu with 1 synced note (2 not on an object)."));
}

use crate::Native;
use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
use dawsu_test_support::Scratch;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::PathBuf;

fn two_samples() -> Vec<Value> {
    vec![json!({ "filename": "ks-a.wav", "durationMs": 100, "usageCount": 3 }), json!({ "filename": "ks-b.wav", "durationMs": 120, "usageCount": 1 })]
}

/// A map open with a `[Keysounds]` difficulty already in its folder.
fn harness_with_keysounds_diff(scratch: &Scratch) -> Harness<'static, Native> {
    harness_opening(scratch, |map, _keysounds| map)
}

/// A mapset with a `[Keysounds]` difficulty; `pick` gets the map and that difficulty and says which one opens.
fn harness_opening(scratch: &Scratch, pick: fn(PathBuf, PathBuf) -> PathBuf) -> Harness<'static, Native> {
    let (source, target) = copy_synthetic_multi_diff(scratch);
    let keysounds = source.with_file_name("dawsu! - Journey (Tests) [Keysounds].osu");
    std::fs::copy(&target, &keysounds).expect("copy a [Keysounds] difficulty");
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, pick(source, keysounds));
    harness
}

fn disabled(harness: &Harness<'_, Native>, label: &str) -> bool {
    harness.get_by_label(label).accesskit_node().is_disabled()
}

/// Renders the Keysounds dialog's preview for real (so its `targetFile` is the application's),
/// then puts two samples into it, as a finished Render preview of four notes has.
fn put_keys_preview(harness: &mut Harness<'static, Native>) {
    harness.state_mut().key_bounce.destination = ExportDestination::KeysoundsDiff;
    harness.state_mut().key_bounce.show();
    crate::smoke_tests::step_until(harness, std::time::Duration::from_secs(20), |n| n.key_bounce.job.is_none());
    let state = &mut harness.state_mut().key_bounce;
    let target = state.preview.as_ref().expect("the preview render came back")["targetFile"].clone();
    state.preview = Some(json!({ "sourceNotes": 4, "baseBytes": 1000, "bouncedBytes": 2000, "samples": two_samples(), "targetFile": target }));
    state.previewed = Some(state.settings());
}

#[test]
fn kittest_keys_commit_names_keysounds_and_warns_it_is_replaced() {
    let scratch = Scratch::new("bounce-keys-target");
    let mut harness = harness_with_keysounds_diff(&scratch);
    put_keys_preview(&mut harness);
    harness.run_steps(2);
    let label = "Commit 2 Keysounds to [Keysounds] →";
    assert!(!disabled(&harness, label), "a fresh preview can be committed to [Keysounds]");
    assert!(harness.query_by_label_contains("to [Hitsounds]").is_none(), "the keys commit writes [Keysounds], not [Hitsounds]");
    assert!(
        harness.query_by_label_contains("dawsu! - Journey (Tests) [Keysounds].osu already exists").is_some(),
        "the dialog warns that Commit replaces the [Keysounds] file"
    );
}

/// The `[Keysounds]` difficulty itself open: Commit would overwrite the open file.
#[test]
fn kittest_keys_commit_on_the_open_keysounds_diff_is_off_and_its_error_names_the_button() {
    let scratch = Scratch::new("bounce-keys-open-target");
    let mut harness = harness_opening(&scratch, |_map, keysounds| keysounds);
    put_keys_preview(&mut harness);
    harness.run_steps(2);
    assert!(disabled(&harness, "Commit 2 Keysounds to [Keysounds] →"), "Commit cannot overwrite the open difficulty");
    assert!(harness.query_by_label_contains("is the open difficulty").is_some(), "the dialog says why");
    // The application refuses it too; its toast is titled as the button.
    harness.state_mut().key_bounce.job = Some((Job::Commit, false));
    harness.run_steps(3);
    assert!(harness.query_by_label("Commit to [Keysounds]").is_some(), "the error toast names the Commit button");
    assert!(harness.query_by_label("Generate [Keysounds]").is_none());
}

#[test]
fn kittest_keys_finished_preview_stands_for_its_settings() {
    let scratch = Scratch::new("bounce-keys-real-preview");
    let mut harness = harness_with_keysounds_diff(&scratch);
    harness.state_mut().key_bounce.destination = ExportDestination::KeysoundsDiff;
    harness.state_mut().key_bounce.show();
    crate::smoke_tests::step_until(&mut harness, std::time::Duration::from_secs(20), |n| n.key_bounce.job.is_none());
    let state = &harness.state().key_bounce;
    assert!(state.preview.is_some(), "the preview render came back");
    assert!(state.previewed == Some(state.settings()), "a finished preview records the settings it was rendered with");
    let target = &state.preview.as_ref().unwrap()["targetFile"];
    assert_eq!(target["name"], json!("dawsu! - Journey (Tests) [Keysounds].osu"), "the application names the file Commit writes");
    assert_eq!((target["exists"].as_bool(), target["isOpen"].as_bool()), (Some(true), Some(false)));
}

#[test]
fn kittest_keys_dialog_names_a_new_keysounds_file() {
    let scratch = Scratch::new("bounce-keys-new-target");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    put_keys_preview(&mut harness);
    harness.run_steps(2);
    assert!(
        harness.query_by_label_contains("Writes dawsu! - Journey (Tests) [Keysounds].osu (a new file)").is_some(),
        "the dialog names the [Keysounds] file it writes when there is none yet"
    );
    assert!(harness.query_by_label_contains("already exists").is_none());
    assert!(!disabled(&harness, "Commit 2 Keysounds to [Keysounds] →"));
}

#[test]
fn kittest_keys_changed_setting_disables_commit_until_a_new_preview() {
    let scratch = Scratch::new("bounce-keys-stale");
    let mut harness = harness_with_keysounds_diff(&scratch);
    put_keys_preview(&mut harness);
    harness.run_steps(2);
    let label = "Commit 2 Keysounds to [Keysounds] →";
    assert!(!disabled(&harness, label), "a fresh preview can be committed");
    harness.state_mut().key_bounce.velocity_buckets = 8;
    harness.run_steps(2);
    assert!(disabled(&harness, label), "the preview was rendered with other settings");
    assert!(harness.query_by_label_contains("render the preview again").is_some(), "the dialog says why Commit is off");
    assert!(harness.query_by_label_contains("(last preview)").is_some(), "the old counts say they are the last preview's");
    // Back to the rendered settings: the preview stands for them again.
    harness.state_mut().key_bounce.velocity_buckets = 4;
    harness.run_steps(2);
    assert!(!disabled(&harness, label));
    assert!(harness.query_by_label_contains("(last preview)").is_none());
}

#[test]
fn kittest_kit_changed_setting_disables_commit_until_a_new_preview() {
    let scratch = Scratch::new("bounce-kit-stale");
    let mut harness = harness_with_keysounds_diff(&scratch);
    {
        let state = &mut harness.state_mut().kit_bounce;
        state.open = true;
        state.job = None;
        state.samples = two_samples();
        state.previewed = Some(state.settings());
    }
    harness.run_steps(2);
    let label = "Commit 2 Samples to [Hitsounds] →";
    assert!(!disabled(&harness, label), "a fresh preview can be committed");
    harness.state_mut().kit_bounce.format = "wav16";
    harness.run_steps(2);
    assert!(harness.query_by_label(label).is_none() || disabled(&harness, label), "the preview was rendered as Ogg Vorbis");
    assert!(harness.query_by_label_contains("render the preview again").is_some(), "the dialog says why Commit is off");
}

/// Files per drum change the list at once, and one click renders and commits.
#[test]
fn kittest_kit_lists_files_per_drum_and_offers_one_click_render() {
    let scratch = Scratch::new("bounce-kit-files");
    let mut harness = crate::smoke_tests::harness_with_a_drum_vst_kit(&scratch, "dawsu! - Files (Tests) [Test].osu");
    harness.state_mut().drum_ui.setup = false;
    harness.state_mut().kit_bounce.show();
    let wait = std::time::Duration::from_secs(20);
    crate::smoke_tests::step_until(&mut harness, wait, |n| n.kit_bounce.review.is_some());
    harness.run_steps(3);
    assert!(!disabled(&harness, "Render and commit to [Hitsounds] →"), "no preview is needed first");
    let files = |n: &Native| n.kit_bounce.review.as_ref().unwrap().rows().iter().map(|r| r["pitch"].as_u64().unwrap()).collect::<Vec<_>>();
    let all = files(harness.state());
    let drum = *all.iter().max_by_key(|&&pitch| all.iter().filter(|&&p| p == pitch).count()).expect("a file to render");
    let first = harness.state().kit_bounce.review.as_ref().unwrap().rows()[0]["instrument"].as_str().unwrap().to_owned();
    assert!(harness.query_all_by_label_contains(&format!("{first}: files")).next().is_some(), "each drum has its own file choice");
    harness.state_mut().kit_bounce.exact = true;
    harness.state_mut().kit_bounce.files[drum as usize] = 1;
    harness.run_steps(1);
    crate::smoke_tests::step_until(&mut harness, wait, |n| n.kit_bounce.review.is_some());
    let limited = files(harness.state());
    let count = |list: &[u64]| list.iter().filter(|&&p| p == drum).count();
    assert!(count(&limited) <= count(&all) && count(&limited) >= 1, "{all:?} became {limited:?}");
}

#[test]
fn kittest_kit_render_preview_on_a_finished_preview_renders_again() {
    let scratch = Scratch::new("bounce-kit-again");
    let mut harness = crate::smoke_tests::harness_with_a_drum_vst_kit(&scratch, "dawsu! - Again (Tests) [Test].osu");
    harness.state_mut().drum_ui.setup = false;
    harness.state_mut().kit_bounce.show();
    crate::smoke_tests::step_until(&mut harness, std::time::Duration::from_secs(20), |n| n.kit_bounce.review.is_some());
    // A finished preview has used up its file check.
    let state = &mut harness.state_mut().kit_bounce;
    state.review = None;
    state.samples = two_samples();
    state.previewed = Some(state.settings());
    harness.run_steps(3);
    harness.get_by_label("Render preview").click();
    // The test instrument has no plug-in behind it, so the render that starts is refused with this message.
    let refused = "Drum instrument is not loaded.";
    assert!(harness.query_by_label_contains(refused).is_none());
    for _ in 0..1000 {
        harness.step();
        assert!(harness.query_by_label_contains("Settings changed").is_none(), "no setting was changed");
        if harness.query_by_label_contains(refused).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("Render preview did not start a render");
}

/// One click stops at the preview when there is something to hear first.
#[test]
fn one_click_render_stops_at_a_cut_sound_or_a_kit_that_is_too_big() {
    let mut kit = KitBounce::default();
    kit.samples = two_samples();
    assert!(!kit.needs_a_look(OSZ_LIMIT_BYTES));
    kit.samples[0]["truncated"] = json!(true);
    assert!(kit.needs_a_look(OSZ_LIMIT_BYTES), "a cut sound");
    kit.samples = two_samples();
    kit.bounced = OSZ_LIMIT_BYTES + 1.0;
    assert!(kit.needs_a_look(OSZ_LIMIT_BYTES * 9.0), "over 10 MB of drums");
    assert!(KitBounce::default().needs_a_look(OSZ_LIMIT_BYTES), "nothing rendered");
}

#[test]
fn rejected_kit_commit_requires_a_new_preview() {
    let scratch = Scratch::new("bounce-kit-rejected");
    let mut harness = harness_with_keysounds_diff(&scratch);
    let state = &mut harness.state_mut().kit_bounce;
    state.show();
    state.samples = two_samples();
    state.previewed = Some(state.settings());
    state.job = Some((Job::Commit, false));
    harness.run_steps(3);
    assert!(harness.state().kit_bounce.previewed.is_none());
    assert!(harness.state().kit_bounce.samples.is_empty());
}

#[test]
fn kittest_kit_bounce_error_is_a_toast() {
    let scratch = Scratch::new("bounce-kit-toast");
    let mut harness = harness_with_keysounds_diff(&scratch);
    // No Drum VST3 is loaded, so the preview render is refused.
    harness.state_mut().kit_bounce.show();
    harness.run_steps(3);
    assert_eq!(harness.state().app.error(), None, "bounce errors go to a toast, not the error line");
    assert!(harness.query_by_label_contains("Load a Drum VST3 instrument first.").is_some(), "the toast says why");
}

#[test]
fn kittest_keys_render_can_be_cancelled() {
    let scratch = Scratch::new("bounce-keys-cancel");
    let mut harness = harness_with_keysounds_diff(&scratch);
    {
        let state = &mut harness.state_mut().key_bounce;
        state.open = true;
        // A render running on the worker: its answer has not come back yet.
        state.job = Some((Job::Render, true));
    }
    // A few frames so the dialog has settled where the pointer clicks.
    harness.run_steps(6);
    harness.get_by_label("Cancel").click();
    harness.run_steps(2);
    assert!(harness.state().key_bounce.cancelling, "Cancel was clicked");
    assert!(harness.state().app.is_bounce_cancelled(), "Cancel stops the running bounce");
    assert!(harness.query_by_label_contains("Cancelling").is_some());
}

#[test]
fn kittest_escape_cancels_a_running_render() {
    let scratch = Scratch::new("bounce-keys-escape");
    let mut harness = harness_with_keysounds_diff(&scratch);
    {
        let state = &mut harness.state_mut().key_bounce;
        state.open = true;
        state.job = Some((Job::Render, true));
    }
    harness.run_steps(4);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(harness.state().key_bounce.open, "the dialog stays open while the render stops");
    assert!(harness.state().key_bounce.cancelling, "Escape starts Cancel");
    assert!(harness.state().app.is_bounce_cancelled(), "Escape stops the running bounce");
}
