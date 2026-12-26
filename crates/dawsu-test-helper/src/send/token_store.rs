//! Where the tester's GitHub sign-in is kept: the Windows Credential Manager (a generic
//! credential, "dawsu-rs/github"), never a file in the data folder. On other systems it is kept in
//! memory until dawsu! closes. Tests use [`MemoryStore`].

use std::sync::Mutex;

/// The stored sign-in: the GitHub name and the token. Its `Debug` hides the token, so a log line
/// or a panic message never shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct SignIn {
    pub login: String,
    pub token: String,
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignIn").field("login", &self.login).field("token", &"<hidden>").finish()
    }
}

pub trait TokenStore: Send + Sync {
    fn load(&self) -> Option<SignIn>;
    fn save(&self, sign_in: &SignIn) -> Result<(), String>;
    fn clear(&self);
}

fn to_blob(sign_in: &SignIn) -> String {
    format!("{}\n{}", sign_in.login, sign_in.token)
}

fn from_blob(blob: &str) -> Option<SignIn> {
    let (login, token) = blob.split_once('\n')?;
    (!login.is_empty() && !token.is_empty()).then(|| SignIn { login: login.to_owned(), token: token.to_owned() })
}

/// A store in memory (tests, and platforms without a credential store).
#[derive(Default)]
pub struct MemoryStore(Mutex<Option<String>>);

impl TokenStore for MemoryStore {
    fn load(&self) -> Option<SignIn> {
        self.0.lock().ok()?.as_deref().and_then(from_blob)
    }

    fn save(&self, sign_in: &SignIn) -> Result<(), String> {
        *self.0.lock().map_err(|_| "The sign-in store is broken.".to_owned())? = Some(to_blob(sign_in));
        Ok(())
    }

    fn clear(&self) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = None;
        }
    }
}

/// The Windows Credential Manager, under `target`; on other systems the memory of this session.
pub struct CredentialStore {
    pub target: String,
    #[cfg(not(windows))]
    session: MemoryStore,
}

impl CredentialStore {
    pub fn github() -> CredentialStore {
        CredentialStore {
            target: "dawsu-rs/github".into(),
            #[cfg(not(windows))]
            session: MemoryStore::default(),
        }
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    #[repr(C)]
    pub struct CredentialW {
        pub flags: u32,
        pub kind: u32,
        pub target_name: *mut u16,
        pub comment: *mut u16,
        pub last_written: [u32; 2],
        pub blob_size: u32,
        pub blob: *mut u8,
        pub persist: u32,
        pub attribute_count: u32,
        pub attributes: *mut c_void,
        pub target_alias: *mut u16,
        pub user_name: *mut u16,
    }

    pub const CRED_TYPE_GENERIC: u32 = 1;
    pub const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
        pub fn CredReadW(target: *const u16, kind: u32, flags: u32, credential: *mut *mut CredentialW) -> i32;
        pub fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        pub fn CredFree(buffer: *mut c_void);
    }

    pub fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

#[cfg(windows)]
impl TokenStore for CredentialStore {
    fn load(&self) -> Option<SignIn> {
        let target = win::wide(&self.target);
        let mut found: *mut win::CredentialW = std::ptr::null_mut();
        // SAFETY: `target` is a NUL-ended UTF-16 string that outlives the call; `found` is written
        // only on success and freed below with CredFree, as the API requires.
        let ok = unsafe { win::CredReadW(target.as_ptr(), win::CRED_TYPE_GENERIC, 0, &mut found) };
        if ok == 0 || found.is_null() {
            return None;
        }
        // SAFETY: on success `found` points at a CREDENTIALW whose blob holds `blob_size` bytes.
        let bytes = unsafe {
            let cred = &*found;
            if cred.blob.is_null() { Vec::new() } else { std::slice::from_raw_parts(cred.blob, cred.blob_size as usize).to_vec() }
        };
        // SAFETY: `found` came from CredReadW and is freed once.
        unsafe { win::CredFree(found.cast()) };
        from_blob(&String::from_utf8(bytes).ok()?)
    }

    fn save(&self, sign_in: &SignIn) -> Result<(), String> {
        let mut target = win::wide(&self.target);
        let mut user = win::wide(&sign_in.login);
        let mut blob = to_blob(sign_in).into_bytes();
        let cred = win::CredentialW {
            flags: 0,
            kind: win::CRED_TYPE_GENERIC,
            target_name: target.as_mut_ptr(),
            comment: std::ptr::null_mut(),
            last_written: [0, 0],
            blob_size: u32::try_from(blob.len()).map_err(|_| "The sign-in is too long to keep.".to_owned())?,
            blob: blob.as_mut_ptr(),
            persist: win::CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: std::ptr::null_mut(),
            target_alias: std::ptr::null_mut(),
            user_name: user.as_mut_ptr(),
        };
        // SAFETY: every pointer in `cred` points into a buffer that lives until the call returns.
        let ok = unsafe { win::CredWriteW(&cred, 0) };
        if ok == 0 { Err("Windows did not keep the sign-in (Credential Manager).".into()) } else { Ok(()) }
    }

    fn clear(&self) {
        let target = win::wide(&self.target);
        // SAFETY: `target` is a NUL-ended UTF-16 string that outlives the call.
        unsafe { win::CredDeleteW(target.as_ptr(), win::CRED_TYPE_GENERIC, 0) };
    }
}

#[cfg(not(windows))]
impl TokenStore for CredentialStore {
    fn load(&self) -> Option<SignIn> {
        self.session.load()
    }

    fn save(&self, sign_in: &SignIn) -> Result<(), String> {
        self.session.save(sign_in)
    }

    fn clear(&self) {
        self.session.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_token() {
        let sign_in = SignIn { login: "tester".into(), token: "ghu_secret123".into() };
        let shown = format!("{sign_in:?} {:?}", Some(&sign_in));
        assert!(!shown.contains("ghu_secret123"), "{shown}");
        assert!(shown.contains("tester"), "the name still helps when debugging: {shown}");
    }

    #[test]
    fn memory_store_keeps_and_forgets_the_sign_in() {
        let store = MemoryStore::default();
        assert_eq!(store.load(), None);
        let sign_in = SignIn { login: "tester".into(), token: "ghu_abc".into() };
        store.save(&sign_in).unwrap();
        assert_eq!(store.load(), Some(sign_in));
        store.clear();
        assert_eq!(store.load(), None);
    }

    #[test]
    fn a_broken_blob_is_no_sign_in() {
        assert_eq!(from_blob("only-a-name"), None);
        assert_eq!(from_blob("\ntoken"), None);
        assert_eq!(from_blob("name\n"), None);
    }

    /// One round trip through the real Credential Manager under a name only this test uses.
    #[cfg(windows)]
    #[test]
    fn the_credential_manager_round_trip_uses_its_own_name() {
        let store = CredentialStore { target: format!("dawsu-rs-test/{}", std::process::id()) };
        store.clear();
        let sign_in = SignIn { login: "tester".into(), token: "not-a-real-token".into() };
        store.save(&sign_in).unwrap();
        let back = store.load();
        store.clear();
        assert_eq!(back, Some(sign_in));
        assert_eq!(store.load(), None, "Sign out removes it");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_sign_in_is_kept_for_the_session() {
        let store = CredentialStore::github();
        let sign_in = SignIn { login: "tester".into(), token: "not-a-real-token".into() };
        store.save(&sign_in).unwrap();
        assert_eq!(store.load(), Some(sign_in));
        store.clear();
        assert_eq!(store.load(), None, "Sign out removes it");
    }
}
