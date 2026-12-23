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
    objects.lines().filter(|l| !l.trim().is_empty()).map(|l| l.split(',').take(4).collect::<Vec<_>>().join(",")).collect()
}

/// `(time, played volume)` of every moment of a standard `.osu` file.
fn moment_volumes(bytes: &[u8]) -> Vec<(i64, i32)> {
    let file = dawsu_osu_format::OsuFile::read(bytes.to_vec()).file;
    match dawsu_hitsounding::decompile(&file, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(hits) => hits.moments().iter().map(|m| (m.time().ms().round() as i64, m.volume())).collect(),
        _ => panic!("not a standard map"),
    }
}

/// The times of the hit circles of a `.osu` file.
fn circle_times(bytes: &[u8]) -> std::collections::BTreeSet<i64> {
    let file = dawsu_osu_format::OsuFile::read(bytes.to_vec()).file;
    file.hit_objects().iter().filter(|o| matches!(o.kind(), dawsu_osu_format::ObjectKind::Circle)).map(|o| o.time().round() as i64).collect()
}

/// The hitsound difficulty with the own volume (above 5 %) of every hit on a target circle raised
/// by 10 (at most 100), so Copy writes the master's volumes into those circles (slider nodes would
/// need green-line pairs the Impetus difficulty has no room for).
fn louder(bytes: &[u8], circles: &std::collections::BTreeSet<i64>) -> Vec<u8> {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let (head, objects) = text.split_once("[HitObjects]").unwrap();
    let objects: Vec<String> = objects
        .split('\n')
        .map(|line| {
            let mut fields: Vec<String> = line.split(',').map(str::to_string).collect();
            let on_circle = fields.get(2).and_then(|t| t.parse::<f64>().ok()).is_some_and(|t| circles.contains(&(t.round() as i64)));
            if fields.len() >= 6
                && on_circle
                && let Some(last) = fields.last_mut()
            {
                let mut sample: Vec<String> = last.split(':').map(str::to_string).collect();
                if let Some(v) = sample.get_mut(3).and_then(|v| v.parse::<i32>().ok().map(|n| (v, n)))
                    && v.1 > 5
                {
                    *v.0 = (v.1 + 10).min(100).to_string();
                }
                *last = sample.join(":");
            }
            fields.join(",")
        })
        .collect();
    format!("{head}[HitObjects]{}", objects.join("\n")).into_bytes()
}

fn level(points: &[(i64, u32)]) -> VolumeEnvelope {
    VolumeEnvelope::new(points.iter().map(|&(time_ms, volume)| VolumePoint { time_ms, volume, curve: CurveKind::Linear }).collect())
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
        let circles = circle_times(&std::fs::read(fixture("catalyst-impetus-std.osu")).unwrap());
        let source = louder(&std::fs::read(fixture("catalyst-hitsound-diff.osu")).unwrap(), &circles);
        Rig::with_source(name, targets, &source, target_fixture)
    }

    /// Like [`Rig::with`], with the given bytes as the Copy source.
    fn with_source(name: &str, targets: &[&str], source_bytes: &[u8], target_fixture: &str) -> Rig {
        let scratch = Scratch::new(name);
        let folder = scratch.path("Songs/Set");
        std::fs::create_dir_all(&folder).unwrap();
        let source = folder.join("Source.osu");
        std::fs::write(&source, source_bytes).unwrap();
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
        app.shell.data_root = data.clone();
        app.doc_session.project_root = Some(data.join("projects"));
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
        while self.app.jobs.busy {
            self.app.poll();
            assert!(Instant::now() < deadline, "export did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(self.app.shell.error.is_none(), "{:?}", self.app.shell.error);
        assert_eq!(self.app.export_status().write_error, None);
        details
    }
}

fn says(details: &[String], what: &str) -> bool {
    details.iter().any(|d| d.contains(what))
}

/// Pinned before S5b (on b371bb3): the target bytes of one Export with no curves file.
const BEFORE_PLAIN: &str = "6d2cb8523b1bdf86";
/// The same, with a shared and a per-difficulty Scale envelope set.
const BEFORE_SCALE: &str = "fd845940990c4375";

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
    assert_ne!(plain, digest(&std::fs::read(fixture("catalyst-impetus-std.osu")).unwrap()), "Copy changed the target");

    // A curves file with a curve only for a difficulty that is not a target changes nothing.
    let mut rig = Rig::new("volume-export-before-other", &["Target", "Other"]);
    rig.curves(&[(1, level(&[(10_000, 40), (60_000, 90)]))]);
    rig.targets.truncate(1);
    let options = rig.options(true);
    let details = rig.export(&options);
    assert_eq!(digest(&rig.bytes()[0]), BEFORE_PLAIN);
    assert!(!says(&details, "Level curve"), "{details:?}");
}

