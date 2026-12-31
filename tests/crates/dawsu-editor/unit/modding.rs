use super::*;
#[test]
fn conversation_keeps_continuations_replies_and_duplicate_stamps() {
    let raw = "[12:34] Mira: 00:01:000 (1,2) - clap\r\n  less here\r\nLee: yes\n00:02.30 and 00:02.30\n00:77:xyz";
    let groups = parse(raw);
    assert_eq!(groups.iter().map(|g| g.text.as_str()).collect::<String>(), raw);
    assert_eq!(groups.len(), 4);
    assert_eq!(groups[0].stamps, [(1000, vec![1, 2])]);
    assert!(groups[1].stamps.is_empty());
    assert_eq!(groups[2].stamps.len(), 2);
    assert!(groups[3].stamps.is_empty());
    assert!(parse("12:31 chat")[0].stamps.is_empty());
    assert_eq!(parse("114.5 - cymbal")[0].stamps[0].0, 114500);
}
