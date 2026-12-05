//! Gate (unchecked-state): every background job slot in `AsyncJobsState` must be checked by
//! `Application::is_busy`, or be listed below with a reason.
//!
//! Why: `apps/native/src/closing.rs` lets the window close when `is_busy()` is false. A job
//! slot that `is_busy` never reads (R-I129-S2: the sample preset job, `lib.rs:882`) lets the
//! app quit while the worker still writes into the data folder or the mapset.
//!
//! Jobs that write files but stay out of `is_busy` (so editing buttons keep working) must be
//! read by `AsyncJobsState::has_disk_write_in_flight`, which `closing.rs` also checks
//! (PL-FINDING-11).
//!
//! The check scans `src/async_jobs.rs` and `src/lib.rs` as text, like `tests/architecture.rs`.
//! Scope: `AsyncJobsState` only (not `sweep`, `export`, `autosave_job`, `stem_separation`).

use dawsu_test_support::workspace_root;
use std::fs;

/// Job slots `is_busy` does not read, one reason each. Remove an entry when `is_busy` starts
/// reading the slot; the test fails on an entry whose field no longer exists.
const NOT_IN_IS_BUSY: &[(&str, &str)] = &[
    (
        "vst3_scan",
        "not in is_busy when this gate was added; plug-in scan, no file write seen in the worker at GATE-1",
    ),
    (
        "keysounds_vst3_load",
        "not in is_busy when this gate was added; plug-in load, no file write seen in the worker at GATE-1",
    ),
    (
        "mixer_fx_add",
        "not in is_busy when this gate was added; FX plug-in load, no file write seen in the worker at GATE-1",
    ),
    (
        "mixer_fx_restore",
        "not in is_busy when this gate was added; FX plug-in reload, no file write seen in the worker at GATE-1",
    ),
    (
        "keysounds_preview_rx",
        "not in is_busy when this gate was added; preview clip, no file write seen in the worker at GATE-1",
    ),
    (
        "drum_vst_bounce",
        "writes under data_root/renders; the close guard waits through has_disk_write_in_flight (PL-FINDING-11)",
    ),
    (
        "keysounds_bounce",
        "writes WAVs into the mapset; the close guard waits through has_disk_write_in_flight (PL-FINDING-11)",
    ),
    (
        "sound_set_save",
        "writes a sound set; the close guard waits through has_disk_write_in_flight (PL-FINDING-11)",
    ),
    (
        "mapset_overview",
        "no mapset writes: reads .osu files and osu!.db; may refresh the Songs index cache (.sidx) in the data folder through an atomic safe_write, so an interrupted close loses nothing (P3-02 S1b)",
    ),
];

/// `is_busy` before the R-I129-S2 fix (commit 28af4b1): the reproduction the gate must catch.
const PRE_FIX_LIB_FIXTURE: &str =
    "impl Application {\n    pub fn is_busy(&self) -> bool {\n        self.busy\n    }\n}\n";

/// The job slots of `AsyncJobsState`: fields holding a worker channel or a `*Jobs` group.
fn job_slots(async_jobs_src: &str) -> Vec<String> {
    let start = async_jobs_src
        .find("struct AsyncJobsState {")
        .expect("struct AsyncJobsState not found in async_jobs.rs: update the gate");
    let mut slots = Vec::new();
    let (_, fields) = async_jobs_src[start..]
        .split_once('\n')
        .expect("struct has fields");
    for line in fields.lines() {
        let line = line.trim();
        if line == "}" {
            break;
        }
        let line = line.strip_prefix("pub(crate) ").unwrap_or(line);
        let Some((name, ty)) = line.split_once(':') else {
            continue;
        };
        let ty = ty.trim().trim_end_matches(',');
        if ty.contains("Receiver<") || ty.ends_with("Jobs") {
            slots.push(name.trim().to_string());
        }
    }
    assert!(
        !slots.is_empty(),
        "no job slots found in AsyncJobsState: update the gate"
    );
    slots
}

