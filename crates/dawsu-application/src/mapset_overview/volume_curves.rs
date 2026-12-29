//! P3-05 S4: the volume curves (Levels) of every difficulty of the open mapset, kept in memory
//! with undo and redo, loaded once per mapset folder and saved by one background writer.
//!
//! The curves live in app data (`<projects root>/volume-curves-<hash>.json`), never in an `.osu`
//! file: editing a curve never edits a map. Nothing here touches the disk on the UI thread. The
//! loader and every write run on their own threads; edits made while a write runs are coalesced
//! into one more write (latest snapshot wins). A corrupt file is renamed aside before the first
//! write and a file from a newer dawsu! puts the curves in read-only mode; neither is ever
//! overwritten.

use super::RowStatus;
use crate::Application;
use crate::project_file::rename_row;
use dawsu_hitsounding::volume_envelope::{LEVEL_MIN_VOLUME, VolumeEnvelope};
use dawsu_hitsounding::volume_group::{CurveEdit, GroupMode, apply_group};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;

/// The curves file format version this build reads and writes.
pub const CURVES_FILE_VERSION: u64 = 1;
/// Undo steps kept per mapset folder.
pub const CURVE_HISTORY_CAP: usize = 100;

/// One volume curve per difficulty, keyed by the lower-case `.osu` file name.
pub type Curves = BTreeMap<String, VolumeEnvelope>;

/// Whether the curves of the current folder can be shown and edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveLoad {
    /// Not read yet (the panel was not visible) or being read.
    Loading,
    /// Loaded and editable.
    Ready,
    /// Shown but never edited or written (a newer or unreadable file).
    ReadOnly,
}

/// The curves file as read by [`load`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Loaded {
    /// No file yet: no curves.
    Missing,
    Curves(Curves),
    /// The file could not be parsed (the overview loader renames it aside; Export never does).
    Corrupt(String),
    /// Saved by a newer dawsu! (`version` above [`CURVES_FILE_VERSION`]).
    Newer(u64),
    /// The file exists but could not be read.
    ReadError(String),
}

impl Loaded {
    /// The curves, or why this build cannot use the file.
    pub(crate) fn into_result(self) -> Result<Curves, String> {
        match self {
            Loaded::Missing => Ok(Curves::new()),
            Loaded::Curves(curves) => Ok(curves),
            Loaded::Newer(version) => Err(format!("Unsupported volume curves version {version}.")),
            Loaded::Corrupt(e) | Loaded::ReadError(e) => Err(e),
        }
    }
}

/// What the loader thread sends back.
struct LoadMsg {
    path: PathBuf,
    curves: Curves,
    read_only: bool,
    status: Option<String>,
}

/// A write running on its own thread.
struct InFlight {
    revision: u64,
    recv: mpsc::Receiver<Result<(), String>>,
    handle: JoinHandle<()>,
}

/// Test gates and counters; they survive a folder change like the overview's `permits`.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct CurveGates {
    /// How many loads may finish.
    pub(crate) load_permits: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// How many writes may write.
    pub(crate) write_permits: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) loads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Writes that reached the gate.
    pub(crate) writes_held: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Writes that finished writing the file.
    pub(crate) writes_done: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// `(what, thread)` for every load, write and flush.
    pub(crate) threads: std::sync::Arc<std::sync::Mutex<Vec<(&'static str, std::thread::ThreadId)>>>,
}

#[cfg(test)]
impl Default for CurveGates {
    fn default() -> Self {
        Self {
            load_permits: std::sync::Arc::new(usize::MAX.into()),
            write_permits: std::sync::Arc::new(usize::MAX.into()),
            loads: Default::default(),
            writes_held: Default::default(),
            writes_done: Default::default(),
            threads: Default::default(),
        }
    }
}

#[cfg(test)]
impl CurveGates {
    fn note(&self, what: &'static str) {
        self.threads.lock().unwrap().push((what, std::thread::current().id()));
    }

