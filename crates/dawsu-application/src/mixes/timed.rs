//! Copy has no manifest. Bind each audio file to the source, target and original
//! lanes. The planner assigns at most one tick or slide at a given song time,
//! so time selects the event, while equal renders can share the same filename.
use super::{name_is_reserved, sha256_hex};
use crate::output::Source;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{copy::SliderCopyPlacement, rules::project_lane_key};
use dawsu_osu_format::{OsuFile, StoryboardSample};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const PREFIX: &str = "dawsu-mix-timed-";
const CHANGED: &str = "A timed slider copy or its WAV changed. Check the storyboard samples before copying again.";

pub(super) struct Scope {
    stem: String,
    time: f64,
    volume: i32,
}

pub(super) struct Previous<'a> {
    pub event: &'a StoryboardSample,
    pub digest: String,
}

// Older copies had either a bare content hash or a placement hash that
// included the old volume. Neither proves ownership of a changed placement.
fn generated(name: &str) -> bool {
    let hex = |s: &str, len| s.len() == len && s.bytes().all(|c| c.is_ascii_hexdigit());
    let Some(rest) = name.strip_prefix(super::PREFIX) else { return false };
    let Some((first, rest)) = rest.split_once('-') else { return false };
    hex(first, 64) || first == "timed" && rest.split_once('-').is_some_and(|(scope, _)| hex(scope, 32))
}

impl Scope {
    pub(super) fn new(
        source: &Source,
        target: &Path,
        placement: &SliderCopyPlacement,
        originals: &BTreeMap<SampleIdentity, SampleIdentity>,
    ) -> Result<Self, String> {
        let mut layers: Vec<_> = placement.layers.iter().map(|(lane, _)| project_lane_key(originals.get(lane).unwrap_or(lane))).collect();
        layers.sort();
        let filename = |p: &Path| p.file_name().and_then(|n| n.to_str()).map(str::to_owned).ok_or("Missing difficulty filename");
        let key = (filename(&source.path)?, filename(target)?, layers);
        let digest = sha256_hex(&serde_json::to_vec(&key).map_err(|e| e.to_string())?);
        Ok(Self { stem: format!("{PREFIX}{:.32}-", digest), time: placement.time.ms(), volume: placement.volume })
    }

    fn name(&self, digest: &str, volume: i32, number: u32, ext: &str, exact: bool) -> String {
        let kind = if exact { "cut" } else { "mix" };
        let fingerprint = sha256_hex(format!("{}{kind}-{volume}-{digest}-{number}.{ext}", self.stem).as_bytes());
        format!("{}{kind}-{fingerprint}-{number}.{ext}", self.stem)
    }

    pub(super) fn previous<'a>(
        &self,
        file: &OsuFile,
        events: &'a [StoryboardSample],
        root: &Path,
        checked: &mut BTreeMap<String, String>,
    ) -> Result<Option<Previous<'a>>, String> {
        let mut previous = None;
        for event in events.iter().filter(|e| e.time == self.time) {
            let name = &event.path;
            if !name.starts_with(&self.stem) {
                if generated(&name.to_ascii_lowercase()) {
                    return Err(CHANGED.into());
                }
                continue;
            }
            let volume = event.volume as i32;
            let expected = format!("Sample,{},0,\"{name}\",{volume}", self.time);
            if previous.is_some() || file.line_text(event.line).as_ref() != Some(&expected) {
                return Err(CHANGED.into());
            }
            let (base, ext) = name.rsplit_once('.').ok_or(CHANGED)?;
            let number = base.rsplit_once('-').and_then(|(_, n)| n.parse::<u32>().ok()).filter(|n| *n > 0).ok_or(CHANGED)?;
            if !checked.contains_key(name) {
                crate::pending::bare_name(name)?;
                let path = crate::safe_child(root, name).map_err(|_| CHANGED)?;
                checked.insert(name.clone(), crate::document::sample_digest(&path)?);
            }
            let digest = &checked[name];
            if self.name(digest, volume, number, ext, name.contains("-cut-")) != *name {
                return Err(CHANGED.into());
            }
            previous = Some(Previous { event, digest: digest.clone() });
        }
        Ok(previous)
    }

    // An event moved in the editor is no longer at the requested time.
    // Never add a second copy if a matching reference remains unaccounted for.
    pub(super) fn check_missing(&self, events: &[StoryboardSample], claimed: &BTreeSet<u64>) -> Result<(), String> {
        if events.iter().any(|e| !claimed.contains(&e.time.to_bits()) && e.path.starts_with(&self.stem)) {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    pub(super) fn allocate(
        &self,
        hash: &str,
        ext: &str,
        exact: bool,
        names: &mut BTreeSet<String>,
        checked: &BTreeMap<String, String>,
        same_outside: impl Fn(&str) -> bool,
    ) -> Result<(String, bool), String> {
        // Search all verified references first. When two cuts rejoin, the
        // later event may still point at the file the first one needs.
        for (name, digest) in checked {
            if digest == hash
                && name.starts_with(&self.stem)
                && let Some(number) = name.rsplit_once('-').and_then(|(_, s)| s.split_once('.')).and_then(|(n, _)| n.parse().ok())
                && self.name(hash, self.volume, number, ext, exact) == *name
            {
                return Ok((name.clone(), true));
            }
        }
        for i in 1..=u32::MAX {
            let name = self.name(hash, self.volume, i, ext, exact);
            if same_outside(&name) {
                return Ok((name, true));
            }
            if !name_is_reserved(&name, names) {
                names.insert(name.clone());
                return Ok((name, false));
            }
        }
        Err("No safe timed sample name is available.".into())
    }
}
