//! What a marker says about the write it was made for, in each of the formats dawsu! writes.

use super::*;
use serde::Deserialize;

/// One file of the write: how it was, and what it was to be. `None` is no file.
pub(super) struct Step {
    pub(super) path: PathBuf,
    pub(super) copy: Option<PathBuf>,
    pub(super) before: Option<String>,
    pub(super) after: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Now {
    Old,
    New,
    Changed,
}

impl Step {
    pub(super) fn is_map(&self) -> bool {
        self.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))
    }

    pub(super) fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    pub(super) fn now(&self) -> Result<Now, String> {
        let now = optional(&self.path)?.as_deref().map(sha256_hex);
        Ok(if now == self.before {
            Now::Old
        } else if now == self.after {
            Now::New
        } else {
            Now::Changed
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Save, Export, Export to osu! and Generate keysounds.
    Write,
    /// Revert and Undo revert. dawsu!'s own records count as files here.
    Revert,
    /// Only dawsu!'s lists of its sounds.
    Lists,
    Unreadable,
}

pub(super) struct Marker {
    pub(super) kind: Kind,
    /// The files that were to change.
    pub(super) steps: Vec<Step>,
    /// The records of a [`Kind::Write`]. Their new contents are not known.
    pub(super) records: Vec<Step>,
    /// The folder with the older copies.
    pub(super) copies: Option<PathBuf>,
    /// The write had a difficulty that keeps its bytes.
    pub(super) unchanged_map: bool,
}

impl Marker {
    pub(super) fn read(bytes: &[u8]) -> Self {
        Self::parse(bytes).unwrap_or(Self { kind: Kind::Unreadable, steps: Vec::new(), records: Vec::new(), copies: None, unchanged_map: false })
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct Entry {
            path: PathBuf,
            prior: Option<PathBuf>,
            before: Option<String>,
            planned: Option<String>,
        }
        type Reverted = (PathBuf, Vec<(PathBuf, Option<String>, Option<String>)>);
        let mut marker = Self { kind: Kind::Write, steps: Vec::new(), records: Vec::new(), copies: None, unchanged_map: false };
        let first: Vec<serde_json::Value> = serde_json::from_slice(bytes).ok()?;
        match first.first()?.as_str() {
            Some("sample ownership" | "cleanup") => marker.kind = Kind::Lists,
            Some(_) => {
                let (backup, changes): Reverted = serde_json::from_slice(bytes).ok()?;
                marker.kind = Kind::Revert;
                for (n, (path, before, after)) in changes.into_iter().enumerate() {
                    let copy = before.is_some().then(|| backup.join(format!("prior-{n}")));
                    marker.steps.push(Step { path, copy, before, after });
                }
                marker.copies = Some(backup);
            }
            None => {
                for Entry { path, prior, before, planned } in serde_json::from_slice::<Vec<Entry>>(bytes).ok()? {
                    let is_record = !is_output(&path, &planned);
                    let step = Step { path, copy: prior, before, after: planned };
                    if is_record { marker.records.push(step) } else { marker.steps.push(step) }
                }
                let copies = marker.all().find_map(|step| step.copy.as_ref()?.parent().map(Path::to_path_buf));
                marker.copies = copies;
            }
        }
        marker.unchanged_map = marker.steps.iter().any(|step| step.is_map() && step.before == step.after);
        marker.steps.retain(|step| step.before != step.after);
        Some(marker)
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &Step> {
        self.steps.iter().chain(&self.records)
    }

    /// The keys of the mapsets it was made for: each has its `created.json` among the records.
    pub(super) fn mapsets(&self) -> impl Iterator<Item = String> {
        self.records.iter().filter(|step| step.name() == "created.json").filter_map(|step| Some(step.path.parent()?.file_name()?.to_str()?.to_owned()))
    }

    /// The Save changes no difficulty, only the session and maybe sounds.
    pub(super) fn same_map(&self) -> bool {
        self.unchanged_map && !self.steps.iter().any(Step::is_map)
    }

    /// The session still waits for the end of the Save, so its hits need the sounds as they were.
    pub(super) fn session_waits(&self) -> Result<bool, String> {
        for record in self.records.iter().filter(|step| step.path.extension().is_some_and(|e| e == "json")) {
            let Some(bytes) = optional(&record.path)? else { continue };
            let Ok(file) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return Ok(true) };
            if ["gain_recovery", "unwritten", "sound_sets"].iter().any(|kept| file["settings"][*kept]["before"].is_string()) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
