//! Behavioral reference: Mapset Verifier 7a4c18d by Naxesss and Mapset Verifier contributors (GPL-3.0).
use super::{Finding, Level};
use crate::sample_checks::{self, Analysis as Health, SampleHealthIssue as Issue};
use dawsu_hitsounding::{Decompiled, Hitsounds, LaneSource, Place, decompile, ranking_criteria::breaks};
use dawsu_osu_format::OsuFile;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    time::SystemTime,
};
// MV pin 7a4c18d: CheckHitsoundDiff.cs:42,55-57.
fn stray(name: &str, objects: bool) -> Option<Finding> {
    let lower = name.to_ascii_lowercase();
    let matches = lower == "_hs_" || lower.split_once("hit").is_some_and(|(_, rest)| rest.contains("sound"));
    if !matches && !crate::desktop_services::is_hs_version_name(name, objects) {
        return None;
    }
    Some(Finding {
        level: if matches { Level::Problem } else { Level::Warning },
        time: None,
        message: format!("Check whether [{name}] belongs in the submitted mapset"),
        dawsu_only: !matches,
    })
}

#[derive(Default)]
struct Usage {
    active_edge: bool,
    first: f64,
    drain: f64,
    times: Vec<f64>,
}
impl Usage {
    // MV pin 7a4c18d: CheckHitSoundImbalance.cs:164-196 and Common.CollectHitSoundFrequency.
    fn frequent(&self, ratio: f32) -> bool {
        let mut last = self.first;
        let mut weight = 0.;
        for &at in &self.times {
            weight = (weight + 1.) * 0.8_f64.powf((at - last) / 1000.);
            if weight >= f64::from(14. / ratio) {
                return true;
            }
            last = at;
        }
        !self.times.is_empty() && self.drain <= 10000. * self.times.len() as f64
    }
}
type Uses = BTreeMap<String, Vec<Usage>>;
fn collect(uses: &mut Uses, hits: &Hitsounds, file: &OsuFile) {
    let objects = file.hit_objects();
    let Some(first) = objects.first().map(|o| o.time()) else { return };
    let end = hits.moments().last().map_or(first, |m| m.time().ms());
    let drain = end - first - breaks(file).iter().map(|(a, b)| (b.min(end) - a.max(first)).max(0.)).sum::<f64>();
    let mut local = BTreeMap::<String, Usage>::new();
    let mut seen = BTreeSet::new();
    let mut record = |obj: dawsu_hitsounding::ObjectId, id: &dawsu_foundation::SampleIdentity, at: f64, active_edge: bool| {
        if let Some(LaneSource::File(name)) = hits.lane(id).map(|l| &l.source) {
            let usage = local.entry(name.clone()).or_insert_with(|| Usage { first, drain, ..Default::default() });
            usage.active_edge |= active_edge;
            if seen.insert((obj, name)) {
                usage.times.push(at);
            }
        }
    };
    let starts: BTreeMap<_, _> = objects.iter().map(|o| (o.line(), o.time())).collect();
    for m in hits.moments() {
        let (obj, active_edge) = match m.place() {
            Place::Circle(object) => (object, true),
            Place::SliderNode { object, node } => (object, node == 0),
            Place::SpinnerEnd(object) => (object, false),
            Place::NoObject => continue,
        };
        for id in m.hits() {
            record(obj, id, starts.get(&obj.line()).copied().unwrap_or(m.time().ms()), active_edge);
        }
    }
    for body in hits.bodies() {
        for id in body.playable_lanes() {
            record(body.object(), &id, body.start().ms(), false);
        }
    }
    for usage in local.values_mut() {
        usage.times.sort_by(f64::total_cmp);
    }
    for (name, u) in local {
        uses.entry(name).or_default().push(u)
    }
}
type Stamp = (SystemTime, u64);

