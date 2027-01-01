//! Edit history: Responsibilities 1, 2, 13 and 13a; invariants 1-5.

use dawsu_editor::{EditError, EditHistory};

type Doc = Vec<i32>;

fn push(h: &mut EditHistory<Doc>, label: &str, value: i32) {
    h.apply(label, true, |d: &mut Doc| -> Result<(), ()> {
        d.push(value);
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_drag_is_one_undo_step_and_undo_waits_until_it_ends() {
    let mut h = EditHistory::new(vec![0]);
    h.begin("Move");
    for x in 1..=3 {
        h.edit(true, |d: &mut Doc| -> Result<(), ()> {
            d[0] = x;
            Ok(())
        })
        .unwrap();
        assert_eq!(h.document()[0], x, "the drag preview is live");
    }
    h.commit();
    assert_eq!(h.steps(), vec!["Move"]);
    h.undo();
    assert_eq!(h.document(), &vec![0]);

    {
        let mut h = EditHistory::new(Vec::new());
        push(&mut h, "A", 1);
        push(&mut h, "B", 2);
        h.undo();
        h.begin("Move");
        assert!(!h.undo(), "nothing is undone during a drag");
        assert!(!h.redo(), "nothing is undone during a drag");
        h.go_to(0);
        assert_eq!(h.document(), &vec![1], "nothing is undone during a drag");
        h.cancel();
    }
}

#[test]
fn a_failed_or_cancelled_change_is_rolled_back_whole() {
    let mut h = EditHistory::new(vec![1]);
    h.begin("Paste");
    h.edit(true, |d: &mut Doc| -> Result<(), String> {
        d.push(2);
        Ok(())
    })
    .unwrap();
    let err = h.edit(true, |d: &mut Doc| -> Result<(), String> {
        d.push(3);
        Err("no room".into())
    });
    assert_eq!(err, Err(EditError::Failed("no room".to_owned())));
    assert_eq!(h.document(), &vec![1]);
    assert!(h.steps().is_empty());
    assert!(!h.is_transaction_open());
    assert!(!h.is_dirty());

    {
        let mut h = EditHistory::new(vec![0]);
        push(&mut h, "Insert", 7);
        let version_steps = h.steps().len();
        h.begin("Move");
        h.edit(true, |d: &mut Doc| -> Result<(), ()> {
            d[0] = 99;
            Ok(())
        })
        .unwrap();
        h.cancel();
        assert_eq!(h.document(), &vec![0, 7], "a cancelled drag leaves no trace");
        assert_eq!(h.steps().len(), version_steps, "a cancelled drag leaves no trace");
        assert!(!h.is_transaction_open(), "a cancelled drag leaves no trace");
    }
}

#[test]
fn undo_redo_and_jumps_reach_every_step() {
    let mut h = EditHistory::new(Vec::new());
    push(&mut h, "A", 1);
    push(&mut h, "B", 2);
    push(&mut h, "C", 3);
    assert!(h.undo());
    assert_eq!(h.document(), &vec![1, 2]);
    assert_eq!(h.steps(), vec!["A", "B", "C"], "undone steps stay in the recent edits list");
    assert!(h.redo());
    assert_eq!(h.document(), &vec![1, 2, 3]);
    h.go_to(1);
    assert_eq!(h.document(), &vec![1]);
    assert_eq!(h.position(), 1);
    h.go_to(99);
    assert_eq!(h.document(), &vec![1, 2, 3], "go_to is clamped");
    h.go_to(0);
    assert!(h.document().is_empty());
    assert!(!h.can_undo());

    {
        let mut h = EditHistory::new(Vec::new());
        push(&mut h, "A", 1);
        push(&mut h, "B", 2);
        h.undo();
        push(&mut h, "C", 3);
        assert!(!h.can_redo(), "a new change drops the undone step");
        assert_eq!(h.steps(), vec!["A", "C"], "a new change drops the undone step");
    }

    {
        let mut h = EditHistory::new(Vec::new());
        let v0 = h.version();
        push(&mut h, "A", 1);
        let v1 = h.version();
        assert!(v1 > v0, "an edit and an undo both count as a change");
        h.undo();
        assert!(h.version() > v1, "an edit and an undo both count as a change");
    }

    {
        let mut h = EditHistory::new(vec![]);
        push(&mut h, "One", 1);
        push(&mut h, "Two", 2);
        h.undo();
        let mut states: Vec<Doc> = h.states().cloned().collect();
        states.sort();
        assert_eq!(states, [vec![], vec![1], vec![1, 2]]);
    }
}

#[test]
fn unsaved_changes_are_known_after_undo_redo_and_new_edits() {
    let mut h = EditHistory::new(Vec::new());
    push(&mut h, "A", 1);
    assert!(h.is_dirty());
    h.mark_clean();
    assert!(!h.is_dirty());
    h.undo();
    assert!(h.is_dirty());
    h.redo();
    assert!(!h.is_dirty());
    push(&mut h, "B", 2);
    h.undo();
    assert!(!h.is_dirty());

    {
        let mut h = EditHistory::new(Vec::new());
        push(&mut h, "A", 1);
        push(&mut h, "B", 2);
        h.mark_clean();
        h.undo();
        push(&mut h, "C", 3);
        assert!(h.is_dirty(), "the saved state is gone");
        h.undo();
        h.undo();
        assert!(h.is_dirty(), "no position equals the saved file any more");
    }

    {
        let mut h = EditHistory::new(vec![1, 2]);
        h.apply("Lane order", false, |d: &mut Doc| -> Result<(), ()> {
            d.reverse();
            Ok(())
        })
        .unwrap();
        assert!(!h.is_dirty(), "only an edit of the map is unsaved");
        assert!(h.can_undo(), "it is still an undo step");
        push(&mut h, "Insert", 3);
        assert!(h.is_dirty(), "only an edit of the map is unsaved");
    }

    {
        let mut h = EditHistory::new(Vec::new());
        push(&mut h, "A", 1);
        push(&mut h, "B", 2);
        h.mark_clean();
        assert_eq!(h.steps(), vec!["A", "B"], "undo goes back past a save");
        h.undo();
        h.undo();
        assert!(h.document().is_empty(), "undo goes back past a save");
    }
}

#[test]
fn nested_begin_joins_the_open_transaction_and_an_empty_one_adds_no_step() {
    let mut h = EditHistory::new(Vec::new());
    h.begin("Outer");
    h.begin("Inner");
    h.edit(true, |d: &mut Doc| -> Result<(), ()> {
        d.push(1);
        Ok(())
    })
    .unwrap();
    h.commit();
    assert!(h.is_transaction_open(), "the inner commit only leaves the inner begin");
    h.commit();
    assert_eq!(h.steps(), vec!["Outer"]);
    h.begin("Nothing");
    h.commit();
    assert_eq!(h.steps(), vec!["Outer"]);
}
