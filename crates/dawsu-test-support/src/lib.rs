//! Test-only helpers (ADR 0039): where the shared test files are, and scratch folders.
//! Only tests use this crate; it is not a module of the module map and never ships.

pub mod osu_db;
pub mod rust_source;

use std::fs;

/// serde_json for the tests that read the oracle's results (ADR 0040).
pub use serde_json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// The root of the dawsu-rs workspace.
pub fn workspace_root() -> PathBuf {
    // Prefer runtime CARGO_MANIFEST_DIR (set by Cargo for the active checkout) so a shared
    // CARGO_TARGET_DIR across throwaway worktrees never reads fixtures from a deleted checkout.
    let start = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    for dir in start.ancestors() {
        if dir.join("Cargo.toml").is_file() && dir.join("crates").join("dawsu-test-support").is_dir() {
            return dir.canonicalize().expect("workspace root");
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").canonicalize().expect("workspace root")
}

/// `tests/fixtures/save-pack/` (ADR 0033). Tests read it and never write to it.
pub fn save_pack_dir() -> PathBuf {
    workspace_root().join("tests").join("fixtures").join("save-pack")
}

/// Every `.osu` file of the save pack as (name relative to the pack, path), sorted by name.
pub fn save_pack_files() -> Vec<(String, PathBuf)> {
    let root = save_pack_dir();
    let mut out = Vec::new();
    for group in ["owner", "synthetic"] {
        for entry in fs::read_dir(root.join(group)).expect("save pack folder") {
            let path = entry.expect("save pack entry").path();
            if path.extension().is_some_and(|e| e == "osu") {
                let name = format!("{group}/{}", path.file_name().unwrap().to_string_lossy());
                out.push((name, path));
            }
        }
    }
    out.sort();
    out
}

/// One save-pack file's bytes, by its name relative to the pack (`owner/catalyst-impetus-std.osu`).
pub fn save_pack_bytes(name: &str) -> Vec<u8> {
    fs::read(save_pack_dir().join(name)).unwrap_or_else(|e| panic!("save pack file {name}: {e}"))
}

/// `tests/fixtures/oracle-cases/`: hand-made maps for the lazer oracle (ADR 0039).
pub fn oracle_cases_dir() -> PathBuf {
    workspace_root().join("tests").join("fixtures").join("oracle-cases")
}

/// Every `.osu` file of the hand-made oracle cases as (name, path), sorted by name.
pub fn oracle_case_files() -> Vec<(String, PathBuf)> {
    osu_files(&oracle_cases_dir())
}

/// The local corpus (not committed), whose folder `DAWSU_CORPUS` names: its `.osu` files as
/// (name, path), sorted by name. `None`, with a note, when the variable is not set.
pub fn corpus_files() -> Option<Vec<(String, PathBuf)>> {
    let Ok(corpus) = std::env::var("DAWSU_CORPUS") else {
        eprintln!("skipped: DAWSU_CORPUS is not set");
        return None;
    };
    Some(osu_files(Path::new(&corpus)))
}

/// The `.osu` files in `dir` itself as (name, path), sorted by name.
pub fn osu_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "osu"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), p))
        .collect();
    out.sort();
    out
}

/// The names of everything in `dir` itself, sorted.
pub fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// `tests/fixtures/lazer-oracle/`: the lazer oracle's committed results (ADRs 0026, 0039).
pub fn oracle_results_dir() -> PathBuf {
    workspace_root().join("tests").join("fixtures").join("lazer-oracle")
}

/// The lazer oracle's result for one input map, checked against that map's bytes: the header
/// must name the same SHA-256, so a result never silently belongs to another version of the map.
/// `group` is the input folder's name (`save-pack` or `oracle-cases`).
pub fn oracle_result(results_dir: &Path, group: &str, name: &str, input: &[u8]) -> serde_json::Value {
    let path = results_dir.join(group).join(format!("{name}.json"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("oracle result {}: {e}", path.display()));
    let value: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("oracle result {}: {e}", path.display()));
    let recorded = value["header"]["input_sha256"].as_str().unwrap_or_default();
    assert_eq!(recorded, sha256_hex(input), "the oracle result {} was made from different bytes; run the lazer oracle again", path.display());
    value
}

pub use dawsu_foundation::digest::sha256_hex;

/// A 16-bit WAV file. With more than one channel, `samples` holds one sample of each in turn.
pub fn wav16(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let mut wav = wav_header(1, sample_rate, channels, 16, samples.len() as u32 * 2);
    wav.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    wav
}

/// The 44 bytes before the samples of a WAV file. `format` is 1 for whole numbers and 3 for floats.
pub fn wav_header(format: u16, sample_rate: u32, channels: u16, bits: u16, data_bytes: u32) -> Vec<u8> {
    let frame = channels * (bits / 8);
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data_bytes).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0");
    wav.extend(format.to_le_bytes());
    wav.extend(channels.to_le_bytes());
    wav.extend(sample_rate.to_le_bytes());
    wav.extend((sample_rate * u32::from(frame)).to_le_bytes());
    wav.extend(frame.to_le_bytes());
    wav.extend(bits.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data_bytes.to_le_bytes());
    wav
}