    fn take(permits: &std::sync::atomic::AtomicUsize) {
        use std::sync::atomic::Ordering::SeqCst;
        loop {
            let n = permits.load(SeqCst);
            if n > 0 && permits.compare_exchange(n, n - 1, SeqCst, SeqCst).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

/// The volume curves of one mapset folder (one field of `OverviewJobs`).
#[derive(Default)]
pub struct VolumeCurvesState {
    folder: PathBuf,
    curves: Curves,
    group: Option<GroupMode>,
    history: Vec<Curves>,
    redo: Vec<Curves>,
    loaded: Option<bool>,
    status: Option<String>,
    /// The curves file, known once loaded.
    path: Option<PathBuf>,
    /// Rises on every change of `curves`.
    revision: u64,
    /// The revision on disk.
    persisted: u64,
    /// The revision whose write failed; not retried until the next change or a flush.
    failed: Option<u64>,
    load: Option<mpsc::Receiver<LoadMsg>>,
    write: Option<InFlight>,
    /// Writes and flushes of earlier states; the next loader waits for them first.
    pending: Vec<JoinHandle<()>>,
    #[cfg(test)]
    pub(crate) gates: CurveGates,
}

impl VolumeCurvesState {
    /// Whether the curves are loaded, still loading, or read-only.
    pub fn load_state(&self) -> CurveLoad {
        match self.loaded {
            None => CurveLoad::Loading,
            Some(false) => CurveLoad::Ready,
            Some(true) => CurveLoad::ReadOnly,
        }
    }

    /// The mapset folder these curves belong to.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn curves(&self) -> &Curves {
        &self.curves
    }

    /// The curve of the difficulty at `diff` (a row path or `.osu` file name).
    pub fn curve(&self, diff: &Path) -> Option<&VolumeEnvelope> {
        self.curves.get(&curve_key(diff)?)
    }

    pub fn group(&self) -> Option<GroupMode> {
        self.group
    }

    pub fn can_undo(&self) -> bool {
        self.loaded == Some(false) && !self.history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.loaded == Some(false) && !self.redo.is_empty()
    }

    /// The last load or write problem, for the lane.
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// Edits not yet on disk.
    pub fn is_dirty(&self) -> bool {
        self.revision != self.persisted
    }

    pub fn is_writing(&self) -> bool {
        self.write.is_some()
    }

    fn in_flight(&self) -> bool {
        self.load.is_some() || self.write.is_some() || self.wants_write()
    }

    fn wants_write(&self) -> bool {
        self.loaded == Some(false) && self.path.is_some() && self.is_dirty() && self.failed != Some(self.revision)
    }

    /// Another folder opened or the map closed: flushes a dirty snapshot on a thread (after the
    /// write in flight), then drops the curves, the history and the status.
    pub(super) fn reset(&mut self, folder: &Path) {
        let old = std::mem::take(self);
        let mut pending = old.pending;
        pending.extend(old.write.map(|w| w.handle));
        let flush = old.loaded == Some(false) && old.revision != old.persisted;
        if let (true, Some(path)) = (flush, old.path) {
            let curves = old.curves;
            let earlier = std::mem::take(&mut pending);
            #[cfg(test)]
            let gates = old.gates.clone();
            pending.push(std::thread::spawn(move || {
                #[cfg(test)]
                gates.note("flush");
                for h in earlier {
                    let _ = h.join();
                }
                #[cfg(test)]
                CurveGates::take(&gates.write_permits);
                let _ = write_curves(&path, &curves);
                #[cfg(test)]
                gates.writes_done.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }));
        }
        *self = Self {
            folder: folder.to_path_buf(),
            pending,
            #[cfg(test)]
            gates: old.gates,
            ..Default::default()
        };
    }

    /// Difficulties of `folder` got other file names, and the file on disk has them already. Also
    /// written again, since a write that runs now still has the old names.
    pub(crate) fn follow_names(&mut self, folder: &Path, names: &[(PathBuf, PathBuf)]) {
        if self.folder != folder {
            return;
        }
        if self.load.is_some() {
            self.reset(folder);
            return;
        }
        let mut renamed = false;
        for (old, new) in names.iter().filter_map(|(old, new)| Some((curve_key(old)?, curve_key(new)?))) {
            for curves in std::iter::once(&mut self.curves).chain(&mut self.history).chain(&mut self.redo) {
                renamed |= rename_row(curves, &old, &new);
            }
        }
        if renamed {
            self.revision += 1;
        }
    }

    /// A difficulty was deleted, and its curve in the file with it. Written again when it was here
    /// too: a load that ran meanwhile, or Undo, must not bring it back.
    fn forget(&mut self, diff: &Path) {
        if diff.parent() != Some(self.folder.as_path()) {
            return;
        }
        if self.load.is_some() {
            let folder = self.folder.clone();
            self.reset(&folder);
            return;
        }
        let Some(key) = curve_key(diff) else { return };
        let mut forgot = false;
        for curves in std::iter::once(&mut self.curves).chain(&mut self.history).chain(&mut self.redo) {
            forgot |= curves.remove(&key).is_some();
        }
        if forgot {
            self.revision += 1;
        }
    }

    fn start_load(&mut self, projects_root: PathBuf) {
        let folder = self.folder.clone();
        let earlier = std::mem::take(&mut self.pending);
        let (send, recv) = mpsc::channel();
        self.load = Some(recv);
        #[cfg(test)]
        let gates = self.gates.clone();
        let loader = std::thread::spawn(move || {
            #[cfg(test)]
            gates.note("load");
            for h in earlier {
                let _ = h.join();
            }
            let msg = load_for_editing(storage_path(&projects_root, &folder));
            #[cfg(test)]
            {
                CurveGates::take(&gates.load_permits);
                gates.loads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            let _ = send.send(msg);
        });
        // It ends after the earlier writes, so whoever waits for it waits for them.
        self.pending.push(loader);
    }

    fn start_write(&mut self) {
        let Some(path) = self.path.clone() else { return };
        let curves = self.curves.clone();
        let (send, recv) = mpsc::channel();
        #[cfg(test)]
        let gates = self.gates.clone();
        let handle = std::thread::spawn(move || {
            #[cfg(test)]
            {
                gates.note("write");
                gates.writes_held.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                CurveGates::take(&gates.write_permits);
            }
            let result = write_curves(&path, &curves);
            #[cfg(test)]
            gates.writes_done.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = send.send(result);
        });
        self.write = Some(InFlight { revision: self.revision, recv, handle });
    }

    /// Records how the write of `revision` ended.
    fn finish_write(&mut self, revision: u64, result: Result<(), String>) -> Result<(), String> {
        match &result {
            Ok(()) => {
                self.persisted = revision;
                if self.failed.take().is_some() {
                    self.status = None;
                }
            }
            Err(e) => {
                self.failed = Some(revision);
                self.status = Some(e.clone());
            }
        }
        result
    }

    /// Records a change of `curves`: one undo step, redo cleared.
    fn push_history(&mut self, before: Curves) {
        self.history.push(before);
        if self.history.len() > CURVE_HISTORY_CAP {
            self.history.remove(0);
        }
        self.redo.clear();
        self.revision += 1;
    }
}

/// The curve key of a difficulty: its lower-case `.osu` file name.
pub fn curve_key(diff: &Path) -> Option<String> {
    diff.file_name().map(|n| n.to_string_lossy().to_lowercase())
}

/// `<projects root>/volume-curves-<hash>.json`, with the hash Shared Base uses for the
/// canonical mapset folder. Canonicalizes, so call it off the UI thread.
pub(crate) fn storage_path(projects_root: &Path, folder: &Path) -> PathBuf {
    path_as_is(projects_root, &folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf()))
}

/// [`storage_path`] of a folder that is canonical, or gone.
pub(crate) fn path_as_is(projects_root: &Path, folder: &Path) -> PathBuf {
    projects_root.join(format!("volume-curves-{}.json", crate::project::path_digest(folder)))
}

/// The file `bytes` with the curve of one difficulty under its new file name. `None` when it has none.
pub(crate) fn rename_difficulty(bytes: &[u8], old: &str, new: &str) -> Option<Vec<u8>> {
    let Loaded::Curves(mut curves) = parse(bytes) else { return None };
    if rename_row(&mut curves, &old.to_lowercase(), &new.to_lowercase()) { encode(&curves).ok() } else { None }
}

/// The file `bytes` without the curve of one difficulty. `None` when it has none.
pub(crate) fn without_difficulty(bytes: &[u8], name: &str) -> Result<Option<Vec<u8>>, String> {
    let mut curves = parse(bytes).into_result()?;
    if curves.remove(&name.to_lowercase()).is_some() { encode(&curves).map(Some) } else { Ok(None) }
}

#[derive(Serialize)]
struct FileOut<'a> {
    version: u64,
    curves: &'a Curves,
}

#[derive(Deserialize)]
struct FileIn {
    curves: Curves,
}

/// Reads and normalises the curves file. Never writes or renames (Export reuses it).
pub(crate) fn load(path: &Path) -> Loaded {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing,
        Err(e) => return Loaded::ReadError(e.to_string()),
    };
    parse(&bytes)
}

