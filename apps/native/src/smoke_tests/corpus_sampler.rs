//! Shared `DAWSU_CORPUS` NTFS-fast indexer, seeded PRNG sampler, and minimal `Scratch` stager.
//!
//! Treats `DAWSU_CORPUS` strictly read-only and never touches live osu! `Songs/` folders.

use dawsu_test_support::Scratch;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static CORPUS_INDEX: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// Minimal deterministic SplitMix64 PRNG (zero external dependencies).
#[derive(Clone, Debug)]
pub(crate) struct SeededRng(u64);

impl SeededRng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub(crate) fn gen_range(&mut self, upper: usize) -> usize {
        debug_assert!(upper > 0);
        (self.next_u64() as usize) % upper
    }
}

/// Resolves the sweep seed from `DAWSU_SEED` (decimal or `0x` hex) or derives one from wall clock.
pub(crate) fn resolve_seed() -> u64 {
    if let Ok(raw) = std::env::var("DAWSU_SEED") {
        let trimmed = raw.trim();
        if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X"))
            && let Ok(v) = u64::from_str_radix(hex, 16)
        {
            return v;
        }
        if let Ok(v) = trimmed.parse::<u64>() {
            return v;
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0x5A17_C0DE_u64, |d| d.as_nanos() as u64);
    nanos ^ (u64::from(std::process::id()) << 32)
}

/// Resolves the sample count from `DAWSU_CORPUS_COUNT` (default `5`).
pub(crate) fn resolve_corpus_count() -> usize {
    std::env::var("DAWSU_CORPUS_COUNT")
        .ok()
        .and_then(|raw| raw.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(5)
}

/// Recursively indexes all `.osu` files under `root` using `entry.file_type()` (NTFS-fast:
/// avoids `entry.metadata()` / `$I30` traps and skips symlinks).
pub(crate) fn index_osu_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file()
                && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))
            {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// Returns the cached `DAWSU_CORPUS` `.osu` index, or `None` when `DAWSU_CORPUS` is unset.
pub(crate) fn corpus_index() -> Option<&'static [PathBuf]> {
    let raw = std::env::var("DAWSU_CORPUS").ok()?;
    let root = PathBuf::from(raw.trim());
    if root.as_os_str().is_empty() || !root.is_dir() {
        return None;
    }
    Some(CORPUS_INDEX.get_or_init(|| index_osu_files(&root)).as_slice())
}

/// Deterministically samples up to `count` distinct paths from `pool` using `seed`.
pub(crate) fn sample_paths(pool: &[PathBuf], count: usize, seed: u64) -> Vec<PathBuf> {
    if pool.is_empty() || count == 0 {
        return Vec::new();
    }
    let take = count.min(pool.len());
    let mut indices: Vec<usize> = (0..pool.len()).collect();
    let mut rng = SeededRng::new(seed);
    for i in 0..take {
        let j = i + rng.gen_range(indices.len() - i);
        indices.swap(i, j);
    }
    indices.into_iter().take(take).map(|i| pool[i].clone()).collect()
}

/// Controls what minimal files are staged into `Scratch` alongside the primary `.osu`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StageOptions {
    pub(crate) copy_siblings: bool,
    pub(crate) copy_osb: bool,
    pub(crate) copy_referenced_samples: bool,
}

impl Default for StageOptions {
    fn default() -> Self {
        Self {
            copy_siblings: true,
            copy_osb: false,
            copy_referenced_samples: false,
        }
    }
}

/// Result of staging a read-only corpus mapset into an isolated `Scratch` subfolder.
pub(crate) struct StagedMapset {
    pub(crate) source_osu: PathBuf,
    pub(crate) staged_osu: PathBuf,
    pub(crate) staged_siblings: Vec<PathBuf>,
    pub(crate) dir: PathBuf,
}

/// Copies only the selected `.osu` (and optionally sibling `.osu` diffs, `.osb`, or referenced
/// hitsound samples) into `scratch/sub_dir`. Never copies videos, backgrounds, or unused media.
pub(crate) fn stage_mapset(
    scratch: &Scratch,
    sub_dir: &str,
    source_osu: &Path,
    opts: StageOptions,
) -> StagedMapset {
    let dir = scratch.path(sub_dir);
    fs::create_dir_all(&dir).expect("create staged mapset dir");

    let file_name = source_osu.file_name().expect("source .osu file name");
    let staged_osu = dir.join(file_name);
    fs::copy(source_osu, &staged_osu)
        .unwrap_or_else(|e| panic!("copy primary .osu {}: {e}", source_osu.display()));

    let mut staged_siblings = Vec::new();
    if let Some(parent) = source_osu.parent()
        && let Ok(entries) = fs::read_dir(parent)
    {
        let mut sibling_sources = Vec::new();
        let mut osb_sources = Vec::new();
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_file() {
                continue;
            }
            let p = entry.path();
            if p == source_osu {
                continue;
            }
            if opts.copy_siblings && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) {
                sibling_sources.push(p);
            } else if opts.copy_osb && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osb")) {
                osb_sources.push(p);
            }
        }
        sibling_sources.sort();
        for src in sibling_sources {
            if let Some(name) = src.file_name() {
                let dst = dir.join(name);
                fs::copy(&src, &dst)
                    .unwrap_or_else(|e| panic!("copy sibling .osu {}: {e}", src.display()));
                staged_siblings.push(dst);
            }
        }
        osb_sources.sort();
        for src in osb_sources {
            if let Some(name) = src.file_name() {
                let dst = dir.join(name);
                fs::copy(&src, &dst)
                    .unwrap_or_else(|e| panic!("copy .osb {}: {e}", src.display()));
            }
        }
        if opts.copy_referenced_samples {
            stage_referenced_samples(parent, &dir, &staged_osu);
        }
    }

    StagedMapset {
        source_osu: source_osu.to_path_buf(),
        staged_osu,
        staged_siblings,
        dir,
    }
}

