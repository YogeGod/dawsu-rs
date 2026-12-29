//! The integration tests of dawsu-application, in one program: each test program links the whole
//! application again. Only `data_folder_override.rs` stays apart, because it changes its process.

mod commands;
mod copy_mixes;
mod corpus_soak;
mod document;
mod drum_corpus_eval;
mod drum_rows_when_off;
mod export_osz;
mod export_osz_unsaved;
mod export_soak;
mod generate_mix;
mod mv_cases;
mod output;
mod recovery;
mod stale_job_status;
mod temp_folder;
mod wave_drum_bands;

use dawsu_application::Application;
use std::time::{Duration, Instant};

/// Polls until `done`, for at most 60 seconds. `what` names it when that is too long.
#[track_caller]
fn until(app: &mut Application, what: &str, done: impl Fn(&Application) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done(app) {
        app.poll();
        assert!(Instant::now() < deadline, "timed out waiting for {what}: {} {:?}", app.status(), app.error());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Polls until no job runs any more. The last one may have ended with an error.
#[track_caller]
fn poll_until_idle(app: &mut Application) {
    until(app, "the job", |app| !app.is_busy());
}
