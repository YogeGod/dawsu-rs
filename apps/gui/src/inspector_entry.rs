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
#[path = "../../../tests/apps/gui/unit/inspector_entry.rs"]
mod tests;
