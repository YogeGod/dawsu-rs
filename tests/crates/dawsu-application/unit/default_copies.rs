use super::*;
use crate::Application;
use crate::tests::{open, poll_until, standard, wait};
use dawsu_foundation::CustomIndex;
use dawsu_hitsounding::copy::CopyOptions;
use dawsu_test_support::Scratch;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:DIFF\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

/// A source whose hit at 1000 ms has a custom hitnormal at index 3 (`normal-hitnormal3.wav`),
/// plus `extra` drawn on it, and a target with a circle at 1000 ms.
pub(super) fn mapset(name: &str, extra: SampleIdentity) -> (Scratch, Application, PathBuf) {
    mapset_at(name, extra, 100)
}

/// `mapset` with `extra` drawn at `volume` (the hit plays at 100).
fn mapset_at(name: &str, extra: SampleIdentity, volume: i32) -> (Scratch, Application, PathBuf) {
    let (scratch, mut app, target) = mapset_with(name, "256,192,1000,1,0,1:0:3:100:", &["normal-hitnormal3.wav"], std::slice::from_ref(&extra));
    if volume != 100 {
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.apply("Hit volume", |hits| hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &extra, volume));
    }
    (scratch, app, target)
}

/// A source whose one hit is `hit` (at 1000 ms), with `files` (custom samples) in the
/// mapset and `extras` drawn on the hit at 100, and a target with a circle at 1000 ms.
fn mapset_with(name: &str, hit: &str, files: &[&str], extras: &[SampleIdentity]) -> (Scratch, Application, PathBuf) {
    let scratch = Scratch::new(name);
    std::fs::write(scratch.path("source.osu"), format!("{}{hit}\n", MAP.replace("DIFF", "Source"))).unwrap();
    std::fs::write(scratch.path("target.osu"), format!("{}100,100,1000,1,0,0:0:0:0:\n", MAP.replace("DIFF", "Target"))).unwrap();
    for file in files {
        std::fs::write(scratch.path(file), dawsu_test_support::wav16(48_000, 1, &[0x2000; 2])).unwrap();
    }
    let source = scratch.path("source.osu").canonicalize().unwrap();
    let target = scratch.path("target.osu").canonicalize().unwrap();
    let mut app = Application::headless();
    let data = dawsu_test_support::data_beside(source.parent().unwrap());
    app.shell.data_root = data.clone();
    app.doc_session.project_root = Some(data.join("projects"));
    open(&mut app, source);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    for extra in extras {
        composer.add(1000.0, extra.clone(), 100, 1.0);
    }
    (scratch, app, target)
}

fn options(target: &Path) -> crate::ExportOptions {
    crate::ExportOptions {
        targets: vec![target.to_path_buf()],
        copy: CopyOptions { leniency: 5.0, ..CopyOptions::default() },
        ..crate::ExportOptions::default()
    }
}

fn preview(app: &mut Application, target: &Path) -> u64 {
    preview_with(app, options(target))
}

fn preview_with(app: &mut Application, options: crate::ExportOptions) -> u64 {
    let id = app.request_export_preview(options).unwrap();
    poll_until(app, "the preview", |app| !app.export_status().running && !app.export_status().waiting);
    assert!(app.export_status().error.is_none(), "{:?}", app.export_status().error);
    id
}

fn export(app: &mut Application, id: u64, scratch: &Scratch) -> BTreeMap<String, Vec<u8>> {
    app.run_export_in(id, scratch.path("backups")).unwrap();
    wait(app);
    assert!(app.export_status().write_error.is_none(), "{:?}", app.export_status().write_error);
    files(scratch)
}

/// Every file in the mapset folder, by name.
pub(super) fn files(scratch: &Scratch) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(scratch.path(""))
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), std::fs::read(entry.path()).unwrap()))
        .collect()
}

#[test]
fn a_target_with_no_version_names_its_moments_after_the_file() {
    let (scratch, mut app, target) = mapset("default-copy-no-version", standard(SampleSet::Soft, Hitsound::Clap, 1));
    std::fs::write(scratch.path("target.osu"), format!("{}100,100,1000,1,0,0:0:0:0:\n", MAP.replace("DIFF", ""))).unwrap();
    preview(&mut app, &target);
    let status = app.export_status();
    let copies = &status.preview.unwrap().default_copies;
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(copies[0].moments, [("target".to_string(), 1000.0)], "the file stem when Version is empty");
}