/// The smallest FLAC file: only its STREAMINFO block, which names the format and the length, and no audio.
pub fn minimal_flac(sample_rate: u32, channels: u16, bits: u16, total_samples: u64) -> Vec<u8> {
    let mut flac = b"fLaC".to_vec();
    // The last metadata block (0x80), STREAMINFO (0x00), 34 bytes long.
    flac.extend([0x80, 0, 0, 34]);
    // The smallest and the largest block have 4096 samples, the size of a frame is not known.
    flac.extend(4096u16.to_be_bytes());
    flac.extend(4096u16.to_be_bytes());
    flac.extend([0; 6]);
    // Sample rate (20 bits), channels - 1 (3 bits), bits - 1 (5 bits), samples (36 bits).
    let packed = (u64::from(sample_rate) << 44) | (u64::from(channels - 1) << 41) | (u64::from(bits - 1) << 36) | total_samples;
    flac.extend(packed.to_be_bytes());
    // No MD5 signature.
    flac.extend([0; 16]);
    flac
}

/// A `.vst3` bundle in `root` whose `moduleinfo.json` names one instrument (no sidecar needed).
pub fn moduleinfo_bundle(root: &Path, name: &str) -> PathBuf {
    let bundle = root.join(format!("{name}.vst3"));
    fs::create_dir_all(bundle.join("Contents").join("Resources")).unwrap();
    #[cfg(target_os = "windows")]
    let inner = bundle.join("Contents").join("x86_64-win").join(format!("{name}.vst3"));
    #[cfg(target_os = "macos")]
    let inner = bundle.join("Contents").join("MacOS").join(name);
    #[cfg(all(unix, not(target_os = "macos")))]
    let inner = bundle.join("Contents").join("x86_64-linux").join(format!("{name}.so"));
    fs::create_dir_all(inner.parent().unwrap()).unwrap();
    fs::write(&inner, b"bin").unwrap();
    let info = serde_json::json!({
        "Factory Info": { "Vendor": "Test Audio" },
        "Classes": [{ "CID": "0123456789ABCDEF0123456789ABCDEF", "Category": "Audio Module Class", "Name": name, "Sub Categories": ["Instrument"] }]
    });
    fs::write(bundle.join("Contents").join("Resources").join("moduleinfo.json"), info.to_string()).unwrap();
    bundle
}

/// The difficulty in the folder that [`ranked_copy`] makes.
pub const RANKED_SOURCE: &str = "Artist - Song (Mapper) [Hard].osu";

/// A mapset folder with a copy of the ranked-style fixture (stacked additions, volume and index
/// changes, a slider, a spinner and a custom file name) and the custom samples it names.
pub fn ranked_copy(scratch: &Scratch) -> PathBuf {
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    let fixture = workspace_root().join("tests").join("fixtures").join("hs-diff-no-mixes").join(RANKED_SOURCE);
    fs::copy(&fixture, folder.join(RANKED_SOURCE)).unwrap();
    for name in ["soft-hitnormal.wav", "soft-hitwhistle.wav", "soft-hitclap.wav", "soft-hitnormal2.wav", "soft-hitwhistle2.wav", "clap-custom.wav"] {
        fs::write(folder.join(name), wav16(48_000, 1, &[0x4000])).unwrap();
    }
    folder
}

static NEXT: AtomicU32 = AtomicU32::new(0);

/// dawsu!'s data folder for a test whose mapset is the scratch folder itself: beside it, as in use.
/// Inside it, the folder watch takes dawsu!'s own stored samples for new sounds of the map. It goes
/// away with the scratch folder.
pub fn data_beside(mapset: &Path) -> PathBuf {
    let mut name = mapset.file_name().expect("a scratch folder").to_owned();
    name.push("-data");
    mapset.with_file_name(name)
}

/// A fresh folder for one test in the system's temporary folder, removed when dropped.
/// Tests run in parallel, so every scratch folder is unique.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Scratch {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("dawsu-test-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(data_beside(&dir));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch folder");
        // The folder's real spelling: the temporary folder may be a short name (`RUNNER~1` on a
        // Windows CI runner) or a link (`/var` -> `/private/var` on macOS), and the app resolves the
        // paths it opens, so a test that seeds data by path must use the same spelling.
        let dir = dir.canonicalize().map(|real| dawsu_foundation::path::plain_os_path(&real)).unwrap_or(dir);
        Scratch(dir)
    }

    pub fn dir(&self) -> &Path {
        &self.0
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(data_beside(&self.0));
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-test-support/unit/lib.rs"]
mod tests;
