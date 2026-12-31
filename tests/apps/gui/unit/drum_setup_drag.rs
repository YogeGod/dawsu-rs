use super::*;

/// Every selection, grabbed row and gap of six rows, against the plain rule: the other rows
/// keep their order, and the moved ones stand together at the gap in theirs.
#[test]
fn moved_rows_stand_together_at_the_gap_and_are_followed() {
    const LEN: usize = 6;
    for mask in 1u32..1 << LEN {
        let rows: Vec<usize> = (0..LEN).filter(|i| mask >> i & 1 == 1).collect();
        for (&grabbed, gap) in rows.iter().flat_map(|row| (0..=LEN).map(move |gap| (row, gap))) {
            let moves = plan_moves(&rows, grabbed, gap, LEN);
            let mut order: Vec<usize> = (0..LEN).collect();
            for &(from, to) in &moves {
                let row = order.remove(from);
                order.insert(to, row);
            }
            let stays = |range: std::ops::Range<usize>| range.filter(|i| !rows.contains(i));
            let expected: Vec<usize> = if gap == grabbed || gap == grabbed + 1 {
                (0..LEN).collect()
            } else {
                stays(0..gap).chain(rows.iter().copied()).chain(stays(gap..LEN)).collect()
            };
            assert_eq!(order, expected, "rows {rows:?}, grabbed {grabbed}, gap {gap}");
            for row in 0..LEN {
                let at = moves.iter().fold(row, |at, &step| row_after_move(at, step));
                assert_eq!(order[at], row, "row {row} is followed through {moves:?}");
            }
        }
    }
}