#[test]
fn a_custom_hitnormal_with_a_default_clap_at_another_index_makes_one_default_copy() {
    let (_scratch, mut app, target) = mapset("default-copy-classify", standard(SampleSet::Soft, Hitsound::Clap, 1));
    preview(&mut app, &target);
    let status = app.export_status();
    let copies = &status.preview.unwrap().default_copies;
    assert_eq!(copies.len(), 1, "{copies:?}");
    let copy = &copies[0];
    assert!(copy.file_name.starts_with("soft-hitclap") && copy.file_name.ends_with(".wav"), "{copy:?}");
    assert_eq!(copy.sound, "soft clap");
    assert_eq!(copy.reason, reason_words(Some(MixReason::IndexesDiffer)));
    assert_eq!(copy.moments, [("Target".to_string(), 1000.0)], "the difficulty's Version name");
    assert!(copy.left_out.contains("the same default sound"), "{}", copy.left_out);
    // The preview's problem list names the copy once, at its first hit, in the review's words.
    let named: Vec<_> = status.problems.iter().filter(|problem| problem.message.contains(&copy.file_name)).collect();
    assert_eq!(named.len(), 1, "{:?}", status.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
    assert!(named[0].message.contains(&copy.reason) && named[0].message.contains("Write the copy"), "{}", named[0].message);
    assert_eq!((named[0].target.as_path(), named[0].time), (target.as_path(), 1000.0));
}

#[test]
fn a_copy_on_two_hits_is_one_problem_at_its_earliest_hit() {
    // The copy plays at 2000 and 1000 ms in the target: one problem, at 1000 ms, not one per hit.
    let (scratch, mut app, _) = mapset_with(
        "default-copy-earliest",
        "256,192,1000,1,0,1:0:3:100:
256,192,2000,1,0,1:0:3:100:",
        &["normal-hitnormal3.wav"],
        &[],
    );
    let target = scratch.path("target.osu");
    std::fs::write(
        &target,
        format!(
            "{}100,100,1000,1,0,0:0:0:0:
100,100,2000,1,0,0:0:0:0:
",
            MAP.replace("DIFF", "Target")
        ),
    )
    .unwrap();
    let target = target.canonicalize().unwrap();
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    for time in [2000.0, 1000.0] {
        composer.add(time, standard(SampleSet::Soft, Hitsound::Clap, 1), 100, 1.0);
    }
    preview(&mut app, &target);
    let status = app.export_status();
    let copies = &status.preview.unwrap().default_copies;
    assert_eq!(copies.len(), 1, "{copies:?}");
    let copy = &copies[0];
    assert_eq!(copy.moments, [("Target".to_string(), 1000.0), ("Target".to_string(), 2000.0)]);
    let named: Vec<_> = status.problems.iter().filter(|problem| problem.message.contains(&copy.file_name)).collect();
    assert_eq!(named.len(), 1, "one problem per copy: {:?}", status.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
    assert_eq!((named[0].target.as_path(), named[0].time), (target.as_path(), 1000.0));
}

#[test]
fn a_mix_of_default_sounds_with_one_layer_at_another_volume_is_not_a_default_copy() {
    // Soft clap at the hit's 100 plus drum clap at 60: a new sound, written without asking.
    let (_scratch, mut app, target) = mapset_with("default-copy-mixed-volume", "256,192,1000,1,0,1:0:3:100:", &["normal-hitnormal3.wav"], &[]);
    let (soft, drum) = (standard(SampleSet::Soft, Hitsound::Clap, 1), standard(SampleSet::Drum, Hitsound::Clap, 1));
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(1000.0, soft, 100, 1.0);
    composer.add(1000.0, drum.clone(), 100, 1.0);
    composer.apply("Hit volume", |hits| hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &drum, 60));
    preview(&mut app, &target);
    let preview = app.export_status().preview.unwrap();
    assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
}

#[test]
fn a_custom_clap_mixed_with_a_default_clap_is_not_a_default_copy() {
    // The clap file holds the mapset's own normal-hitclap3.wav and the default soft clap.
    let (_scratch, mut app, target) = mapset_with(
        "default-copy-mixed",
        "256,192,1000,1,8,1:0:3:100:",
        &["normal-hitnormal3.wav", "normal-hitclap3.wav"],
        &[standard(SampleSet::Soft, Hitsound::Clap, 1)],
    );
    preview(&mut app, &target);
    let status = app.export_status();
    let preview = status.preview.unwrap();
    assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
    assert!(preview.plan.mix_paths().any(|path| path.to_string_lossy().contains("hitclap")), "the clap mix is written");
    assert!(status.problems.iter().all(|problem| !problem.message.starts_with("Default sound copy")));
}

#[test]
fn a_custom_hitnormal_mixed_with_a_default_hitnormal_is_not_a_default_copy() {
    let (_scratch, mut app, target) = mapset("default-copy-mixed-normal", standard(SampleSet::Soft, Hitsound::Normal, 1));
    preview(&mut app, &target);
    let status = app.export_status();
    let preview = status.preview.unwrap();
    assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
    assert_eq!(preview.plan.mix_paths().count(), 1, "the mix of the two hitnormals is still written");
}

#[test]
fn a_mix_of_two_default_claps_is_a_default_copy() {
    // Owner 2026-12-06: a file whose every sound is a default sound at the hit's volume counts.
    let (_scratch, mut app, target) = mapset_with(
        "default-copy-two-defaults",
        "256,192,1000,1,0,1:0:3:100:",
        &["normal-hitnormal3.wav"],
        &[standard(SampleSet::Soft, Hitsound::Clap, 1), standard(SampleSet::Drum, Hitsound::Clap, 1)],
    );
    preview(&mut app, &target);
    let preview = app.export_status().preview.unwrap();
    let copies = &preview.default_copies;
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies[0].file_name.contains("hitclap"), "{copies:?}");
    assert_eq!(copies[0].sound, "soft clap and drum clap");
    assert!(!copies[0].left_out.contains("the same default sound"), "a mix is not the skin's one sound: {}", copies[0].left_out);
    assert!(copies[0].left_out.contains("together"), "{}", copies[0].left_out);
    assert!(!preview.plan.mix_paths().any(|path| path.to_string_lossy().contains("hitclap")), "left out by default");
}

