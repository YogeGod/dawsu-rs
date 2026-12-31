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
#[path = "../../../../tests/crates/dawsu-application/unit/rc_audit/sample_health.rs"]
mod tests;
