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
