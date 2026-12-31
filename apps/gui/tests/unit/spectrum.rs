use super::*;

/// Tauri's spectrum cases.
#[test]
fn the_spectrum_helpers_read_as_tauri_s() {
    assert_eq!(freq_to_note(440.0), Some(("A4".into(), 69, 0)));
    assert_eq!(freq_to_note(261.6256).map(|n| n.0), Some("C4".into()));
    assert_eq!(apply_tilt(-20.0, 1000.0, 4.5), -20.0);
    assert!((apply_tilt(-20.0, 2000.0, 4.5) + 15.5).abs() < 1e-6);
    assert!((apply_tilt(-20.0, 500.0, 4.5) + 24.5).abs() < 1e-6);
    assert!(bin_to_freq(0, SPECTRUM_BINS) >= 19.9 && bin_to_freq(SPECTRUM_BINS - 1, SPECTRUM_BINS) <= 20001.0);
    assert_eq!(magma_rgb(0.0), [10, 8, 18]);
    assert_eq!(magma_rgb(1.0), [252, 253, 191]);
    assert!((freq_to_x(x_to_freq(123.0, 320.0), 320.0) - 123.0).abs() < 1e-9);
    assert_eq!(freq_to_note(10.0), None);
}
