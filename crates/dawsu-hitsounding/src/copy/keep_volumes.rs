//! Per-target "keep volumes" (P3-05 OD11-A): Export lists the Copy targets that have a Level
//! curve in `CopyOptions::keep_volumes`, and Copy keeps those targets' own volumes, as with
//! "Copy volumes" off, so the curve written after Copy gives the same bytes on every Export.

use super::CopyOptions;
use std::borrow::Cow;

/// The options Copy plans target `index` (in the targets' order) with: `copy_volumes` is off for
/// a listed target, everything else is unchanged.
pub(super) fn for_target(options: &CopyOptions, index: usize) -> Cow<'_, CopyOptions> {
    if options.copy_volumes && options.keep_volumes.contains(&index) {
        Cow::Owned(CopyOptions { copy_volumes: false, ..options.clone() })
    } else {
        Cow::Borrowed(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copy::{CopyOutcome, TargetOutcome, copy_hitsounds};
    use crate::decompile::{Decompiled, decompile};
    use dawsu_osu_format::OsuFile;

    /// Two circles and a slider, a red line at 100 % and a green line at `line` %; the circles
    /// hold `own` % as their own volume.
    fn map(line: u32, own: u32) -> OsuFile {
        let text = format!(
            "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n500,-100,4,1,0,{line},0,0\n[HitObjects]\n256,192,1000,1,2,0:0:0:{own}:\n256,192,2000,1,8,0:0:0:{own}:\n100,100,3000,2,0,L|200:100,1,140\n"
        );
        OsuFile::read(text.into_bytes()).file
    }

    fn volumes(file: &OsuFile) -> Vec<i32> {
        match decompile(file, &[], &|| false, &mut |_, _| {}) {
            Decompiled::Done(hits) => hits.moments().iter().map(|m| m.volume()).collect(),
            _ => panic!("not a standard map"),
        }
    }

    fn copy(options: &CopyOptions) -> Vec<OsuFile> {
        let source_file = map(60, 80);
        let Decompiled::Done(source) = decompile(&source_file, &[], &|| false, &mut |_, _| {}) else {
            panic!("source");
        };
        let targets = [map(40, 30), map(40, 30)];
        match copy_hitsounds(&source, &source_file, &targets, &[], options, &|| false, &mut |_, _| {}) {
            CopyOutcome::Targets(outcomes) => outcomes
                .into_iter()
                .map(|o| match o {
                    TargetOutcome::Planned(t) => t.file,
                    _ => panic!("refused"),
                })
                .collect(),
            _ => panic!("Copy failed"),
        }
    }

    #[test]
    fn listed_target_gets_copy_volumes_off() {
        let options = CopyOptions { keep_volumes: vec![1], ..CopyOptions::default() };
        assert!(for_target(&options, 0).copy_volumes);
        assert!(!for_target(&options, 1).copy_volumes);
        assert!(matches!(for_target(&options, 0), Cow::Borrowed(_)));
        let kept = for_target(&options, 1);
        assert_eq!(*kept, CopyOptions { copy_volumes: false, ..options.clone() }, "nothing else changes");
    }

    #[test]
    fn empty_list_changes_nothing() {
        let options = CopyOptions::default();
        assert!(options.keep_volumes.is_empty());
        assert!(matches!(for_target(&options, 0), Cow::Borrowed(_)));
        let off = CopyOptions { copy_volumes: false, keep_volumes: vec![0], ..CopyOptions::default() };
        assert!(!for_target(&off, 0).copy_volumes);
    }

    #[test]
    fn copy_keeps_only_the_listed_targets_volumes() {
        let before = volumes(&map(40, 30));
        let source = volumes(&map(60, 80));
        assert_ne!(before, source, "the fixture has volumes to copy");
        let files = copy(&CopyOptions { keep_volumes: vec![0], ..CopyOptions::default() });
        assert_eq!(volumes(&files[0]), before, "target 0 keeps its volumes");
        assert_eq!(volumes(&files[1]), source, "target 1 gets the master's volumes");
        let plain = copy(&CopyOptions::default());
        assert_eq!(files[1].to_bytes(), plain[1].to_bytes(), "an unlisted target is copied as before");
    }
}
