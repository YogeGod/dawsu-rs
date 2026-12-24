use super::*;
use dawsu_test_support::Scratch;
use std::io::Read;

fn sample() -> Report {
    Report {
        kind: Kind::Bug,
        text: "Save crashed\nI pressed Ctrl+S in C:\\Users\\Yoge\\Maps".into(),
        version: Some("2.0.0-beta.3".into()),
        system: Some("Windows 11 (build 26300), x86_64".into()),
        log: Some("opened c:/users/YOGE/AppData/Local/dawsu-rs/map.osu\nyoge pressed save".into()),
        screenshot_png: Some(vec![0x89, b'P', b'N', b'G']),
        share_screenshot: false,
    }
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            out.push(u8::from_str_radix(&text[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn the_user_name_leaves_paths_and_text_in_any_case_and_slash() {
    let r = Redactor::new("Yoge");
    assert_eq!(r.apply(r"C:\Users\Yoge\AppData"), r"C:\Users\<user>\AppData");
    assert_eq!(r.apply("c:/users/YOGE/x.osu"), "c:/users/<user>/x.osu");
    assert_eq!(r.apply(r"C:\\Users\\yoge\\x"), r"C:\\Users\\<user>\\x");
    assert_eq!(r.apply("yoge pressed save"), "<user> pressed save");
    assert_eq!(r.apply("Yogesh and yoge_2 stay"), "Yogesh and yoge_2 stay", "only the whole name goes");
}

#[test]
fn a_short_name_goes_only_from_user_folders_and_other_letters_work() {
    let r = Redactor::new("al");
    assert_eq!(r.apply(r"C:\Users\AL\x and al too"), r"C:\Users\<user>\x and al too");
    let r = Redactor::new("Bjørn");
    assert_eq!(r.apply(r"C:\Users\BJØRN\x"), r"C:\Users\<user>\x");
    assert_eq!(Redactor::new("").apply(r"C:\Users\x"), r"C:\Users\<user>", "no name: the folder after Users still goes");
    assert_eq!(Redactor::new("").apply("no paths here"), "no paths here");
}

#[test]
fn any_folder_after_users_goes_as_in_the_relay() {
    let r = Redactor::new("Yoge");
    assert_eq!(r.apply(r"D:\Users\Alice\x and c:/users/bob/y"), r"D:\Users\<user>\x and c:/users/<user>/y");
    assert_eq!(r.apply(r"C:\Documents and Settings\Carol\z"), r"C:\Documents and Settings\<user>\z");
    assert_eq!(r.apply("/home/dave/x and /Users/erin/y"), "/home/<user>/x and /Users/<user>/y");
    assert_eq!(r.apply(r"C:\\Users\\frank\\x"), r"C:\\Users\\<user>\\x", "escaped slashes too");
    assert_eq!(r.apply(r"see C:\Users\"), r"see C:\Users\", "no folder, nothing to take");
    assert_eq!(r.apply("my users/ folder and /homework/x"), "my users/ folder and /homework/x", "only a whole folder name after a slash");
}

#[test]
fn the_profile_folder_name_goes_too_when_it_differs_from_the_user_name() {
    // USERNAME "yoge", but the profile folder was made as "Yoge Gaming" (a space).
    let r = Redactor::with_names(&["yoge", "Yoge Gaming"]);
    assert_eq!(r.apply(r"C:\Users\Yoge Gaming\Songs and Yoge Gaming said hi"), r"C:\Users\<user>\Songs and <user> said hi");
    assert_eq!(last_folder(r"C:\Users\Yoge Gaming\"), "Yoge Gaming");
    assert_eq!(last_folder("/home/x"), "x");
}

#[test]
fn the_person_at_this_computer_is_taken_out_of_other_folders_too() {
    // Linux mounts a second disk under the user name, outside of `/home`.
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap();
    let disk = format!("/run/media/{}/Songs", last_folder(&home));
    assert_eq!(Redactor::from_env().apply(&disk), "/run/media/<user>/Songs");
}

#[test]
fn the_body_holds_only_the_ticked_items_and_no_user_name() {
    let report = sample().redacted(&Redactor::new("Yoge"));
    let body = report.body();
    assert!(body.starts_with("### What happened\n\nSave crashed"));
    assert!(body.contains("- dawsu! version: 2.0.0-beta.3"));
    assert!(body.contains("- System: Windows 11"));
    assert!(body.contains("screenshot.png in the zip file"));
    assert!(body.contains("<details><summary>Recent log"));
    assert!(!body.to_lowercase().contains("yoge"), "{body}");
    let bare = Report { kind: Kind::Idea, text: "Bigger buttons".into(), ..Report::default() };
    assert_eq!(bare.body(), "### The idea\n\nBigger buttons\n", "nothing ticked: only the text");
}

#[test]
fn the_title_takes_the_first_line_and_the_kind() {
    assert_eq!(sample().title(), "[bug] Save crashed");
    let long = Report { text: "x".repeat(80), ..Report::default() };
    assert_eq!(long.title().chars().count(), "[bug] ".len() + 61);
    assert_eq!(Report::default().title(), "[bug] (no text)");
}

#[test]
fn the_issue_link_is_prefilled_and_never_longer_than_the_cap() {
    let report = sample().redacted(&Redactor::new("Yoge"));
    let url = report.issue_url();
    assert!(url.starts_with(&format!("{ISSUES_URL}?labels=bug&title=")));
    assert!(decode(&url).contains(&report.body()), "a short report goes in whole");
    let idea = Report { kind: Kind::Idea, ..sample() }.issue_url();
    assert!(idea.contains("labels=idea"));

    let long_log = Report { log: Some("line\n".repeat(5_000)), ..sample() };
    let url = long_log.issue_url();
    assert!(url.len() <= URL_CAP, "{}", url.len());
    assert!(decode(&url).contains("The recent log is in the zip file"));

    let long_text = Report { text: "ø".repeat(9_000), log: None, ..sample() };
    let url = long_text.issue_url();
    assert!(url.len() <= URL_CAP, "{}", url.len());
    let body = decode(&url);
    assert!(body.contains(CUT_NOTE), "the cut is marked");
    assert!(body.matches('ø').count() > 500, "as much text as fits stays");
}

#[test]
fn the_zip_holds_the_same_report_and_the_picture() {
    let report = sample().redacted(&Redactor::new("Yoge"));
    let bytes = report.zip_bytes().unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut md = String::new();
    zip.by_name("report.md").unwrap().read_to_string(&mut md).unwrap();
    assert_eq!(md, report.body(), "the preview and the zip are the same text");
    let mut png = Vec::new();
    zip.by_name("screenshot.png").unwrap().read_to_end(&mut png).unwrap();
    assert_eq!(png, vec![0x89, b'P', b'N', b'G']);
    let no_shot = Report { screenshot_png: None, ..report };
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(no_shot.zip_bytes().unwrap())).unwrap();
    assert!(zip.by_name("screenshot.png").is_err(), "an unticked picture stays out");
}

#[test]
fn save_writes_a_new_zip_and_never_replaces_one() {
    let scratch = Scratch::new("report-save");
    let dir = scratch.path("reports");
    let report = sample();
    let path = report.save(&dir, "20261212T120000000Z").unwrap();
    assert_eq!(path, dir.join("20261212T120000000Z-bug.zip"));
    assert!(path.is_file());
    assert!(report.save(&dir, "20261212T120000000Z").is_err(), "the same name is never written over");
}

#[test]
fn tail_keeps_the_last_lines_and_encode_keeps_safe_bytes() {
    assert_eq!(tail("a\nb\nc\nd", 2), "c\nd");
    assert_eq!(tail("a", 5), "a");
    assert_eq!(percent_encode("a b/ø-_.~"), "a%20b%2F%C3%B8-_.~");
}

#[test]
fn the_system_line_names_the_os() {
    let line = system_line();
    assert!(line.contains(std::env::consts::ARCH), "{line}");
    #[cfg(windows)]
    assert!(line.starts_with("Windows "), "{line}");
}
