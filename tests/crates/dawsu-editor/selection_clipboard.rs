//! Selection (Responsibility 3) and clipboard (Responsibility 3a).

use dawsu_editor::{Clipboard, Selection};
use dawsu_foundation::SongTime;

fn t(ms: f64) -> SongTime {
    SongTime::from_ms(ms)
}

#[test]
fn r3_the_selection_keeps_a_primary_item_and_bumps_its_version() {
    let mut s = Selection::new();
    let v0 = s.version();
    s.add(1);
    s.add(2);
    assert_eq!(s.primary(), Some(&2));
    s.toggle(2);
    assert!(!s.contains(&2));
    assert_eq!(s.primary(), Some(&1), "the primary passes to the last item still selected");
    s.toggle(3);
    assert!(s.contains(&3) && s.contains(&1));
    s.replace([7, 8]);
    assert_eq!(s.len(), 2);
    assert_eq!(s.primary(), Some(&7));
    assert!(s.version() > v0);
    s.clear();
    assert!(s.is_empty());

    {
        let mut s = Selection::new();
        s.add(1);
        s.add(2);
        s.retain(|i| *i != 2);
        assert_eq!(s.primary(), Some(&1), "the primary item was removed");
        s.retain(|_| false);
        assert_eq!(s.primary(), None, "the primary item was removed");
    }
}

#[test]
fn r3a_the_clipboard_keeps_times_relative_to_the_first_item_and_pastes_at_the_playhead() {
    let mut c = Clipboard::new();
    c.copy([(t(1500.0), "b"), (t(1000.0), "a"), (t(1750.0), "c")]);
    let pasted = c.paste_at(t(4000.0));
    assert_eq!(pasted, vec![(t(4000.0), "a"), (t(4500.0), "b"), (t(4750.0), "c")]);
}
