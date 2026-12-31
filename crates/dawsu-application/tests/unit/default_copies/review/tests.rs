//! Copy hitsounds and Generate hitsound difficulty write a default sound copy only when the
//! mapper chose Write the copy in the review; leaving it out changes no other file.

use crate::Application;
use crate::default_copies::tests::{MAP, files, mapset};
use crate::tests::{standard, wait};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
use dawsu_hitsounding::copy::CopyOptions;
use dawsu_test_support::Scratch;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn soft_clap() -> SampleIdentity {
    standard(SampleSet::Soft, Hitsound::Clap, 1)
}

/// The review's one default copy: its file name. The review does not list it to be written.
fn offered(app: &Application) -> String {
    let review = app.output_review().unwrap_or_else(|| panic!("{:?}", app.shell.error));
    let (copies, write) = app.output_default_copies();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(write.is_empty(), "a new review starts at Leave it out");
    let name = copies[0].file_name.clone();
    assert!(name.starts_with("soft-hitclap"), "{name}");
    assert!(!review.mix_paths().any(|path| path.ends_with(&name)), "left out of the review's files");
    let named: Vec<_> = app.output_problems().into_iter().filter(|problem| problem.message.contains(&name)).collect();
    assert_eq!(named.len(), 1, "named once in the problem list");
    assert!(named[0].message.contains("in the review") && !named[0].message.contains("Export"), "{}", named[0].message);
    name
}

/// Writes the review, choosing Write the copy first when `write`.
fn write(app: &mut Application, scratch: &Scratch, name: &str, write: bool) -> BTreeMap<String, Vec<u8>> {
    if write {
        app.choose_output_default_copy(None, false);
        app.choose_output_default_copy(Some(name), true);
    } else {
        // Write the copy, then Leave it out again.
        app.choose_output_default_copy(None, true);
        app.choose_output_default_copy(Some(name), false);
    }
    app.apply_output_in(scratch.path("backups"));
    wait(app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    files(scratch)
}

#[test]
fn copy_hitsounds_writes_a_default_copy_only_when_chosen_and_leaving_it_out_changes_no_other_file() {
    let copy = |app: &mut Application, target: PathBuf| {
        app.copy_hitsounds(vec![target], CopyOptions { leniency: 5.0, ..CopyOptions::default() });
        wait(app);
    };
    let (left_scratch, mut app, target) = mapset("review-copy-left-out", soft_clap());
    copy(&mut app, target);
    let name = offered(&app);
    let left = write(&mut app, &left_scratch, &name, false);
    assert!(!left.contains_key(&name), "{:?}", left.keys());
    let untouched = format!("{}100,100,1000,1,0,0:0:0:0:\n", MAP.replace("DIFF", "Target"));
    assert_ne!(left["target.osu"], untouched.as_bytes(), "the copy wrote the target");

    let (written_scratch, mut app, target) = mapset("review-copy-written", soft_clap());
    copy(&mut app, target);
    assert_eq!(offered(&app), name);
    let mut written = write(&mut app, &written_scratch, &name, true);
    let file = written.remove(&name).expect("the chosen copy is written");
    assert_eq!(file, std::fs::read(crate::default_sounds::path("soft-hitclap.wav").unwrap()).unwrap());
    assert_eq!(written, left, "every other file is byte-identical");
}

/// The Generate receipt's mix names, read from the plan's tracking file.
fn receipt_mixes(path: &std::path::Path) -> Vec<String> {
    let receipt: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    receipt["mixes"].as_array().unwrap().iter().map(|name| name.as_str().unwrap().to_string()).collect()
}

#[test]
fn generate_writes_a_default_copy_only_when_chosen_and_its_receipt_lists_it_then() {
    let generate = |app: &mut Application| {
        app.set_export_settings(crate::ExportSettings { pair_samples: true, ..crate::ExportSettings::default() }).unwrap();
        app.generate_with_options(false, false);
        wait(app);
        let plan = app.output_review().unwrap_or_else(|| panic!("{:?}", app.shell.error));
        plan.generation.clone().expect("Generate records a receipt")
    };
    let (left_scratch, mut app, _) = mapset("review-generate-left-out", soft_clap());
    let receipt = generate(&mut app);
    let name = offered(&app);
    let left = write(&mut app, &left_scratch, &name, false);
    assert!(!left.contains_key(&name), "{:?}", left.keys());
    let left_mixes = receipt_mixes(&receipt);
    assert!(!left_mixes.contains(&name), "{left_mixes:?}");

    let (written_scratch, mut app, _) = mapset("review-generate-written", soft_clap());
    let receipt = generate(&mut app);
    assert_eq!(offered(&app), name);
    let mut written = write(&mut app, &written_scratch, &name, true);
    assert!(written.remove(&name).is_some(), "the chosen copy is written");
    assert_eq!(written, left, "every other file is byte-identical");
    let mut expected = left_mixes;
    expected.push(name);
    let mut mixes = receipt_mixes(&receipt);
    mixes.sort();
    expected.sort();
    assert_eq!(mixes, expected, "the receipt lists Generate's chosen copy");
}

#[test]
fn a_new_review_starts_at_leave_it_out_and_choices_need_a_review() {
    let (_scratch, mut app, target) = mapset("review-copy-fresh", soft_clap());
    app.choose_output_default_copy(None, true);
    assert!(app.output_default_copies().0.is_empty());
    let options = CopyOptions { leniency: 5.0, ..CopyOptions::default() };
    app.copy_hitsounds(vec![target.clone()], options.clone());
    wait(&mut app);
    let name = offered(&app);
    app.choose_output_default_copy(Some(&name), true);
    assert!(app.output_default_copies().1.contains(&name));
    app.clear_output_review();
    assert!(app.output_default_copies().0.is_empty(), "no review, no copies");
    app.copy_hitsounds(vec![target], options);
    wait(&mut app);
    offered(&app);
}
