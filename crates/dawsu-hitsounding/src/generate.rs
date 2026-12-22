//! New hitsound diff and Generate hitsound diff (design doc "Generate and Copy hitsounds",
//! Responsibilities 1-5 and 11-12; the Generate and Copy plan, Tasks 2 and 4).
//!
//! A plan is a changed copy of the source difficulty: it starts from the source's bytes (ADR 0028
//! Decision 3) and keeps its line endings, BOM and format version. Because of that it must be
//! written only as a new file (`OsuFile::save_new`): written over the source's path, the one
//! write's changed-on-disk check would pass and the source would be replaced. Planning opens and
//! writes no file (invariant 1).

use crate::compile::{Compiled, Placement, SaveProblem, compile, mix_problem};
use crate::copy::set_moment;
use crate::decompile::{Decompiled, decompile};
use crate::lazer::control_points::{CONTROL_POINT_LENIENCY, ControlPoints, SamplePointData, offset_for};
use crate::model::{Hitsounds, MomentId};
use crate::rules::{self, Answer, Kind, PartKind, saved_volume};
use dawsu_foundation::SampleIdentity;
use dawsu_osu_format::number::try_parse_int;
use dawsu_osu_format::{HitSample, OsuFile};
use std::collections::{BTreeMap, BTreeSet};

/// The Version a generated hitsound difficulty gets (old app `HitsoundDiff.Version`).
pub const HITSOUNDS_VERSION: &str = "Hitsounds";

/// The outcome of Generate hitsound diff.
#[derive(Debug, Clone)]
pub enum GenerateOutcome {
    /// The planned difficulty, its file name in the source's folder, and the groups compile could
    /// not write (each circle stays a bare hitnormal; the app decides whether to write anyway).
    Planned {
        file: OsuFile,
        file_name: String,
        problems: Vec<SaveProblem>,
        expected_hitsounds: Option<Box<Hitsounds>>,
    },
    /// A file with the hitsound difficulty's name is already in the folder. Replacing an earlier
    /// output comes with the app (M3); in M2 it is refused (plan decision C).
    NameTaken,
    /// A difficulty in the folder already has the Version "Hitsounds".
    VersionTaken,
    Cancelled,
}