#[test]
fn export_writes_a_default_copy_only_when_chosen_and_leaving_it_out_changes_no_other_file() {
    let clap = || standard(SampleSet::Soft, Hitsound::Clap, 1);
    // No choice: Leave it out.
    let (left_scratch, mut app, target) = mapset("default-copy-left-out", clap());
    let id = preview(&mut app, &target);
    let name = app.export_status().preview.unwrap().default_copies[0].file_name.clone();
    let left = export(&mut app, id, &left_scratch);
    assert!(!left.contains_key(&name), "{:?}", left.keys());

    // Write the copy, then Leave it out again: still not written.
    let (again_scratch, mut app, target) = mapset("default-copy-chose-back", clap());
    let id = preview(&mut app, &target);
    app.choose_default_copy(None, true);
    app.choose_default_copy(Some(&name), false);
    assert!(!export(&mut app, id, &again_scratch).contains_key(&name));

    // Write the copy: only that file is added; every other file is byte-identical.
    let (written_scratch, mut app, target) = mapset("default-copy-written", clap());
    let id = preview(&mut app, &target);
    app.choose_default_copy(Some(&name), true);
    let mut written = export(&mut app, id, &written_scratch);
    let copy = written.remove(&name).expect("the chosen copy is written");
    let default = std::fs::read(crate::default_sounds::path("soft-hitclap.wav").unwrap()).unwrap();
    assert_eq!(copy, default, "the copy is the default sound as it is");
    assert_eq!(written, left);
}

#[test]
fn a_new_preview_keeps_the_choices_by_file_name() {
    let (scratch, mut app, target) = mapset("default-copy-rerun", standard(SampleSet::Soft, Hitsound::Clap, 1));
    preview(&mut app, &target);
    let name = app.export_status().preview.unwrap().default_copies[0].file_name.clone();
    app.choose_default_copy(Some(&name), true);
    // Another option change runs the preview again: the choice stays.
    let id = preview_with(&mut app, crate::ExportOptions { slider_audio: true, ..options(&target) });
    assert!(app.export_status().preview.unwrap().write_copies.contains(&name));
    assert!(export(&mut app, id, &scratch).contains_key(&name));

    // Leave it out is carried over too, and closing Export forgets the choices.
    let (_scratch, mut app, target) = mapset("default-copy-rerun-left", standard(SampleSet::Soft, Hitsound::Clap, 1));
    preview(&mut app, &target);
    app.choose_default_copy(None, true);
    app.choose_default_copy(None, false);
    preview(&mut app, &target);
    assert!(app.export_status().preview.unwrap().write_copies.is_empty());
    app.choose_default_copy(None, true);
    app.cancel_export_preview();
    preview(&mut app, &target);
    assert!(app.export_status().preview.unwrap().write_copies.is_empty(), "a new Export session starts at Leave it out");
}

/// A Hitsound-only preview into a new folder `name` that already holds another `target.osu`: the
/// folder, that file and the preview's id.
fn blocked_hitsound_only_preview(app: &mut Application, target: &Path, name: &str) -> (Scratch, PathBuf, u64) {
    let destination = Scratch::new(name);
    let blocker = destination.path("target.osu");
    std::fs::write(&blocker, b"other contents").unwrap();
    let hs = crate::ExportOptions {
        write_mode: crate::export_manifest::ExportWriteMode::HitsoundOnly,
        hitsound_only_dir: Some(destination.dir().to_path_buf()),
        ..options(target)
    };
    let id = preview_with(app, hs);
    (destination, blocker, id)
}