pub(super) type Cache = BTreeMap<String, (std::path::PathBuf, Stamp, Health)>;
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}
fn health(out: &mut Vec<Finding>, (report, delay): &Health, usage: &[Usage]) {
    use Level::*;
    // MV pin 7a4c18d: CheckHitSoundLength.cs:52, CheckHitSoundFormat.cs:54,
    // CheckSilentHitSounds.cs:49, CheckHitSoundDelay.cs:167-184.
    let active = usage.iter().any(|u| u.active_edge);
    // MV checks at -40 dBFS. Never use this cutoff for editing or auto-fix.
    let silence = (report.bytes != sample_checks::STANDARD_SILENT_WAV_BYTES
        && report.peak.is_some_and(|p| p < 0.01)
        && !report.issues.iter().any(|i| matches!(i, Issue::NonStandardSilence { .. })))
    .then_some(Issue::NonStandardSilence { bytes: report.bytes });
    for issue in report.issues.iter().chain(silence.iter()) {
        let (level, local) = match issue {
            Issue::Mp3ActiveHitsound if !active => continue,
            Issue::TooShort { .. } | Issue::NonStandardSilence { .. } | Issue::Mp3ActiveHitsound => (Problem, false),
            Issue::SilentChannel { .. } | Issue::Unreadable => (Warning, false),
            Issue::StereoImbalance { ratio, .. } => (if usage.iter().any(|u| u.frequent(*ratio)) { Warning } else { Minor }, false),
            Issue::LateImpact { .. } => continue,
            Issue::TruePeakHot { .. } | Issue::SampleRateTooHigh { .. } | Issue::TooSmallForStable { .. } => (Warning, true),
        };
        let message = match issue {
            Issue::SampleRateTooHigh { hz } => format!("{} uses {hz} Hz, above the recommended 48 kHz", report.name),
            Issue::Unreadable => format!("Error checking {}. The audio could not be decoded", report.name),
            _ => issue.plain_english(&report.name),
        };
        out.push(Finding { level, time: None, message, dawsu_only: local });
    }
    if active
        && let Some((ms, pure)) = delay
        && *ms > 0
    {
        out.push(Finding::new(
            if *pure >= 5 {
                Problem
            } else if *ms >= 5 {
                Warning
            } else {
                Minor
            },
            None,
            format!("{} takes {ms} ms to reach half its peak", report.name),
        ))
    }
}
pub(super) fn scan(
    root: &Path,
    active: &Path,
    file: &OsuFile,
    hits: &Hitsounds,
    pending: &crate::pending::Pending,
    cache: &mut Cache,
    cancel: &dyn Fn() -> bool,
) -> Vec<Finding> {
    if cancel() {
        return vec![];
    }
    let mut uses = Uses::new();
    collect(&mut uses, hits, file);
    let mut rows = vec![];
    // Sibling maps on disk cannot reference this session's uncommitted replacements.
    let listing = crate::pending::listing(root, &Default::default()).unwrap_or_default();
    if let Some(f) = stray(&file.value("Metadata", "Version").unwrap_or_default(), !file.hit_objects().is_empty()) {
        rows.push(f);
    }
    for name in listing.iter().filter(|n| sibling_candidate(n)) {
        if cancel() {
            return vec![];
        }
        if active.file_name().is_some_and(|a| a == name.as_str() || (cfg!(windows) && a.to_string_lossy().to_lowercase() == name.to_lowercase())) {
            continue;
        }
        let Ok(path) = crate::safe_child(root, name) else { continue };
        let Ok(bytes) = fs::read(&path) else { continue };
        let other = OsuFile::read(bytes).file;
        if let Some(f) = stray(&other.value("Metadata", "Version").unwrap_or_default(), !other.hit_objects().is_empty()) {
            rows.push(f)
        }
        match decompile(&other, &listing, cancel, &mut |_, _| {}) {
            Decompiled::Done(sibling) => collect(&mut uses, &sibling, &other),
            Decompiled::UnsupportedMode { .. } => rows.push(Finding {
                level: Level::Warning,
                time: None,
                message: format!("Skipped sample checks for {name}. Live checks support osu!standard only."),
                dawsu_only: true,
            }),
            Decompiled::Cancelled => return vec![],
        }
    }
    cache.retain(|name, _| uses.contains_key(name));
    for (name, usage) in uses {
        if cancel() {
            return vec![];
        }
        // A bounced lane can already play before Save copies it into the mapset.
        // The content-addressed staging path changes even for same-size bounces.
        let Some(path) = pending.get(&name).map(|p| p.path.clone()).or_else(|| crate::safe_child(root, &name).ok()) else {
            cache.remove(&name);
            continue;
        };
        let Some(current) = stamp(&path) else {
            cache.remove(&name);
            continue;
        };
        if cache.get(&name).is_none_or(|(source, s, _)| *source != path || *s != current) {
            cache.remove(&name);
            if let Ok(mut result) = sample_checks::inspect_with_delay(&path) {
                result.0.name.clone_from(&name);
                cache.insert(name.clone(), (path, current, result));
            }
        }
        if let Some((_, _, report)) = cache.get(&name) {
            health(&mut rows, report, &usage)
        }
    }
    rows
}

