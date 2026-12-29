use super::*;

fn draft() -> Entry {
    let mut sheet = Sheet::new(vec![Line::new(500., 500., 4)]);
    sheet.marks = vec![Mark { time_ms: 500., locked: true }, Mark { time_ms: 1000., locked: false }];
    Entry { sheet, baseline: vec![Line::new(480., 500., 4)], shift_ms: 20. }
}

fn copy_lines() -> Vec<Line> {
    vec![Line::new(480., 500., 4), Line::new(4480., 400., 4), Line::new(12480., 500., 4)]
}

// Enter at the loader boundary with a saved draft for the same map folder.
fn restored(entry: Entry, lines: Vec<Line>) -> Session {
    let mut s = Session::silent(tests::folder());
    let doc = Document::demo();
    let mut source = Arc::unwrap_or_clone(doc.source);
    source.map_path = Some(s.root.join("Copy.osu"));
    source.map_lines = lines;
    source.audio_hash = "a".repeat(64);
    source.map_key = "b".repeat(64);
    let store = Store::open(&s.root, &source.audio_hash).unwrap().save(source.map_key.clone(), entry).unwrap();
    s.incoming = Some(Incoming::Song(Box::new(Loaded { source, waveform: doc.waveform, store: Some(Arc::new(store)), preference: DEFAULT_SHIFT_MS })));
    s.switch_when_saved();
    assert_eq!(s.error, None);
    assert!(s.song.is_some());
    s
}

#[test]
fn exported_copy_offers_map_timing_with_marks_and_one_undo() {
    let mut s = restored(draft(), copy_lines());
    assert!(s.draft_conflict());
    assert_eq!(s.snapshot().unwrap(), draft());
    s.use_map();
    assert_eq!(s.error, None);
    assert!(!s.draft_conflict());
    let mapped = s.snapshot().unwrap();
    assert_eq!(mapped.baseline, copy_lines());
    assert_eq!(mapped.sheet.lines, source::to_sound(&copy_lines(), 20.));
    assert_eq!(mapped.sheet.marks, draft().sheet.marks);
    s.undo();
    assert_eq!(s.snapshot().unwrap(), draft());
    assert!(!s.can_undo() && !s.draft_conflict());
    s.redo();
    assert_eq!(s.snapshot().unwrap(), mapped);
}

#[test]
fn matching_baseline_or_shifted_lines_or_empty_map_need_no_choice() {
    let mut edited = draft();
    edited.baseline = copy_lines();
    let mut matching = draft();
    matching.sheet.lines = source::to_sound(&copy_lines(), matching.shift_ms);
    for s in [restored(edited, copy_lines()), restored(matching, copy_lines()), restored(draft(), vec![])] {
        assert!(!s.draft_conflict());
        assert!(!s.message.contains("Map timing changed"));
    }
}

#[test]
fn keep_draft_only_acknowledges_this_open() {
    let mut s = restored(draft(), copy_lines());
    assert!(s.draft_conflict());
    let revision = s.revision;
    s.keep_draft();
    assert!(!s.draft_conflict() && !s.saving() && !s.can_undo() && !s.can_redo());
    assert_eq!(s.revision, revision);
    assert_eq!(s.snapshot().unwrap(), draft());
    assert_eq!(s.store.as_ref().unwrap().get(&"b".repeat(64)), Some(&draft()));
}

#[test]
fn rejected_lock_and_no_op_keep_choice_until_an_edit() {
    let mut s = restored(draft(), vec![Line::new(480.75, 500., 4)]);
    s.use_map();
    assert!(s.error.is_some() && s.draft_conflict());
    assert_eq!(s.snapshot().unwrap(), draft());
    assert!(!s.can_undo() && !s.saving());
    s.set_shift(s.shift_ms);
    assert!(s.draft_conflict());
    s.edit(Edit::Shift { delta_ms: 1 });
    assert!(s.can_undo() && !s.draft_conflict());
}

#[test]
fn failed_open_preserves_choice_until_source_switches() {
    let mut s = restored(draft(), copy_lines());
    s.open(s.root.join("missing.osu"));
    let start = Instant::now();
    while s.opening() {
        s.poll();
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::yield_now();
    }
    assert!(s.error.is_some() && s.draft_conflict());
    assert_eq!(s.snapshot().unwrap(), draft());
    s.demo();
    assert!(s.song.as_ref().unwrap().is_demo && !s.draft_conflict());
}