/// The text between the braces of the first function matching `signature`.
fn fn_body<'a>(src: &'a str, signature: &str) -> &'a str {
    let start = src
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` not found: update the gate"));
    let open = start + src[start..].find('{').expect("function has no body");
    let mut depth = 0usize;
    for (i, c) in src[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &src[open + 1..open + i];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced braces in `{signature}`");
}

fn reads_slot(body: &str, slot: &str) -> bool {
    // A slot named only in a `//` comment is not read.
    body.lines()
        .map(|line| line.split_once("//").map_or(line, |(code, _)| code))
        .flat_map(|code| code.split(|c: char| !(c.is_alphanumeric() || c == '_')))
        .any(|word| word == slot)
}

/// Slots `is_busy` neither reads nor lists in `NOT_IN_IS_BUSY`, plus stale list entries.
fn violations(async_jobs_src: &str, lib_src: &str) -> Vec<String> {
    let slots = job_slots(async_jobs_src);
    let is_busy = fn_body(lib_src, "pub fn is_busy(&self)");
    let mut out = Vec::new();
    for slot in &slots {
        let listed = NOT_IN_IS_BUSY.iter().any(|(name, _)| name == slot);
        // `self.async_jobs.is_active()` reads every slot (checked by the test below).
        let read = reads_slot(is_busy, slot) || is_busy.contains("async_jobs.is_active()");
        if !read && !listed {
            out.push(format!(
                "`{slot}` is not checked by Application::is_busy (lib.rs) and not in NOT_IN_IS_BUSY"
            ));
        }
        if read && listed {
            out.push(format!(
                "`{slot}` is checked by is_busy now: remove it from NOT_IN_IS_BUSY"
            ));
        }
    }
    for (name, _) in NOT_IN_IS_BUSY {
        if !slots.iter().any(|slot| slot == name) {
            out.push(format!(
                "NOT_IN_IS_BUSY lists `{name}`, which is no longer a job slot: remove it"
            ));
        }
    }
    out
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn every_background_job_keeps_the_window_open_or_is_listed_with_a_reason() {
    let async_jobs = read("crates/dawsu-application/src/async_jobs.rs");
    let lib = read("crates/dawsu-application/src/lib.rs");
    let found = violations(&async_jobs, &lib);
    assert!(
        found.is_empty(),
        "a background job the window-close guard does not wait for (apps/native/src/closing.rs uses is_busy):\n{}",
        found.join("\n")
    );
}

#[test]
fn every_job_slot_counts_in_async_jobs_is_active() {
    let async_jobs = read("crates/dawsu-application/src/async_jobs.rs");
    let is_active = fn_body(&async_jobs, "pub(crate) fn is_active(&self)");
    let missing: Vec<_> = job_slots(&async_jobs)
        .into_iter()
        .filter(|slot| !reads_slot(is_active, slot))
        .collect();
    assert!(
        missing.is_empty(),
        "AsyncJobsState::is_active does not read: {missing:?}"
    );
}

/// Job slots that write files: the close guard must wait for each (PL-FINDING-11).
const WRITES_FILES: &[&str] = &[
    "drum_vst_bounce",
    "keysounds_bounce",
    "sound_set_save",
    "drum_presets",
];

#[test]
fn the_close_guard_waits_for_every_job_that_writes_files() {
    let async_jobs = read("crates/dawsu-application/src/async_jobs.rs");
    let disk = fn_body(&async_jobs, "pub(crate) fn has_disk_write_in_flight(&self)");
    let missing: Vec<_> = WRITES_FILES
        .iter()
        .filter(|slot| !reads_slot(disk, slot))
        .collect();
    assert!(
        missing.is_empty(),
        "AsyncJobsState::has_disk_write_in_flight does not read: {missing:?}"
    );
    let closing = read("apps/native/src/closing.rs");
    let guard = fn_body(&closing, "pub fn guard(");
    let code: String = guard
        .lines()
        .map(|line| line.split_once("//").map_or(line, |(code, _)| code))
        .collect();
    assert!(
        code.matches("has_disk_write_in_flight()").count() >= 2,
        "closing.rs guard must check has_disk_write_in_flight() for both the close request and the close after Save"
    );
}

#[test]
fn the_gate_catches_the_r_i129_s2_bug() {
    let async_jobs = read("crates/dawsu-application/src/async_jobs.rs");
    let found = violations(&async_jobs, PRE_FIX_LIB_FIXTURE);
    assert!(
        found.iter().any(|v| v.contains("`drum_presets`")),
        "the pre-fix is_busy body must be flagged: {found:?}"
    );
}
