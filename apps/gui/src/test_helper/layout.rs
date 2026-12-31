//! Where the owner left the mascot and whether the panel was open (T9 of the build 3 bug plan):
//! `panel.json` in the helper folder, next to `chat.jsonl`. Read and written by the worker only
//! (file IO stays off the egui thread); the panel keeps the values and clamps the mascot into the
//! window on every frame, so a smaller window never puts it off-screen.

use dawsu_foundation::safe_write;
use eframe::egui::{Pos2, pos2};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const FILE: &str = "panel.json";

/// The saved layout. The default (no file) is the mascot in the bottom-right corner, panel folded.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct Layout {
    /// Top-left of the dragged mascot, in points; `None`: the bottom-right corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mascot: Option<[f32; 2]>,
    /// The panel was open (not minimized).
    #[serde(default)]
    pub(crate) open: bool,
}

impl Layout {
    pub(crate) fn new(mascot: Option<Pos2>, open: bool) -> Layout {
        Layout { mascot: mascot.map(|p| [p.x, p.y]), open }
    }

    pub(crate) fn mascot_at(&self) -> Option<Pos2> {
        self.mascot.map(|[x, y]| pos2(x, y))
    }
}

/// Reads `panel.json` in the helper folder `root`; `None` when it is missing or broken (the next
/// change writes it again).
pub(crate) fn load(root: &Path) -> Option<Layout> {
    let layout: Layout = serde_json::from_slice(&std::fs::read(root.join(FILE)).ok()?).ok()?;
    layout.mascot.is_none_or(|[x, y]| x.is_finite() && y.is_finite()).then_some(layout)
}

pub(crate) fn save(root: &Path, layout: &Layout) -> Result<(), String> {
    let json = serde_json::to_vec(layout).map_err(|e| e.to_string())?;
    safe_write::write_new(&root.join(FILE), &json).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/test_helper/layout.rs"]
mod tests;