/// A Level curve over most of the Impetus difficulty.
fn impetus_curve() -> VolumeEnvelope {
    level(&[(10_000, 40), (60_000, 90), (120_000, 30), (180_000, 70)])
}

#[test]
fn export_twice_with_level_curve_is_byte_identical_on_save_pack_sliders() {
    let mut rig = Rig::new("volume-export-three", &["Target"]);
    rig.curves(&[(0, impetus_curve())]);
    let before = rig.bytes().remove(0);
    let options = rig.options(true);
    let mut runs = Vec::new();
    for run in 1..=3 {
        let details = rig.export(&options);
        assert!(says(&details, "Level curve written"), "{details:?}");
        let bytes = rig.bytes().remove(0);
        eprintln!("run {run}: digest {} green lines {}", digest(&bytes), green_lines(&bytes));
        runs.push(bytes);
    }
    eprintln!("before: digest {} green lines {}", digest(&before), green_lines(&before));
    assert_ne!(digest(&runs[0]), BEFORE_PLAIN, "the curve reached the target");
    assert!(runs[0] == runs[1] && runs[1] == runs[2], "Exports 1-3 differ");
}

#[test]
fn export_reads_curves_file_itself_while_overview_hidden() {
    let mut rig = Rig::new("volume-export-hidden", &["Target"]);
    rig.curves(&[(0, impetus_curve())]);
    let file = std::fs::read(rig.curves_path()).unwrap();
    let options = rig.options(true);
    let details = rig.export(&options);
    assert!(says(&details, "Level curve written"), "{details:?}");
    assert_ne!(digest(&rig.bytes()[0]), BEFORE_PLAIN);
    assert_eq!(rig.app.volume_curves().load_state(), CurveLoad::Loading, "the overview never loaded the curves");
    assert_eq!(std::fs::read(rig.curves_path()).unwrap(), file, "Export never writes the curves file");
}

#[test]
fn level_curve_wins_over_shared_and_per_diff_scale_envelopes() {
    let mut scaled = Rig::new("volume-export-level-wins", &["Target"]);
    set_scale_envelopes(&mut scaled);
    scaled.curves(&[(0, impetus_curve())]);
    let options = scaled.options(true);
    let details = scaled.export(&options);
    assert!(says(&details, crate::export::volume_curves::SCALE_SKIPPED), "{details:?}");
    assert!(!says(&details, "Applied master volume curve"), "{details:?}");

    let mut level_only = Rig::new("volume-export-level-only", &["Target"]);
    level_only.curves(&[(0, impetus_curve())]);
    let options = level_only.options(true);
    level_only.export(&options);
    assert_eq!(scaled.bytes(), level_only.bytes(), "no Scale envelope reached the Level target");
}

#[test]
fn apply_volume_envelope_off_skips_level_curves_too() {
    let mut rig = Rig::new("volume-export-off", &["Target"]);
    rig.curves(&[(0, impetus_curve())]);
    let options = rig.options(false);
    let details = rig.export(&options);
    assert!(!says(&details, "Level curve"), "{details:?}");

    let mut plain = Rig::new("volume-export-off-plain", &["Target"]);
    let options = plain.options(false);
    plain.export(&options);
    assert_eq!(rig.bytes(), plain.bytes(), "with the checkbox off, Copy copies volumes and no curve runs");
}

#[test]
fn curve_target_keeps_its_volumes_from_copy() {
    let mut rig = Rig::new("volume-export-keep", &["Target"]);
    // A short span: outside it the curve asks for nothing, so Copy's choice shows there.
    rig.curves(&[(0, level(&[(100_000, 50), (120_000, 50)]))]);
    let before = moment_volumes(&rig.bytes()[0]);
    let options = rig.options(true);
    rig.export(&options);
    let after = moment_volumes(&rig.bytes()[0]);
    assert_eq!(before.len(), after.len());
    let outside = |(t, _): &&(i64, i32)| *t < 99_000 || *t > 121_000;
    let kept: Vec<_> = before.iter().filter(outside).collect();
    let now: Vec<_> = after.iter().filter(outside).collect();
    assert_eq!(kept, now, "Copy kept the curve target's own volumes");
    let inside = after.iter().filter(|(t, _)| (100_000..=120_000).contains(t)).filter(|(_, v)| *v != 50).count();
    assert!(inside * 10 < after.iter().filter(|(t, _)| (100_000..=120_000).contains(t)).count(), "the curve was written");
}

