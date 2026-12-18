//! Copy hitsounds and Generate hitsound difficulty write a default sound copy only when the
//! mapper chose Write the copy in the review; leaving it out changes no other file.

use crate::Application;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::copy::CopyOptions;
use dawsu_test_support::Scratch;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:DIFF\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

fn soft_clap() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) }
}

/// A source whose hit at 1000 ms has a custom hitnormal at index 3 (`normal-hitnormal3.wav`) and
/// a default soft clap drawn on it, and a target with a circle at 1000 ms.
fn mapset(name: &str) -> (Scratch, Application, PathBuf) {
    let scratch = Scratch::new(name);
    std::fs::write(scratch.path("source.osu"), format!("{}256,192,1000,1,0,1:0:3:100:\n", MAP.replace("DIFF", "Source"))).unwrap();
    std::fs::write(scratch.path("target.osu"), format!("{}100,100,1000,1,0,0:0:0:0:\n", MAP.replace("DIFF", "Target"))).unwrap();
    let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0".to_vec();
    wav.extend([0x00, 0x20, 0x00, 0x20]);
    std::fs::write(scratch.path("normal-hitnormal3.wav"), &wav).unwrap();
    let source = scratch.path("source.osu").canonicalize().unwrap();
    let target = scratch.path("target.osu").canonicalize().unwrap();
    let mut app = Application::headless();
    let data = source.parent().unwrap().join("data");
    app.shell.data_root = data.clone();
    app.doc_session.project_root = Some(data.join("projects"));
    app.request_open(source);
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, soft_clap(), 100, 1.0);
    (scratch, app, target)
}

fn wait(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline, "job did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Every file in the mapset folder, by name.
fn files(scratch: &Scratch) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(scratch.path(""))
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), std::fs::read(entry.path()).unwrap()))
        .collect()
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
    let (left_scratch, mut app, target) = mapset("review-copy-left-out");
    copy(&mut app, target);
    let name = offered(&app);
    let left = write(&mut app, &left_scratch, &name, false);
    assert!(!left.contains_key(&name), "{:?}", left.keys());
    let untouched = format!("{}100,100,1000,1,0,0:0:0:0:\n", MAP.replace("DIFF", "Target"));
    assert_ne!(left["target.osu"], untouched.as_bytes(), "the copy wrote the target");

    let (written_scratch, mut app, target) = mapset("review-copy-written");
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
    let (left_scratch, mut app, _) = mapset("review-generate-left-out");
    let receipt = generate(&mut app);
    let name = offered(&app);
    let left = write(&mut app, &left_scratch, &name, false);
    assert!(!left.contains_key(&name), "{:?}", left.keys());
    let left_mixes = receipt_mixes(&receipt);
    assert!(!left_mixes.contains(&name), "{left_mixes:?}");

    let (written_scratch, mut app, _) = mapset("review-generate-written");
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
    let (_scratch, mut app, target) = mapset("review-copy-fresh");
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