pub(crate) fn parse(bytes: &[u8]) -> Loaded {
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(v) => v,
        Err(e) => return Loaded::Corrupt(e.to_string()),
    };
    // The version first: a newer file may hold curve kinds this build cannot parse.
    let Some(version) = value.get("version").and_then(serde_json::Value::as_u64) else {
        return Loaded::Corrupt("no version".into());
    };
    if version > CURVES_FILE_VERSION {
        return Loaded::Newer(version);
    }
    match serde_json::from_value::<FileIn>(value) {
        Ok(file) => Loaded::Curves(normalise(file.curves)),
        Err(e) => Loaded::Corrupt(e.to_string()),
    }
}

/// Lower-case keys, sorted unique points (`VolumeEnvelope::new`), then the 6 % Level floor.
fn normalise(curves: Curves) -> Curves {
    curves
        .into_iter()
        .map(|(key, env)| {
            let mut env = VolumeEnvelope::new(env.points);
            for p in &mut env.points {
                p.volume = p.volume.max(LEVEL_MIN_VOLUME);
            }
            (key.to_lowercase(), env)
        })
        .filter(|(_, env)| !env.is_empty())
        .collect()
}

fn write_curves(path: &Path, curves: &Curves) -> Result<(), String> {
    let parent = path.parent().ok_or("Invalid volume curves path.")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("Could not save volume curves: {e}"))?;
    dawsu_foundation::safe_write::write_new(path, &encode(curves)?).map_err(|e| format!("Could not save volume curves: {e}"))
}

