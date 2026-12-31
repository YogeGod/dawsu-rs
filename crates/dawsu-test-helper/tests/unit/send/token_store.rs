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
