use super::*;

#[test]
fn osu_line_diff_identical_files_is_empty() {
    let content = b"[TimingPoints]\r\n1000,500,4,1,0,100,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
    let diff = compute_osu_line_diff(content, content, DEFAULT_DIFF_MAX_LINES);
    assert!(diff.is_empty());
    assert!(diff.byte_identical);
    assert_eq!(diff.added, 0);
    assert_eq!(diff.removed, 0);
    assert_eq!(diff.truncated, 0);
    assert!(diff.sections.is_empty());
    assert!(diff.entries.is_empty());
}

#[test]
fn osu_line_diff_reports_inserted_greenline_and_edited_hitobject_with_line_numbers() {
    let old = concat!("[TimingPoints]\n", "1000,500,4,1,0,100,1,0\n", "\n", "[HitObjects]\n", "256,192,1000,1,0,0:0:0:0:\n", "256,192,2000,1,0,0:0:0:0:\n",);
    let new = concat!(
        "[TimingPoints]\n",
        "1000,500,4,1,0,100,1,0\n",
        "1500,-100,4,2,1,80,0,0\n",
        "\n",
        "[HitObjects]\n",
        "256,192,1000,1,4,0:0:0:80:\n",
        "256,192,2000,1,0,0:0:0:0:\n",
    );
    let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), DEFAULT_DIFF_MAX_LINES);
    assert_eq!(diff.added, 2);
    assert_eq!(diff.removed, 1);
    assert_eq!(diff.truncated, 0);
    assert_eq!(
        diff.entries,
        vec![
            OsuDiffLine { section: Some("[TimingPoints]".into()), line: 3, kind: OsuDiffKind::Added, text: "1500,-100,4,2,1,80,0,0".into() },
            OsuDiffLine { section: Some("[HitObjects]".into()), line: 5, kind: OsuDiffKind::Removed, text: "256,192,1000,1,0,0:0:0:0:".into() },
            OsuDiffLine { section: Some("[HitObjects]".into()), line: 6, kind: OsuDiffKind::Added, text: "256,192,1000,1,4,0:0:0:80:".into() },
        ]
    );
}

#[test]
fn osu_line_diff_truncates_cleanly_at_cap() {
    let mut old = String::from("[HitObjects]\n");
    let mut new = String::from("[HitObjects]\n");
    for i in 0..10 {
        old.push_str(&format!("256,192,{},1,0,0:0:0:0:\n", i * 100));
        new.push_str(&format!("256,192,{},1,8,0:0:0:70:\n", i * 100));
    }
    let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), 5);
    assert_eq!(diff.added, 10);
    assert_eq!(diff.removed, 10);
    assert_eq!(diff.entries.len(), 5);
    assert_eq!(diff.truncated, 15);
}

#[test]
fn osu_line_diff_handles_brand_new_file() {
    let new = "[Metadata]\nVersion:Hitsounds\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:";
    let diff = compute_osu_line_diff(&[], new.as_bytes(), 2);
    assert!(!diff.byte_identical);
    assert_eq!(diff.added, 4);
    assert_eq!(diff.removed, 0);
    assert_eq!(diff.entries.len(), 2);
    assert_eq!(diff.truncated, 2);
    assert_eq!(diff.entries[0].line, 1);
    assert_eq!(diff.entries[0].kind, OsuDiffKind::Added);
    assert_eq!(diff.entries[1].section.as_deref(), Some("[Metadata]"));
}

