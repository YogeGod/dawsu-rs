use super::corpus_soak::{CORPUS_DIR, corpus_osu_files};
use dawsu_application::{Document, output};
use dawsu_test_support::Scratch;
use std::fs;
use std::path::Path;

fn soak_export_one(source_osu: &Path, idx: usize) -> Result<(), String> {
    let scratch = Scratch::new(&format!("export-soak-{idx}"));
    let root = scratch.path("mapset");
    fs::create_dir_all(&root).map_err(|e| format!("mkdir failed: {e}"))?;
    let source_path = root.join("Artist - Song (Mapper) [Hard].osu");
    let target_path = root.join("Artist - Song (Mapper) [Insane].osu");
    let backups = scratch.path("backups");

    let original_bytes = fs::read(source_osu).map_err(|e| format!("read failed: {e}"))?;
    fs::write(&source_path, &original_bytes).map_err(|e| format!("write source failed: {e}"))?;
    fs::write(&target_path, &original_bytes).map_err(|e| format!("write target failed: {e}"))?;

    let doc = Document::read(&source_path).map_err(|e| format!("Document::read rejected cleanly: {e}"))?;

    let source = output::Source::from_document(&doc);

    // 1. Generate [Hitsounds] difficulty and verify source stays byte-identical.
    let gen_plan = output::generate(&source, &|| false).map_err(|e| format!("output::generate refused cleanly: {e}"))?;
    let generated_path = gen_plan.files[0].path.clone();
    gen_plan.apply(&backups, &|| false).map_err(|e| format!("generate apply failed: {e}"))?;
    if fs::read(&source_path).map_err(|e| format!("re-read source failed: {e}"))? != original_bytes {
        return Err("generate modified source .osu".into());
    }
    Document::read(&generated_path).map_err(|e| format!("reopen generated failed: {e}"))?;

    // 2. Copy to target difficulty and verify target reopens cleanly while source stays byte-identical.
    let copy_plan =
        output::copy(&source, std::slice::from_ref(&target_path), &Default::default(), &|| false).map_err(|e| format!("output::copy refused cleanly: {e}"))?;
    copy_plan.apply(&backups, &|| false).map_err(|e| format!("copy apply failed: {e}"))?;
    if fs::read(&source_path).map_err(|e| format!("re-read source after copy failed: {e}"))? != original_bytes {
        return Err("copy modified source .osu".into());
    }
    Document::read(&target_path).map_err(|e| format!("reopen copied target failed: {e}"))?;

    Ok(())
}

/// Exports at most `most` maps, spread over the whole corpus.
fn soak_export(test: &str, most: usize) {
    let files = corpus_osu_files();
    if files.is_empty() {
        eprintln!("Skipping {test}: corpus not present at {CORPUS_DIR}");
        return;
    }
    let step = (files.len() / most).max(1);
    let mut passed = 0usize;
    let mut rejected = 0usize;
    let mut refused = 0usize;
    let mut failures = Vec::new();

    for (idx, path) in files.iter().step_by(step).take(most).enumerate() {
        match soak_export_one(path, idx) {
            Ok(()) => passed += 1,
            Err(msg) if msg.starts_with("Document::read rejected cleanly:") => rejected += 1,
            Err(msg) if msg.contains("refused cleanly:") => refused += 1,
            Err(msg) => failures.push(format!("{}: {msg}", path.display())),
        }
    }
    let tested = passed + rejected + refused + failures.len();
    eprintln!("{test}: tested={tested}, passed={passed}, rejected={rejected}, refused={refused}, failed={}", failures.len());
    assert!(failures.is_empty(), "{test} failures ({}/{tested}):\n{}", failures.len(), failures.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
    assert!(passed > 0, "all {tested} maps were rejected or refused, so no export was checked");
}

#[test]
fn export_sample_soak_20_maps() {
    soak_export("export_sample_soak_20_maps", 20);
}

#[test]
#[ignore]
fn export_full_soak_all_maps() {
    soak_export("export_full_soak_all_maps", usize::MAX);
}
