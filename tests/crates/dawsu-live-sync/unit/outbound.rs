use super::*;

#[test]
fn links_to_osu_hold_a_valid_time_and_the_picked_circles_and_open_only_stable() {
    assert_eq!(format_osu_edit_uri(0.0), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(-250.0), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(f64::NAN), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(f64::NEG_INFINITY), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(f64::INFINITY), "osu://edit/00:00:000");
    assert_eq!(format_osu_edit_uri(62_345.6), "osu://edit/01:02:346");
    assert_eq!(format_osu_edit_uri(86_400_000.0), "osu://edit/1440:00:000");
    assert_eq!(format_osu_edit_uri(999_999_999.0), "osu://edit/1440:00:000");

    assert_eq!(format_osu_edit_selection_uri(79_982.0, &[1]), "osu://edit/01:19:982%20(1)");
    assert_eq!(format_osu_edit_selection_uri(79_982.0, &[4, 1, 2]), "osu://edit/01:19:982%20(4,1,2)");
    assert_eq!(format_osu_edit_selection_uri(79_982.0, &[]), "osu://edit/01:19:982");
    assert_eq!(format_osu_edit_selection_uri(79_982.0, &[1, 0, 2]), "osu://edit/01:19:982");
    let too_many: Vec<u32> = (1..=(MAX_OSU_EDIT_SELECTION_COMBOS as u32 + 1)).collect();
    assert_eq!(format_osu_edit_selection_uri(79_982.0, &too_many), "osu://edit/01:19:982");

    // The program that Windows opens such a link with.
    assert!(command_targets_osu_stable(r#""C:\Users\alice\AppData\Local\osu!\osu!.exe" "%1""#));
    assert!(command_targets_osu_stable(r#"C:\osu!\osu!.exe %1"#));
    assert!(command_targets_osu_stable(r#"C:\Program Files\osu!\osu!.exe "%1""#));
    assert!(command_targets_osu_stable(r#""D:\Games\OSU!\OSU!.EXE" "%1""#));

    for command in [r#""C:\Program Files\osu!\osu!.exe" "%1""#, r"C:\Program Files\osu!\osu!.exe %1"] {
        assert_eq!(extract_executable_path(command), r"C:\Program Files\osu!\osu!.exe", "{command}");
    }

    assert!(!command_targets_osu_stable(""));
    assert!(!command_targets_osu_stable(r#""C:\Users\alice\AppData\Local\osulazer\current\osu!.exe" "%1""#));
    assert!(!command_targets_osu_stable(r#""C:\Games\osu!lazer\osu!.exe" "%1""#));
    assert!(!command_targets_osu_stable(r#""C:\Windows\System32\cmd.exe" /c osu!.exe "%1""#));
    assert!(!command_targets_osu_stable(r#""C:\Tools\fake_osu!.exe" "%1""#));
}
