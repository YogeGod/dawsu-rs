use super::{EntryEdit, entry_edit};

#[test]
fn enter_shifts_by_the_change_from_the_shown_value() {
    assert_eq!(entry_edit(70.0, 80.0, false), EntryEdit::Shift(10.0));
    assert_eq!(entry_edit(1000.0, 1500.0, false), EntryEdit::Shift(500.0));
    assert_eq!(entry_edit(80.0, 65.0, false), EntryEdit::Shift(-15.0));
}

#[test]
fn ctrl_enter_sets_the_typed_value() {
    assert_eq!(entry_edit(70.0, 80.0, true), EntryEdit::Set(80.0));
    assert_eq!(entry_edit(1000.0, 1500.0, true), EntryEdit::Set(1500.0));
}

#[test]
fn an_unchanged_value_does_nothing_unless_ctrl_sets_it() {
    assert_eq!(entry_edit(70.0, 70.0, false), EntryEdit::Nothing);
    assert_eq!(entry_edit(70.0, 70.0, true), EntryEdit::Set(70.0), "Ctrl+Enter lines every hit up on the shown one");
}

#[test]
fn non_finite_input_does_nothing() {
    assert_eq!(entry_edit(70.0, f64::NAN, true), EntryEdit::Nothing);
    assert_eq!(entry_edit(f64::INFINITY, 80.0, false), EntryEdit::Nothing);
}
