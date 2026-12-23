//! The snapshots made in one mapset (the copy-samples-as-one-snapshot record), kept in dawsu!'s
//! data folder so placing a set again reuses its files.

use dawsu_foundation::{SampleIdentity, digest::sha256_hex, safe_write};
use dawsu_hitsounding::sound_sets::{SetSource, SoundSet};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAX_RECORD_BYTES: u64 = 16 * 1024 * 1024;

/// The snapshots made in one mapset, so placing a set again reuses its files.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SnapshotRecord {
    pub entries: Vec<SnapshotEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapshotEntry {
    pub set_id: String,
    /// The checksum of the set's sounds (ids, roles and audio), which names this version.
    pub audio: String,
    pub files: Vec<SnapshotFile>,
    /// False while the files are being written: a crash leaves the entry pending, never reused.
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapshotFile {
    pub member_id: String,
    pub name: String,
    pub sha256: String,
}

impl SnapshotRecord {
    /// Records the files of `entry` a Save wrote (`written`, lowercase names), adding to the
    /// finished entry for the same files, else replacing this version's entries with a finished
    /// one. Returns false when the Save wrote none of its files.
    pub fn add_written(&mut self, entry: &SnapshotEntry, written: &std::collections::BTreeSet<String>) -> bool {
        let files: Vec<SnapshotFile> = entry.files.iter().filter(|f| written.contains(&f.name.to_ascii_lowercase())).cloned().collect();
        if files.is_empty() {
            return false;
        }
        let same = |e: &&mut SnapshotEntry| {
            e.done
                && e.set_id == entry.set_id
                && e.audio == entry.audio
                && files.iter().all(|f| e.files.iter().all(|g| g.member_id != f.member_id || g.name == f.name))
        };
        match self.entries.iter_mut().find(|e| same(e)) {
            Some(existing) => {
                for file in files {
                    if !existing.files.iter().any(|g| g.member_id == file.member_id && g.name == file.name) {
                        existing.files.push(file);
                    }
                }
            }
            None => {
                self.entries.retain(|e| !(e.set_id == entry.set_id && e.audio == entry.audio));
                self.entries.push(SnapshotEntry { files, done: true, ..entry.clone() });
            }
        }
        true
    }
}

pub struct RecordFile {
    path: PathBuf,
    read: Option<Vec<u8>>,
    pub record: SnapshotRecord,
}

/// Where the record of a mapset folder is kept.
pub fn record_path(data_root: &Path, mapset: &Path) -> PathBuf {
    data_root.join("sound-set-snapshots").join(format!("{}.json", sha256_hex(mapset.to_string_lossy().as_bytes())))
}

impl RecordFile {
    pub fn open(data_root: &Path, mapset: &Path) -> Result<Self, String> {
        let path = record_path(data_root, mapset);
        let read = match std::fs::metadata(&path) {
            Ok(meta) if meta.len() > MAX_RECORD_BYTES => return Err("The saved hit snapshot record is too large.".into()),
            Ok(_) => Some(std::fs::read(&path).map_err(|e| format!("Reading the saved hit snapshot record: {e}"))?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.to_string()),
        };
        let record = match &read {
            Some(bytes) => serde_json::from_slice(bytes).map_err(|e| format!("Reading the saved hit snapshot record: {e}"))?,
            None => SnapshotRecord::default(),
        };
        Ok(Self { path, read, record })
    }

    pub fn write(&mut self) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(&self.record).map_err(|e| e.to_string())?;
        let folder = self.path.parent().expect("record has a folder");
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        match &self.read {
            Some(read) => {
                match safe_write::replace(&self.path, read, &bytes, &safe_write::BackupPolicy::new(folder.join("backups"), 5)).map_err(|e| e.to_string())? {
                    safe_write::WriteOutcome::Saved { .. } => {}
                    safe_write::WriteOutcome::ChangedOnDisk => return Err("The saved hit snapshot record changed on disk. Try again.".into()),
                }
            }
            None => safe_write::create(&self.path, &bytes).map_err(|e| e.to_string())?,
        }
        self.read = Some(bytes);
        Ok(())
    }

    /// The last finished snapshot of this version of the set, as the set on its mapset files.
    pub fn previous(&self, set: &SoundSet, audio: &str) -> Option<SoundSet> {
        previous_in(self.record.entries.iter().filter(|e| e.done), set, audio)
    }

    pub fn indexes(&self) -> impl Iterator<Item = u32> + '_ {
        self.record.entries.iter().flat_map(|e| e.files.iter()).filter_map(|f| match dawsu_hitsounding::rules::read_sample_file_name(&f.name) {
            Some(SampleIdentity::Standard { index, .. }) => Some(index.get()),
            _ => None,
        })
    }
}

/// The last snapshot among `entries` of this version of the set, as the set on its files.
pub fn previous_in<'a>(entries: impl DoubleEndedIterator<Item = &'a SnapshotEntry>, set: &SoundSet, audio: &str) -> Option<SoundSet> {
    {
        let entry = entries.rev().find(|e| e.set_id == set.id && e.audio == audio)?;
        let members = set
            .members
            .iter()
            .map(|m| {
                let file = entry.files.iter().find(|f| f.member_id == m.id)?;
                let mut m = m.clone();
                m.lane = dawsu_hitsounding::sound_sets::SetLane { source: SetSource::File, name: file.name.clone(), missing: false, kept: Default::default() };
                Some(m)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(SoundSet { members, ..set.clone() })
    }
}
