//! A mania sibling supplies gameplay slots only. The editable difficulty
//! remains the standard/catch host and never receives mania hit objects.
use crate::Application;
use dawsu_keysounding::performance::Reference;
use dawsu_osu_format::OsuFile;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

type ResultMap = Result<(Reference, OsuFile), String>;
struct Request {
    generation: u64,
    revision: u64,
    expected: Option<Reference>,
    rx: mpsc::Receiver<ResultMap>,
}
#[derive(Default)]
pub(crate) struct State {
    loaded: Option<(u64, Reference, OsuFile)>,
    pending: Option<Request>,
    listing: Option<Listing>,
    failed: Option<(u64, Reference, String)>,
}

pub(crate) fn file(app: &Application) -> Result<&OsuFile, String> {
    let Some(want) = &app.keysound.keysounds.document.reference else {
        return app.document().map(|d| &d.file).ok_or_else(|| "Open a difficulty first.".into());
    };
    let generation = app.doc_session.document_generation;
    let state = &app.keysound.reference;
    if let Some((g, r, map)) = &state.loaded
        && generation == *g
        && r == want
    {
        return Ok(map);
    }
    if let Some((g, r, why)) = &state.failed
        && generation == *g
        && r == want
    {
        return Err(why.clone());
    }
    Err("Loading mania reference.".into())
}

pub(crate) fn read(path: &Path) -> ResultMap {
    let parent = path.parent().ok_or("Missing mapset folder.")?.canonicalize().map_err(|e| e.to_string())?;
    let real = path.canonicalize().map_err(|e| e.to_string())?;
    if real.parent() != Some(&parent) || !real.extension().is_some_and(|s| s.eq_ignore_ascii_case("osu")) {
        return Err("Choose a sibling .osu file.".into());
    }
    use std::io::Read;
    const MAX: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(&real).and_then(|f| f.take(MAX + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX {
        return Err("Mania reference exceeds 16 MB.".into());
    }
    let sha256 = dawsu_foundation::digest::sha256_hex(&bytes);
    let map = OsuFile::read(bytes).file;
    if map.value("General", "Mode").is_none_or(|v| v.trim() != "3") || map.format_version().is_none() {
        return Err("Choose an osu!mania difficulty from this mapset.".into());
    }
    Ok((Reference { name: path.file_name().and_then(|s| s.to_str()).ok_or("Invalid reference name.")?.into(), sha256 }, map))
}

pub(crate) fn sibling(app: &Application, name: &str) -> Result<PathBuf, String> {
    let d = app.document().ok_or("Open a difficulty first.")?;
    // On reopen the sibling scan may still describe the previous folder.
    // The stored basename is safe only as a single child under this host.
    let requested = Path::new(name);
    if requested.file_name() != Some(requested.as_os_str())
        || name.contains(['/', '\\', ':'])
        || !requested.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu"))
    {
        return Err("Choose a sibling .osu file.".into());
    }
    let path = d.path.with_file_name(name);
    if crate::keysound_ops::same_file_name(&path, &d.path) {
        return Err("Choose a different difficulty.".into());
    }
    Ok(path)
}
pub(super) fn request(app: &mut Application, name: &str, expected: Option<Reference>) -> Result<(), String> {
    if expected.is_none() && !app.document().is_some_and(|d| d.difficulties.iter().any(|p| p.file_name().and_then(|f| f.to_str()) == Some(name))) {
        return Err("Choose a listed mania difficulty.".into());
    }
    let path = sibling(app, name)?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read(&path));
    });
    app.keysound.reference.pending = Some(Request { generation: app.doc_session.document_generation, revision: app.keysounds_revision(), expected, rx });
    Ok(())
}