#[test]
fn a_hitsound_only_retry_writes_the_copies_chosen_then() {
    let (scratch, mut app, target) = mapset("default-copy-hs-retry", standard(SampleSet::Soft, Hitsound::Clap, 1));
    let (destination, blocker, id) = blocked_hitsound_only_preview(&mut app, &target, "default-copy-hs-retry-out");
    let name = app.export_status().preview.unwrap().default_copies[0].file_name.clone();
    // Left out on the first try, which fails on the file already there.
    app.run_export_in(id, scratch.path("backups")).unwrap();
    wait(&mut app);
    assert!(app.export_status().write_error.is_some());
    assert_eq!(app.export_status().preview.unwrap().id, id, "the same preview is kept for a retry");
    // Write the copy, then retry the same preview.
    app.choose_default_copy(Some(&name), true);
    std::fs::remove_file(&blocker).unwrap();
    export(&mut app, id, &scratch);
    assert!(destination.path(&name).is_file(), "the copy chosen before the retry is written");

    // The other way: Write the copy on the failing try, Leave it out on the retry.
    let (scratch, mut app, target) = mapset("default-copy-hs-retry-left", standard(SampleSet::Soft, Hitsound::Clap, 1));
    let (destination, blocker, id) = blocked_hitsound_only_preview(&mut app, &target, "default-copy-hs-retry-left-out");
    app.choose_default_copy(Some(&name), true);
    app.run_export_in(id, scratch.path("backups")).unwrap();
    wait(&mut app);
    assert!(app.export_status().write_error.is_some());
    app.choose_default_copy(Some(&name), false);
    std::fs::remove_file(&blocker).unwrap();
    export(&mut app, id, &scratch);
    assert!(!destination.path(&name).exists(), "the copy left out before the retry is not written");
}

#[test]
fn exporting_twice_with_the_copy_left_out_offers_it_again_and_leaves_no_extra_file() {
    // A second export moves the mix to a new index whether or not the copy was written (the
    // index churn is older than this change); this checks that Leave it out adds nothing to it.
    let (scratch, mut app, target) = mapset("default-copy-twice", standard(SampleSet::Soft, Hitsound::Clap, 1));
    let id = preview(&mut app, &target);
    let first = export(&mut app, id, &scratch);
    let id = preview(&mut app, &target);
    let copies = app.export_status().preview.unwrap().default_copies.clone();
    assert_eq!(copies.len(), 1, "the copy is offered again: {copies:?}");
    let second = export(&mut app, id, &scratch);
    assert!(!second.keys().any(|name| name.starts_with("soft-hitclap")), "{:?}", second.keys());
    assert_eq!(second.len(), first.len(), "no file piles up: {:?}", second.keys());
}

#[test]
fn a_2_4_0_mix_with_the_copy_left_out_is_kept_on_the_next_export() {
    let extras = [standard(SampleSet::Normal, Hitsound::Normal, 4), standard(SampleSet::Soft, Hitsound::Clap, 1)];
    let files = ["normal-hitnormal3.wav", "normal-hitnormal4.wav"];
    let (scratch, mut app, target) = mapset_with("default-copy-2-4-0", "256,192,1000,1,0,1:0:3:100:", &files, &extras);
    for file in files {
        let late = [vec![0.0; 960], vec![0.2; 4_800]].concat();
        std::fs::write(scratch.path(file), dawsu_export::mixdown::encode_wav16(&late).unwrap()).unwrap();
    }
    let before = export_names(&scratch);
    let id = preview(&mut app, &target);
    let mut first = export(&mut app, id, &scratch);
    let mix = first.keys().find(|name| name.contains("hitnormal") && !before.contains(*name)).expect("a merged hitnormal").clone();
    // 2.4.0 wrote the same file with 24 silent frames first.
    let samples = dawsu_audio::decode(&scratch.path(&mix)).unwrap().samples.to_vec();
    assert!(samples[0] != 0.0, "made anew: starts at the hit");
    let old = dawsu_export::mixdown::encode_wav16(&[vec![0.0; 48], samples].concat()).unwrap();
    std::fs::write(scratch.path(&mix), &old).unwrap();
    first.insert(mix, old);

    let id = preview(&mut app, &target);
    let second = export(&mut app, id, &scratch);
    assert!(second == first, "same files, same index: {:?}", second.keys());
}

fn export_names(scratch: &Scratch) -> std::collections::BTreeSet<String> {
    std::fs::read_dir(scratch.path("")).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()
}

