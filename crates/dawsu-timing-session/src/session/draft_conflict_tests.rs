use super::*;

fn draft() -> Entry {
    let mut sheet = Sheet::new(vec![Line::new(500., 500., 4)]);
    sheet.marks = vec![Mark { time_ms: 500., locked: true }, Mark { time_ms: 1000., locked: false }];
    Entry { click_setup: Default::default(), track: Default::default(), sheet, baseline: vec![Line::new(480., 500., 4)], shift_ms: 20. }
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

fn painted() -> Entry {
    let mut entry = draft();
    entry.track.whole = Some(Signature { numerator: 7, denominator: 8, accents: vec![4, 2, 4, 2, 3, 0, 2] });
    entry
}

#[test]
fn map_meter_respects_locks_and_detected_timing_preserves_accents() {
    let mut s = restored(painted(), vec![Line::new(480.75, 500., 4)]);
    s.use_map();
    assert!(s.error.is_some() && s.draft_conflict());
    assert_eq!(s.snapshot().unwrap(), painted());
    assert!(!s.can_undo() && !s.saving());
    s.song.as_mut().unwrap().analysis.lines = vec![Line::new(500., 250., 7)];
    s.use_analysis();
    assert!(s.can_undo());
    assert_eq!(s.snapshot().unwrap().track, painted().track);
}

#[test]
fn matching_map_takes_meter_without_forking_or_changing_marks() {
    let mut s = restored(painted(), painted().baseline);
    assert!(!s.draft_conflict());
    assert_eq!(s.song.as_ref().unwrap().source.map_key, "b".repeat(64));
    s.use_map();
    assert!(s.snapshot().unwrap().track.is_empty());
    assert_eq!(s.snapshot().unwrap().sheet, painted().sheet);
    s.undo();
    assert_eq!(s.snapshot().unwrap(), painted());
}

fn reopen(s: &mut Session, name: &str, lines: Vec<Line>) {
    let doc = Document::demo();
    let mut source = Arc::unwrap_or_clone(doc.source);
    source.map_path = Some(s.root.join(name));
    source.map_lines = lines;
    source.audio_hash = "a".repeat(64);
    source.map_key = "b".repeat(64);
    let store = if s.store.is_none() { Some(Arc::new(Store::open(&s.root, &source.audio_hash).unwrap())) } else { None };
    s.incoming = Some(Incoming::Song(Box::new(Loaded { source, waveform: doc.waveform, store, preference: DEFAULT_SHIFT_MS })));
    s.switch_when_saved();
    assert_eq!(s.error, None);
    assert!(s.incoming.is_none());
}

#[test]
fn fresh_map_inherits_only_same_audio_clicks_and_classic_reset_persists() {
    let root = tests::folder();
    let mut song = painted();
    song.click_setup = ClickSetup::preset(ClickKit::Block);
    song.click_setup.slots[1].volume = 49;
    Store::open(&root, &"c".repeat(64)).unwrap().save("song".into(), song.clone()).unwrap();
    let mut s = Session::silent(root.clone());
    reopen(&mut s, "Riff.osu", copy_lines());
    assert_eq!(s.snapshot().unwrap().click_setup, ClickSetup::default());
    drop(s);

    let hash = "a".repeat(64);
    Store::open(&root, &hash).unwrap().save("song".into(), song.clone()).unwrap();
    let path = root.join("timing").join(format!("{hash}.json"));
    let before = std::fs::read(&path).unwrap();
    let mut s = Session::silent(root.clone());
    reopen(&mut s, "Riff.osu", copy_lines());
    let mut expected = Entry {
        sheet: Sheet::new(source::to_sound(&copy_lines(), DEFAULT_SHIFT_MS)),
        track: MeterTrack::default(),
        click_setup: song.click_setup,
        shift_ms: DEFAULT_SHIFT_MS,
        baseline: copy_lines(),
    };
    assert_eq!(s.snapshot().unwrap(), expected);
    assert!(!s.saving() && !s.can_undo() && !s.draft_conflict());
    assert_eq!(std::fs::read(path).unwrap(), before);

    expected.click_setup = ClickSetup::default();
    s.set_meter_and_sound(MeterTrack::default(), expected.click_setup).unwrap();
    s.flush().unwrap();
    drop(s);
    let mut s = Session::silent(root);
    reopen(&mut s, "Riff.osu", copy_lines());
    assert_eq!(s.snapshot().unwrap(), expected);
    assert_eq!(s.store.as_ref().unwrap().get("song"), Some(&song));
}

#[test]
fn difficulty_classic_reset_wins_over_folder_and_song_clicks() {
    let mut folder = painted();
    folder.click_setup = ClickSetup::preset(ClickKit::Stick);
    let mut s = restored(folder.clone(), copy_lines());
    let root = s.root.clone();
    s.use_map();
    s.set_meter_and_sound(MeterTrack::default(), ClickSetup::default()).unwrap();
    s.flush().unwrap();
    drop(s);
    let mut song = draft();
    song.click_setup = ClickSetup::preset(ClickKit::Block);
    Store::open(&root, &"a".repeat(64)).unwrap().save("song".into(), song).unwrap();
    let mut s = Session::silent(root);
    reopen(&mut s, "Copy.osu", copy_lines());
    assert_eq!(s.snapshot().unwrap().click_setup, ClickSetup::default());
    reopen(&mut s, "Start.osu", folder.baseline.clone());
    assert_eq!(s.snapshot().unwrap(), folder);
}

#[test]
fn converted_maps_keep_separate_drafts_across_saves_switches_and_reopen() {
    for mode in [MeterExport::Exact, MeterExport::Split7] {
        let original = painted();
        let lines = export_lines(&original.baseline, &original.track, 12000., mode).unwrap();
        let mut s = restored(original.clone(), lines.clone());
        assert!(s.draft_conflict());
        let key = s.song.as_ref().unwrap().source.map_key.clone();
        assert_ne!(key, "b".repeat(64));
        s.keep_draft();
        assert!(!s.saving() && s.store.as_ref().unwrap().get(&key).is_none());
        s.use_map();
        let mapped = s.snapshot().unwrap();
        assert!(mapped.track.is_empty() && !s.draft_conflict());
        assert!(s.message.contains("meter") && s.message.contains("Undo"));
        assert_eq!(mapped.sheet.lines, source::to_sound(&lines, original.shift_ms));
        assert_eq!(mapped.sheet.marks, original.sheet.marks);
        assert!(s.song.as_ref().unwrap().count.bars.is_empty());
        s.flush().unwrap();
        s.undo();
        assert_eq!(s.snapshot().unwrap(), original);
        s.flush().unwrap();
        s.redo();
        assert_eq!(s.snapshot().unwrap(), mapped);
        s.flush().unwrap();
        let root = s.root.clone();
        drop(s);
        let mut s = Session::silent(root);
        reopen(&mut s, "Start.osu", original.baseline.clone());
        assert_eq!(s.snapshot().unwrap(), original);
        reopen(&mut s, "Copy.osu", lines);
        assert_eq!(s.song.as_ref().unwrap().source.map_key, key);
        assert_eq!(s.snapshot().unwrap(), mapped);
        assert!(!s.draft_conflict());
    }
}

#[test]
fn sound_only_edits_and_history_leave_the_map_timing_choice_open() {
    let mut s = restored(draft(), copy_lines());
    assert!(s.draft_conflict());
    let setup = ClickSetup::preset(ClickKit::Stick);
    s.set_meter_and_sound(draft().track, setup).unwrap();
    assert!(s.draft_conflict());
    assert_eq!(s.snapshot().unwrap().click_setup, setup);
    s.undo();
    assert!(s.draft_conflict());
    assert_eq!(s.snapshot().unwrap(), draft());
    s.redo();
    assert!(s.draft_conflict());
    assert_eq!(s.snapshot().unwrap().click_setup, setup);
    s.use_map();
    assert!(!s.draft_conflict());
    let mapped = s.snapshot().unwrap();
    assert_eq!(mapped.sheet.lines, source::to_sound(&copy_lines(), draft().shift_ms));
    assert_eq!(mapped.click_setup, setup);
}

#[test]
fn map_adoption_preserves_sound_only_draft_at_a_separate_destination() {
    let mut entry = draft();
    entry.click_setup = ClickSetup::preset(ClickKit::Stick);
    let mut s = restored(entry.clone(), vec![Line::new(480., 250., 7)]);
    assert!(s.draft_conflict());
    assert_ne!(s.song.as_ref().unwrap().source.map_key, "b".repeat(64));
    s.use_map();
    assert!(s.error.is_none());
    assert_eq!(s.snapshot().unwrap().click_setup, entry.click_setup);
    s.undo();
    assert_eq!(s.snapshot().unwrap(), entry);
}