pub(crate) fn encode(curves: &Curves) -> Result<Vec<u8>, String> {
    serde_json::to_vec_pretty(&FileOut { version: CURVES_FILE_VERSION, curves }).map_err(|e| format!("Could not save volume curves: {e}"))
}

/// The loader thread's work: read, and rename an unreadable file aside before anything writes.
fn load_for_editing(path: PathBuf) -> LoadMsg {
    let (curves, read_only, status) = match load(&path) {
        Loaded::Missing => (Curves::new(), false, None),
        Loaded::Curves(curves) => (curves, false, None),
        Loaded::Newer(_) => (Curves::new(), true, Some("Volume curves were saved by a newer dawsu!; editing is off".to_string())),
        Loaded::ReadError(e) => (Curves::new(), true, Some(format!("Volume curves file could not be read ({e}); editing is off"))),
        Loaded::Corrupt(_) => match keep_aside(&path) {
            Some(name) => (Curves::new(), false, Some(format!("Volume curves file was unreadable; kept as {name}"))),
            None => (Curves::new(), true, Some("Volume curves file was unreadable and could not be kept aside; editing is off".to_string())),
        },
    };
    LoadMsg { path, curves, read_only, status }
}

/// Renames `<name>.json` to a free `<name>.corrupt-<unix seconds>.json` and returns the new name.
pub(crate) fn keep_aside(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // A rename replaces an existing target on Windows: only a free name is used.
    let target = (0..100).map(|n| path.with_file_name(format!("{stem}.corrupt-{}.json", secs + n))).find(|t| !t.exists())?;
    dawsu_foundation::safe_write::rename_waiting(path, &target).ok()?;
    Some(target.file_name()?.to_string_lossy().into_owned())
}

impl Application {
    /// The volume curves of the open mapset folder.
    pub fn volume_curves(&self) -> &VolumeCurvesState {
        &self.jobs.async_jobs.mapset_overview.volume_curves
    }

    /// The curves are loading or being written (native keeps polling).
    pub(super) fn volume_curves_in_flight(&self) -> bool {
        self.jobs.async_jobs.mapset_overview.volume_curves.in_flight()
    }

    /// Applies one gesture to the curve of `diff` (a row path or `.osu` file name), and with
    /// group editing on to every grouped row (every readable osu!standard row). One undo step.
    /// Refused (`false`) while loading or read-only, for an unknown or non-osu!standard row, and
    /// when the edit changes nothing.
    pub fn volume_curve_edit(&mut self, diff: &Path, edit: CurveEdit) -> bool {
        let Some(key) = curve_key(diff) else { return false };
        let st = &mut self.jobs.async_jobs.mapset_overview;
        let rows: Vec<String> =
            st.overview.rows.iter().filter(|r| matches!(r.mode, 0 | 2) && r.status == RowStatus::Ready).filter_map(|r| curve_key(&r.path)).collect();
        let vc = &mut st.volume_curves;
        if vc.loaded != Some(false) || !rows.contains(&key) {
            return false;
        }
        let grouped: Vec<&String> = if vc.group.is_some() { rows.iter().collect() } else { vec![&key] };
        let mut work: Curves = grouped.iter().map(|k| ((*k).clone(), vc.curves.get(*k).cloned().unwrap_or_default())).collect();
        apply_group(edit, &key, &mut work, vc.group);
        let mut next = vc.curves.clone();
        for (k, env) in work {
            if env.is_empty() {
                next.remove(&k);
            } else {
                next.insert(k, env);
            }
        }
        if next == vc.curves {
            return false;
        }
        let before = std::mem::replace(&mut vc.curves, next);
        vc.push_history(before);
        self.bump_view_revision();
        true
    }

