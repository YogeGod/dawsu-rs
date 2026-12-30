//! Step-by-step collapse for toolbar rows (R-TOOLBAR-COLLAPSE): a row draws at a level
//! (`0` = full), measures the width that level needs, and keeps the largest width it has seen per
//! level. Each frame picks the lowest level whose known width fits; a level not measured yet is
//! tried once. Widths only grow while the row's content stays the same, so at one window width
//! the level never goes back and forth.

use eframe::egui;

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
mod tests {
    use super::*;

    #[test]
    fn unknown_levels_are_tried_and_known_ones_pick_the_lowest_fit() {
        assert_eq!(choose(&[None, None, None], 500.0), 0);
        assert_eq!(choose(&[Some(900.0), None, None], 500.0), 1);
        assert_eq!(choose(&[Some(900.0), Some(700.0), Some(450.0)], 500.0), 2);
        assert_eq!(choose(&[Some(900.0), Some(700.0), Some(450.0)], 800.0), 1);
        assert_eq!(choose(&[Some(900.0), Some(700.0), Some(650.0)], 500.0), 2, "the last level when nothing fits");
    }

    #[test]
    fn a_width_never_flips_between_levels() {
        let mut needs = vec![None; 4];
        let avail = 640.0;
        let mut seen = Vec::new();
        // Level n needs 1000 - 150 n, a little more every other frame (a snap chip that grows).
        for frame in 0..12 {
            let level = choose(&needs, avail);
            seen.push(level);
            let need = 1000.0 - 150.0 * level as f32 + if frame % 2 == 0 { 0.0 } else { 8.0 };
            remember(&mut needs, level, need);
        }
        let settled = seen[3..].to_vec();
        assert!(settled.iter().all(|&l| l == settled[0]), "levels {seen:?}");
        assert!(seen.windows(2).all(|w| w[1] >= w[0]), "the level only goes up at one width: {seen:?}");
    }

    #[test]
    fn a_wider_window_goes_back_to_the_full_level() {
        let mut needs = vec![None; 3];
        remember(&mut needs, 0, 900.0);
        remember(&mut needs, 1, 700.0);
        assert_eq!(choose(&needs, 899.0), 1);
        assert_eq!(choose(&needs, 900.0), 0);
    }
}
