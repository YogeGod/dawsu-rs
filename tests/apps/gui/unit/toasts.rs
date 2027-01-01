use super::*;

fn input(tone: &'static str, title: &str) -> Input {
    Input { tone, title: title.into(), ..Input::default() }
}

fn ids(list: &[Toast]) -> Vec<u64> {
    list.iter().map(|t| t.id).collect()
}

/// Tauri's toasts.test.mjs, case for case (the action and markup cases aside).
#[test]
fn toasts_behave_as_tauri_s() {
    let toast = make_toast(&input("", "Saved"), 7);
    assert_eq!(
        (toast.id, toast.tone, toast.title.as_str(), toast.body.as_str(), toast.sticky, toast.remaining_ms),
        (7, "info", "Saved", "", false, Some(5000.0))
    );
    assert_eq!(make_toast(&Input { duration_ms: Some(1200.0), ..Input::default() }, 1).remaining_ms, Some(1200.0));
    assert_eq!(make_toast(&Input::default(), 2).title, "Notice");

    assert!(make_toast(&input("error", "Save failed"), 1).sticky);
    assert!(make_toast(&Input { sticky: true, ..Input::default() }, 3).sticky);
    assert!(!make_toast(&input("warning", ""), 4).sticky);
    assert_eq!(make_toast(&input("error", ""), 5).remaining_ms, None);

    let list = push_toast(&push_toast(&[], make_toast(&input("", "one"), 1), 3), make_toast(&input("", "two"), 2), 3);
    assert_eq!(ids(&list), [2, 1]);

    let mut list = Vec::new();
    for id in 1..=4 {
        list = push_toast(&list, make_toast(&input("error", &id.to_string()), id), 3);
    }
    assert_eq!(ids(&list), [4, 3, 2, 1]);

    let mut list = Vec::new();
    for (id, tone) in [(1, ""), (2, "error"), (3, ""), (4, "")] {
        list = push_toast(&list, make_toast(&input(tone, &id.to_string()), id), 3);
    }
    assert_eq!(ids(&list), [4, 3, 2]);
    list = push_toast(&list, make_toast(&input("", "5"), 5), 3);
    assert_eq!(ids(&list), [5, 4, 2]);

    let mut list = Vec::new();
    for id in 1..=3 {
        list = push_toast(&list, make_toast(&input("", &id.to_string()), id), 2);
    }
    assert_eq!(ids(&list), [3, 2]);

    let mut toast = resume_toast(&make_toast(&Input { duration_ms: Some(5000.0), ..Input::default() }, 1), 1000.0);
    toast = pause_toast(&toast, 3000.0);
    assert_eq!(toast.remaining_ms, Some(3000.0));
    toast = resume_toast(&toast, 13000.0);
    assert_eq!(toast.remaining_ms, Some(3000.0));
    assert_eq!(pause_toast(&toast, 14000.0).remaining_ms, Some(2000.0));

    let toast = pause_toast(&resume_toast(&make_toast(&Input { duration_ms: Some(1000.0), ..Input::default() }, 1), 0.0), 400.0);
    assert_eq!(pause_toast(&toast, 900.0).remaining_ms, Some(600.0));
    assert_eq!(pause_toast(&resume_toast(&toast, 0.0), 5000.0).remaining_ms, Some(0.0));

    let sticky = make_toast(&input("error", ""), 1);
    assert_eq!(resume_toast(&sticky, 10.0), sticky);
    assert_eq!(pause_toast(&sticky, 20.0), sticky);

    // Coalescing: a second non-sticky "Saved" toast replaces the first instead of stacking.
    let first_saved = make_toast(&Input { tone: "success", title: "Saved".into(), body: "Saved with backup".into(), ..Input::default() }, 10);
    let second_saved =
        make_toast(&Input { tone: "success", title: "Saved".into(), body: "Saved with backup · Removed 3 unused sample files".into(), ..Input::default() }, 11);
    let other = make_toast(&input("info", "Other"), 12);
    let list = push_toast(&push_toast(&push_toast(&[], first_saved, 4), other, 4), second_saved, 4);
    assert_eq!(ids(&list), [11, 12]);
    assert!(list[0].body.contains("Removed 3 unused"));
    // A refused shortcut key pressed twice left two equal error cards.
    {
        let refused = |id| make_toast(&Input { tone: "error", title: "Shortcut".into(), body: "This key is unavailable.".into(), ..Input::default() }, id);
        let other = make_toast(&input("error", "Shortcut"), 2);
        let list = push_toast(&push_toast(&push_toast(&[], refused(1), 3), other, 3), refused(3), 3);
        assert_eq!(ids(&list), [3, 2], "the newest copy stays, a different text keeps its own card");
    }
}

/// The clean-up after the Save adds a sentence. The message grows, and keeps its Save button.
#[test]
fn an_export_has_one_message_that_keeps_its_save_button() {
    let card = |title: &str, body: &str, saves_after, id| make_toast(&Input { title: title.into(), body: body.into(), saves_after, ..Input::default() }, id);
    let text = "Exported to 1 difficulty. Saved [HS].";
    let reminder = "Check for unsaved work in osu! before reloading with Ctrl+L.";
    let first = push_toast(&[], card("Exported", &format!("{text} {reminder}"), Some(7), 1), 3);
    let list = push_toast(&first, card("Exported", &format!("{text} Removed 1 unused sample file."), None, 2), 3);
    assert_eq!(ids(&list), [2]);
    assert_eq!((list[0].saves_after, list[0].sticky), (Some(7), true));
    assert!(list[0].body.contains("Removed 1 unused sample file.") && list[0].body.contains(reminder), "{}", list[0].body);
    let list = push_toast(&list, card("Exported", "Exported to 3 difficulties.", None, 3), 3);
    assert_eq!(ids(&list), [3, 2], "another export has a message of its own");
    assert_eq!(crate::announce::toast_tone("Exported", "Exported to 1 difficulty. [HS] has newer edits that are not saved."), "warning");
}