    /// Steps back one gesture (on every row it changed).
    pub fn volume_curve_undo(&mut self) -> bool {
        let vc = &mut self.jobs.async_jobs.mapset_overview.volume_curves;
        if !vc.can_undo() {
            return false;
        }
        let previous = vc.history.pop().unwrap_or_default();
        vc.redo.push(std::mem::replace(&mut vc.curves, previous));
        vc.revision += 1;
        self.bump_view_revision();
        true
    }

    pub fn volume_curve_redo(&mut self) -> bool {
        let vc = &mut self.jobs.async_jobs.mapset_overview.volume_curves;
        if !vc.can_redo() {
            return false;
        }
        let next = vc.redo.pop().unwrap_or_default();
        vc.history.push(std::mem::replace(&mut vc.curves, next));
        vc.revision += 1;
        self.bump_view_revision();
        true
    }

    /// Group editing for the next gestures (`None`: each edit changes only its row).
    pub fn set_group_editing(&mut self, group: Option<GroupMode>) {
        let vc = &mut self.jobs.async_jobs.mapset_overview.volume_curves;
        if vc.group != group {
            vc.group = group;
            self.bump_view_revision();
        }
    }

    pub(crate) fn forget_volume_curve(&mut self, diff: &Path) {
        self.jobs.async_jobs.mapset_overview.volume_curves.forget(diff);
    }

    /// Called once per overview poll: starts the load when the panel is visible, receives the
    /// load and write results, and starts one write when the curves are dirty.
    pub(super) fn poll_volume_curves(&mut self) {
        let projects_root = self.doc_session.project_root.clone().unwrap_or_else(|| self.shell.data_root.join("projects"));
        let st = &mut self.jobs.async_jobs.mapset_overview;
        let visible = st.visible;
        let vc = &mut st.volume_curves;
        if visible && vc.loaded.is_none() && vc.load.is_none() && !vc.folder.as_os_str().is_empty() {
            vc.start_load(projects_root);
        }
        let mut status = None;
        let mut changed = false;
        if let Some(recv) = &vc.load {
            match recv.try_recv() {
                Ok(msg) => {
                    vc.load = None;
                    vc.path = Some(msg.path);
                    vc.curves = msg.curves;
                    vc.loaded = Some(msg.read_only);
                    vc.status = msg.status.clone();
                    status = msg.status;
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    vc.load = None;
                    vc.loaded = Some(true);
                    let msg = "Volume curves could not be loaded; editing is off".to_string();
                    vc.status = Some(msg.clone());
                    status = Some(msg);
                    changed = true;
                }
            }
        }
        if let Some(write) = &vc.write {
            let result = match write.recv.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("Could not save volume curves.".to_string())),
            };
            if let Some(result) = result {
                let revision = write.revision;
                vc.write = None;
                if let Err(e) = vc.finish_write(revision, result) {
                    status = Some(e);
                }
                changed = true;
            }
        }
        if vc.write.is_none() && vc.wants_write() {
            vc.start_write();
        }
        if let Some(status) = status {
            self.set_status(status);
        } else if changed {
            self.bump_view_revision();
        }
    }

    /// Before the window closes: waits for a write that runs, then writes what is still not on disk
    /// on this thread, also after an earlier write failed.
    pub fn save_volume_curves_now(&mut self) -> Result<(), String> {
        let vc = &mut self.jobs.async_jobs.mapset_overview.volume_curves;
        for earlier in vc.pending.drain(..) {
            let _ = earlier.join();
        }
        let mut result = Ok(());
        let mut tried = vc.persisted;
        if let Some(write) = vc.write.take() {
            // A writer that died sends nothing, and then `recv` ends with an error.
            let written = write.recv.recv().unwrap_or_else(|_| Err("Could not save volume curves.".to_string()));
            result = vc.finish_write(write.revision, written);
            tried = write.revision;
        }
        // One that failed only just now has waited for the file already.
        if tried != vc.revision
            && vc.loaded == Some(false)
            && let Some(path) = vc.path.clone()
        {
            let written = write_curves(&path, &vc.curves);
            result = vc.finish_write(vc.revision, written);
        }
        self.bump_view_revision();
        result
    }

    #[cfg(test)]
    pub(crate) fn volume_curve_gates(&self) -> CurveGates {
        self.jobs.async_jobs.mapset_overview.volume_curves.gates.clone()
    }
}
