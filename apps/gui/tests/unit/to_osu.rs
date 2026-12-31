use super::*;

#[test]
fn a_row_says_what_happens_and_what_is_lost() {
    let row = |state, chosen, changes| Row { chosen, changes, ..Row::new("hard.osu".into(), "Hard".into(), state) };
    let says = |row: &Row| what_happens(row).1;
    assert_eq!(says(&row(State::Same, true, false)), "osu! has it already");
    assert_eq!(says(&row(State::Missing, false, false)), "not in osu!");
    assert_eq!(details(&row(State::Same, true, true)), None);
    let changed = Row { no_object: 1, left_out: 2, timed_in_osu: 1, timed_deleted: 1, ..row(State::Changed, true, true) };
    assert_eq!(what_happens(&changed), (Tone::Good, "changed in osu!, gets the other hitsounds".into()));
    let all =
        "1 hit without an object there · 2 hits not fitting there · 1 timed sample that is only in osu! stays · 1 timed sample that is gone in osu! stays away";
    assert_eq!(details(&changed).as_deref(), Some(all));
    assert_eq!(says(&row(State::Changed, false, false)), "stays as it is");
}

#[test]
fn a_row_says_which_side_wins() {
    let row = |chosen, changes| Row { chosen, changes, ..Row::new("hard.osu".into(), "Hard".into(), State::Changed) };
    let says = |row: &Row| (what_happens(row).1, theirs(row).map(|(_, text)| text), button(row).map(|(label, _)| label));
    let line = |text: &str| Some(text.to_owned());
    assert_eq!(says(&row(true, true)), ("changed in osu!, gets only the hitsounds".into(), None, None));
    let both = Row { kept: 12, ..row(true, true) };
    assert_eq!(says(&both), ("changed in osu!, gets the other hitsounds".into(), line("12 hits changed in osu! stay."), Some("Use the project's instead")));
    let only_osu = Row { kept: 1, ..row(true, false) };
    assert_eq!(says(&only_osu), ("hitsounds changed in osu!, stays as it is".into(), line("1 hit changed in osu! stays."), Some("Use the project's instead")));
    let timed = Row { timed_deleted: 1, ..row(true, false) };
    assert_eq!(says(&timed), ("hitsounds changed in osu!, stays as it is".into(), None, Some("Use the project's instead")));
    let replaced = Row { replaced: true, ..row(true, true) };
    let lost = "The hitsounds changed in osu! will be replaced. dawsu! keeps a backup.";
    assert_eq!(says(&replaced), ("changed in osu!, gets only the hitsounds".into(), line(lost), Some("Keep them")));
    assert_eq!(says(&Row { replaced: true, ..row(false, false) }), ("stays as it is".into(), None, None));

    let unsure = |chosen| Row { unsure: true, ..row(chosen, chosen) };
    assert_eq!(what_happens(&unsure(false)).0, Tone::Warning);
    let cannot_tell = "dawsu! cannot tell which hitsounds in osu! are newer. Switch this on to use the project's.";
    assert_eq!(says(&unsure(false)), ("changed in osu!, stays as it is".into(), line(cannot_tell), None));
    let lost = "Its hitsounds in osu! will be replaced. dawsu! keeps a backup.";
    assert_eq!(says(&unsure(true)), ("changed in osu!, gets only the hitsounds".into(), line(lost), None));
}

#[test]
fn an_osz_without_its_video_is_no_surprise() {
    assert_eq!(without_videos(&[]), None);
    assert_eq!(without_videos(&["video.mp4".into()]).as_deref(), Some("A project has no video, so an .osz of it does not have video.mp4."));
}

#[test]
fn a_long_list_of_names_is_cut() {
    let names: Vec<String> = (1..=10).map(|n| n.to_string()).collect();
    assert_eq!(some_of(&names), "1, 2, 3, 4, 5, 6, 7, 8 and 2 more");
    assert_eq!(some_of(&names[..8]), "1, 2, 3, 4, 5, 6, 7, 8");
}
