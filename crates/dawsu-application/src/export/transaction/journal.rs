//! Write-ahead evidence for reviewed output and Save. The caller holds all mapset
//! locks until publication, bookkeeping and any guarded rollback are finished.
use super::*;
mod marker;
pub(crate) mod put_back;
mod retry;
pub(crate) mod settle;
use crate::{mixes::StagedMix, project::Project};

#[derive(Serialize)]
struct Entry {
    path: PathBuf,
    prior: Option<PathBuf>,
    before: Option<String>,
    planned: Option<String>,
    #[serde(skip)]
    ledger: Option<pending::Ledger>,
}

// Unlike private records with no planned digest, a sample returning to the skin must
// be absent after the write. Rollback may only recreate it into that vacant slot.
fn is_output(path: &Path, planned: &Option<String>) -> bool {
    planned.is_some() || pending::return_to_skin::is_slot(path)
}

impl Entry {
    fn current(&self) -> Result<Option<String>, String> {
        Ok(optional(&self.path)?.as_deref().map(sha256_hex))
    }

    fn restore(&self) -> Result<(), String> {
        let now = self.current()?;
        if now == self.before {
            return Ok(());
        }
        // Only restore published files whose contents still match our write.
        // Private metadata is serialized by the mapset and ledger locks.
        if is_output(&self.path, &self.planned) && now != self.planned {
            return Err(format!("External change to {}", self.path.display()));
        }
        if let Some(prior) = &self.prior {
            let bytes = fs::read(prior).map_err(err)?;
            if self.before != Some(sha256_hex(&bytes)) {
                return Err(format!("Damaged recovery copy {}", prior.display()));
            }
            if now.is_some() {
                safe_write::write_new(&self.path, &bytes).map_err(err)?;
            } else {
                safe_write::create(&self.path, &bytes).map_err(err)?;
            }
        } else {
            fs::remove_file(&self.path).map_err(err)?;
        }
        Ok(())
    }
}

pub(crate) struct Journal {
    dir: PathBuf,
    entries: Vec<Entry>,
    markers: Vec<PathBuf>,
    armed: bool,
    unwritten: usize,
}

