//! Step-by-step collapse for toolbar rows (R-TOOLBAR-COLLAPSE): a row draws at a level
//! (`0` = full), measures the width that level needs, and keeps the largest width it has seen per
//! level. Each frame picks the lowest level whose known width fits; a level not measured yet is
//! tried once. Widths only grow while the row's content stays the same, so at one window width
//! the level never goes back and forth.

/// Which of the toolbar's window-width label switches apply (Default hitsounding, Object lines,
/// Keysounds Ghosts/Typing, Event Color, and compact Snap at 1680 px; Playhead text, `Insert Vol`,
/// and full-width Snap at 2040 px). A row's fit key holds it, so widths measured with other labels
/// are measured again (a fresh window and a resized one pick the same level).
pub fn label_band(ctx: &egui::Context) -> u8 {
    let width = ctx.content_rect().width();
    u8::from(width >= 1200.0) + u8::from(width >= 1680.0) + u8::from(width >= 2040.0)
}

/// The lowest level whose need fits `avail` (an unknown need is tried); the last level otherwise.
pub fn choose(needs: &[Option<f32>], avail: f32) -> usize {
    needs.iter().position(|need| need.is_none_or(|n| n <= avail + 0.5)).unwrap_or(needs.len().saturating_sub(1))
}

/// Remembers `need` for `level`, keeping the largest width seen.
pub fn remember(needs: &mut [Option<f32>], level: usize, need: f32) {
    if let Some(slot) = needs.get_mut(level) {
        *slot = Some(slot.map_or(need, |old| old.max(need)));
    }
}

#[derive(Clone, Default)]
struct Needs {
    key: u64,
    needs: Vec<Option<f32>>,
}

/// The level to draw the row `id` at, for `avail` points. `key` names the row's content (mode,
/// preset, label setting): a new key forgets the widths measured for the old content.
pub fn level(ctx: &egui::Context, id: egui::Id, key: u64, levels: usize, avail: f32) -> usize {
    ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<Needs>(id);
        if state.key != key || state.needs.len() != levels {
            *state = Needs { key, needs: vec![None; levels] };
        }
        choose(&state.needs, avail)
    })
}

/// Records the width the row `id` needed at `level`. When the row did not fit, the pass is drawn
/// again at the next level (a discarded pass is never shown; past egui's pass limit, the next
/// frame does it). Returns whether the row still collapses (this level is not the one it keeps).
pub fn record(ctx: &egui::Context, id: egui::Id, level: usize, need: f32, avail: f32) -> bool {
    let more = ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<Needs>(id);
        remember(&mut state.needs, level, need);
        need > avail + 0.5 && level + 1 < state.needs.len()
    });
    if more {
        ctx.request_discard("a toolbar row collapses one more step");
        ctx.request_repaint();
    }
    more
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-ui/unit/fit.rs"]
mod tests;
