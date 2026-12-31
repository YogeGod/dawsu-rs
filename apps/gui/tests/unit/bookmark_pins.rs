use super::*;

#[test]
fn a_pin_tip_names_the_time_label_and_click() {
    let plain = Bookmark { time: SongTime::from_ms(61_234.0), label: None };
    assert_eq!(pin_tip(&plain), "Bookmark 01:01:234\nClick to jump here");
    let named = Bookmark { time: SongTime::from_ms(500.0), label: Some("Kiai".into()) };
    assert_eq!(pin_tip(&named), "Bookmark 00:00:500: Kiai\nClick to jump here");
}
use dawsu_foundation::SongTime;

fn marks(ms: &[f64]) -> Vec<Bookmark> {
    ms.iter().map(|&t| Bookmark { time: SongTime::from_ms(t), label: None }).collect()
}

#[test]
fn visible_culls_to_the_window() {
    let all = marks(&[100.0, 500.0, 900.0, 1500.0]);
    let shown: Vec<f64> = visible(&all, 400.0, 1000.0).iter().map(|m| m.time.ms()).collect();
    assert_eq!(shown, [500.0, 900.0]);
    assert!(visible(&all, 2000.0, 3000.0).is_empty());
    assert!(visible(&[], 0.0, 1000.0).is_empty());
}

#[test]
fn pin_at_picks_the_nearest_pin_within_its_flag() {
    let all = marks(&[1000.0, 1040.0]);
    let x_of = |ms: f64| (ms / 5.0) as f32; // 5 ms/px: pins at 200 px and 208 px.
    assert_eq!(pin_at(&all, 203.0, x_of), Some(1000.0));
    assert_eq!(pin_at(&all, 206.0, x_of), Some(1040.0));
    assert_eq!(pin_at(&all, 220.0, x_of), None);
}