#[test]
fn generate_base_with_paired_samples_holds_back_one_default_copy() {
    let (scratch, mut app, _target) = mapset("default-copy-base", standard(SampleSet::Soft, Hitsound::Clap, 1));
    app.set_export_settings(crate::ExportSettings { pair_samples: true, ..crate::ExportSettings::default() }).unwrap();
    let id = preview_with(&mut app, crate::ExportOptions { targets: Vec::new(), base: true, ..crate::ExportOptions::default() });
    let copies = app.export_status().preview.unwrap().default_copies.clone();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies[0].file_name.starts_with("soft-hitclap"), "{copies:?}");
    assert!(!export(&mut app, id, &scratch).contains_key(&copies[0].file_name), "left out by default");
}

/// Exports `case` twice, the copy left out and then written, and checks that writing it only
/// adds the copy: every other exported file is byte-identical. Answers the copy, whether the
/// written copy is still on disk after the write, and whether writing it added a file to
/// `data/removed-samples` (a sweep right after the write moved it there).
fn left_out_changes_no_other_file(case: impl Fn(&str) -> (Scratch, Application, crate::ExportOptions)) -> (DefaultCopy, bool, bool) {
    let (left_scratch, mut app, options) = case("left");
    let id = preview_with(&mut app, options);
    let copies = app.export_status().preview.unwrap().default_copies.clone();
    assert_eq!(copies.len(), 1, "{copies:?}");
    let left = export(&mut app, id, &left_scratch);
    assert!(!left.contains_key(&copies[0].file_name), "left out by default: {:?}", left.keys());
    let (written_scratch, mut app, options) = case("written");
    let id = preview_with(&mut app, options);
    app.choose_default_copy(Some(&copies[0].file_name), true);
    let mut written = export(&mut app, id, &written_scratch);
    let on_disk = written.remove(&copies[0].file_name).is_some();
    assert_eq!(written, left, "Leave it out changes no other file");
    let swept = removed_samples(&written_scratch) > removed_samples(&left_scratch);
    (copies[0].clone(), on_disk, swept)
}

/// The sample files under the scratch map's `data/removed-samples` folder.
fn removed_samples(scratch: &Scratch) -> usize {
    fn count(dir: &Path) -> usize {
        std::fs::read_dir(dir).map_or(0, |entries| {
            entries
                .flatten()
                .map(|entry| match entry.file_type() {
                    Ok(kind) if kind.is_dir() => count(&entry.path()),
                    Ok(kind) if kind.is_file() && entry.path().extension().is_some_and(|ext| ext != "lock") => 1,
                    _ => 0,
                })
                .sum()
        })
    }
    count(&scratch.path("data").join("removed-samples"))
}

/// A source whose one hit (`hit`, at `time`) plays only `sound` (its hitnormal taken off).
fn only_at(name: &str, hit: &str, time: f64, sound: SampleIdentity) -> (Scratch, Application, PathBuf) {
    let (scratch, mut app, target) = mapset_with(name, hit, &[], &[]);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(time, sound, 100, 1.0);
    let normal = composer.hitsounds().moments()[0]
        .hits()
        .find(|hit| matches!(hit, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }))
        .cloned()
        .unwrap();
    composer.apply("Remove", |hits| hits.remove_hit(dawsu_hitsounding::MomentId(0), &normal));
    (scratch, app, target)
}

/// A source whose hit at 1000 ms plays only `sound`, and a target with a circle there.
fn only(name: &str, sound: SampleIdentity) -> (Scratch, Application, crate::ExportOptions) {
    let (scratch, app, target) = only_at(name, "256,192,1000,1,0,0:0:0:0:", 1000.0, sound);
    (scratch, app, options(&target))
}

#[test]
fn a_file_name_sample_missing_from_the_mapset_is_a_default_sound() {
    // missing.wav is not in the mapset: the hit plays the skin's normal hitnormal. Two claps
    // of other sets make the hit a mix, so its hitnormal file holds only that default sound.
    let clap = |set| standard(set, Hitsound::Clap, 1);
    let case = |run: &str| {
        let (scratch, app, target) =
            mapset_with(&format!("default-copy-file-name-{run}"), "256,192,1000,1,0,0:0:0:0:missing.wav", &[], &[clap(SampleSet::Soft), clap(SampleSet::Drum)]);
        (scratch, app, options(&target))
    };
    let (_scratch, mut app, options) = case("classify");
    preview_with(&mut app, options);
    let copies = app.export_status().preview.unwrap().default_copies.clone();
    let normal = copies.iter().find(|copy| copy.file_name.contains("hitnormal")).expect("the hitnormal file is a copy");
    assert_eq!(normal.sound, "normal hitnormal", "the file-name sample as the skin plays it: {normal:?}");
    // The file is the object's soft hitnormal slot: left out, the skin's soft hitnormal plays.
    assert!(normal.left_out.contains("instead of the normal hitnormal"), "{}", normal.left_out);
    assert_eq!(normal.moments, [("Target".to_string(), 1000.0)]);
}

