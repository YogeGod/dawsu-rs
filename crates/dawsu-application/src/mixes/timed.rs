//! Copy has no export manifest. A new timed cut carries two fingerprints: the
//! original placement, and that placement with its exact WAV and allocation.
//! A changed or ambiguous match must stop review before a second sound is added.
use super::{RenderedMix, StagedMix, name_is_reserved, sha256_hex};
use crate::output::Source;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{copy::SliderCopyPlacement, rules::project_lane_key};
use dawsu_osu_format::{OsuFile, StoryboardSample};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const PREFIX: &str = "dawsu-mix-timed-";
const CHANGED: &str = "A timed slider copy or its WAV changed. Check the storyboard samples before copying again.";

pub(super) fn is_scoped(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(PREFIX))
}

pub(super) struct Scope {
    stem: String,
    time: f64,
    volume: i32,
}

pub(super) struct Previous<'a> {
    event: &'a StoryboardSample,
    digest: String,
}

impl Scope {
    pub(super) fn new(
        source: &Source,
        target: &Path,
        placement: &SliderCopyPlacement,
        originals: &BTreeMap<SampleIdentity, SampleIdentity>,
    ) -> Result<Self, String> {
        let mut layers: Vec<_> = placement.layers.iter().map(|(lane, gain)| (project_lane_key(originals.get(lane).unwrap_or(lane)), *gain)).collect();
        layers.sort();
        let time = placement.time.ms();
        let volume = placement.volume;
        let filename = |p: &Path| p.file_name().and_then(|n| n.to_str()).map(str::to_owned).ok_or("Missing difficulty filename");
        let key = (filename(&source.path)?, filename(target)?, time.to_bits(), format!("{:?}", placement.role), volume, layers);
        let digest = sha256_hex(&serde_json::to_vec(&key).map_err(|e| e.to_string())?);
        Ok(Self { stem: format!("{PREFIX}{:.32}-", digest), time, volume })
    }

    fn name(&self, digest: &str, number: u32) -> String {
        let fingerprint = sha256_hex(format!("{}{digest}-{number}", self.stem).as_bytes());
        format!("{}{fingerprint}-{number}.wav", self.stem)
    }

    pub(super) fn previous<'a>(&self, file: &OsuFile, events: &'a [StoryboardSample], root: &Path) -> Result<Option<Previous<'a>>, String> {
        let mut previous = None;
        for event in events.iter().filter(|e| e.time == self.time && e.path.to_ascii_lowercase().starts_with(&self.stem)) {
            let name = &event.path;
            let expected = format!("Sample,{},0,\"{name}\",{}", self.time, self.volume);
            if previous.is_some() || file.line_text(event.line).as_ref() != Some(&expected) {
                return Err(CHANGED.into());
            }
            let number =
                name.strip_suffix(".wav").and_then(|s| s.rsplit_once('-')).and_then(|(_, n)| n.parse::<u32>().ok()).filter(|n| *n > 0).ok_or(CHANGED)?;
            crate::pending::bare_name(name)?;
            let path = crate::safe_child(root, name).map_err(|_| CHANGED)?;
            let digest = crate::document::sample_digest(&path)?;
            if self.name(&digest, number) != *name {
                return Err(CHANGED.into());
            }
            previous = Some(Previous { event, digest });
        }
        Ok(previous)
    }

    pub(super) fn stage(
        &self,
        root: &Path,
        mixed: RenderedMix,
        prior: Option<Previous<'_>>,
        file: &mut OsuFile,
        inputs: &mut Vec<(PathBuf, String)>,
        names: &mut BTreeSet<String>,
    ) -> Result<(String, StagedMix), String> {
        let hash = sha256_hex(&mixed.bytes);
        let (name, reuse) = match prior {
            Some(old) if old.digest == hash => (old.event.path.clone(), true),
            other => {
                if let Some(old) = other {
                    inputs.push((root.join(&old.event.path), old.digest));
                    file.remove_storyboard_sample(old.event.line).map_err(|_| CHANGED)?;
                }
                let name =
                    (1..=u32::MAX).map(|i| self.name(&hash, i)).find(|name| !name_is_reserved(name, names)).ok_or("No safe timed sample name is available.")?;
                names.insert(name.clone());
                (name, false)
            }
        };
        let mix = StagedMix { path: root.join(&name), wav: mixed.bytes, reuse, overwrite_digest: None, index: None, notes: mixed.notes, default_copy: None };
        Ok((name, mix))
    }
}
