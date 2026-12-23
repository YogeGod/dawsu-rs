//! Only the hitsounds of a project's difficulty, on the difficulty as osu! has it.

use super::plan::Folder;
use super::{CANCELLED, Cancel};
use crate::mixes::StagedMix;
use crate::output::{self, CopyTarget, Source};
use dawsu_hitsounding::copy::{CopyMode, CopyOptions};
use dawsu_hitsounding::index_packing::AdditionOnlyNormal;
use dawsu_hitsounding::{Decompiled, decompile};
use dawsu_osu_format::OsuFile;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(super) struct Copied {
    pub(super) file: OsuFile,
    pub(super) no_object: usize,
    pub(super) left_out: usize,
    /// The new mixed sounds of this and the earlier difficulties.
    pub(super) mixes: Vec<StagedMix>,
}

/// `known` says whether a timed sound is one of the project: those come from the project, and any
/// other stays as osu! has it.
#[allow(clippy::too_many_arguments)]
pub(super) fn hitsounds(
    project: &Folder,
    defaults: &Path,
    (name, ours): (&str, &OsuFile),
    path: PathBuf,
    theirs: Vec<u8>,
    known: &dyn Fn(&str) -> bool,
    mixes: Vec<StagedMix>,
    cancel: Cancel<'_>,
) -> Result<Copied, String> {
    let hits = match decompile(ours, &project.names, cancel, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
        Decompiled::UnsupportedMode { .. } => return Err("It changed in osu!, and dawsu! can copy hitsounds alone only in osu! standard.".into()),
        Decompiled::Cancelled => return Err(CANCELLED.into()),
    };
    let source = Source {
        file: ours.clone(),
        hits,
        path: project.path(name),
        folder_files: project.names.clone(),
        version: 0,
        pending: Default::default(),
        export_index_schema: Default::default(),
    };
    let mut target = CopyTarget::read(path, theirs);
    for sample in target.file.storyboard_samples() {
        if known(&sample.path) {
            let _ = target.file.remove_storyboard_sample(sample.line);
        }
    }
    // Everything as the project has it. An object it does not know keeps its sound.
    let options = CopyOptions {
        mode: CopyMode::OverwriteOnlyDefined,
        always_preserve_5_volume: false,
        copy_storyboarded_samples: true,
        ignore_hitsound_satisfied_samples: false,
        addition_only_normal: AdditionOnlyNormal::Difficulty,
        leave_out: true,
        ..CopyOptions::default()
    };
    let mut plan = output::copy_onto(&source, defaults, target, &options, mixes, cancel)?;
    if let Some(skipped) = plan.skipped.first() {
        return Err(skipped.reason.clone());
    }
    let checked = plan.verify_and_finalize(&source, &HashMap::new(), false);
    if !checked.passed {
        return Err(checked.first_error.unwrap_or_else(|| "The result did not pass its check.".into()));
    }
    let counts = plan.hit_counts().first().map(|(_, counts)| *counts).unwrap_or_default();
    let file = plan.files.pop().ok_or("Nothing was copied.")?.file;
    Ok(Copied { file, no_object: counts.no_object, left_out: counts.left_out + counts.others_left_out, mixes: plan.mixes })
}
