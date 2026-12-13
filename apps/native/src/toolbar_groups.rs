//! Resizable toolbar groups (owner, 2026-12-12). Each group in the workspace toolbar has a dotted
//! grip on its right edge:
//!
//! - Drag the grip to the left: the group gets narrower and its labels go (icons with tooltips
//!   only). Drag it back to the right: the labels come back.
//! - Double-click the grip: the group shows its labels again.
//! - The narrow groups are UI settings, not map data: they are saved on release to
//!   `<data_root>/toolbar-groups.json` with `safe_write`, next to `panel-sizes.json`.
//!
//! A narrow group is always icons; a wide one follows the toolbar (Compact toolbar and the
//! narrow-window steps still make it icons).

use eframe::egui::{self, Pos2, Rect, Sense, vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The file the narrow groups are kept in, under the data folder.
pub const FILE: &str = "toolbar-groups.json";
/// The grip's hit width; the dotted line is drawn in its middle.
const GRIP_W: f32 = 6.0;

/// The saved widths of the groups the user made narrow, by group key. A group not here shows its
/// labels.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarGroups {
    pub narrow: BTreeMap<String, f32>,
}

impl ToolbarGroups {
    /// Reads `<data_root>/toolbar-groups.json`; a missing or broken file gives no narrow groups.
    pub fn read(data_root: &Path) -> Self {
        let read: Self = std::fs::read_to_string(data_root.join(FILE)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Self { narrow: read.narrow.into_iter().filter(|(_, w)| w.is_finite() && *w > 0.0).collect() }
    }

    /// Writes the narrow groups atomically to `<data_root>/toolbar-groups.json`.
    pub fn write(&self, data_root: &Path) -> Result<(), String> {
        std::fs::create_dir_all(data_root).map_err(|e| e.to_string())?;
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        dawsu_foundation::safe_write::write_new(&data_root.join(FILE), &json).map_err(|e| e.to_string())
    }
}

/// The groups of one window: the saved state, where it is saved, the drag in progress and the
/// widths each group was last drawn at (`full`: with labels, `icons`: without).
#[derive(Clone, Default)]
struct State {
    root: PathBuf,
    groups: ToolbarGroups,
    drag: Option<(String, f32, f32)>,
    full: BTreeMap<String, f32>,
    icons: BTreeMap<String, f32>,
}

fn state_id() -> egui::Id {
    egui::Id::unique("dawsu-toolbar-groups")
}

/// Reads the saved groups once per window (each egui Context keeps its own copy).
pub fn load(ctx: &egui::Context, data_root: &Path) {
    if ctx.data(|d| d.get_temp::<State>(state_id()).is_some_and(|s| s.root == data_root)) {
        return;
    }
    let state = State { root: data_root.to_path_buf(), groups: ToolbarGroups::read(data_root), ..State::default() };
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
}

fn with_state<R>(ctx: &egui::Context, f: impl FnOnce(&mut State) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<State>(state_id())))
}

/// Makes the group `key` narrow without a drag (the before/after shots).
#[cfg(test)]
pub(crate) fn set_narrow_for_tests(ctx: &egui::Context, key: &str) {
    with_state(ctx, |s| s.groups.narrow.insert(key.to_string(), 1.0));
}

/// A grip drag whose release was never seen (its grip was not drawn that frame).
#[cfg(test)]
pub(crate) fn lose_drag_release_for_tests(ctx: &egui::Context, key: &str, start: f32, origin: f32) {
    with_state(ctx, |s| s.drag = Some((key.to_string(), start, origin)));
}

/// A hash of the narrow groups, for the toolbar's narrow-window fit key.
pub fn fit_hash(ctx: &egui::Context) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    with_state(ctx, |s| s.groups.narrow.keys().for_each(|k| k.hash(&mut h)));
    h.finish()
}

/// Whether the user made the group `key` narrow (icons only).
pub fn is_narrow(ctx: &egui::Context, key: &str) -> bool {
    with_state(ctx, |s| s.groups.narrow.contains_key(key))
}

/// Draws one toolbar group with a resize grip on its right edge. `compact` is the toolbar's own
/// icon state; `gap` is the space after the group, where the grip's dotted line sits. `add` draws
/// the group with the compact state to use.
pub fn group<R>(ui: &mut egui::Ui, key: &str, label: &str, compact: bool, gap: f32, add: impl FnOnce(&mut egui::Ui, bool) -> R) -> R {
    // Any group, drawn or not, ends a leftover drag while the button is up (also one whose grip
    // went to the `…` menu, so its own check never runs).
    if !ui.input(|i| i.pointer.primary_down()) && with_state(ui.ctx(), |s| s.drag.take().is_some()) {
        save(ui.ctx());
    }
    let narrow = is_narrow(ui.ctx(), key);
    let icons = compact || narrow;
    let shown = ui.scope(|ui| add(ui, icons));
    let rect = shown.response.rect;
    with_state(ui.ctx(), |s| {
        let widths = if icons { &mut s.icons } else { &mut s.full };
        widths.insert(key.to_string(), rect.width());
    });
    grip(ui, key, label, rect, gap, compact);
    shown.inner
}

