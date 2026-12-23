//! P3-05 S5a: the volume-only `WritePlan` the reviewed "Write volume curves" path applies
//! (`docs/plans/2026-12-04-p3-05-volume-automation.md` § 8.1 M8).
//!
//! A child module of `output` so it can build `PlannedFile`s and reach the plan's private fields.
//! Each file's `expected` bytes and baseline are the on-disk file read at plan time, so the
//! pre-write verification in `WritePlan::apply` checks the rasterizer's output against the disk:
//! red lines and hit objects unchanged, the file re-reads byte-identical, and it plays what the
//! plan read back from it. No mixes and no pending files are staged.

use super::{PlannedFile, Source, VerifyExpectation, WritePlan};
use dawsu_osu_format::OsuFile;
use std::path::PathBuf;

impl WritePlan {
    /// A plan that writes `files` (path, planned file, on-disk bytes at plan time) and nothing
    /// else. `source` must be the open document's [`Source`], so `apply_output` accepts it.
    pub fn volume_only(source: &Source, files: Vec<(PathBuf, OsuFile, Vec<u8>)>, details: Vec<String>) -> WritePlan {
        // The files verification reads back against: the mapset folder on disk.
        let disk_files = source.path.parent().and_then(|root| crate::pending::listing(root, &crate::pending::Pending::default()).ok()).unwrap_or_default();
        let files = files
            .into_iter()
            .map(|(path, file, expected)| {
                let baseline = OsuFile::read(expected.clone()).file;
                // What the planned file plays; verification checks that the written bytes still
                // play it (a later green-line cleanup must not change a sound). A file that does
                // not decompile fails verification (an empty expectation), so nothing is written.
                let expectation = match dawsu_hitsounding::decompile(&file, &disk_files, &|| false, &mut |_, _| {}) {
                    dawsu_hitsounding::Decompiled::Done(hits) => VerifyExpectation::Hitsounds(hits),
                    _ => VerifyExpectation::NewEmptyDiff,
                };
                PlannedFile::new(path, file, Some(expected), expectation, false, Some(&baseline), None)
            })
            .collect();
        WritePlan {
            label: "Write volume curves".into(),
            files,
            mixes: Vec::new(),
            pending: Vec::new(),
            ledger: None,
            combinations: Vec::new(),
            generation: None,
            generated: None,
            include_slider_audio: false,
            details,
            volume_notes: Vec::new(),
            targets: Vec::new(),
            moments: Vec::new(),
            left_out: Vec::new(),
            own: Vec::new(),
            recorded: false,
            skipped: Vec::new(),
            starter: None,
            hs_mode_targets: Vec::new(),
            sample_warnings: Vec::new(),
            export_index_schema: Default::default(),
            tick_writes: Default::default(),
            verification: Default::default(),
            pending_snapshot: None,
            source: source.path.clone(),
            version: source.version,
        }
    }
}