#[test]
fn osu_line_diff_marathon_500_objects_with_inserted_greenlines_has_no_line_shift() {
    let mut old = String::from("[TimingPoints]\n0,500,4,1,0,100,1,0\n");
    let mut new = String::from("[TimingPoints]\n0,500,4,1,0,100,1,0\n");
    for i in 0..20 {
        new.push_str(&format!("{},-100,4,2,1,{},0,0\n", i * 500 + 250, 70 + (i % 20)));
    }
    old.push_str("\n[HitObjects]\n");
    new.push_str("\n[HitObjects]\n");
    for i in 0..500 {
        let t = i * 250 + 1000;
        old.push_str(&format!("256,192,{t},1,0,0:0:0:0:\n"));
        if i % 2 == 0 {
            new.push_str(&format!("256,192,{t},1,8,0:0:0:80:\n"));
        } else {
            new.push_str(&format!("256,192,{t},1,0,0:0:0:0:\n"));
        }
    }
    let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), DEFAULT_DIFF_MAX_LINES);
    assert!(!diff.byte_identical);
    assert_eq!(diff.added, 20 + 250);
    assert_eq!(diff.removed, 250);
    assert_eq!(diff.entries.len(), DEFAULT_DIFF_MAX_LINES);
    assert_eq!(diff.truncated, (20 + 500) - DEFAULT_DIFF_MAX_LINES);
    // Every TimingPoints line stays scoped to [TimingPoints] and every HitObjects line to [HitObjects].
    let tp_entries: Vec<_> = diff.entries.iter().filter(|e| e.section.as_deref() == Some("[TimingPoints]")).collect();
    let ho_entries: Vec<_> = diff.entries.iter().filter(|e| e.section.as_deref() == Some("[HitObjects]")).collect();
    assert_eq!(tp_entries.len(), 20);
    assert_eq!(ho_entries.len(), DEFAULT_DIFF_MAX_LINES - 20);
    assert!(tp_entries.iter().all(|e| e.text.contains("-100")));
    assert!(ho_entries.iter().all(|e| e.text.starts_with("256,192,")));
}

#[test]
fn osu_line_diff_orders_sections_and_allocates_fair_budget() {
    let mut old = String::from("[TimingPoints]\n0,500,4,1,0,100,1,0\n");
    let mut new = String::from("[TimingPoints]\n0,500,4,1,0,100,1,0\n");
    for i in 1..=250 {
        new.push_str(&format!("{},-100,4,2,1,80,0,0\n", i * 100));
    }
    old.push_str("\n[HitObjects]\n");
    new.push_str("\n[HitObjects]\n");
    for i in 0..50 {
        let t = i * 300 + 50000;
        old.push_str(&format!("128,128,{t},1,0,0:0:0:0:\n"));
        new.push_str(&format!("128,128,{t},1,4,0:0:0:90:\n"));
    }
    let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), DEFAULT_DIFF_MAX_LINES);
    assert_eq!(
        diff.sections,
        vec![
            OsuDiffSectionCount { section: "[TimingPoints]".into(), added: 250, removed: 0, truncated: 150 },
            OsuDiffSectionCount { section: "[HitObjects]".into(), added: 50, removed: 50, truncated: 0 },
        ]
    );
    let tp_shown = diff.entries.iter().filter(|e| e.section.as_deref() == Some("[TimingPoints]")).count();
    let ho_shown = diff.entries.iter().filter(|e| e.section.as_deref() == Some("[HitObjects]")).count();
    assert_eq!(ho_shown, 100);
    assert_eq!(tp_shown, 100);
    assert_eq!(diff.entries.len(), 200);
    assert_eq!(diff.truncated, 150);
}

#[test]
fn osu_line_diff_handles_300_stacked_duplicate_prefix_hit_objects() {
    let mut old = String::from("[HitObjects]\n");
    let mut new = String::from("[HitObjects]\n");
    // All 300 circles share identical (x, y, time, type) prefix; >256 edits would overflow Myers without the O(N) path.
    for _ in 0..300 {
        old.push_str("256,192,1000,1,0,0:0:0:0:\n");
        new.push_str("256,192,1000,1,8,0:0:0:80:\n");
    }
    let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), DEFAULT_DIFF_MAX_LINES);
    assert_eq!(diff.added, 300);
    assert_eq!(diff.removed, 300);
    assert_eq!(diff.entries.len(), DEFAULT_DIFF_MAX_LINES);
    assert_eq!(diff.truncated, 400);
    assert_eq!(diff.sections, vec![OsuDiffSectionCount { section: "[HitObjects]".into(), added: 300, removed: 300, truncated: 400 }]);
}

#[test]
fn osu_line_diff_crlf_vs_lf_only_sets_byte_identical_false_with_empty_entries() {
    let old = b"osu file format v14\r\n[General]\r\nMode:0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
    let new = b"osu file format v14\n[General]\nMode:0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let diff = compute_osu_line_diff(old, new, DEFAULT_DIFF_MAX_LINES);
    assert!(!diff.byte_identical);
    assert!(diff.is_empty());
    assert_eq!(diff.added, 0);
    assert_eq!(diff.removed, 0);
    assert!(diff.sections.is_empty());
    assert!(diff.entries.is_empty());
}
