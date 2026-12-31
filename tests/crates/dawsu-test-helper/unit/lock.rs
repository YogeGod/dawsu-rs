use super::*;
use dawsu_test_support::Scratch;

#[test]
fn a_second_app_lock_holder_is_refused_until_the_first_lets_go() {
    let scratch = Scratch::new("helper-lock");
    let path = scratch.path("app.lock");
    let first = AppLock::acquire(&path).unwrap();
    assert!(matches!(first, LockOutcome::Held(_)));
    assert!(matches!(AppLock::acquire(&path).unwrap(), LockOutcome::InUse));
    drop(first);
    assert!(matches!(AppLock::acquire(&path).unwrap(), LockOutcome::Held(_)));
}