fn stage_referenced_samples(src_root: &Path, dst_root: &Path, osu_path: &Path) {
    let Ok(bytes) = fs::read(osu_path) else {
        return;
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut section = "";
    let mut refs = HashSet::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            section = line;
            continue;
        }
        if section == "[HitObjects]" {
            // Last colon-separated field of the trailing hitSample tuple is optional filename.
            if let Some(last_comma) = line.rsplit(',').next()
                && let Some(file) = last_comma.rsplit(':').next()
            {
                let trimmed = file.trim().trim_matches('"');
                if is_audio_sample_ref(trimmed) {
                    refs.insert(trimmed.to_string());
                }
            }
        } else if section == "[Events]" && (line.starts_with("Sample,") || line.starts_with("5,")) {
            let parts: Vec<&str> = line.split(',').collect();
            if let Some(raw_file) = parts.get(3) {
                let trimmed = raw_file.trim().trim_matches('"');
                if is_audio_sample_ref(trimmed) {
                    refs.insert(trimmed.to_string());
                }
            }
        }
    }
    for rel in refs {
        let rel_path = Path::new(&rel);
        if !is_safe_relative_sample_path(rel_path) {
            continue;
        }
        let src = src_root.join(rel_path);
        if src.is_file() {
            let dst = dst_root.join(rel_path);
            if let Some(parent) = dst.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::copy(&src, &dst);
        }
    }
}

fn is_safe_relative_sample_path(path: &Path) -> bool {
    let mut has_normal = false;
    for comp in path.components() {
        match comp {
            std::path::Component::Normal(_) => has_normal = true,
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => return false,
        }
    }
    has_normal
}

fn is_audio_sample_ref(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    ext.eq_ignore_ascii_case("wav")
        || ext.eq_ignore_ascii_case("ogg")
        || ext.eq_ignore_ascii_case("mp3")
}

/// Formats a copy-pasteable 1-command replay string for a sampled corpus run.
pub(crate) fn replay_hint(seed: u64, count: usize, map: &Path) -> String {
    format!(
        "DAWSU_SEED={seed} DAWSU_CORPUS_COUNT={count} map={}",
        map.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_is_deterministic_and_stages_only_osu_by_default() {
        let scratch = Scratch::new("kittest-sampler");
        let root = scratch.path("fake-corpus");
        let set_a = root.join("1001 Artist - Song A");
        let set_b = root.join("1002 Artist - Song B");
        fs::create_dir_all(&set_a).unwrap();
        fs::create_dir_all(&set_b).unwrap();
        let a1 = set_a.join("Artist - Song A [Normal].osu");
        let a2 = set_a.join("Artist - Song A [Hard].osu");
        let video = set_a.join("video.mp4");
        let bg = set_a.join("bg.jpg");
        let osb = set_a.join("Artist - Song A.osb");
        let b1 = set_b.join("Artist - Song B [Insane].osu");
        fs::write(&a1, "osu file format v14\n").unwrap();
        fs::write(&a2, "osu file format v14\n").unwrap();
        fs::write(&video, vec![0u8; 1024]).unwrap();
        fs::write(&bg, vec![0u8; 512]).unwrap();
        fs::write(&osb, "[Events]\n").unwrap();
        fs::write(&b1, "osu file format v14\n").unwrap();

        let indexed = index_osu_files(&root);
        assert_eq!(indexed, vec![a2.clone(), a1.clone(), b1.clone()]);

        let s1 = sample_paths(&indexed, 2, 42);
        let s2 = sample_paths(&indexed, 2, 42);
        assert_eq!(s1, s2, "same seed must produce identical sample order");
        assert_eq!(s1.len(), 2);
        assert_ne!(s1[0], s1[1]);

        let staged = stage_mapset(&scratch, "staged-a", &a1, StageOptions::default());
        assert!(staged.staged_osu.is_file());
        assert_eq!(staged.staged_siblings.len(), 1);
        assert!(!staged.dir.join("video.mp4").exists(), "never copy videos");
        assert!(!staged.dir.join("bg.jpg").exists(), "never copy backgrounds");
        assert!(!staged.dir.join("Artist - Song A.osb").exists(), "skip .osb by default");

        assert!(is_safe_relative_sample_path(Path::new("kick.wav")));
        assert!(is_safe_relative_sample_path(Path::new("samples/kick.wav")));
        assert!(!is_safe_relative_sample_path(Path::new("../escape.wav")));
        assert!(!is_safe_relative_sample_path(Path::new("/rooted.wav")));
        #[cfg(windows)]
        {
            assert!(!is_safe_relative_sample_path(Path::new(r"\rooted.wav")));
            assert!(!is_safe_relative_sample_path(Path::new(r"C:drive.wav")));
        }
    }
}
