//! Cubase Info Line number entry for several selected hits (P2-04 S3): Enter applies the change
//! from the shown value to every selected hit (differences kept), Ctrl/Cmd+Enter sets them all to
//! the typed value. The shown value is the earliest selected hit's.

/// What one confirmed entry asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntryEdit {
    /// Add this to every selected hit's value.
    Shift(f64),
    /// Give every selected hit this value.
    Set(f64),
    /// Nothing to do.
    Nothing,
}

/// The edit for `typed` entered over `shown`: relative unless `absolute` (Ctrl/Cmd+Enter).
pub fn entry_edit(shown: f64, typed: f64, absolute: bool) -> EntryEdit {
    if !shown.is_finite() || !typed.is_finite() {
        return EntryEdit::Nothing;
    }
    if absolute {
        EntryEdit::Set(typed)
    } else if typed == shown {
        EntryEdit::Nothing
    } else {
        EntryEdit::Shift(typed - shown)
    }
}

#[cfg(test)]
mod tests {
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
}
