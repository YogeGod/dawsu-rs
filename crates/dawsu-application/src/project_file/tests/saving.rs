//! Putting the finished file in place: a step that fails keeps the old file.

use super::*;
use dawsu_foundation::safe_write::WriteOutcome;

struct Case {
    scratch: Scratch,
    here: Computer,
    map: PathBuf,
    target: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let (here, map) = (Computer::new(&scratch, "here"), mapset(&scratch));
        std::fs::create_dir_all(scratch.path("Projects")).unwrap();
        let target = scratch.path("Projects/Song.dawsuhs");
        Self { scratch, here, map, target }
    }

    fn save_with(&self, target: &Path, expected: &Expected, cancel: &dyn Fn() -> bool) -> Result<(Packed, WriteOutcome), String> {
        let request = PackRequest { map: &self.map, roots: self.here.roots(), open_keysounds: None, origin: None, plugins: &[] };
        save_project(&request, target, expected, &self.scratch.path("backups"), cancel, &mut |_, _| {})
    }

    fn save(&self, expected: &Expected) -> Result<(Packed, WriteOutcome), String> {
        self.save_with(&self.target, expected, RUN)
    }

    /// The project folder holds the target with these bytes and nothing else.
    fn unchanged(&self, bytes: &[u8]) {
        assert_eq!(tree(&self.scratch.path("Projects")), BTreeMap::from([("Song.dawsuhs".to_owned(), bytes.to_vec())]));
    }
}

#[test]
fn each_save_keeps_the_five_versions_before_it() {
    let case = Case::new("project-save-five");
    let mut ids = Vec::new();
    let mut expected = Expected::Anything;
    for _ in 0..7 {
        let (packed, outcome) = case.save(&expected).unwrap();
        assert_eq!(outcome, WriteOutcome::Saved { warnings: vec![] });
        assert_eq!(save_id(&case.target).unwrap(), packed.save_id);
        expected = Expected::Save(packed.save_id.clone());
        ids.push(packed.save_id);
    }
    let backups = scratch_files(&case.scratch.path("backups"));
    let mut kept: Vec<String> = backups.iter().map(|path| save_id(path).unwrap()).collect();
    kept.sort();
    let mut before = ids[1..6].to_vec();
    before.sort();
    assert_eq!(kept, before);
}

fn scratch_files(dir: &Path) -> Vec<PathBuf> {
    tree(dir).into_keys().map(|name| dir.join(name)).collect()
}

#[test]
fn a_file_from_another_save_is_not_replaced() {
    let case = Case::new("project-save-changed");
    let (first, _) = case.save(&Expected::Anything).unwrap();
    case.save(&Expected::Save(first.save_id.clone())).unwrap();
    let now = std::fs::read(&case.target).unwrap();
    assert_eq!(case.save(&Expected::Save(first.save_id.clone())).unwrap().1, WriteOutcome::ChangedOnDisk);
    case.unchanged(&now);
    // Something else under the name, for example a file a cloud program is still writing.
    std::fs::write(&case.target, b"half a file").unwrap();
    assert_eq!(case.save(&Expected::Save(first.save_id.clone())).unwrap().1, WriteOutcome::ChangedOnDisk);
    case.unchanged(b"half a file");
    // Gone: there is nothing to lose, so the project is written again.
    std::fs::remove_file(&case.target).unwrap();
    assert!(matches!(case.save(&Expected::Save(first.save_id)).unwrap().1, WriteOutcome::Saved { .. }));
}

#[test]
fn a_stop_at_any_moment_keeps_the_old_file() {
    let case = Case::new("project-save-stop");
    case.save(&Expected::Anything).unwrap();
    let old = std::fs::read(&case.target).unwrap();
    let calls = std::cell::Cell::new(0usize);
    case.save_with(&case.target, &Expected::Anything, &|| {
        calls.set(calls.get() + 1);
        false
    })
    .unwrap();
    std::fs::write(&case.target, &old).unwrap();
    let total = calls.get();
    assert!(total > 10, "packing and reading back both ask");
    for at in [1, total / 3, total / 2, total] {
        let n = std::cell::Cell::new(0);
        let stopped = case.save_with(&case.target, &Expected::Anything, &|| {
            n.set(n.get() + 1);
            n.get() >= at
        });
        assert_eq!(stopped.unwrap_err(), "Cancelled.", "at {at} of {total}");
        case.unchanged(&old);
    }
}

