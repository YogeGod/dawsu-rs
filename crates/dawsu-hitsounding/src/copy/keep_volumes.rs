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
#[path = "../../../../tests/crates/dawsu-hitsounding/unit/copy/keep_volumes.rs"]
mod tests;
