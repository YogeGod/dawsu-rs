//! P3-05 S5b: the Export hook for Level curves (`export/volume_curves.rs`) and Copy's per-target
//! "keep volumes" list (OD11-A). Copied save-pack fixtures in a scratch folder only.

use super::*;
use crate::mapset_overview::volume_curves::{CurveLoad, storage_path};
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};

const OWNER: &str = "../../tests/fixtures/save-pack/owner";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(OWNER).join(name)
}

/// FNV-1a 64: a stable digest for pinning bytes in a test.
fn digest(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Green lines in a `.osu` file.
fn green_lines(bytes: &[u8]) -> usize {
    let file = dawsu_osu_format::OsuFile::read(bytes.to_vec()).file;
    file.timing_points().iter().filter(|tp| !tp.uninherited()).count()
}

/// `(x, y, time, type)` of every hit object, in file order.
fn objects(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let objects = text.split_once("[HitObjects]").map_or("", |(_, rest)| rest);
    objects
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split(',').take(4).collect::<Vec<_>>().join(","))
        .collect()
}

/// `(time, played volume)` of every moment of a standard `.osu` file.
fn moment_volumes(bytes: &[u8]) -> Vec<(i64, i32)> {
    let file = dawsu_osu_format::OsuFile::read(bytes.to_vec()).file;
    match dawsu_hitsounding::decompile(&file, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(hits) => {
            hits.moments().iter().map(|m| (m.time().ms().round() as i64, m.volume())).collect()
        }
        _ => panic!("not a standard map"),
    }
}

fn level(points: &[(i64, u32)]) -> VolumeEnvelope {
    VolumeEnvelope::new(
        points.iter().map(|&(time_ms, volume)| VolumePoint { time_ms, volume, curve: CurveKind::Linear }).collect(),
    )
}

/// A mapset folder in a scratch dir: the hitsound difficulty as the Copy source and copies of
/// the Impetus difficulty (sliders, node volumes on green lines) as targets.
struct Rig {
    scratch: Scratch,
    folder: PathBuf,
    targets: Vec<PathBuf>,
    app: Application,
}

impl Rig {
    fn new(name: &str, targets: &[&str]) -> Rig {
        Rig::with(name, targets, "catalyst-impetus-std.osu")
    }

    fn with(name: &str, targets: &[&str], target_fixture: &str) -> Rig {
        let scratch = Scratch::new(name);
        let folder = scratch.path("Songs/Set");
        std::fs::create_dir_all(&folder).unwrap();
        let source = folder.join("Source.osu");
        std::fs::copy(fixture("catalyst-hitsound-diff.osu"), &source).unwrap();
        let targets: Vec<PathBuf> = targets
            .iter()
            .map(|t| {
                let path = folder.join(format!("{t}.osu"));
                std::fs::copy(fixture(target_fixture), &path).unwrap();
                path.canonicalize().unwrap()
            })
            .collect();
        let folder = folder.canonicalize().unwrap();
        let mut app = Application::headless();
        // Shared Base, curves, backups and receipts stay in the scratch folder.
        let data = scratch.path("data");
        app.data_root = data.clone();
        app.project_root = Some(data.join("projects"));
        open(&mut app, source.canonicalize().unwrap());
        Rig { scratch, folder, targets, app }
    }

    fn curves_path(&self) -> PathBuf {
        storage_path(&self.scratch.path("data").join("projects"), &self.folder)
    }

    /// Writes the curves file Export reads (version 1), keyed by target file name.
    fn curves(&self, curves: &[(usize, VolumeEnvelope)]) {
        let map: serde_json::Map<String, serde_json::Value> = curves
            .iter()
            .map(|(i, env)| {
                let key = self.targets[*i].file_name().unwrap().to_string_lossy().to_lowercase();
                (key, serde_json::to_value(env).unwrap())
            })
            .collect();
        self.raw_curves(&serde_json::to_vec(&serde_json::json!({ "version": 1, "curves": map })).unwrap());
    }

    fn raw_curves(&self, bytes: &[u8]) {
        let path = self.curves_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn options(&self, apply: bool) -> crate::ExportOptions {
        crate::ExportOptions {
            targets: self.targets.clone(),
            apply_volume_envelope: apply,
            // Copy volumes, not sample sets: with sets, Copy refuses 14 Impetus hits (lookup windows).
            copy: dawsu_hitsounding::copy::CopyOptions { copy_sample_sets: false, ..Default::default() },
            ..crate::ExportOptions::default()
        }
    }

    fn bytes(&self) -> Vec<Vec<u8>> {
        self.targets.iter().map(|p| std::fs::read(p).unwrap()).collect()
    }

    /// Previews until current; the preview's review lines, or the preview's error.
    fn preview(&mut self, options: &crate::ExportOptions) -> Result<(u64, Vec<String>), String> {
        for _ in 0..20 {
            self.app.request_export_preview(options.clone()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                self.app.poll();
                let status = self.app.export_status();
                if !status.running && !status.waiting {
                    break;
                }
                assert!(Instant::now() < deadline, "preview did not finish");
                std::thread::sleep(Duration::from_millis(5));
            }
            if !self.app.export_status().stale {
                break;
            }
        }
        let status = self.app.export_status();
        if let Some(error) = status.error {
            return Err(error.to_string());
        }
        let preview = status.preview.expect("a finished preview");
        Ok((preview.id, preview.plan.details.clone()))
    }

    /// One Export: preview, then write with backups inside the scratch folder. The review lines.
    fn export(&mut self, options: &crate::ExportOptions) -> Vec<String> {
        let (id, details) = self.preview(options).unwrap();
        let backups = self.scratch.path("backups");
        self.app.run_export_in(id, backups).unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.app.busy {
            self.app.poll();
            assert!(Instant::now() < deadline, "export did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(self.app.error.is_none(), "{:?}", self.app.error);
        assert_eq!(self.app.export_status().write_error, None);
        details
    }
}

fn says(details: &[String], what: &str) -> bool {
    details.iter().any(|d| d.contains(what))
}

/// Pinned before S5b (on b371bb3): the target bytes of one Export with no curves file.
const BEFORE_PLAIN: &str = "9b53e81f2aa44b8b";
/// The same, with a shared and a per-difficulty Scale envelope set.
const BEFORE_SCALE: &str = "96845ff01c4c35c2";

fn set_scale_envelopes(rig: &mut Rig) {
    rig.app.shared_base_set_volume_envelope(None, level(&[(0, 50)])).unwrap();
    let name = rig.targets[0].file_name().unwrap().to_string_lossy().to_lowercase();
    rig.app.shared_base_set_volume_envelope(Some(&name), level(&[(0, 70), (100_000, 40)])).unwrap();
}

#[test]
fn export_without_level_curve_is_byte_identical_to_before() {
    let mut rig = Rig::new("volume-export-before-plain", &["Target"]);
    let options = rig.options(true);
    rig.export(&options);
    let plain = digest(&rig.bytes()[0]);

    let mut rig = Rig::new("volume-export-before-scale", &["Target"]);
    set_scale_envelopes(&mut rig);
    let options = rig.options(true);
    rig.export(&options);
    let scale = digest(&rig.bytes()[0]);
    eprintln!("plain {plain} scale {scale}");
    assert_eq!(plain, BEFORE_PLAIN);
    assert_eq!(scale, BEFORE_SCALE);
}