fn sibling_candidate(name: &str) -> bool {
    !name.contains('/') && name.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("osu"))
}

pub(super) type DiskState = BTreeMap<String, Stamp>;
pub(super) fn disk_state(root: &Path) -> DiskState {
    crate::pending::listing(root, &Default::default())
        .unwrap_or_default()
        .into_iter()
        .filter(|name| {
            sibling_candidate(name) || name.rsplit_once('.').is_some_and(|(_, ext)| matches!(ext.to_ascii_lowercase().as_str(), "wav" | "ogg" | "mp3"))
        })
        .filter_map(|name| Some((name.clone(), stamp(&crate::safe_child(root, &name).ok()?)?)))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn only_circle_and_slider_head_trigger_mp3_and_delay() {
        let file = OsuFile::read(
            b"osu file format v14\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n\
            256,192,1000,2,0,L|356:192,2,100,0|0|0,1:0|2:0|3:0,1:0:1:0:\n\
            256,192,3000,8,0,4000,2:0:2:0:\n256,192,5000,1,0,1:0:2:0:\n"
                .to_vec(),
        )
        .file;
        let names = ["normal-hitnormal", "soft-hitnormal", "drum-hitnormal", "normal-sliderslide", "soft-hitnormal2", "normal-hitnormal2"];
        let listing: Vec<_> = names.map(|n| format!("{n}.mp3")).into();
        let Decompiled::Done(hits) = decompile(&file, &listing, &|| false, &mut |_, _| {}) else { panic!() };
        let mut uses = Uses::new();
        collect(&mut uses, &hits, &file);
        for (i, name) in listing.iter().enumerate() {
            let mut r = sample_checks::inspect_pcm(name, &[0.4; 2400], 48000, 1, 4844, false);
            r.issues.push(Issue::Mp3ActiveHitsound);
            let mut rows = vec![];
            health(&mut rows, &(r, Some((5, 5))), &uses[name]);
            assert_eq!(rows.len(), if i == 0 || i == 5 { 2 } else { 0 }, "{name}");
        }
    }
    #[test]
    fn live_silence_cutoff_leaves_editor_audio_alone() {
        for peak in [0., 0.0099, 0.01] {
            let r = sample_checks::inspect_pcm("quiet.wav", &[peak; 2400], 48000, 1, 4844, true);
            assert_eq!(r.is_healthy(), peak != 0.);
            let mut rows = vec![];
            health(&mut rows, &(r, None), &[]);
            assert_eq!(rows.len(), usize::from(peak < 0.01));
        }
    }
    #[test]
    fn nested_maps_are_not_siblings() {
        let scratch = dawsu_test_support::Scratch::new("rc-backup");
        let path = scratch.path("test.osu");
        let root = path.parent().unwrap();
        let map = "osu file format v14\n[Metadata]\nVersion:Hard\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n";
        fs::write(&path, map).unwrap();
        fs::create_dir(root.join("backup")).unwrap();
        fs::write(root.join("backup/hs.osu"), map.replace("Hard", "Hitsounds")).unwrap();
        let doc = crate::Document::read(&path).unwrap();
        assert!(scan(root, &path, &doc.file, doc.composer.hitsounds(), &doc.pending, &mut Cache::new(), &|| false).is_empty());
        assert!(!disk_state(root).contains_key("backup/hs.osu"));
    }
    #[cfg(windows)]
    #[test]
    fn active_map_uses_memory_even_with_different_case() {
        let scratch = dawsu_test_support::Scratch::new("rc-case");
        let path = scratch.path("test.osu");
        let root = path.parent().unwrap();
        let map = "osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n";
        fs::write(&path, map).unwrap();
        let doc = crate::Document::read(&path).unwrap();
        fs::write(&path, map.replace("Mode:0", "Mode:3")).unwrap();
        assert!(scan(root, &root.join("TEST.OSU"), &doc.file, doc.composer.hitsounds(), &doc.pending, &mut Cache::new(), &|| false).is_empty());
    }
    #[test]
    fn unsupported_sibling_reports_partial_sample_coverage() {
        let scratch = dawsu_test_support::Scratch::new("rc-other-mode");
        let path = scratch.path("test.osu");
        let root = path.parent().unwrap();
        let map =
            "osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n";
        fs::write(&path, map).unwrap();
        fs::write(root.join("other.osu"), map.replace("Mode:0", "Mode:3")).unwrap();
        let doc = crate::Document::read(&path).unwrap();
        assert!(scan(root, &path, &doc.file, doc.composer.hitsounds(), &doc.pending, &mut Cache::new(), &|| true).is_empty());
        let rows = scan(root, &path, &doc.file, doc.composer.hitsounds(), &doc.pending, &mut Cache::new(), &|| false);
        assert!(rows.iter().any(|r| r.dawsu_only && r.message.contains("other.osu") && r.time.is_none()));
    }

    #[test]
    fn changed_and_deleted_samples_are_rechecked() {
        let scratch = dawsu_test_support::Scratch::new("rc-replace");
        let path = scratch.path("test.osu");
        let root = path.parent().unwrap();
        let bytes =
            b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,3,80,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:3:0:\n";
        fs::write(&path, bytes).unwrap();
        let sample = root.join("normal-hitnormal3.wav");
        fs::write(&sample, b"broken").unwrap();
        fs::write(root.join("unused.wav"), b"broken").unwrap();
        let doc = crate::Document::read(&path).unwrap();
        let mut cache = Cache::new();
        let mut check = || scan(root, &path, &doc.file, doc.composer.hitsounds(), &doc.pending, &mut cache, &|| false);
        let first = check();
        assert_eq!(first.len(), 1);
        assert!(first[0].message.contains("Error checking"));
        std::thread::sleep(Duration::from_millis(35));
        fs::write(&sample, sample_checks::encode_pcm16_wav(&[0.4; 2400], 48000, 1).unwrap()).unwrap();
        assert!(check().is_empty());
        fs::write(&sample, b"broken again").unwrap();
        assert_eq!(check().len(), 1);
        fs::remove_file(&sample).unwrap();
        assert!(check().is_empty());
        assert!(cache.is_empty());
    }
    #[test]
    fn severity_table() {
        use Level::*;
        for (issue, level, local) in [
            (Issue::TooShort { duration_ms: 24. }, Problem, false),
            (Issue::Mp3ActiveHitsound, Problem, false),
            (Issue::NonStandardSilence { bytes: 500 }, Problem, false),
            (Issue::SilentChannel { side: "left" }, Warning, false),
            (Issue::StereoImbalance { ratio: 2., louder: "right" }, Minor, false),
            (Issue::TruePeakHot { true_peak_dbtp: 1. }, Warning, true),
            (Issue::TooSmallForStable { bytes: 500 }, Warning, true),
            (Issue::SampleRateTooHigh { hz: 96000 }, Warning, true),
            (Issue::Unreadable, Warning, false),
        ] {
            let mut r = sample_checks::inspect_pcm("a.wav", &[0.4; 2400], 48000, 1, 4844, true);
            r.issues = vec![issue];
            let mut rows = vec![];
            health(&mut rows, &(r, None), &[Usage { active_edge: true, ..Default::default() }]);
            assert_eq!((rows[0].level, rows[0].dawsu_only), (level, local));
        }
        for (delay, level) in [((1, 1), Minor), ((4, 4), Minor), ((5, 4), Warning), ((5, 5), Problem)] {
            let r = sample_checks::inspect_pcm("a.wav", &[0.4; 2400], 48000, 1, 4844, true);
            let mut rows = vec![];
            health(&mut rows, &(r, Some(delay)), &[Usage { active_edge: true, ..Default::default() }]);
            assert_eq!(rows[0].level, level);
        }
    }
    #[test]
    fn stereo_notice_does_not_change_mix_audio() {
        let samples = [0.25, 0.1].repeat(4800);
        let report = sample_checks::inspect_pcm("stereo.wav", &samples, 48000, 2, 19244, true);
        assert!(matches!(report.issues.as_slice(), [Issue::StereoImbalance { .. }]));
        let bytes = sample_checks::encode_pcm16_wav(&samples, 48000, 2).unwrap();
        assert!(sample_checks::auto_fix_wav_bytes(&bytes).unwrap().is_none());
    }
    #[test]
    fn names_and_density() {
        for name in ["Hit Sounds", "_hs_", "HiT more SOUND"] {
            assert_eq!(stray(name, true).unwrap().level, Level::Problem)
        }
        assert!(stray("HS", true).unwrap().dawsu_only);
        assert!(stray("Hard", false).unwrap().dawsu_only);
        assert!(stray("Hard", true).is_none());
        let mut usage = Usage { first: 0., drain: 200000., times: vec![0.; 6], active_edge: false };
        assert!(!usage.frequent(2.));
        usage.times.push(0.);
        assert!(usage.frequent(2.));
        usage.times = vec![0., 100000.];
        assert!(!usage.frequent(2.));
        usage.drain = 20000.;
        assert!(usage.frequent(2.));
    }
}
