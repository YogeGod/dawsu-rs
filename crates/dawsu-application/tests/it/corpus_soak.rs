use dawsu_application::{Document, drum_classify, save_document};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::LaneSource;
use dawsu_hitsounding::model::Lane;
use dawsu_test_support::Scratch;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) const CORPUS_DIR: &str = r"E:\GitHub\dawsu-hitsounding-editor\corpus";

/// Empty without a corpus. A corpus that cannot be read fails.
pub(super) fn corpus_osu_files() -> Vec<PathBuf> {
    let entries = match fs::read_dir(CORPUS_DIR) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        entries => entries.unwrap_or_else(|error| panic!("{CORPUS_DIR}: {error}")),
    };
    let mut files: Vec<PathBuf> = entries.map(|entry| entry.unwrap_or_else(|error| panic!("{CORPUS_DIR}: {error}")).path()).collect();
    files.retain(|path| path.extension().is_some_and(|extension| extension == "osu"));
    files.sort();
    files
}

fn clap_normal() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) }
}

fn soak_one_map(source: &Path, idx: usize) -> Result<(), String> {
    let scratch = Scratch::new(&format!("corpus-soak-{idx}"));
    let copy = scratch.path("map.osu");
    let backups = scratch.path("backups");
    let original_bytes = fs::read(source).map_err(|e| format!("read failed: {e}"))?;
    fs::write(&copy, &original_bytes).map_err(|e| format!("write copy failed: {e}"))?;

    // Non-standard modes or intentionally malformed corpus files may be rejected cleanly.
    let mut doc = Document::read(&copy).map_err(|e| format!("Document::read rejected cleanly: {e}"))?;

    // 1. No-op save must leave the .osu file byte-identical.
    let noop_result = save_document(&doc, backups.clone()).map_err(|e| format!("no-op save failed: {e}"))?;
    let after_noop = fs::read(&copy).map_err(|e| format!("read after no-op failed: {e}"))?;
    if after_noop != original_bytes {
        return Err(format!("no-op save modified bytes ({} -> {})", original_bytes.len(), after_noop.len()));
    }
    doc.file = noop_result.file;

    // 2. Edit -> Undo -> Redo -> Save -> Reopen round-trip.
    let first_moment = doc.composer.hitsounds().moments().first();
    let target_time = first_moment.map(|m| m.time().ms()).unwrap_or(1000.0);

    // Pick a standard hitsound not already on the first moment, matching its set/index if any.
    let (existing_set, existing_index) = first_moment
        .and_then(|m| {
            m.hits().find_map(|id| match id {
                SampleIdentity::Standard { set, index, .. } => Some((*set, *index)),
                _ => None,
            })
        })
        .unwrap_or((SampleSet::Normal, CustomIndex::new(0)));

    let candidate_sound = [Hitsound::Clap, Hitsound::Whistle, Hitsound::Finish, Hitsound::Normal]
        .into_iter()
        .find(|hs| {
            !first_moment.is_some_and(|m| {
                m.hits().any(|id| {
                    matches!(
                        id,
                        SampleIdentity::Standard { sound: Sound::Hit(s), .. } if *s == *hs
                    )
                })
            })
        })
        .unwrap_or(Hitsound::Clap);

    let identity = SampleIdentity::Standard { set: existing_set, sound: Sound::Hit(candidate_sound), index: existing_index };

    doc.composer.add(target_time, identity.clone(), 75, 5.0);
    doc.composer.undo();
    doc.composer.redo();

    let edit_report = match save_document(&doc, backups) {
        Ok(report) => report,
        Err(e) if e.starts_with("Save needs review:") => {
            return Err(format!("Save needs review (expected safety refusal): {e}"));
        }
        Err(e) => return Err(format!("edit save failed: {e}")),
    };
    let reopened = Document::read(&copy).map_err(|e| format!("reopen after save failed: {e}"))?;
    if edit_report.problems.is_empty() {
        let has_hit_after = reopened.composer.hitsounds().moments().iter().find(|m| (m.time().ms() - target_time).abs() < 1.0).is_some_and(|m| {
            m.hits().any(|id| {
                matches!(
                    id,
                    SampleIdentity::Standard { sound: Sound::Hit(s), .. } if *s == candidate_sound
                )
            })
        });

        if !has_hit_after {
            return Err(format!("round-trip hit missing at {target_time}ms for {identity:?} (problems={:?})", edit_report.problems));
        }
    }

    Ok(())
}

#[test]
fn corpus_sample_soak_25_maps() {
    let files = corpus_osu_files();
    if files.is_empty() {
        eprintln!("Skipping corpus_sample_soak_25_maps: corpus not present at {CORPUS_DIR}");
        return;
    }
    let step = (files.len() / 25).max(1);
    let mut passed = 0usize;
    let mut rejected = 0usize;
    let mut failures = Vec::new();

    for (idx, path) in files.iter().step_by(step).take(25).enumerate() {
        match soak_one_map(path, idx) {
            Ok(()) => passed += 1,
            Err(msg) if msg.starts_with("Document::read rejected cleanly:") => rejected += 1,
            Err(msg) => failures.push(format!("{}: {msg}", path.display())),
        }
    }
    let tested = passed + rejected + failures.len();
    eprintln!("corpus_sample_soak_25_maps: tested={tested}, passed={passed}, rejected={rejected}, failed={}", failures.len());
    assert!(failures.is_empty(), "Corpus sample soak failures:\n{}", failures.join("\n"));
    assert!(passed > 0, "all {tested} maps were rejected, so no round trip was checked");
}

#[test]
#[ignore]
fn corpus_full_soak_all_maps() {
    let files = corpus_osu_files();
    if files.is_empty() {
        eprintln!("Skipping corpus_full_soak_all_maps: corpus not present at {CORPUS_DIR}");
        return;
    }
    let mut passed = 0usize;
    let mut rejected = 0usize;
    let mut review_refused = 0usize;
    let mut failures = Vec::new();

    for (idx, path) in files.iter().enumerate() {
        match soak_one_map(path, idx) {
            Ok(()) => passed += 1,
            Err(msg) if msg.starts_with("Document::read rejected cleanly:") => rejected += 1,
            Err(msg) if msg.starts_with("Save needs review (expected safety refusal):") => review_refused += 1,
            Err(msg) => failures.push(format!("{}: {msg}", path.display())),
        }
    }
    let tested = files.len();
    eprintln!("corpus_full_soak_all_maps: tested={tested}, passed={passed}, rejected={rejected}, review_refused={review_refused}, failed={}", failures.len());
    assert!(
        failures.is_empty(),
        "Corpus full soak failures ({}/{}):\n{}",
        failures.len(),
        tested,
        failures.iter().take(25).cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(passed > 0, "all {tested} maps were rejected or refused, so no round trip was checked");
}

#[test]
fn drum_classifier_handles_lanes_without_panic() {
    let lanes = vec![
        Lane { identity: SampleIdentity::File("custom-kick.wav".into()), source: LaneSource::File("custom-kick.wav".into()) },
        Lane { identity: clap_normal(), source: LaneSource::Skin },
    ];
    let kit = drum_classify::auto_detect_drum_map(&lanes, |_| None);
    kit.validate().unwrap();
    assert!(!kit.rows.is_empty());
}