#[test]
fn one_default_sound_passed_through_as_a_file_of_its_own_is_a_default_copy() {
    // A soft slider tick alone on a circle needs a file of its own; Export passes the skin's
    // file through as it is (Single sample format: Source).
    let tick = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Slider(dawsu_foundation::SliderSound::Tick), index: CustomIndex::new(1) };
    let (copy, on_disk, _) = left_out_changes_no_other_file(|run| only(&format!("default-copy-single-{run}"), tick.clone()));
    assert!(on_disk, "Write the copy writes it");
    assert!(dawsu_hitsounding::rules::read_sample_file_name(&copy.file_name).is_none(), "a file name, not an indexed slot: {copy:?}");
    assert_eq!(copy.sound, "soft slider tick");
    assert_eq!(copy.reason, reason_words(Some(MixReason::OtherSound)));
    assert!(copy.left_out.contains("keep the file name") && copy.left_out.contains("normal hitnormal instead of the soft slider tick"), "{}", copy.left_out);
    assert_eq!(copy.moments, [("Target".to_string(), 1000.0)]);
}

#[test]
fn a_slider_tick_rendered_from_a_default_sound_is_a_default_copy() {
    // The source hit at 1500 ms plays the default soft clap; the target's slider has a tick there.
    let case = |run: &str| {
        let clap = standard(SampleSet::Soft, Hitsound::Clap, 1);
        let (scratch, app, target) = only_at(&format!("default-copy-tick-{run}"), "256,192,1500,1,0,0:0:0:0:", 1500.0, clap);
        // The target's 2-beat slider from 1000 ms has its tick at 1500 ms.
        let slider = "100,192,1000,2,0,L|380:192,1,280,0|0,0:0|0:0,0:0:0:0:\n";
        let target_map = MAP.replace("DIFF", "Target").replace("[TimingPoints]", "[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]");
        std::fs::write(&target, format!("{target_map}{slider}")).unwrap();
        let options = crate::ExportOptions { tick_policy: dawsu_hitsounding::tick_render::TickPolicy::Render, ..options(&target) };
        (scratch, app, options)
    };
    // A rendered tick file is moved to data/removed-samples right after the write, even when
    // it is not a default copy and with stale-sample cleanup off (PL-FINDING-63). So Write the
    // copy shows as one more removed sample than Leave it out: the file was written.
    let (copy, on_disk, swept) = left_out_changes_no_other_file(case);
    assert!(on_disk || swept, "Write the copy writes the tick file");
    assert!(copy.file_name.starts_with("normal-slidertick"), "{copy:?}");
    assert_eq!(copy.sound, "soft clap");
    assert!(copy.reason.starts_with("Slider ticks play only"), "{}", copy.reason);
    assert!(
        copy.left_out.contains("These slider ticks keep their index, so players hear their skin's normal slider tick instead of the soft clap"),
        "{}",
        copy.left_out
    );
    assert_eq!(copy.moments, [("Target".to_string(), 1500.0)]);
}

#[test]
fn a_timed_slider_sound_of_a_default_sound_is_written_without_asking() {
    // The source circle on the slider's tick at 1500 ms plays a file-name sample not in the
    // mapset (a default sound); Copy puts it on the drum target's tick as a timed storyboard
    // sample. What players hear without that file is not checked against lazer yet, so it is
    // not offered as a default copy (open point, R-DEFAULT-COPY-MORE-CASES): it is written.
    let slider = "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:
";
    let hits = format!("{slider}256,192,1500,1,0,0:0:0:0:missing.wav");
    let (scratch, mut app, target) = mapset_with("default-copy-timed", &hits, &[], &[]);
    let drum = MAP.replace("DIFF", "Target").replace("0,500,4,1,0,100,1,0", "0,500,4,3,0,100,1,0");
    std::fs::write(&target, format!("{drum}{slider}")).unwrap();
    let copy =
        CopyOptions { mode: dawsu_hitsounding::copy::CopyMode::OverwriteOnlyDefined, copy_to_slider_ticks: true, leniency: 5.0, ..CopyOptions::default() };
    let id = preview_with(&mut app, crate::ExportOptions { copy, ..options(&target) });
    let copies = app.export_status().preview.unwrap().default_copies.clone();
    assert!(copies.is_empty(), "{copies:?}");
    let written = export(&mut app, id, &scratch);
    let map = dawsu_osu_format::OsuFile::read(written["target.osu"].clone()).file;
    let events = map.storyboard_samples();
    assert_eq!(events.iter().map(|event| event.time).collect::<Vec<_>>(), [1500.0], "{events:?}");
    assert!(written.contains_key(&events[0].path), "the timed sample's file is written: {:?}", written.keys());
}

