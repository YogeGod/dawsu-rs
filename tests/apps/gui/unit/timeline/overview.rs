use super::*;

#[test]
fn shorter_overview_hides_later_lanes_without_mixing_them_into_visible_ones() {
    let moments: Vec<_> = (0..15).map(|i| (f64::from(i * 10), 80, vec![30 - i as usize])).collect();
    let dots = overview_dots(&moments, 160., 16);
    let shown = |height| visible_dots(&dots, height).collect::<Vec<_>>();
    assert_eq!(shown(27.), [(0, 0, 1, 80)]);
    assert_eq!(shown(29.), [(0, 0, 2, 80), (1, 1, 2, 80)]);
    assert_eq!(shown(45.).len(), 10);
    assert!(shown(45.).iter().all(|&(col, row, count, _)| col == row && count == 10));
    assert_eq!(shown(65.), dots);
}
