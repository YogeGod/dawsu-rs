use super::*;

#[test]
fn format_osu_edit_uri_clamps_and_rounds_safely() {
    assert_eq!(format_osu_edit_uri(0.0), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(-250.0), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(f64::NAN), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(f64::NEG_INFINITY), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(f64::INFINITY), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(62_345.6), "osu://edit/01:02:346");
    assert_eq!(format_osu_edit_uri(86_400_000.0), "osu://edit/1440:00:000");
    assert_eq!(format_osu_edit_uri(999_999_999.0), "osu://edit/1440:00:000");
}

#[test]
fn format_osu_edit_selection_uri_preserves_time_order_and_percent_encodes_space() {
    assert_eq!(format_osu_edit_selection_uri(79_982.0, &[1]), "osu://edit/01:19:982%20(1)");
    assert_eq!(format_osu_edit_selection_uri(79_982.0, &[4, 1, 2]), "osu://edit/01:19:982%20(4,1,2)");
    assert_eq!(format_osu_edit_selection_uri(79_982.0, &[]), "osu://edit/01:19:982");
    assert_eq!(format_osu_edit_selection_uri(79_982.0, &[1, 0, 2]), "osu://edit/01:19:982");
    let too_many: Vec<u32> = (1..=(MAX_OSU_EDIT_SELECTION_COMBOS as u32 + 1)).collect();
    assert_eq!(format_osu_edit_selection_uri(79_982.0, &too_many), "osu://edit/01:19:982");
}

#[test]
fn command_targets_osu_stable_accepts_stable_and_rejects_lazer_or_wrappers() {
    assert!(command_targets_osu_stable(r#""C:\Users\alice\AppData\Local\osu!\osu!.exe" "%1""#));
    assert!(command_targets_osu_stable(r#"C:\osu!\osu!.exe %1"#));
    assert!(command_targets_osu_stable(r#"C:\Program Files\osu!\osu!.exe "%1""#));
    assert!(command_targets_osu_stable(r#""D:\Games\OSU!\OSU!.EXE" "%1""#));

    assert!(!command_targets_osu_stable(""));
    assert!(!command_targets_osu_stable(r#""C:\Users\alice\AppData\Local\osulazer\current\osu!.exe" "%1""#));
    assert!(!command_targets_osu_stable(r#""C:\Games\osu!lazer\osu!.exe" "%1""#));
    assert!(!command_targets_osu_stable(r#""C:\Windows\System32\cmd.exe" /c osu!.exe "%1""#));
    assert!(!command_targets_osu_stable(r#""C:\Tools\fake_osu!.exe" "%1""#));
}