#[test]
fn a_default_clap_at_another_volume_is_a_new_sound_and_is_written_without_asking() {
    let (_scratch, mut app, target) = mapset_at("default-copy-quiet", standard(SampleSet::Soft, Hitsound::Clap, 1), 60);
    preview(&mut app, &target);
    let preview = app.export_status().preview.unwrap();
    assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
    assert!(preview.plan.mix_paths().any(|path| path.to_string_lossy().contains("hitclap")), "the quieter clap is written");
}

#[test]
fn a_whole_hit_file_or_tick_below_full_volume_is_not_marked() {
    let clap = standard(SampleSet::Soft, Hitsound::Clap, 1);
    let (scratch, app, _) = mapset("default-copy-marked-volume", clap.clone());
    let hits = app.doc_session.document.as_ref().unwrap().composer.hitsounds().clone();
    let mix = || StagedMix::indexed_bytes(&scratch.path(""), "normal-hitnormal5.wav", 5, vec![1]);
    for kind in [Kind::Hit, Kind::Tick] {
        assert_eq!(marked(mix(), &[(clap.clone(), 80)], [&hits; 2], kind).default_copy, None, "{kind:?} at 80");
        assert_eq!(marked(mix(), &[(clap.clone(), 100), (clap.clone(), 99)], [&hits; 2], kind).default_copy, None, "{kind:?} with a layer at 99");
        let full = marked(mix(), &[(clap.clone(), 100)], [&hits; 2], kind).default_copy.expect("at 100 it is a copy");
        assert_eq!((full.kind, full.sounds.len()), (kind, 1));
    }
}

#[test]
fn a_single_sound_rendered_with_auto_fix_is_written_without_asking() {
    // Auto-fix trims and fixes the rendered file, so its bytes are not the default sound.
    let tick = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Slider(dawsu_foundation::SliderSound::Tick), index: CustomIndex::new(1) };
    let (_scratch, mut app, options) = only("default-copy-auto-fix", tick);
    preview_with(&mut app, crate::ExportOptions { auto_fix_staged_mixes: true, ..options });
    let preview = app.export_status().preview.unwrap();
    assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
    assert!(preview.plan.mix_paths().next().is_some(), "the rendered file is written");
}

#[test]
fn a_mix_with_the_silent_hitnormal_is_written_without_asking() {
    // The whistle and the clap are the mapper's own files of two sets, so the hit needs files
    // at a new index and a silent hitnormal beside them. The source's other hit takes Export's
    // start index (100) with no file. None of it is a default copy.
    let own = ["soft-hitwhistle.wav", "drum-hitclap.wav"];
    let (scratch, mut app, target) = mapset_with("default-copy-silent", "256,192,500,1,0,1:0:100:100:\n256,192,1000,1,0,0:0:0:0:", &own, &[]);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(1000.0, standard(SampleSet::Soft, Hitsound::Whistle, 1), 100, 1.0);
    composer.add(1000.0, standard(SampleSet::Drum, Hitsound::Clap, 1), 100, 1.0);
    let at = composer.hitsounds().moments().iter().position(|m| m.time().ms() == 1000.0).unwrap();
    let normal = composer.hitsounds().moments()[at]
        .hits()
        .find(|hit| matches!(hit, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }))
        .cloned()
        .unwrap();
    composer.apply("Remove", |hits| hits.remove_hit(dawsu_hitsounding::MomentId(at), &normal));
    let options = crate::ExportOptions { addition_only_normal: dawsu_hitsounding::index_packing::AdditionOnlyNormal::Silent, ..options(&target) };
    let id = preview_with(&mut app, options);
    let copies = app.export_status().preview.unwrap().default_copies.clone();
    assert!(copies.is_empty(), "{copies:?}");
    let written = export(&mut app, id, &scratch);
    for role in ["-hitwhistle", "-hitclap"] {
        assert!(written.keys().any(|name| name.contains(role) && !own.contains(&name.as_str())), "{role} is written: {:?}", written.keys());
    }
    assert!(written.iter().any(|(name, bytes)| name.contains("-hitnormal") && bytes.as_slice() == crate::STANDARD_SILENT_WAV), "{:?}", written.keys());
}