/// Plans a hitsound difficulty from `source` (decompiled from `source_file`, edits included): one
/// centred circle per group of moments at one time (the file's time, rounded half to even), with
/// the group's hits and volume written on the circle by compile (design doc Responsibility 2).
/// Slider body and tick audio are not included in M2: they always need a sample file.
/// `cancel` is looked at between groups and inside decompile and compile; `progress` gets
/// (groups done, groups in total).
pub fn generate(
    source: &Hitsounds,
    source_file: &OsuFile,
    source_file_name: &str,
    folder: &[(String, Option<String>)],
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> GenerateOutcome {
    generate_with_version(source, source_file, source_file_name, HITSOUNDS_VERSION, folder, cancel, progress)
}

/// Same as [`generate`], but targets an explicit `version` (e.g. `"Hitsounds 2"`).
pub fn generate_with_version(
    source: &Hitsounds,
    source_file: &OsuFile,
    source_file_name: &str,
    version: &str,
    folder: &[(String, Option<String>)],
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> GenerateOutcome {
    generate_without(source, source_file, source_file_name, version, folder, &BTreeSet::new(), cancel, progress)
}

/// Same as [`generate_with_version`], without a circle for the groups at the file times of
/// `left_out` ([`crate::hs::hs_group_time`]): Export leaves out what no circle can hold.
#[allow(clippy::too_many_arguments)]
pub fn generate_without(
    source: &Hitsounds,
    source_file: &OsuFile,
    source_file_name: &str,
    version: &str,
    folder: &[(String, Option<String>)],
    left_out: &BTreeSet<i64>,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> GenerateOutcome {
    let file_name = file_name_for(source_file, source_file_name, version);
    if folder.iter().any(|(name, _)| name.to_lowercase() == file_name.to_lowercase()) {
        return GenerateOutcome::NameTaken;
    }
    if folder.iter().any(|(_, v)| v.as_deref().is_some_and(|v| v.to_lowercase() == version.to_lowercase())) {
        return GenerateOutcome::VersionTaken;
    }

    // Groups: every moment with a hit, by its file time rounded half to even (old app: .NET's
    // Math.Round), the format-version offset taken off.
    let offset = offset_for(source_file.format_version());
    let mut groups: BTreeMap<i64, Vec<(SampleIdentity, i32)>> = BTreeMap::new();
    for m in source.moments() {
        if m.hits().next().is_none() {
            continue;
        }
        let key = (m.time().ms() - offset).round_ties_even() as i64;
        if left_out.contains(&key) {
            continue;
        }
        groups.entry(key).or_default().extend(m.hits().map(|h| (h.clone(), m.hit_volume(h))));
    }

    let mut file = empty_copy(source_file, version);
    file.append_hit_objects(&groups.keys().map(|t| format!("256,192,{t},1,0,0:0:0:0:")).collect::<Vec<_>>());
    let mut circles = match decompile(&file, &source.folder_files, cancel, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        Decompiled::Cancelled => return GenerateOutcome::Cancelled,
        // The copy keeps the source's mode, which the source's decompile already accepted.
        Decompiled::UnsupportedMode { .. } => return GenerateOutcome::Planned { file, file_name, problems: Vec::new(), expected_hitsounds: None },
    };

    let mut problems = Vec::new();
    let total = groups.len();
    for (i, layers) in groups.values().enumerate() {
        if cancel() {
            return GenerateOutcome::Cancelled;
        }
        let volumes: BTreeSet<i32> = layers.iter().map(|l| saved_volume(l.1)).collect();
        let lanes: BTreeSet<SampleIdentity> = layers.iter().map(|l| l.0.clone()).collect();
        if volumes.len() > 1 || lanes.len() < layers.len() {
            // One circle holds one volume and each lane once: this group needs a sample mix.
            let m = &circles.moments()[i];
            problems.push(SaveProblem { time: m.time(), place: m.place(), kind: mix_problem(layers) });
        } else {
            set_moment(&mut circles, MomentId(i), &lanes.into_iter().collect::<Vec<_>>(), layers[0].1);
        }
        progress(i + 1, total);
    }

    match compile(&file, &circles, Placement::OnObjects, cancel, &mut |_, _| {}) {
        Compiled::Done { file, problems: more } => {
            problems.extend(more);
            problems.sort_by(|a, b| a.time.ms().total_cmp(&b.time.ms()));
            GenerateOutcome::Planned { file, file_name, problems, expected_hitsounds: Some(Box::new(circles)) }
        }
        Compiled::Cancelled => GenerateOutcome::Cancelled,
    }
}

/// The outcome of New hitsound diff.
#[derive(Debug, Clone)]
pub enum NewDiff {
    /// The planned difficulty and the file name it is written under, in the source's folder.
    Planned {
        file: OsuFile,
        file_name: String,
    },
    BlankName,
    /// Another difficulty in the folder has this Version (compared ignoring case).
    VersionTaken,
    /// A file with this name is in the folder (compared ignoring case, as Windows does).
    NameTaken,
}

/// Plans a new difficulty from `source`: every hit object removed, `Version:` set to `version`
/// (trimmed), `BeatmapID:` to 0, and `StackLeniency:` to 0, every other line kept. `folder` lists
/// the folder's `.osu` files with their Versions, which the caller reads.
pub fn new_hitsound_diff(source: &OsuFile, source_file_name: &str, version: &str, folder: &[(String, Option<String>)]) -> NewDiff {
    plan_named(source, source_file_name, version, folder, empty_copy)
}

/// Plans a hitsound difficulty that plays exactly like `source`: every line kept byte for byte
/// (timing points with their sample set, index and volume, and each hit object with its
/// hitsound, sample sets, index, volume and file name), only `Version:` set to `version`
/// (trimmed) and `BeatmapID:` to 0. It uses the sample files the source already uses, so writing
/// it needs no mix or other new sample file, and it places no hit the source does not have.
pub fn hitsound_diff_like_source(source: &OsuFile, source_file_name: &str, version: &str, folder: &[(String, Option<String>)]) -> NewDiff {
    plan_named(source, source_file_name, version, folder, renamed_copy)
}

/// Plans Generate hitsound difficulty: the source with only its hit objects replaced, by one hit
/// circle at the playfield centre (256,192, no new combo) per moment the source plays. A circle
/// keeps its time and hit sample text; each slider edge (head, repeats, tail) becomes a circle at
/// the edge time with that edge's edgeSound and edgeSet (or the slider's own sound and banks); a
/// spinner becomes a circle at its end time with its sound and hit sample. `StackLeniency:` is set
/// to 0 so centred circles never stack diagonally; timing points and every other line are kept byte
/// for byte, so the circles use the source's sample files and no mix or other sample file is needed. Slider body sounds (slide, whistle) and ticks have no circle form
/// and are left out; no hit the source does not play is added. Times are written as whole
/// milliseconds, rounded half to even with the format-version offset taken off (as [`generate`]).
pub fn hitsound_diff_circles(source: &OsuFile, source_file_name: &str, version: &str, folder: &[(String, Option<String>)]) -> NewDiff {
    plan_named(source, source_file_name, version, folder, circles_copy)
}

/// Whether a generated hitsound diff plays every moment of `source` with the exact same hits and
/// volumes, at the same time (exact for whole-ms moments, or one of the two bracketing whole ms
/// when a fractional slider edge or spinner end was placed as an integer-ms circle).
pub fn plays_like_source(planned: &Hitsounds, planned_version: Option<u32>, source: &Hitsounds, source_version: Option<u32>) -> bool {
    let extract = |hits: &Hitsounds, version: Option<u32>| -> Vec<(Vec<(SampleIdentity, i32)>, f64)> {
        let offset = offset_for(version);
        let mut out: Vec<(Vec<(SampleIdentity, i32)>, f64)> = hits
            .moments()
            .iter()
            .map(|m| {
                let mut layers: Vec<(SampleIdentity, i32)> = m.hits().map(|h| (h.clone(), m.hit_volume(h))).collect();
                layers.sort();
                (layers, m.time().ms() - offset)
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        out
    };
    let p = extract(planned, planned_version);
    let s = extract(source, source_version);
    p.len() == s.len() && p.iter().zip(&s).all(|((pl, pt), (sl, st))| pl == sl && *pt >= st.floor() && *pt <= st.ceil())
}

/// The source with its hit objects replaced by centred circles (see [`hitsound_diff_circles`]).
fn circles_copy(source: &OsuFile, version: &str) -> OsuFile {
    let mut file = empty_copy(source, version);
    file.append_hit_objects(&circle_lines(source));
    file
}

/// One centred circle line per moment the source's objects play, sorted by time (ties in the
/// source's order, so two objects at one time keep both circles).
fn circle_lines(source: &OsuFile) -> Vec<String> {
    let Answer::Objects(answers) = rules::answer(source, &[]) else { return Vec::new() };
    let raw: BTreeMap<_, _> = source.hit_objects().into_iter().map(|o| (o.line(), o)).collect();
    let cp = ControlPoints::from_file(source);
    let offset = offset_for(source.format_version());
    let same_sample = |a: Option<&SamplePointData>, b: Option<&SamplePointData>| match (a, b) {
        (Some(x), Some(y)) => x.bank == y.bank && x.volume == y.volume && x.custom_sample_bank == y.custom_sample_bank,
        (None, None) => true,
        _ => false,
    };
    // Whole-ms file time: prefer half-to-even rounding, unless that crosses a timing point that
    // changes the sample set/index/volume (e.g. a +6 ms restore green line after a slider edge);
    // in that case keep the bracketing integer ms (`floor` or `ceil`) on the source's side.
    let file_time = |ms: f64, lookup_time: f64| -> i64 {
        let raw_t = ms - offset;
        let rounded = raw_t.round_ties_even() as i64;
        let want = cp.sample_point_at(lookup_time);
        for candidate in [rounded, raw_t.floor() as i64, raw_t.ceil() as i64] {
            if same_sample(cp.sample_point_at(candidate as f64 + offset + CONTROL_POINT_LENIENCY), want) {
                return candidate;
            }
        }
        rounded
    };
    let mut circles: Vec<(f64, String)> = Vec::new();
    for a in &answers {
        let Some(o) = raw.get(&a.line) else { continue };
        match a.kind {
            Kind::Circle => {
                // Keep the time text and the hit sample as written; only place and type change.
                let text = source.line_text(o.line()).filter(|t| t.split(',').count() > 4).map(|t| {
                    let mut fields: Vec<&str> = t.split(',').collect();
                    fields[0] = "256";
                    fields[1] = "192";
                    fields[3] = "1";
                    fields.join(",")
                });
                let text = text.unwrap_or_else(|| circle(file_time(a.start_time, a.lookup_time), o.hitsound(), &sample_text(o.hit_sample())));
                circles.push((o.time(), text));
            }
            Kind::Spinner => {
                let end = file_time(a.end_time.unwrap_or(a.start_time), a.lookup_time);
                circles.push((end as f64, circle(end, o.hitsound(), &sample_text(o.hit_sample()))));
            }
            Kind::Slider => {
                let (Some(s), Some(fields)) = (&a.slider, o.slider()) else { continue };
                // The slider's own hit sample: lazer reads only its banks.
                let banks = o.hit_sample().map_or((0, 0), |h| (h.normal_set, h.addition_set));
                let edge = |raw_node: usize, lookup_node: usize, ms: f64| {
                    let sound = fields.edge_sounds.as_ref().and_then(|e| e.get(raw_node)).map_or(o.hitsound(), |e| try_parse_int(e));
                    let sample = match fields.edge_sets.as_ref().and_then(|e| e.get(raw_node)).and_then(Option::as_ref) {
                        Some(set) => sample_text(Some(set)),
                        None => format!("{}:{}:0:0:", banks.0, banks.1),
                    };
                    let lookup = s.node_lookup_times.get(lookup_node).copied().unwrap_or(ms + CONTROL_POINT_LENIENCY);
                    let t = file_time(ms, lookup);
                    (t as f64, circle(t, sound, &sample))
                };
                let mut node = 0;
                let mut tail = a.end_time.unwrap_or(a.start_time);
                for p in &s.parts {
                    match p.kind {
                        PartKind::Head => circles.push(edge(0, 0, p.time)),
                        PartKind::Repeat => {
                            node += 1;
                            circles.push(edge(node, node, p.time));
                        }
                        PartKind::Tick => {}
                        PartKind::Tail => tail = p.time,
                    }
                }
                // Zero-length multi-repeat sliders drop repeats in lazer and keep the last raw node as tail.
                let raw_tail_node = fields.slides.saturating_sub(1).max(0) as usize + 1;
                circles.push(edge(raw_tail_node, s.repeat_count + 1, tail));
            }
        }
    }
    // A stable sort: objects at one time keep the source's order.
    circles.sort_by(|a, b| a.0.total_cmp(&b.0));
    circles.into_iter().map(|c| c.1).collect()
}

fn circle(time: i64, sound: i32, sample: &str) -> String {
    format!("256,192,{time},1,{sound},{sample}")
}

/// `normal:addition:index:volume:filename`, as a circle reads it in full.
fn sample_text(sample: Option<&HitSample>) -> String {
    match sample {
        Some(s) => format!("{}:{}:{}:{}:{}", s.normal_set, s.addition_set, s.index, s.volume, s.filename.as_deref().unwrap_or("")),
        None => "0:0:0:0:".to_string(),
    }
}

/// The name checks New hitsound diff and the copy of the source share; `make` builds the file.
fn plan_named(source: &OsuFile, source_file_name: &str, version: &str, folder: &[(String, Option<String>)], make: fn(&OsuFile, &str) -> OsuFile) -> NewDiff {
    let version = version.trim();
    if version.is_empty() {
        return NewDiff::BlankName;
    }
    let file_name = file_name_for(source, source_file_name, version);
    if folder.iter().any(|(name, _)| name.to_lowercase() == file_name.to_lowercase()) {
        return NewDiff::NameTaken;
    }
    if folder.iter().any(|(_, v)| v.as_deref().is_some_and(|v| v.to_lowercase() == version.to_lowercase())) {
        return NewDiff::VersionTaken;
    }
    NewDiff::Planned { file: make(source, version), file_name }
}

/// Makes a new `[Hitsounds]` diff's timing lines name the skin's samples (sample index 0).
/// HS mode writes values on objects only, and an object cannot ask for index 0 (on an object it
/// means "as the timing line"), so lines copied with a custom index would leave every skin lane
/// unwritable. Only the index field changes; time, beat length, set, volume and effects stay.
pub fn skin_index_timing(file: &mut OsuFile) {
    for point in file.timing_points() {
        if point.sample_index().is_some_and(|index| index != 0) {
            // The line already has the field, so setting it needs no fill and can't be refused.
            let _ = file.set_field(point.line(), 4, "0");
        }
    }
}

/// The source with no hit objects, the given Version, `BeatmapID:0`, and `StackLeniency: 0`.
fn empty_copy(source: &OsuFile, version: &str) -> OsuFile {
    let mut file = source.clone();
    file.remove_all_hit_objects();
    rename(&mut file, version);
    let _ = file.set_value("General", "StackLeniency", "0");
    file
}

/// The source with the given Version and `BeatmapID:0`, every other line kept.
fn renamed_copy(source: &OsuFile, version: &str) -> OsuFile {
    let mut file = source.clone();
    rename(&mut file, version);
    file
}

fn rename(file: &mut OsuFile, version: &str) {
    // Neither can be refused: the text holds no line break, and a line that is not UTF-8 keeps
    // its bytes (it stays a difference the change summary shows).
    let _ = file.set_value("Metadata", "Version", version);
    let _ = file.set_value("Metadata", "BeatmapID", "0");
}

/// `Artist - Title (Creator) [Version].osu`, or, without an artist or title, the source's file
/// name with its `[...]` part replaced (old app `HitsoundDiff.FileNameFor`).
pub fn file_name_for(source: &OsuFile, source_file_name: &str, version: &str) -> String {
    let meta = |key: &str| source.value("Metadata", key).unwrap_or_default();
    let (artist, title) = (meta("Artist"), meta("Title"));
    let name = if !artist.is_empty() && !title.is_empty() {
        format!("{artist} - {title} ({}) [{version}].osu", meta("Creator"))
    } else {
        match (source_file_name.rfind('['), source_file_name.ends_with("].osu")) {
            (Some(open), true) => format!("{}[{version}].osu", &source_file_name[..open]),
            _ => source_file_name.to_string(),
        }
    };
    // One fixed set on every system: the characters Windows does not allow in a file name, and
    // control characters (the old app used the running system's set, which differs on Linux).
    name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect()
}
