use super::{EntryEdit, entry_edit};

#[test]
fn a_typed_value_shifts_every_hit_or_sets_it_with_ctrl() {
    assert_eq!(entry_edit(70.0, 80.0, false), EntryEdit::Shift(10.0));
    assert_eq!(entry_edit(1000.0, 1500.0, false), EntryEdit::Shift(500.0));
    assert_eq!(entry_edit(80.0, 65.0, false), EntryEdit::Shift(-15.0));

    // Ctrl+Enter sets it.
    assert_eq!(entry_edit(70.0, 80.0, true), EntryEdit::Set(80.0));
    assert_eq!(entry_edit(1000.0, 1500.0, true), EntryEdit::Set(1500.0));

    // The same value again.
    assert_eq!(entry_edit(70.0, 70.0, false), EntryEdit::Nothing);
    assert_eq!(entry_edit(70.0, 70.0, true), EntryEdit::Set(70.0), "Ctrl+Enter lines every hit up on the shown one");

    // No number.
    assert_eq!(entry_edit(70.0, f64::NAN, true), EntryEdit::Nothing);
    assert_eq!(entry_edit(f64::INFINITY, 80.0, false), EntryEdit::Nothing);
}
