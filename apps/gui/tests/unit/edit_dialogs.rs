use super::*;

/// Tauri's Apply checks: each dialog's fields within their ranges, else its message.
#[test]
fn apply_checks_the_fields_as_tauri_does() {
    let d = |kind, f: &dyn Fn(&mut EditDialog)| {
        let mut dialog = EditDialog { kind: Some(kind), copies: 1, gap: 1, strength: 100.0, high: 100, percent: 100.0, ..EditDialog::default() };
        f(&mut dialog);
        dialog.check().err()
    };
    assert_eq!(d("quantize", &|x| x.strength = 50.0), None);
    assert_eq!(d("quantize", &|x| x.strength = 0.5), Some("Enter a strength from 1% to 100%."));
    assert_eq!(d("range", &|x| x.offset = f64::NAN), Some("Enter a time offset in milliseconds."));
    assert_eq!(
        d("range", &|x| {
            x.offset = f64::NAN;
            x.operation = 2
        }),
        None,
        "Delete needs no offset"
    );
    assert_eq!(d("scale", &|x| x.high = 101), Some("Enter volumes from 0% to 100% and a scale of at least 0%."));
    assert_eq!(d("scale", &|x| x.percent = -1.0), Some("Enter volumes from 0% to 100% and a scale of at least 0%."));
}
