//! Recovery and publication must distinguish absent, corrupt and unreadable ledgers.
use super::{Ledger, LedgerFile, Path, PendingSample};
impl Ledger {
    pub(crate) fn scoped<T>(&self, f: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
        self.locked(|| f(&self.path))
    }
    pub(crate) fn strict_entries(&self) -> Result<Vec<PendingSample>, String> {
        self.scoped(|p| crate::original_snapshot::recovery_set::optional(p)?.as_deref().map(Self::decode).transpose().map(Option::unwrap_or_default))
    }
    pub(crate) fn decode(bytes: &[u8]) -> Result<Vec<PendingSample>, String> {
        serde_json::from_slice::<LedgerFile>(bytes).map(|v| v.files).map_err(|e| format!("Invalid created samples ledger: {e}"))
    }
}