#[test]
fn a_failed_backup_or_an_unreadable_record_keeps_the_old_file() {
    let case = Case::new("project-save-fails");
    case.save(&Expected::Anything).unwrap();
    let old = std::fs::read(&case.target).unwrap();
    std::fs::write(case.scratch.path("backups"), b"in the way").unwrap();
    assert!(case.save(&Expected::Anything).is_err());
    case.unchanged(&old);
    std::fs::remove_file(case.scratch.path("backups")).unwrap();

    let folder = case.map.parent().unwrap().canonicalize().unwrap();
    let base = stores::MapsetStore::SharedBase.path(&case.here.roots(), &folder);
    stores::create(&base, b"{ damaged").unwrap();
    let error = case.save(&Expected::Anything).unwrap_err();
    assert!(error.contains("so nothing was saved"), "{error}");
    case.unchanged(&old);
}

/// A record that packs but that Open refuses would only show when the work is needed again.
#[test]
fn a_project_that_could_not_be_opened_again_is_not_saved() {
    let case = Case::new("project-save-unopenable");
    case.save(&Expected::Anything).unwrap();
    let old = std::fs::read(&case.target).unwrap();
    let sha256 = dawsu_foundation::digest::sha256_hex(b"sound");
    stores::create(&case.here.data.join("pending-samples").join(format!("{sha256}.wav")), b"sound").unwrap();
    case.here.save_session(&case.map, |s| {
        s.pending_samples = Some(vec![crate::pending::PendingSample { name: "sub/soft-hitclap5.wav".into(), sha256: sha256.clone() }]);
    });
    let error = case.save(&Expected::Anything).unwrap_err();
    assert!(error.contains("so nothing was saved"), "{error}");
    case.unchanged(&old);
}

#[cfg(windows)]
#[test]
fn a_target_another_program_holds_keeps_the_old_file() {
    use std::os::windows::fs::OpenOptionsExt;
    let case = Case::new("project-save-held");
    case.save(&Expected::Anything).unwrap();
    let old = std::fs::read(&case.target).unwrap();
    // Reading and writing are shared, renaming is not, as a virus scanner can hold a file.
    let held = std::fs::OpenOptions::new().read(true).share_mode(3).open(&case.target).unwrap();
    let result = case.save(&Expected::Anything);
    drop(held);
    assert!(result.is_err());
    case.unchanged(&old);
}

/// Run by hand: `cargo test -p dawsu-application --lib measure_a_300_mb_project -- --ignored --nocapture`.
/// The process's peak memory must stay far under the size of the project.
#[test]
#[ignore = "a measurement with 300 MB of files"]
fn measure_a_300_mb_project() {
    let case = Case::new("project-measure");
    let folder = case.map.parent().unwrap();
    // Noise, the worst case for compressing, written in small parts so the peak is not the test's own.
    let mut state = 1u64;
    let mut noise = |name: &str, megabytes: usize| {
        let mut file = std::fs::File::create(folder.join(name)).unwrap();
        for _ in 0..megabytes * 16 {
            let part: Vec<u8> = std::iter::repeat_with(|| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                (state >> 33) as u8
            })
            .take(1 << 16)
            .collect();
            std::io::Write::write_all(&mut file, &part).unwrap();
        }
    };
    noise("audio.mp3", 100);
    (2..22).for_each(|i| noise(&format!("soft-hitclap{i}.wav"), 10));
    let peak = || {
        let ask = format!("[int]((Get-Process -Id {}).PeakWorkingSet64 / 1MB)", std::process::id());
        let output = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ask]).output();
        output.map_or_else(|_| "?".into(), |o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    println!("peak memory before: {} MB", peak());
    let there = Computer::new(&case.scratch, "there");
    let timed = |what: &str, run: &mut dyn FnMut()| {
        let start = std::time::Instant::now();
        run();
        println!("{what}: {:.1} s, peak memory so far {} MB", start.elapsed().as_secs_f64(), peak());
    };
    timed("first save", &mut || drop(case.save(&Expected::Anything).unwrap()));
    timed("save over it, with a backup", &mut || drop(case.save(&Expected::Anything).unwrap()));
    timed("open", &mut || drop(there.open(&case.target, &case.scratch.path("there/one")).unwrap()));
    println!("project file: {} MB", std::fs::metadata(&case.target).unwrap().len() >> 20);
}

#[test]
fn a_target_inside_the_map_or_with_another_ending_is_refused() {
    let case = Case::new("project-save-target");
    let folder = case.map.parent().unwrap();
    let before = tree(folder);
    let inside = folder.join("sb/Song.dawsuhs");
    assert_eq!(case.save_with(&inside, &Expected::Anything, RUN).unwrap_err(), "Save the project outside the map's own folder.");
    assert_eq!(tree(folder), before);
    assert!(case.save_with(&case.map, &Expected::Anything, RUN).unwrap_err().contains(".dawsuhs"));
    assert_eq!(tree(folder), before);
}