/// The grip's dotted line and its drag: left past the middle of the group's labelled and icon
/// widths makes it narrow, right past it gives the labels back.
fn grip(ui: &mut egui::Ui, key: &str, label: &str, group: Rect, gap: f32, compact: bool) {
    let p = crate::theme::palette();
    let x = group.right() + (gap * 0.5).max(1.0);
    let hit = Rect::from_center_size(Pos2::new(x, group.center().y), vec2(GRIP_W, group.height()));
    let resp = ui.interact(hit, ui.scope_id().with(("toolbar-group-grip", key)), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Splitter, true, format!("Resize {label}")));
    let ctx = ui.ctx().clone();
    if resp.double_clicked() {
        with_state(&ctx, |s| {
            s.drag = None;
            s.groups.narrow.remove(key);
        });
        save(&ctx);
    } else if resp.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin()).map_or(x, |o| o.x);
        with_state(&ctx, |s| s.drag = Some((key.to_string(), group.width(), origin)));
    }
    // A drag lives only while the button is down. Its release can go unseen when the grip is not
    // drawn in that frame (the group moved to the `…` menu): the drag then ends here, so it never
    // follows the plain hover (the owner's dead snap slider, 2026-12-13).
    if !ui.input(|i| i.pointer.primary_down()) && with_state(&ctx, |s| s.drag.take_if(|(k, _, _)| k == key).is_some()) {
        save(&ctx);
    }
    if let Some(pos) = ui.input(|i| i.pointer.interact_pos()).filter(|_| ui.input(|i| i.pointer.primary_down())) {
        with_state(&ctx, |s| {
            let Some((_, start, origin)) = s.drag.clone().filter(|(k, _, _)| k == key) else { return };
            let target = (start + pos.x - origin).max(1.0);
            let full = s.full.get(key).copied();
            let icons = s.icons.get(key).copied();
            // The middle of the two widths; before the group was ever drawn as icons, 16 px under full.
            let middle = match (full, icons) {
                (Some(f), Some(i)) if i < f => (f + i) * 0.5,
                (Some(f), _) => f - 16.0,
                _ => start - 16.0,
            };
            if target < middle {
                s.groups.narrow.insert(key.to_string(), target.min(icons.unwrap_or(target)));
            } else {
                s.groups.narrow.remove(key);
            }
        });
    }
    if resp.drag_stopped() && with_state(&ctx, |s| s.drag.take().is_some()) {
        save(&ctx);
    }
    let active = resp.hovered() || resp.dragged();
    if active {
        ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    // The dotted line: always shown (dim), the accent while hovered or dragged.
    let ink = if active {
        p.accent
    } else if compact {
        p.muted.gamma_multiply(0.7)
    } else {
        p.muted
    };
    let (top, bottom) = (group.top() + 7.0, group.bottom() - 7.0);
    let mut y = top;
    while y <= bottom {
        ui.painter().circle_filled(Pos2::new(x, y), 1.0, ink);
        y += 4.0;
    }
}

fn save(ctx: &egui::Context) {
    static FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let (root, groups) = with_state(ctx, |s| (s.root.clone(), s.groups.clone()));
    if root.as_os_str().is_empty() {
        return;
    }
    crate::prefs::save_result(&FAILING, "Toolbar group widths", groups.write(&root));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_groups_survive_a_write_and_a_broken_file_gives_none() {
        let dir = dawsu_test_support::Scratch::new("toolbar-groups-file");
        let root = dir.path("");
        let mut groups = ToolbarGroups::default();
        groups.narrow.insert("tools".into(), 80.0);
        groups.write(&root).unwrap();
        assert_eq!(ToolbarGroups::read(&root), groups);
        std::fs::write(dir.path(FILE), b"{ not json").unwrap();
        assert_eq!(ToolbarGroups::read(&root), ToolbarGroups::default(), "a broken file falls back to no narrow groups");
        std::fs::write(dir.path(FILE), br#"{"narrow":{"tools":-3.0,"vol":40.0}}"#).unwrap();
        assert_eq!(ToolbarGroups::read(&root).narrow.keys().collect::<Vec<_>>(), ["vol"], "a width under 0 is dropped");
    }
}
