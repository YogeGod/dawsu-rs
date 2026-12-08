//! Start screen heights: the Songs folder card list fills the free height of the window in whole
//! card rows, and Recent stays at most three rows tall so it never starves the card list.

/// One row of Songs cards: 112 px card plus the 10 px gap under it.
pub(super) const CARD_ROW_PITCH: f32 = 122.0;
/// The card list shows at least this many full rows, even in a short window (the page scrolls).
const MIN_CARD_ROWS: f32 = 3.0;
/// Recent shows at most this many rows; more scroll inside it.
const RECENT_MAX_ROWS: usize = 3;
const RECENT_CHIP_H: f32 = 40.0;
pub(super) const RECENT_GAP: f32 = 8.0;
/// Space above the Recent rows: 16 px gap, the "Recent" heading, 10 px gap.
const RECENT_HEAD_H: f32 = 16.0 + 18.0 + 10.0;

/// Recent entries per row in a column `col_w` wide.
pub(super) fn recent_cols(col_w: f32) -> usize {
    ((col_w + RECENT_GAP) / 268.0).floor().max(1.0) as usize
}

/// Height of the Recent rows box: all rows, capped at [`RECENT_MAX_ROWS`].
pub(super) fn recent_rows_height(items: usize, col_w: f32) -> f32 {
    let rows = items.div_ceil(recent_cols(col_w)).min(RECENT_MAX_ROWS);
    if rows == 0 { 0.0 } else { rows as f32 * (RECENT_CHIP_H + RECENT_GAP) - RECENT_GAP }
}

/// Height the Recent section takes under the Songs card (0 when there are no recent maps).
pub(super) fn recent_section_height(items: usize, col_w: f32) -> f32 {
    if items == 0 { 0.0 } else { RECENT_HEAD_H + recent_rows_height(items, col_w) }
}

/// Height of the Songs card list given the free height `room` down to its page bottom: whole
/// card rows only (never a row cut by the list's own edge), at least [`MIN_CARD_ROWS`].
pub(super) fn songs_cards_height(room: f32) -> f32 {
    let rows = if room.is_finite() { (room / CARD_ROW_PITCH).floor() } else { 0.0 };
    rows.max(MIN_CARD_ROWS) * CARD_ROW_PITCH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_list_is_whole_rows_and_never_under_three() {
        assert_eq!(songs_cards_height(-200.0), 3.0 * CARD_ROW_PITCH);
        assert_eq!(songs_cards_height(f32::NAN), 3.0 * CARD_ROW_PITCH);
        assert_eq!(songs_cards_height(5.5 * CARD_ROW_PITCH), 5.0 * CARD_ROW_PITCH);
    }

    #[test]
    fn recent_is_capped_at_three_rows() {
        assert_eq!(recent_section_height(0, 1040.0), 0.0);
        assert_eq!(recent_rows_height(1, 1040.0), 40.0);
        assert_eq!(recent_rows_height(30, 1040.0), 3.0 * 48.0 - 8.0);
    }
}