pub(crate) fn poll(app: &mut Application) {
    let generation = app.doc_session.document_generation;
    if app.keysound.reference.pending.is_none() {
        if let Some(want) = app.keysound.keysounds.document.reference.clone()
            && file(app).is_err()
            && !app.keysound.reference.failed.as_ref().is_some_and(|(g, r, _)| *g == generation && *r == want)
            && let Err(why) = request(app, &want.name, Some(want.clone()))
        {
            app.keysound.reference.failed = Some((generation, want, why));
            app.keysound.keysound_history.revision += 1;
            app.bump_view_revision();
        }
        return;
    }
    let Some(task) = app.keysound.reference.pending.as_ref() else { return };
    let result = match task.rx.try_recv() {
        Ok(r) => r,
        Err(mpsc::TryRecvError::Empty) => return,
        Err(_) => Err("Reference worker stopped.".into()),
    };
    let task = app.keysound.reference.pending.take().unwrap();
    if task.generation != generation || task.revision != app.keysounds_revision() || app.jobs.async_jobs.keysound_write.is_some() {
        return;
    }
    let result = result.and_then(|(r, map)| {
        if task.expected.as_ref().is_some_and(|expected| *expected != r) {
            return Err("Mania reference changed. Select it again to review assignments.".into());
        }
        if app.document().is_none_or(|d| d.file.value("General", "AudioFilename") != map.value("General", "AudioFilename")) {
            return Err("Choose a difficulty with the same song.".into());
        }
        Ok((r, map))
    });
    match result {
        Ok((r, map)) => {
            if app.keysound.keysounds.document.reference.as_ref() != Some(&r) {
                let before = app.keysound.keysounds.document.clone();
                app.keysound.keysounds.document.reference = Some(r.clone());
                app.keysound.keysound_history.record(before);
            } else {
                app.keysound.keysound_history.revision += 1;
            }
            app.keysound.reference.loaded = Some((generation, r, map));
            app.keysound.reference.failed = None;
            crate::keysound_ops::on_document_changed(app, true);
        }
        Err(why) => {
            if let Some(want) = task.expected {
                app.keysound.reference.failed = Some((generation, want, why.clone()));
            }
            app.set_error(Some(why));
            app.keysound.keysound_history.revision += 1;
        }
    }
    app.bump_view_revision();
}

// The overview has mode and version but no AudioFilename. Check the same
// bounded file as selection on a worker, never on the inspector thread.
struct Listing {
    generation: u64,
    rx: mpsc::Receiver<Option<serde_json::Value>>,
    rows: Vec<serde_json::Value>,
    next: usize,
}

pub(super) fn list(app: &mut Application, cancel: bool) -> Result<serde_json::Value, String> {
    use serde_json::{Value, json};
    const LIMIT: usize = 64;
    if cancel {
        app.keysound.reference.listing = None;
        return Ok(Value::Null);
    }
    let generation = app.document_generation();
    let mut next = 0;
    let mut rows = Vec::new();
    if let Some(mut job) = app.keysound.reference.listing.take().filter(|job| job.generation == generation) {
        loop {
            match job.rx.try_recv() {
                Ok(Some(row)) => job.rows.push(row),
                Ok(None) => {}
                Err(mpsc::TryRecvError::Empty) => {
                    app.keysound.reference.listing = Some(job);
                    return Ok(Value::Null);
                }
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
        next = job.next;
        rows = job.rows;
    }
    let d = app.document().ok_or("Open a difficulty first.")?;
    let song = d.file.value("General", "AudioFilename").filter(|s| !s.trim().is_empty()).ok_or("This difficulty has no song.")?;
    if next >= d.difficulties.len() {
        return Ok(Value::Array(rows));
    }
    let batch = &d.difficulties[next..];
    let paths = batch.iter().take(LIMIT).filter_map(|path| sibling(app, path.file_name()?.to_str()?).ok()).collect::<Vec<_>>();
    next += batch.len().min(LIMIT);
    // A message for every candidate lets closing the picker cancel even
    // a folder full of standard maps. The candidate limit bounds the queue.
    let (tx, rx) = mpsc::sync_channel(LIMIT);
    std::thread::Builder::new()
        .name("mania-references".into())
        .spawn(move || {
            for path in paths {
                let row = read(&path).ok().and_then(|(reference, map)| {
                    if map.value("General", "AudioFilename").as_deref() != Some(song.as_str()) {
                        return None;
                    }
                    let columns =
                        map.value("Difficulty", "CircleSize").and_then(|s| s.trim().parse::<f32>().ok()).unwrap_or(4.).round().clamp(1., 18.) as usize;
                    let version = map.value("Metadata", "Version").filter(|s| !s.trim().is_empty()).unwrap_or_else(|| reference.name.clone());
                    let version = version.chars().take(48).collect::<String>();
                    Some(json!({"name":reference.name, "version":version, "columns":columns}))
                });
                if tx.send(row).is_err() {
                    return;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    app.keysound.reference.listing = Some(Listing { generation, rx, rows, next });
    Ok(Value::Null)
}
