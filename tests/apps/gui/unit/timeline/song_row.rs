use super::*;

#[test]
fn idle_combos_reserve_space_for_selection_and_clear_guides() {
    let mut labels = Vec::new();
    for (x, number) in [(25., 1), (50., 2), (150., 3), (180., 4), (210., 5), (310., 6)] {
        queue_combo(&mut labels, x, number, number == 4);
    }
    assert_eq!(labels, [(25., 1, false), (180., 4, true), (310., 6, false)]);
    let guides = [180., 193.];
    let center = label_center(180., 18., true, 0., 400., &guides).unwrap();
    assert!(center + 18. < 180.);
    let narrow = label_center(180., 18., true, 150., 400., &guides).unwrap();
    assert!(narrow - 18. > 193.);
    assert_eq!(label_center(180., 18., false, 0., 400., &guides), None);
    assert_eq!(label_center(390., 18., false, 0., 400., &guides), None);
}