#[test]
fn a_slider_head_mix_of_default_sounds_is_a_default_copy_at_its_hit() {
    // The source hit at 1000 ms plays a soft and a drum hitnormal (default sounds); the
    // target's slider head there gets them in one indexed file.
    let case = |run: &str| {
        let (scratch, app, target) =
            mapset_with(&format!("default-copy-slider-node-{run}"), "256,192,1000,1,0,2:0:0:100:", &[], &[standard(SampleSet::Drum, Hitsound::Normal, 1)]);
        let slider = "100,192,1000,2,0,L|380:192,1,280,0|0,0:0|0:0,0:0:0:0:\n";
        let target_map = MAP.replace("DIFF", "Target").replace("[TimingPoints]", "[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]");
        std::fs::write(&target, format!("{target_map}{slider}")).unwrap();
        (scratch, app, options(&target))
    };
    let (_scratch, mut app, options) = case("classify");
    preview_with(&mut app, options);
    let status = app.export_status();
    let copies = &status.preview.unwrap().default_copies;
    assert_eq!(copies.len(), 1, "{copies:?}");
    let copy = &copies[0];
    assert!(copy.file_name.starts_with("normal-hitnormal"), "an indexed slider-head file: {copy:?}");
    assert_eq!(copy.sound, "soft hitnormal and drum hitnormal");
    assert_eq!(copy.moments, [("Target".to_string(), 1000.0)]);
    assert_eq!(
        copy.left_out,
        format!(
            "Left out: {} is not written. These hits keep their index, so players hear only their skin's normal hitnormal instead of the soft hitnormal and drum hitnormal together.",
            copy.file_name
        )
    );
    // Listed with its problem line, at its hit.
    let named: Vec<_> = status.problems.iter().filter(|problem| problem.message == problem_words(copy)).collect();
    assert_eq!(named.len(), 1, "{:?}", status.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
    assert_eq!(named[0].time, 1000.0);
    let (_, on_disk, _) = left_out_changes_no_other_file(case);
    assert!(on_disk, "Write the copy writes it");
}

#[test]
fn export_packing_keeps_default_hitnormal_separate_from_other_sets_custom_hitnormal() {
    let (scratch, mut app, _) = mapset_with(
        "default-copy-hitnormal-pack-guard",
        "256,192,1000,1,0,1:0:0:100:\n256,192,2000,1,0,2:0:4:100:",
        &["soft-hitclap3.wav", "soft-hitnormal4.wav", "soft-hitfinish3.wav"],
        &[],
    );
    let target = scratch.path("target.osu");
    std::fs::write(&target, format!("{}100,100,1000,1,0,0:0:0:0:\n100,100,2000,1,0,0:0:0:0:\n", MAP.replace("DIFF", "Target"))).unwrap();
    let target = target.canonicalize().unwrap();
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    // 1000 ms: default normal-hitnormal (skin) + custom soft-hitclap3 (IndexesDiffer -> per-role merge).
    composer.add(1000.0, standard(SampleSet::Soft, Hitsound::Clap, 3), 100, 1.0);
    // 2000 ms: custom soft-hitnormal4 + custom soft-hitfinish3 (IndexesDiffer -> per-role merge).
    composer.add(2000.0, standard(SampleSet::Soft, Hitsound::Finish, 3), 100, 1.0);

    let id = preview_with(&mut app, options(&target));
    let copies = app.export_status().preview.unwrap().default_copies.clone();
    assert_eq!(copies.len(), 1, "only 1000 ms default normal-hitnormal should be offered: {copies:?}");
    assert!(copies[0].file_name.starts_with("normal-hitnormal"), "{copies:?}");

    // Export leaving default copies out (hold_back strips 1000 ms normal-hitnormal).
    let _written = export(&mut app, id, &scratch);
    let folder_files: Vec<String> =
        std::fs::read_dir(target.parent().unwrap()).unwrap().filter_map(|e| e.ok()).filter_map(|e| e.file_name().into_string().ok()).collect();
    let exported = dawsu_osu_format::OsuFile::read(std::fs::read(&target).unwrap()).file;
    let Decompiled::Done(hits) = decompile(&exported, &folder_files, &|| false, &mut |_, _| {}) else {
        panic!("exported target failed to decompile");
    };
    let m1000 = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() <= 1.0).unwrap();
    let m2000 = hits.moments().iter().find(|m| (m.time().ms() - 2000.0).abs() <= 1.0).unwrap();
    let norm1 = m1000.hits().find(|h| matches!(h, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).unwrap();
    let norm2 = m2000.hits().find(|h| matches!(h, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).unwrap();
    let (SampleIdentity::Standard { index: idx1, .. }, SampleIdentity::Standard { index: idx2, .. }) = (norm1, norm2) else { unreachable!() };
    assert_ne!(idx1.get(), idx2.get(), "1000 ms and 2000 ms must use separate custom indexes so leaving out normal-hitnormal never exposes soft-hitnormal");
    assert!(matches!(hits.lane(norm1).unwrap().source, LaneSource::Skin), "1000 ms hitnormal must fall back to skin, got {:?}", hits.lane(norm1));
    assert!(matches!(hits.lane(norm2).unwrap().source, LaneSource::File(_)), "2000 ms hitnormal must play custom file, got {:?}", hits.lane(norm2));
}
