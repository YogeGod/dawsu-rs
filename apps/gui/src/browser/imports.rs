//! Puts browser samples in the map without blocking the UI: a sample that "Start at hit" must cut
//! is decoded, cut and written on a worker ([`StageJob`]); the map change follows once it is done.
//! A sample with nothing to stage (the setting off, the map's own file, or a copy staged before)
//! goes in at once.

use super::Browser;
use dawsu_application::Application;
use dawsu_application::sample_trim::{ImportSource, StageJob, staged_now};
use dawsu_foundation::SampleIdentity;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What to do with the staged files.
pub(crate) enum ImportThen {
    /// The lane (source key) gets the sample (Select, Enter, a drop on a lane).
    Assign { lane: String },
    /// One new lane (Import of one sample, a drop on the empty timeline).
    AddLane,
    /// One new lane for a row of the drum map (a drop on a drum row).
    DrumRow { row_id: String },
    /// New lanes, or the `replace` lane's sample plus new lanes (a multi-sample drop or Import).
    AddLanes { replace: Option<SampleIdentity> },
    /// Matches samples by osu! hitsound slot to replace existing lanes in place, adding unmatched
    /// samples as new lanes, all in one undo step.
    AutoFitPack,
}

/// A file's size and time.
type Stamp = Option<(u64, std::time::SystemTime)>;

fn stamp(file: &Path) -> Stamp {
    std::fs::metadata(file).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

pub(crate) struct PendingImport {
    map: PathBuf,
    /// `document_generation` when the mapper asked: a reopened difficulty has the same path.
    generation: u64,
    /// The picked files as they were then.
    files: Vec<(PathBuf, Stamp)>,
    then: ImportThen,
    job: StageJob,
}

/// Imports `sources` into `map`: at once when nothing needs a decode, else after a worker staged them.
pub(crate) fn queue(app: &mut Application, browser: &mut Browser, map: PathBuf, sources: Vec<ImportSource>, then: ImportThen) {
    if sources.is_empty() {
        return;
    }
    let ready: Option<Vec<PathBuf>> = sources.iter().map(|s| staged_now(app.data_root(), s)).collect();
    if browser.pending_imports.is_empty()
        && let Some(paths) = ready
    {
        return finish(app, browser, &map, then, paths.into_iter().map(Ok).collect());
    }
    let generation = app.document_generation();
    let files = sources.iter().map(|s| (s.path.clone(), stamp(&s.path))).collect();
    let job = match ready {
        // Behind an import still staging, a ready one waits its turn.
        Some(paths) => StageJob::done(paths.into_iter().map(Ok).collect()),
        None => StageJob::start(app.data_root().to_path_buf(), sources),
    };
    browser.pending_imports.push(PendingImport { map, generation, files, then, job });
}

/// Applies the imports whose staging is done. Runs every frame, whether or not the browser shows.
pub(crate) fn poll(ctx: &egui::Context, app: &mut Application, browser: &mut Browser) {
    if browser.pending_imports.is_empty() {
        return;
    }
    // In queue order, so two imports land in the order the user made them.
    for p in std::mem::take(&mut browser.pending_imports) {
        match p.job.try_take() {
            Some(mut staged) if browser.pending_imports.is_empty() => {
                if app.document_generation() != p.generation {
                    app.set_error(Some("The difficulty was saved or reopened during import. Add the sample again.".into()));
                    continue;
                }
                for (result, (file, before)) in staged.iter_mut().zip(&p.files) {
                    if stamp(file) != *before {
                        let name = file.file_name().unwrap_or_default().to_string_lossy();
                        *result = Err(format!("{name} changed while it was being read. Add it again."));
                    }
                }
                finish(app, browser, &p.map, p.then, staged);
            }
            Some(staged) => browser.pending_imports.push(PendingImport { job: StageJob::done(staged), ..p }),
            None => browser.pending_imports.push(p),
        }
    }
    if !browser.pending_imports.is_empty() {
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

fn finish(app: &mut Application, browser: &mut Browser, map: &Path, then: ImportThen, staged: Vec<Result<PathBuf, String>>) {
    // The user opened another map while the worker ran: the samples were for the old one.
    if app.document().map(|d| d.path.as_path()) != Some(map) {
        app.set_error(Some("Difficulty changed. Select the file again.".into()));
        return;
    }
    if let ImportThen::Assign { lane } = &then
        && app
            .document()
            .and_then(|d| d.composer.lanes.get(app.active_lane()))
            .is_none_or(|current| dawsu_application::presentation::scene_lane_key(current) != *lane)
    {
        app.set_error(Some("Active lane changed. Check the lane and retry.".into()));
        return;
    }
    let count = staged.len();
    let first_ok = staged.first().is_some_and(Result::is_ok);
    let mut paths = Vec::new();
    let mut first_err = None;
    for result in staged {
        match result {
            Ok(path) => paths.push(path),
            Err(err) => {
                first_err.get_or_insert(err);
            }
        }
    }
    if paths.is_empty() {
        if let Some(err) = first_err {
            app.set_error(Some(err));
        }
        return;
    }
    let skipped = count - paths.len();
    let result = match then {
        ImportThen::Assign { lane } => dawsu_application::presentation::assign_sample(app, map, &lane, paths.swap_remove(0), false),
        ImportThen::AddLane => app.add_lane_from_file(map, &paths[0]).map(|_| ()),
        ImportThen::DrumRow { row_id } => app.add_lane_from_file(map, &paths[0]).map(|lane| {
            browser.new_drum_lanes.push((map.to_path_buf(), row_id, dawsu_application::presentation::scene_lane_key(&lane)));
        }),
        // The lane keeps its sound when the sample meant for it could not be read.
        ImportThen::AddLanes { replace } => app.drop_samples(map, replace.filter(|_| first_ok), &paths).map(|()| {
            let failed_tail = app.status().split_once("Not added:").map(|(_, rest)| rest.to_string()).unwrap_or_default();
            crate::timeline_dnd::warn_mp3_drops(app, &paths, &failed_tail);
        }),
        ImportThen::AutoFitPack => app.auto_fit_samples(map, &paths).map(|()| {
            let failed_tail = app.status().split_once("Not added:").map(|(_, rest)| rest.to_string()).unwrap_or_default();
            crate::timeline_dnd::warn_mp3_drops(app, &paths, &failed_tail);
        }),
    };
    if let Err(err) = result {
        app.set_error(Some(err));
    } else if let Some(err) = first_err {
        app.set_error(Some(format!("Skipped {skipped} of {count} samples. {err}")));
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/browser/imports.rs"]
mod tests;
