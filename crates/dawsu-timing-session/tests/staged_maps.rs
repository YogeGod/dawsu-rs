//! Local oracle inputs only. Each run keeps its source copies, outputs and reports.
mod common;

use dawsu_osu_format::OsuFile;
use dawsu_timing_session::Edit;
use serde_json::{Value, json};
use std::{
    error::Error,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

// Each parent has already been checked. Reject links and Windows junctions
// before traversing a child, even if they point elsewhere inside the run.
fn checked(path: PathBuf, directory: bool) -> Result<PathBuf> {
    let m = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err("reparse point in staged input or output".into());
        }
    }
    let expected_type = if directory { m.is_dir() } else { m.is_file() };
    if !expected_type || path.canonicalize()? != path {
        return Err(format!("expected a plain local path at {}", path.display()).into());
    }
    Ok(path)
}

fn counts(file: &OsuFile) -> Value {
    let points = file.timing_points();
    let red = points.iter().filter(|p| p.uninherited()).count();
    json!({"red": red, "green": points.len() - red, "objects": file.hit_objects_shared().len()})
}

fn exercise(input: PathBuf, out: &Path, report: &mut Value) -> Result<()> {
    let input = checked(input, true)?;
    let source = checked(input.join("test.osu"), false)?;
    if source.metadata()?.len() > 16 * 1024 * 1024 {
        return Err("map exceeds the session size limit".into());
    }
    let file = OsuFile::read(fs::read(&source)?).file;
    report["src"] = counts(&file);
    let name = file.general("AudioFilename").ok_or("missing AudioFilename")?;
    // Match a real directory entry. Never use a map-supplied path for I/O.
    let audio = fs::read_dir(&input)?
        .filter_map(|e| e.ok())
        .find(|e| e.file_name().to_str().is_some_and(|s| s.eq_ignore_ascii_case(&name)))
        .ok_or("stage the referenced audio beside test.osu")?;
    let audio_path = checked(audio.path(), false)?;
    if dawsu_audio::AudioCodec::from_path(&audio_path).is_none() {
        return Err("expected a local audio file".into());
    }
    let map = out.join("test.osu");
    File::create_new(&map)?.write_all(file.original_bytes())?;
    io::copy(&mut File::open(audio_path)?, &mut File::create_new(out.join(audio.file_name()))?)?;
    let mut session = common::open(&out.join("profile"), &map)?;
    session.edit(Edit::Shift { delta_ms: 14 });
    if let Some(reason) = session.error.take() {
        return Err(reason.into());
    }
    let target = out.join("timing.osu");
    common::save(&mut session, &target)?;
    let parsed = OsuFile::read(fs::read(target)?);
    report["dst"] = counts(&parsed.file);
    if !parsed.warnings.is_empty() || report["src"]["objects"] != report["dst"]["objects"] || report["src"]["red"] != report["dst"]["red"] {
        return Err("readback warnings or changed object/red count".into());
    }
    Ok(())
}

#[test]
#[ignore = "requires disposable DAWSU_TIMING_STAGED/inputs/<numeric id>/test.osu and local audio"]
fn exercise_staged_maps() -> Result<()> {
    let supplied = PathBuf::from(std::env::var_os("DAWSU_TIMING_STAGED").ok_or("set DAWSU_TIMING_STAGED to an absolute scratch folder")?);
    if !supplied.is_absolute() || supplied.parent().is_none() {
        return Err("expected an absolute scratch folder below the drive root".into());
    }
    let root = supplied.canonicalize()?;
    let inputs = checked(root.join("inputs"), true)?;
    let outputs = root.join("outputs");
    if let Err(e) = fs::create_dir(&outputs)
        && e.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    let outputs = checked(outputs, true)?;
    let run = outputs.join(format!("run-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()));
    fs::create_dir(&run)?;
    println!("Outputs in {}", run.display());
    let temp = run.join("pamuso");
    fs::create_dir(&temp)?;
    dawsu_osu_format::set_temp_folder(temp);
    let mut total = 0;
    let mut failed = 0;
    for entry in fs::read_dir(inputs)? {
        let entry = entry?;
        let id = entry.file_name();
        let Some(id) = id.to_str().filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())) else { continue };
        total += 1;
        let out = run.join(id);
        fs::create_dir(&out)?;
        let mut report = json!({"id": id, "src": null, "dst": null, "delta_ms": 14, "outcome": "saved"});
        if let Err(error) = exercise(entry.path(), &out, &mut report) {
            report["reason"] = json!(error.to_string());
            if out.join("timing.osu").try_exists()? {
                failed += 1;
                report["outcome"] = json!("failed");
            } else {
                report["outcome"] = json!("refused");
            }
        }
        writeln!(File::create_new(out.join("report.json"))?, "{report}")?;
        println!("{report}");
    }
    assert!(total > 0, "no numeric staged cases found");
    assert_eq!(failed, 0, "inspect the saved files and reports");
    Ok(())
}