#[test]
fn non_curve_targets_still_get_copied_volumes() {
    let mut rig = Rig::new("volume-export-others", &["Curve", "Plain"]);
    rig.curves(&[(0, impetus_curve())]);
    let before = moment_volumes(&rig.bytes()[1]);
    let options = rig.options(true);
    let details = rig.export(&options);
    assert!(says(&details, "Curve.osu: Level curve written"), "{details:?}");
    assert!(!says(&details, "Plain.osu: Level curve"), "{details:?}");
    let bytes = rig.bytes();
    assert_eq!(digest(&bytes[1]), BEFORE_PLAIN, "the other target is copied as before S5b");
    assert_ne!(moment_volumes(&bytes[1]), before, "Copy wrote the master's volumes into it");
}

#[test]
fn export_target_refused_by_copy_gets_no_curve_and_review_says_so() {
    let mut rig = Rig::with("volume-export-refused", &["Keys"], "../synthetic/mania-4k-holds-keysounds.osu");
    rig.curves(&[(0, level(&[(0, 40), (2_000, 90)]))]);
    let before = rig.bytes();
    let options = rig.options(true);
    let error = rig.preview(&options).expect_err("Copy refuses a mania target");
    assert!(error.contains("Keys.osu"), "{error}");
    assert!(error.ends_with(crate::export::volume_curves::NO_LEVEL_WRITTEN), "{error}");
    assert_eq!(rig.bytes(), before, "nothing was written");

    // A curve only for a difficulty that is not a target leaves the refusal text as before.
    let mut rig = Rig::with("volume-export-refused-other", &["Keys", "Other"], "../synthetic/mania-4k-holds-keysounds.osu");
    rig.curves(&[(1, level(&[(0, 40), (2_000, 90)]))]);
    rig.targets.truncate(1);
    let options = rig.options(true);
    let error = rig.preview(&options).expect_err("Copy refuses a mania target");
    assert!(!error.contains(crate::export::volume_curves::NO_LEVEL_WRITTEN), "{error}");
}

/// A skipped difficulty before it moves neither the curve nor the volumes Copy keeps to another one.
#[test]
fn a_skipped_difficulty_does_not_shift_the_level_curve() {
    let export = |name: &str, with_mania: bool| {
        let mut rig = Rig::new(name, &["Keys", "Target"]);
        let mania = std::fs::read(fixture("../synthetic/mania-4k-holds-keysounds.osu")).unwrap();
        std::fs::write(&rig.targets[0], &mania).unwrap();
        rig.curves(&[(1, impetus_curve())]);
        let mut options = rig.options(true);
        if !with_mania {
            options.targets.remove(0);
        }
        let details = rig.export(&options);
        assert!(says(&details, "Target.osu: Level curve written"), "{details:?}");
        let [keys, target] = <[Vec<u8>; 2]>::try_from(rig.bytes()).unwrap();
        assert!(keys == mania, "the mania difficulty is untouched");
        target
    };
    assert!(export("volume-export-skipped", true) == export("volume-export-not-chosen", false), "the same file with and without the skipped difficulty");
}

#[test]
fn export_with_unreadable_curves_file_uses_no_level_curve_and_says_so() {
    for (name, bytes, says_what) in [
        ("volume-export-corrupt", b"{ not json".to_vec(), "Volume curves file could not be read"),
        ("volume-export-newer", br#"{"version":2,"curves":{"target.osu":{"points":[]}}}"#.to_vec(), "saved by a newer dawsu!"),
    ] {
        let mut rig = Rig::new(name, &["Target"]);
        rig.raw_curves(&bytes);
        let options = rig.options(true);
        rig.preview(&options).unwrap();
        let notes = rig.app.export_status().preview.unwrap().plan.volume_notes.clone();
        assert!(notes.len() == 1 && says(&notes, says_what), "the window warns: {notes:?}");
        let exported = crate::output::Exported::of(&rig.app.export_status().preview.unwrap().plan, 0);
        assert!(says(&exported.notes(), says_what), "and so does the message after Ctrl+S: {exported:?}");
        let details = rig.export(&options);
        assert!(says(&details, says_what), "{details:?}");
        assert!(says(&details, crate::export::volume_curves::NO_LEVELS), "{details:?}");
        assert_eq!(digest(&rig.bytes()[0]), BEFORE_PLAIN, "no Level curve, and Copy copied volumes");
        assert_eq!(std::fs::read(rig.curves_path()).unwrap(), bytes, "never renamed or rewritten");
        let projects = rig.curves_path().parent().unwrap().to_path_buf();
        assert_eq!(std::fs::read_dir(projects).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("corrupt")).count(), 0);
    }
}

#[test]
fn export_with_level_curve_never_adds_moves_or_removes_objects() {
    let mut rig = Rig::new("volume-export-objects", &["Target"]);
    rig.curves(&[(0, impetus_curve())]);
    let before = objects(&rig.bytes()[0]);
    let options = rig.options(true);
    rig.export(&options);
    assert_eq!(objects(&rig.bytes()[0]), before);
}

