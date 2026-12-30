use super::*;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Decompiled, LaneSource, cue_list, decompile};
use dawsu_osu_format::FolderIndex;
use std::collections::BTreeMap;

fn note(row: &mut Row, kind: &str, name: &str, time: Option<f64>) {
    if let Some(ms) = time.filter(|ms| ms.is_finite())
        && row.first_ms.is_none_or(|t| ms < t)
    {
        row.first_ms = Some(ms);
        row.first_use = Some((kind.to_owned(), name.to_owned()));
    }
    if row.details.len() < 2048 {
        if !row.details.is_empty() {
            row.details.push('\n')
        }
        row.details.push_str(&format!("{kind} · {name}"));
        if let Some(ms) = time {
            row.details.push_str(&format!(" · {ms:.0} ms"))
        }
    }
}

fn audio(name: &str) -> bool {
    crate::played::is_sound(name) || extension(Path::new(name), "flac")
}

pub(super) fn find(files: &mut Files<'_>, info: &Summary, map: &OsuFile, source: &Path, bytes: &[u8], row: &mut Row) -> Result<(), String> {
    let mut names = info.names.clone();
    let mut staged = BTreeMap::new();
    let mut matched = BTreeSet::new();
    let mut missing = BTreeSet::new();
    let same_name = |name: &str| source.file_name().zip(Path::new(name).file_name()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    for pending in info.session.iter().flat_map(|s| s.pending_samples.iter().flatten()) {
        let kept = project_file::kept_name(&pending.sha256, &pending.name).ok_or("Invalid pending sound")?;
        let name = &pending.name;
        let key = name.to_lowercase();
        if staged.insert(key, kept.clone()).is_some() {
            return Err("Ambiguous staged sample".into());
        }
        names.retain(|n| !n.eq_ignore_ascii_case(name));
        names.push(name.clone());
        match files.read(&kept, AUDIO, true) {
            Ok(content) if sha256_hex(&content) == pending.sha256 => {
                if content == bytes {
                    matched.insert(name.clone());
                } else if same_name(name) {
                    note(row, "Different staged audio", name, None)
                }
            }
            _ => {
                check(files.cancel)?;
                missing.insert(name.clone());
            }
        }
    }
    for name in info.names.iter().filter(|n| audio(n)) {
        check(files.cancel)?;
        let matches = match files.matches_audio(name, bytes) {
            Ok(matches) => matches,
            Err(_) => {
                check(files.cancel)?;
                // Different sizes already return Ok(false). An unreadable candidate
                // could be a renamed copy, but cannot supply a jump time.
                missing.insert(name.clone());
                continue;
            }
        };
        if matches {
            if staged.contains_key(&name.to_lowercase()) {
                note(row, "Exported file · replaced in draft", name, None);
            } else {
                matched.insert(name.clone());
            }
        } else if same_name(name) {
            note(row, "Different audio", name, None);
        }
    }
    row.exact_file = !matched.is_empty();
    let hits = match decompile(map, &names, files.cancel, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
        Decompiled::Cancelled => return Err("Search cancelled".into()),
        Decompiled::UnsupportedMode { mode } => return Err(format!("Cannot resolve samples for mode {mode}")),
    };
    let lane_name = |key: &str| {
        let id = crate::project::lane_identity(key)?;
        match hits.lane(&id).map(|l| &l.source) {
            Some(LaneSource::File(name)) => Some(name.clone()),
            _ => match id {
                SampleIdentity::File(name) => Some(name),
                _ => None,
            },
        }
    };
    let folder = FolderIndex::new(&names);
    let mut uses = BTreeMap::<(String, &str), f64>::new();
    let mut skin = false;
    let mut add = |name: &str, kind: &'static str, ms: f64| {
        if let Some(real) = folder.find(name) {
            if matched.contains(real) {
                uses.entry((real.into(), kind)).and_modify(|at| *at = at.min(ms)).or_insert(ms);
            }
        } else if same_name(name) {
            missing.insert(name.into());
        }
    };
    let cues = cue_list(&hits, &[], &[]);
    for cue in &cues {
        match cue.sample() {
            SampleIdentity::File(name) => add(name, "Direct", cue.time().ms()),
            _ => skin = true,
        }
    }
    for hit in info.session.iter().flat_map(|s| s.unanchored.iter().flatten()) {
        if let Some(name) = lane_name(&hit.lane) {
            add(&name, "Direct", hit.time)
        }
    }
    let mut events = map.storyboard_samples();
    for name in info.names.iter().filter(|n| extension(Path::new(n), "osb") && !n.contains('/')) {
        let sb = OsuFile::from_bytes(files.read(name, MAP, false)?);
        events.extend(sb.storyboard_samples_after(map));
    }
    for event in events {
        let name = folder.find(&event.path).or_else(|| {
            names
                .iter()
                .find(|n| audio(n) && Path::new(n).with_extension("").as_os_str().eq_ignore_ascii_case(Path::new(&event.path).with_extension("").as_os_str()))
                .map(String::as_str)
        });
        add(name.unwrap_or(&event.path), "Storyboard", event.time);
    }
    if let Some(recovery) = info.session.as_ref().and_then(|s| s.gain_recovery.as_ref()) {
        let revision = row.map_digest.clone();
        let mut digests = BTreeMap::new();
        for (rendered, time, voice, outputs) in recovery.layers(&revision) {
            check(files.cancel)?;
            if voice.digest != row.source_digest {
                continue;
            }
            let Some(name) = lane_name(&voice.lane) else {
                note(row, "Unverified layer", &voice.lane, None);
                continue;
            };
            // The map plays a rounded circle. The editor restores each voice at its own time.
            let group = |ms| dawsu_hitsounding::hs::hs_group_time(map, dawsu_foundation::SongTime::from_ms(ms));
            let mut valid = !outputs.is_empty() && (time - rendered).abs() <= 0.5 && group(time) == group(rendered);
            for out in outputs {
                let Some(file) = lane_name(&out.lane) else {
                    valid = false;
                    break;
                };
                if !cues
                    .iter()
                    .any(|cue| cue.time().ms().to_bits() == rendered.to_bits() && matches!(cue.sample(), SampleIdentity::File(played) if *played==file))
                {
                    valid = false;
                    break;
                }
                let digest = digests.entry(file.clone()).or_insert_with(|| {
                    let kept = staged.get(&file.to_lowercase());
                    files.read(kept.unwrap_or(&file), AUDIO, kept.is_some()).ok().map(|content| sha256_hex(&content))
                });
                check(files.cancel)?;
                valid &= digest.as_ref() == Some(&out.digest);
            }
            if valid && matched.contains(&name) { add(&name, "Layer in mix", time) } else { note(row, "Unverified layer", &name, None) }
        }
    }
    for lane in hits.lanes() {
        if let (LaneSource::Skin, SampleIdentity::File(name)) = (&lane.source, &lane.identity)
            && same_name(name)
        {
            missing.insert(name.clone());
        }
    }
    for ((name, kind), ms) in uses {
        matched.remove(&name);
        let stage = if staged.contains_key(&name.to_lowercase()) { " · staged" } else { "" };
        note(row, &format!("{kind}{stage}"), &name, Some(ms));
    }
    for name in matched {
        let kind = if staged.contains_key(&name.to_lowercase()) { "Unused here · staged" } else { "Unused here" };
        note(row, kind, &name, None)
    }
    for name in missing {
        note(row, "Unverified · missing bytes", &name, None)
    }
    if skin && !row.details.is_empty() {
        note(row, "Skin sounds", "not checked", None)
    }
    Ok(())
}