impl Journal {
    pub(crate) fn new(data: &Path) -> Result<Self, String> {
        let parent = data.join("mapset-locks");
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(err)?.as_nanos();
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = parent.join(format!("write-{}-{timestamp}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&dir).map_err(err)?;
        Ok(Self { dir, entries: Vec::new(), markers: Vec::new(), armed: false, unwritten: 0 })
    }

    pub(crate) fn folder(&mut self, data: &Path, folder: &Path) -> Result<(), String> {
        let root = folder.canonicalize().map_err(err)?;
        let marker = data.join("mapset-locks").join(pending::mapset_key(&root)).with_extension("journal");
        if !self.markers.contains(&marker) {
            self.markers.push(marker);
            self.track(&export_manifest::manifest_path(data, &root), None)?;
            let dir = original_snapshot::snapshot_dir(data, &root);
            self.track(&dir.join("after-revert.json"), None)?;
            self.track(&dir.join("created.json"), None)?;
        }
        Ok(())
    }

    pub(crate) fn track(&mut self, path: &Path, planned: Option<String>) -> Result<(), String> {
        let bytes = optional(path)?;
        let before = bytes.as_deref().map(sha256_hex);
        let prior = if let Some(bytes) = bytes {
            let p = self.dir.join(format!("prior-{}", self.entries.len()));
            safe_write::create(&p, &bytes).map_err(err)?;
            if fs::read(&p).map_err(err)? != bytes {
                return Err(format!("Failed to verify {}", p.display()));
            }
            Some(p)
        } else {
            None
        };
        self.entries.push(Entry { path: path.to_owned(), prior, before, planned, ledger: None });
        Ok(())
    }

    pub(crate) fn ledger(&mut self, ledger: Option<&pending::Ledger>) -> Result<(), String> {
        if let Some(ledger) = ledger {
            ledger.scoped(|p| self.track(p, None))?;
            self.entries.last_mut().unwrap().ledger = Some(ledger.clone());
        }
        Ok(())
    }

    pub(crate) fn skip_unwritten(&mut self, count: usize) {
        self.unwritten = count;
    }

    pub(super) fn samples<'a>(&mut self, ledger: Option<&pending::Ledger>, mixes: impl Iterator<Item = &'a StagedMix>) -> Result<BTreeSet<String>, String> {
        let mut written = BTreeSet::new();
        self.ledger(ledger)?;
        for mix in mixes.filter(|m| !m.is_reused()) {
            self.track(&mix.path, Some(mix.digest()))?;
            written.insert(mix.path.file_name().and_then(|n| n.to_str()).ok_or("Invalid sample name")?.to_ascii_lowercase());
        }
        Ok(written)
    }

    pub(crate) fn arm(&mut self) -> Result<(), String> {
        let bytes = serde_json::to_vec(&self.entries).map_err(err)?;
        for (i, marker) in self.markers.iter().enumerate() {
            if let Err(e) = safe_write::create(marker, &bytes) {
                self.armed = true;
                for prior in &self.markers[..i] {
                    safe_write::remove_waiting(prior).map_err(err)?;
                }
                self.armed = false;
                return Err(err(e));
            }
        }
        self.armed = true;
        Ok(())
    }

    /// The files are as they should be, so a marker that another program holds is no failure: it and
    /// the copies stay, and the next look clears them. Its receipt goes first, because a marker
    /// beside one waits for the same Save.
    fn release(&mut self) {
        let mut held = false;
        for marker in &self.markers {
            let _ = safe_write::remove_waiting(&marker.with_extension("retry"));
            held |= safe_write::remove_waiting(marker).is_err();
        }
        self.armed = held;
    }

    fn interrupted(&self, cause: String, detail: String) -> String {
        format!("{cause}. Disk changes may remain ({detail}). Recovery required: {}", self.markers[0].display())
    }

    // apply() already unwinds its own outputs and may intentionally leave a
    // staged project for recovery. Never undo someone else's conflicting edit.
    pub(super) fn applied<T>(&mut self, result: Result<T, String>) -> Result<T, String> {
        let Err(cause) = result else { return result };
        for entry in &self.entries {
            if is_output(&entry.path, &entry.planned) && entry.current().as_ref() != Ok(&entry.before) {
                return Err(self.interrupted(cause, entry.path.display().to_string()));
            }
        }
        // Publication can leave an empty ledger or reorder replaced entries.
        for entry in &self.entries {
            if let Some(ledger) = &entry.ledger
                && let Err(detail) = ledger.scoped(|_| entry.restore())
            {
                return Err(self.interrupted(cause, detail));
            }
        }
        self.release();
        Err(cause)
    }

    pub(crate) fn finish<T>(mut self, result: Result<T, String>, project: Option<&Project>) -> Result<T, String> {
        if let Err(cause) = result {
            let rollback = (|| {
                if let Some(project) = project {
                    project.check_current()?;
                }
                // Restore difficulties before removing any sample they may use.
                for entry in self.entries.iter().rev().skip(self.unwritten) {
                    if let Some(ledger) = &entry.ledger {
                        ledger.scoped(|_| entry.restore())?;
                    } else {
                        entry.restore()?;
                    }
                }
                Ok(())
            })();
            if let Err(detail) = rollback {
                return Err(self.interrupted(cause, detail));
            }
            self.release();
            return Err(cause);
        }
        self.release();
        result
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        if !self.armed {
            for entry in &self.entries {
                if let Some(prior) = &entry.prior {
                    let _ = fs::remove_file(prior);
                }
            }
            let _ = fs::remove_dir(&self.dir);
        }
    }
}