/// `normalSet:additionSet:index` of every hit object, in file order.
fn object_sets(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let objects = text.split_once("[HitObjects]").map_or("", |(_, rest)| rest);
    objects.lines().filter(|l| !l.trim().is_empty()).map(|l| l.rsplit(',').next().unwrap_or("").split(':').take(3).collect::<Vec<_>>().join(":")).collect()
}

/// The same `.osu` file with every hit object's `normalSet:additionSet:index` set to `0:0:0`
/// (volume and file name kept), so sample-set Copy has to write every hit's sets back.
fn without_sets(bytes: &[u8]) -> Vec<u8> {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let (head, objects) = text.split_once("[HitObjects]").unwrap();
    let objects: Vec<String> = objects
        .split('\n')
        .map(|line| {
            let mut fields: Vec<String> = line.split(',').map(str::to_string).collect();
            if fields.len() >= 6
                && let Some(last) = fields.last_mut()
            {
                let mut sample: Vec<String> = last.split(':').map(str::to_string).collect();
                for field in sample.iter_mut().take(3) {
                    "0".clone_into(field);
                }
                *last = sample.join(":");
            }
            fields.join(",")
        })
        .collect();
    format!("{head}[HitObjects]{}", objects.join("\n")).into_bytes()
}

/// Three Exports with the default Copy options (sample sets copied too) from `master` (volumes
/// raised on circles) into a target with the master's hits but no object sample sets, so Copy
/// refuses nothing and must write every hit's sets back: sample-set Copy must not fight the
/// curve's green lines. Returns `(target before, the three runs)`.
fn three_default_exports(name: &str, master_fixture: &str, curve: VolumeEnvelope) -> (Vec<u8>, Vec<Vec<u8>>) {
    let master = std::fs::read(fixture(master_fixture)).unwrap();
    let circles = circle_times(&master);
    let mut rig = Rig::with_source(name, &["Target"], &louder(&master, &circles), master_fixture);
    std::fs::write(&rig.targets[0], without_sets(&master)).unwrap();
    rig.curves(&[(0, curve.clone())]);
    let before = rig.bytes().remove(0);
    assert_ne!(object_sets(&before), object_sets(&master), "the target starts without the master's sets");
    let options = crate::ExportOptions {
        targets: rig.targets.clone(),
        apply_volume_envelope: true,
        copy: dawsu_hitsounding::copy::CopyOptions::default(),
        ..crate::ExportOptions::default()
    };
    assert!(options.copy.copy_sample_sets && options.copy.copy_volumes, "the default Copy copies sets and volumes");
    let mut runs = Vec::new();
    for run in 1..=3 {
        let details = rig.export(&options);
        assert!(says(&details, "Level curve written"), "{details:?}");
        let bytes = rig.bytes().remove(0);
        eprintln!("{name} run {run}: digest {} green lines {}", digest(&bytes), green_lines(&bytes));
        runs.push(bytes);
    }
    eprintln!("{name} before: digest {} green lines {}", digest(&before), green_lines(&before));
    assert_ne!(runs[0], before, "the curve reached the target");
    assert_ne!(object_sets(&runs[0]), object_sets(&before), "sample-set Copy wrote the master's sets");

    // Control: the same Export with sample-set Copy off gives other bytes, so the runs above
    // really had sample-set Copy and the Level curve on the same green lines.
    let mut control = Rig::with_source(&format!("{name}-control"), &["Target"], &louder(&master, &circles), master_fixture);
    std::fs::write(&control.targets[0], &before).unwrap();
    control.curves(&[(0, curve)]);
    let mut off = options.clone();
    off.targets = control.targets.clone();
    off.copy.copy_sample_sets = false;
    control.export(&off);
    assert_ne!(control.bytes().remove(0), runs[0], "sample-set Copy changed the Export");
    (before, runs)
}

#[test]
fn export_three_times_with_level_curve_and_default_copy_is_byte_identical_on_circles() {
    let curve = level(&[(10_000, 40), (80_000, 90), (160_000, 30), (300_000, 70)]);
    let (before, runs) = three_default_exports("volume-export-three-default-circles", "catalyst-hitsound-diff.osu", curve);
    assert!(green_lines(&runs[0]) > green_lines(&before), "the curve added green lines");
    assert!(runs[0] == runs[1] && runs[1] == runs[2], "Exports 1-3 differ");
}

#[test]
fn export_three_times_with_level_curve_and_default_copy_is_byte_identical_on_sliders() {
    let (before, runs) = three_default_exports("volume-export-three-default-sliders", "catalyst-impetus-std.osu", impetus_curve());
    assert_ne!(green_lines(&runs[0]), 0, "{}", green_lines(&before));
    assert!(runs[0] == runs[1] && runs[1] == runs[2], "Exports 1-3 differ");
}
