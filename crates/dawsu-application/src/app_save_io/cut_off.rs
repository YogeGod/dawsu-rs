//! A write to a map folder that was cut off: what became of it, and the question about it.

use crate::Application;
use crate::export::transaction::settle::Look;

impl Application {
    /// The map is open. What the look at its folder found is said last.
    pub(super) fn cut_off_on_open(&mut self, look: Result<Look, String>) {
        match look {
            Ok(Look::Cleared(Some(text))) => self.shell.status = text,
            Ok(_) => {}
            Err(error) => self.shell.warnings.push(error),
        }
    }
}
