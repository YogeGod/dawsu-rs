//! Local comparison with S1. Point the two variables at staged copies and a fresh results directory.
//! cargo test --release -p dawsu-timing --test local -- --ignored --nocapture
use dawsu_foundation::safe_write;
use dawsu_timing::{Line, analyze};
use serde::Serialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Default, Serialize)]
struct Measurement {
    idx: u64,
    frames: usize,
    rate: u32,
    channels: usize,
    lines: Vec<(f64, f64, u8)>,
    pulse: Vec<(f64, f64, u8)>,
    margins: Vec<[f64; 4]>,
    secs: f64,
    attacks: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

fn row(line: Line) -> (f64, f64, u8) {
    (line.time_ms, line.beat_ms, line.meter)
}

fn measure(idx: u64, path: &Path) -> Measurement {
    let mut out = Measurement { idx, ..Measurement::default() };
    let Ok(audio) = dawsu_audio::decode(path) else {
        // Decoder diagnostics can contain the source path.
        out.reason = Some("decode failed".into());
        return out;
    };
    out.channels = audio.channels;
    out.rate = audio.sample_rate;
    out.frames = audio.samples.len() / out.channels;
    // Match the reference timer: exclude decoding and serialization.
    let start = Instant::now();
    let result = analyze(&audio.samples, out.channels, out.rate, &|| false, &|_| {});
    out.secs = start.elapsed().as_secs_f64();
    match result {
        Err(reason) => out.reason = Some(reason),
        Ok(answer) => {
            out.lines = answer.lines.into_iter().map(row).collect();
            out.pulse = answer.pulse.into_iter().map(row).collect();
            out.margins = answer.margins.into_iter().map(|m| [m.start_ms, m.end_ms, m.count, m.phase]).collect();
            out.attacks = answer.attacks.len();
            if out.lines.is_empty() {
                out.reason = Some("no beat found".into());
            }
        }
    }
    out
}

#[test]
#[ignore = "requires staged audio copies and a separate output directory"]
fn measure_local() -> Result<(), Box<dyn std::error::Error>> {
    let input = PathBuf::from(env::var_os("DAWSU_TIMING_INPUT").expect("set DAWSU_TIMING_INPUT")).canonicalize()?;
    let output = PathBuf::from(env::var_os("DAWSU_TIMING_OUTPUT").expect("set DAWSU_TIMING_OUTPUT"));
    fs::create_dir_all(&output)?;
    let output = output.canonicalize()?;
    assert_ne!(input, output, "use a separate results directory");
    let mut files = Vec::new();
    for entry in fs::read_dir(input)? {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_type()?.is_file() {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit()) {
            files.push((stem.parse::<u64>()?, output.join(format!("{stem}.json")), path));
        }
    }
    assert!(!files.is_empty(), "no numbered copies");
    files.sort_by_key(|file| file.0);
    assert!(files.windows(2).all(|pair| pair[0].0 != pair[1].0), "duplicate recording index");
    for (idx, target, path) in files {
        if target.try_exists()? {
            continue;
        }
        let result = measure(idx, &path);
        safe_write::write_new(&target, &serde_json::to_vec(&result)?)?;
        eprintln!("{idx}: {:.3}s, {} lines", result.secs, result.lines.len());
    }
    Ok(())
}
