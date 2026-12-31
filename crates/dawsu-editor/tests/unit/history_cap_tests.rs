use super::*;

#[test]
fn history_caps_at_max_steps_and_updates_clean_position() {
    let mut h = EditHistory::new(0usize);
    for i in 1..=(MAX_HISTORY_STEPS + 20) {
        let _ = h.apply("inc", true, |doc| {
            *doc = i;
            Ok::<_, ()>(())
        });
    }
    assert_eq!(h.position(), MAX_HISTORY_STEPS);
    assert!(h.is_dirty(), "evicted clean=0 state must leave history dirty");

    h.mark_clean();
    assert!(!h.is_dirty());
    let _ = h.apply("extra", true, |doc| {
        *doc += 1;
        Ok::<_, ()>(())
    });
    assert_eq!(h.position(), MAX_HISTORY_STEPS);
    assert!(h.is_dirty());
    assert!(h.undo());
    assert!(!h.is_dirty(), "shifting clean index on eviction must allow undo back to saved state");
}
