use super::*;
use crate::tests::open_text as open_map;
use dawsu_hitsounding::reanchor::PlaceKind;
use dawsu_live_sync::{LiveEdgeSound, LiveObjectHitsoundDelta, LiveObjectKind, LiveSelectionSnapshot, SyncDirection, TosuClientKind, TosuSnapshot};
use dawsu_test_support::Scratch;
use std::time::{Duration, Instant};

const LIVE_EDIT_MAP: &str = "\
osu file format v14

[General]
Mode: 0
SampleSet: Normal

[Metadata]
Title: LiveEditTest
Artist: Tester
Creator: Mapper
Version: Hard

[Difficulty]
SliderMultiplier: 1.4
SliderTickRate: 1

[TimingPoints]
0,500,4,2,0,80,1,0

[HitObjects]
256,192,1000,1,2,0:0:0:0:
256,192,2000,2,0,L|356:192,1,100,0|0,0:0|0:0,0:0:0:0:
256,192,4000,12,0,5000,0:0:0:0:
";

const CUSTOM_FILE_CIRCLE_MAP: &str = "\
osu file format v14

[General]
Mode: 0
SampleSet: Normal

[Metadata]
Title: CustomFileTest
Artist: Tester
Creator: Mapper
Version: Hard

[Difficulty]
SliderMultiplier: 1.4
SliderTickRate: 1

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,0:0:5:85:kick-layer.wav
";

/// A circle as osu!'s editor reports it after a change of its sounds.
pub(crate) fn circle_delta(ms: i32, sound_type: i32, sample_set: i32) -> LiveObjectHitsoundDelta {
    LiveObjectHitsoundDelta {
        start_time_ms: ms,
        end_time_ms: ms,
        kind: LiveObjectKind::Circle,
        sound_type,
        sample_set,
        addition_set: 0,
        edge_sounds: Vec::new(),
    }
}

fn hit(set: SampleSet, sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
}

#[test]
fn pending_slider_disk_conflict_requires_choice() {
    let scratch = Scratch::new("disk-slider-conflict");
    let (mut app, map) = open_map(&scratch, "Slider.osu", LIVE_EDIT_MAP);
    app.doc_session
        .document
        .as_mut()
        .unwrap()
        .composer
        .history
        .apply("Set Drum", true, |h| {
            h.set_body_set(0, SampleSet::Drum);
            Ok::<_, std::convert::Infallible>(())
        })
        .unwrap();
    let external = LIVE_EDIT_MAP.replace("0|0,0:0|0:0,0:0:0:0:", "0|0,0:0|0:0,1:0:0:0:");
    std::fs::write(&map, external).unwrap();
    let before = app.document_generation();
    app.spawn_live_sync_disk_parse();
    let deadline = Instant::now() + Duration::from_secs(60);
    while before == app.document_generation() {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(app.live_sync_view().pending_conflict_count, 1);
    assert_eq!(app.document().unwrap().composer.hitsounds().bodies()[0].set(), Some(SampleSet::Drum));
    app.resolve_live_sync_conflicts(true);
    assert_eq!(app.document().unwrap().composer.hitsounds().bodies()[0].set(), Some(SampleSet::Normal));
}

#[test]
fn pending_slider_choice_and_ambiguous_time_are_safe() {
    assert_eq!(super::LiveEditIndex::nearest(&[(1000., 0), (1000., 1)], 1000.), None);
    let scratch = Scratch::new("pending-body");
    let (mut app, _) = open_map(&scratch, "Slider.osu", LIVE_EDIT_MAP);
    app.doc_session
        .document
        .as_mut()
        .unwrap()
        .composer
        .history
        .apply("Set Drum", true, |hits| {
            hits.set_body_set(0, SampleSet::Drum);
            Ok::<_, std::convert::Infallible>(())
        })
        .unwrap();
    let delta = LiveObjectHitsoundDelta {
        start_time_ms: 2000,
        end_time_ms: 2357,
        kind: LiveObjectKind::Slider,
        sound_type: 0,
        sample_set: 1,
        addition_set: 0,
        edge_sounds: vec![],
    };
    app.apply_live_osu_hitsound_deltas(&[delta]);
    assert_eq!(app.document().unwrap().composer.hitsounds().bodies()[0].set(), Some(SampleSet::Drum));
    assert_eq!(app.live_sync_view().pending_conflict_count, 1);
    app.resolve_live_sync_conflicts(true);
    assert_eq!(app.document().unwrap().composer.hitsounds().bodies()[0].set(), Some(SampleSet::Normal));
    app.command("undo");
    assert_eq!(app.document().unwrap().composer.hitsounds().bodies()[0].set(), Some(SampleSet::Drum));
}

/// The slider of [`LIVE_EDIT_MAP`] as osu!'s editor reports it.
fn body_delta(sound_type: i32, sample_set: i32) -> LiveObjectHitsoundDelta {
    LiveObjectHitsoundDelta { end_time_ms: 2357, kind: LiveObjectKind::Slider, ..circle_delta(2000, sound_type, sample_set) }
}

fn set_drum_body(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Set Drum", |hits| hits.set_body_set(0, SampleSet::Drum));
}

/// The map of [`LIVE_EDIT_MAP`] with Live Sync on and its slider saved as Drum.
fn with_a_saved_drum_body(scratch: &Scratch) -> Application {
    let (mut app, map) = open_map(scratch, "Slider.osu", LIVE_EDIT_MAP);
    app.shell.preferences.live_sync_enabled = true;
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.plugins.live_sync.set_test_synced(false);
    set_drum_body(&mut app);
    app.save();
    crate::tests::wait(&mut app);
    assert!(app.document().unwrap().delivery.protected_bodies.contains(&0), "{:?}", app.error());
    // The slide is Drum now, a whistle would still be Soft.
    assert!(std::fs::read_to_string(&map).unwrap().contains(",3:2:0:0:"));
    app
}

/// The saved slider of [`with_a_saved_drum_body`] as osu! reads it from its line.
fn saved_body_delta(sound_type: i32) -> LiveObjectHitsoundDelta {
    LiveObjectHitsoundDelta { addition_set: 2, ..body_delta(sound_type, 3) }
}

#[test]
fn a_saved_slider_body_that_osu_has_can_be_changed_there() {
    let scratch = Scratch::new("confirmed-body");
    let mut app = with_a_saved_drum_body(&scratch);
    app.apply_live_osu_hitsound_deltas(&[saved_body_delta(0)]);
    app.apply_live_osu_hitsound_deltas(&[saved_body_delta(2)]);
    assert_eq!(app.live_sync_view().pending_conflict_count, 0, "osu! had the saved slider before its change");
    assert!(app.document().unwrap().composer.hitsounds().bodies()[0].whistle());
}

#[test]
fn a_slider_conflict_ends_when_osu_has_the_saved_slider() {
    let scratch = Scratch::new("settled-body");
    let mut app = with_a_saved_drum_body(&scratch);
    app.apply_live_osu_hitsound_deltas(&[body_delta(0, 1)]);
    assert_eq!(app.live_sync_view().pending_conflict_count, 1, "osu! still has an older version and changes that");
    app.apply_live_osu_hitsound_deltas(&[saved_body_delta(0)]);
    assert_eq!(app.live_sync_view().pending_conflict_count, 0, "osu! took the saved version: nothing is left to ask");
}

#[test]
fn a_slider_conflict_ends_when_both_agree_before_a_save() {
    let scratch = Scratch::new("agreed-body");
    let (mut app, _) = open_map(&scratch, "Slider.osu", LIVE_EDIT_MAP);
    set_drum_body(&mut app);
    app.apply_live_osu_hitsound_deltas(&[body_delta(0, 1)]);
    assert_eq!(app.live_sync_view().pending_conflict_count, 1, "Drum here, Normal in osu!");
    app.apply_live_osu_hitsound_deltas(&[saved_body_delta(0)]);
    assert_eq!(app.live_sync_view().pending_conflict_count, 0, "osu! has Drum too now");
}

#[test]
fn what_osu_does_not_report_of_a_slider_stays_in_the_question() {
    let scratch = Scratch::new("file-only-volume");
    let mut app = with_a_saved_drum_body(&scratch);
    let ours = app.document().unwrap().composer.hitsounds().bodies()[0].state();
    let SampleIdentity::Standard { set, sound, index } = ours.whistle_lane.clone() else { panic!("{ours:?}") };
    assert!(ours.volume != 35 && index.get() != 3);
    let whistle_lane = SampleIdentity::Standard { set, sound, index: CustomIndex::new(3) };
    // The file of osu! had another volume and another sample number.
    let in_file = dawsu_hitsounding::BodyState { volume: 35, whistle_lane, ..ours.clone() };
    app.doc_session.document.as_mut().unwrap().delivery.body_conflicts.insert(0, in_file.clone());
    let asked = |app: &Application| app.document().unwrap().delivery.body_conflicts.get(&0).cloned();
    app.apply_live_osu_hitsound_deltas(&[body_delta(0, 1)]);
    let theirs = asked(&app).unwrap();
    assert_eq!((theirs.set, theirs.volume), (Some(SampleSet::Normal), 35), "osu! reports the set only");
    app.apply_live_osu_hitsound_deltas(&[saved_body_delta(0)]);
    assert_eq!(asked(&app), Some(in_file), "the set is the same now, the volume and the number are not");
}

#[test]
fn a_report_from_osu_changes_only_the_open_question_about_a_slider() {
    let scratch = Scratch::new("body-question-first");
    let mut app = with_a_saved_drum_body(&scratch);
    let state = |app: &Application| app.document().unwrap().composer.hitsounds().bodies()[0].state();
    let ours = state(&app);
    let in_file = dawsu_hitsounding::BodyState { volume: 35, ..ours.clone() };
    app.doc_session.document.as_mut().unwrap().delivery.body_conflicts.insert(0, in_file);
    // First the slider that dawsu! has, at another volume, then a Normal one.
    for report in [saved_body_delta(0), body_delta(0, 1)] {
        app.apply_live_osu_hitsound_deltas(std::slice::from_ref(&report));
        assert_eq!(state(&app), ours, "{report:?}");
    }
    app.resolve_live_sync_conflicts(true);
    assert_eq!((state(&app).set, state(&app).volume), (Some(SampleSet::Normal), 35));
}

#[test]
fn a_sound_that_osu_adds_gets_the_volume_of_the_hit() {
    let scratch = Scratch::new("added-volume");
    let (mut app, _) = open_map(&scratch, "Volume.osu", LIVE_EDIT_MAP);
    let (normal, whistle) = (hit(SampleSet::Soft, Hitsound::Normal), hit(SampleSet::Soft, Hitsound::Whistle));
    // Each sound of the hit gets 35 % of its own. The 80 % of the hit itself stay, and nothing plays at them.
    app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| {
        hits.set_hit_volume(MomentId(0), &normal, 35);
        hits.set_hit_volume(MomentId(0), &whistle, 35);
    });
    let volume = |app: &Application| app.document().unwrap().composer.hitsounds().moment(MomentId(0)).hit_volume(&whistle);
    // osu! takes the whistle away and puts it back.
    app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 0, 0)]);
    assert_eq!(app.live_sync_view().pending_conflict_count, 1);
    app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 2, 0)]);
    assert_eq!((app.live_sync_view().pending_conflict_count, volume(&app)), (0, 35));
}

#[test]
fn after_take_osu_the_next_change_there_needs_no_answer() {
    let scratch = Scratch::new("after-take");
    let mut app = with_a_saved_drum_body(&scratch);
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, hit(SampleSet::Soft, Hitsound::Clap), 80, 1.0);
    let report = |app: &mut Application, sample_set: i32| {
        app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 2, sample_set), body_delta(0, sample_set)]);
        app.live_sync_view().pending_conflict_count
    };
    assert_eq!(report(&mut app, 1), 2);
    app.resolve_live_sync_conflicts(true);
    assert_eq!(report(&mut app, 2), 0);
    assert_eq!(app.document().unwrap().composer.hitsounds().bodies()[0].set(), Some(SampleSet::Soft));
}

#[test]
fn an_older_report_does_not_let_osu_change_a_newer_edit() {
    let scratch = Scratch::new("stale-report");
    let (mut app, _) = open_map(&scratch, "Stale.osu", LIVE_EDIT_MAP);
    let report = |app: &mut Application, sample_set: i32| {
        app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 2, sample_set), body_delta(0, sample_set)]);
        app.live_sync_view().pending_conflict_count
    };
    // osu! makes a hit and a slider Normal and then Soft again, and dawsu! has both changes.
    assert_eq!(report(&mut app, 1), 0);
    app.command("undo");
    assert_eq!(report(&mut app, 2), 0);
    // Normal again, only in dawsu!.
    app.command("redo");
    assert_eq!(report(&mut app, 3), 2, "Drum in osu! asks, for the hit and the slider");
}

#[test]
fn a_question_about_the_end_of_a_slider_ends_when_both_agree() {
    let scratch = Scratch::new("agreed-tail");
    let (mut app, _) = open_map(&scratch, "Slider.osu", LIVE_EDIT_MAP);
    let clap = hit(SampleSet::Soft, Hitsound::Clap);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let tail = composer.hitsounds().moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).map(MomentId).unwrap();
    composer.apply("Clap", |hits| {
        hits.add_hit_with_volume(tail, clap.clone(), 80);
    });
    // osu! reports the slider with these sounds at its end.
    let report = |app: &mut Application, sound_type: i32| {
        let edge = |sound_type| LiveEdgeSound { sound_type, sample_set: 0, addition_set: 0 };
        app.apply_live_osu_hitsound_deltas(&[LiveObjectHitsoundDelta { edge_sounds: vec![edge(0), edge(sound_type)], ..body_delta(0, 0) }]);
        app.live_sync_view().pending_conflict_count
    };
    assert_eq!(report(&mut app, 4), 1, "a clap here, a finish in osu!");
    assert_eq!(report(&mut app, 8), 0, "osu! has the clap too now");

    // osu! reports neither the volume nor the number of the sample. The question keeps those of the file.
    assert_eq!(report(&mut app, 4), 1);
    let clap_3 = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(3) };
    let asked = &mut app.plugins.live_sync.pending_conflicts[0].incoming_hits;
    asked.hits.retain(|lane, _| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }));
    asked.hits.insert(clap_3.clone(), 35);
    let in_file = asked.clone();
    assert_eq!(report(&mut app, 8), 1, "the sound is the same now, its volume and its number are not");
    assert_eq!(app.plugins.live_sync.pending_conflicts[0].incoming_hits, in_file);
}

#[test]
fn keep_dawsu_adds_no_undo_step_and_leaves_redo() {
    let scratch = Scratch::new("keep-dawsu-redo");
    let (mut app, _) = open_map(&scratch, "Slider.osu", LIVE_EDIT_MAP);
    set_drum_body(&mut app);
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, hit(SampleSet::Soft, Hitsound::Clap), 80, 1.0);
    app.command("undo");
    app.apply_live_osu_hitsound_deltas(&[body_delta(0, 1)]);
    assert_eq!(app.live_sync_view().pending_conflict_count, 1);

    app.resolve_live_sync_conflicts(false);
    let doc = app.document().unwrap();
    assert_eq!(doc.composer.hitsounds().bodies()[0].set(), Some(SampleSet::Drum));
    assert_eq!((doc.composer.history.position(), doc.composer.history.can_redo()), (1, true));
}

#[test]
fn live_unsaved_circle_and_slider_edge_edits_apply_undoably_without_arming_auto_push() {
    let scratch = Scratch::new("live-sync-stage2b-edits");
    let (mut app, _) = open_map(&scratch, "LiveEdit.osu", LIVE_EDIT_MAP);

    app.shell.preferences.live_sync_enabled = true;
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_auto_push_edits = true;
    app.plugins.live_sync.set_test_synced(false);
    app.poll_live_sync_auto_push();

    // 1. Circle at 1000 ms adds Clap (2 -> 10); Slider at 2000 ms sets body Normal+Drum whistle,
    //    head Drum+Whistle, tail Auto (0:0 -> must resolve to timing point Soft, NOT body Normal!) + Clap.
    let deltas = vec![
        circle_delta(1000, 10, 0),
        LiveObjectHitsoundDelta {
            start_time_ms: 2000,
            end_time_ms: 2357,
            kind: LiveObjectKind::Slider,
            sound_type: 2,
            sample_set: 1,
            addition_set: 3,
            edge_sounds: vec![LiveEdgeSound { sound_type: 2, sample_set: 3, addition_set: 0 }, LiveEdgeSound { sound_type: 8, sample_set: 0, addition_set: 0 }],
        },
    ];

    assert!(app.apply_live_osu_hitsound_deltas(&deltas));

    {
        let hits = app.document().unwrap().composer.hitsounds();
        let circle = hits.find_moment_by_time_and_kind(1000.0, PlaceKind::Circle, 1.5).unwrap();
        assert!(hits.moment(circle).has_hit(&hit(SampleSet::Soft, Hitsound::Normal)));
        assert!(hits.moment(circle).has_hit(&hit(SampleSet::Soft, Hitsound::Whistle)));
        assert!(hits.moment(circle).has_hit(&hit(SampleSet::Soft, Hitsound::Clap)));

        let body = &hits.bodies()[0];
        assert_eq!(body.set(), Some(SampleSet::Normal));
        assert!(body.whistle());
        assert_eq!(body.whistle_set(), Some(SampleSet::Drum));

        let head = hits.find_moment_by_time_and_kind(2000.0, PlaceKind::SliderNode(0), 1.5).unwrap();
        assert!(hits.moment(head).has_hit(&hit(SampleSet::Drum, Hitsound::Normal)));
        assert!(hits.moment(head).has_hit(&hit(SampleSet::Drum, Hitsound::Whistle)));

        // Tail edge has 0:0 -> resolves directly from timing point (Soft), matching decompile!
        let tail = hits.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).map(MomentId).unwrap();
        assert!(hits.moment(tail).has_hit(&hit(SampleSet::Soft, Hitsound::Normal)));
        assert!(hits.moment(tail).has_hit(&hit(SampleSet::Soft, Hitsound::Clap)));
    }

    // Auto-push MUST NOT arm for an edit that originated in osu!stable.
    app.poll_live_sync_auto_push();
    assert!(app.plugins.live_sync.auto_push_due.is_none(), "live edit from osu! must never echo back via auto-push");

    // Re-applying identical deltas is a clean no-op.
    assert!(!app.apply_live_osu_hitsound_deltas(&deltas));

    // Body-set-only change with Auto whistle_set (None) must update whistle_lane and keep whistle_set == None.
    let body_auto_whistle = vec![LiveObjectHitsoundDelta {
        start_time_ms: 2000,
        end_time_ms: 2357,
        kind: LiveObjectKind::Slider,
        sound_type: 2,
        sample_set: 3,
        addition_set: 0,
        edge_sounds: Vec::new(),
    }];
    assert!(app.apply_live_osu_hitsound_deltas(&body_auto_whistle));
    {
        let body = &app.document().unwrap().composer.hitsounds().bodies()[0];
        assert_eq!(body.set(), Some(SampleSet::Drum));
        assert_eq!(body.whistle_set(), None);
        assert!(matches!(body.whistle_lane(), SampleIdentity::Standard { set: SampleSet::Drum, .. }));
    }
    assert!(!app.apply_live_osu_hitsound_deltas(&body_auto_whistle), "body auto-whistle must be idempotent");

    // Pressing Undo twice cleanly reverts both edits.
    app.command("undo");
    app.command("undo");
    let hits = app.document().unwrap().composer.hitsounds();
    let circle = hits.find_moment_by_time_and_kind(1000.0, PlaceKind::Circle, 1.5).unwrap();
    assert!(!hits.moment(circle).has_hit(&hit(SampleSet::Soft, Hitsound::Clap)));
    assert!(hits.moment(circle).has_hit(&hit(SampleSet::Soft, Hitsound::Whistle)));
}

#[test]
fn multi_delta_batch_collapse_prevents_toggle_stuck_on_and_dual_hitnormals() {
    let scratch = Scratch::new("live-sync-stage2b-collapse");
    let (mut app, _) = open_map(&scratch, "Collapse.osu", LIVE_EDIT_MAP);

    // Toggle Clap ON then OFF in one queued batch -> must be a clean no-op, NOT stuck ON!
    let toggle_on_off = vec![circle_delta(1000, 10, 0), circle_delta(1000, 2, 0)];
    assert!(!app.apply_live_osu_hitsound_deltas(&toggle_on_off));

    // Bank cycle Normal(1) -> Soft(2) -> Drum(3) in one batch -> must land ONLY on Drum, never dual hitnormals!
    let bank_cycle = vec![circle_delta(1000, 2, 1), circle_delta(1000, 2, 3)];
    assert!(app.apply_live_osu_hitsound_deltas(&bank_cycle));
    let hits = app.document().unwrap().composer.hitsounds();
    let circle = hits.find_moment_by_time_and_kind(1000.0, PlaceKind::Circle, 1.5).unwrap();
    let normals: Vec<_> = hits.moment(circle).hits().filter(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).collect();
    assert_eq!(normals, vec![&hit(SampleSet::Drum, Hitsound::Normal)]);
}

#[test]
fn custom_file_backed_circle_toggle_preserves_file_without_synthesizing_hitnormal() {
    let scratch = Scratch::new("live-sync-stage2b-custom-file");
    let (mut app, _) = open_map(&scratch, "CustomFile.osu", CUSTOM_FILE_CIRCLE_MAP);

    let delta = vec![circle_delta(1000, 8, 0)];
    assert!(app.apply_live_osu_hitsound_deltas(&delta));

    let hits = app.document().unwrap().composer.hitsounds();
    let circle = hits.find_moment_by_time_and_kind(1000.0, PlaceKind::Circle, 1.5).unwrap();
    assert!(hits.moment(circle).has_hit(&SampleIdentity::File("kick-layer.wav".into())));
    assert!(
        !hits.moment(circle).hits().any(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })),
        "must never synthesize Standard Hit(Normal) on a File-backed circle"
    );
    // Clap inherits the object's explicit custom index `5`!
    let clap_5 = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(5) };
    assert!(hits.moment(circle).has_hit(&clap_5));
}

#[test]
fn requesting_reload_does_not_discard_real_incoming_edits() {
    for success in [false, true] {
        let scratch = Scratch::new("live-sync-reload-result");
        let (mut app, _) = open_map(&scratch, "Reload.osu", LIVE_EDIT_MAP);
        app.shell.preferences.live_sync_enabled = true;
        app.plugins.live_sync.set_test_synced(false);
        let (tx, rx) = std::sync::mpsc::channel();
        app.plugins.live_sync.outbound_job = Some(rx);
        app.plugins.live_sync.outbound_job_is_reload = true;
        app.plugins.live_sync.pending_live_hitsound_deltas.push(circle_delta(1000, 10, 0));
        app.flush_live_sync_editor_diffs(0);
        assert_eq!(app.plugins.live_sync.pending_live_hitsound_deltas.len(), 1);
        assert!(!app.is_dirty());
        tx.send(if success { Ok(()) } else { Err("focus blocked".into()) }).unwrap();
        app.poll_live_sync_outbound();
        app.flush_live_sync_editor_diffs(dawsu_audio::monotonic_now_ns());
        assert_eq!(app.plugins.live_sync.reload_suppress_until_ns.is_some(), success);
        assert!(app.plugins.live_sync.pending_live_hitsound_deltas.is_empty());
        assert!(app.is_dirty(), "sending Ctrl+L is not proof of reload");
        assert!(app.plugins.live_sync.auto_push_due.is_none());
    }
}

#[test]
fn live_selection_respects_edits_only_reload_suppress_and_status_transitions() {
    let scratch = Scratch::new("live-sync-stage2b-guards");
    let (mut app, _) = open_map(&scratch, "Guards.osu", LIVE_EDIT_MAP);

    let rev_before = app.playback.playhead_seek_revision;
    let sel = LiveSelectionSnapshot { selected: vec![(1000, LiveObjectKind::Circle), (2000, LiveObjectKind::Slider)] };
    assert!(app.apply_live_osu_selection(&sel));
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([0, 1]));
    assert_eq!(app.playback.playhead_seek_revision, rev_before);
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());

    // EditsOnly must ignore inbound osu! selection changes.
    app.shell.preferences.live_sync_enabled = true;
    app.shell.preferences.live_sync_direction = SyncDirection::EditsOnly;
    app.plugins.live_sync.set_test_synced(false);
    app.plugins.live_sync.pending_live_selection = Some(LiveSelectionSnapshot::default());
    app.flush_live_sync_editor_diffs(1_000_000);
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([0, 1]), "EditsOnly must not clobber local selection");

    // A request cannot erase an independent edit during transport settling.
    app.plugins.live_sync.reload_suppress_until_ns = Some(5_000_000);
    app.plugins.live_sync.pending_live_hitsound_deltas.push(circle_delta(1000, 10, 0));
    app.flush_live_sync_editor_diffs(2_000_000);
    assert!(app.plugins.live_sync.pending_live_hitsound_deltas.is_empty());
    let circle = app.document().unwrap().composer.hitsounds().find_moment_by_time_and_kind(1000.0, PlaceKind::Circle, 1.5).unwrap();
    assert!(app.document().unwrap().composer.hitsounds().moment(circle).has_hit(&hit(SampleSet::Soft, Hitsound::Clap)));
}

#[test]
fn bidirectional_editor_switching_workflow_stays_consistent_end_to_end() {
    use dawsu_editor::tempo::SnapMode;

    let scratch = Scratch::new("live-sync-switching-e2e");
    let (mut app, map) = open_map(&scratch, "SwitchE2E.osu", LIVE_EDIT_MAP);
    let original_song_gain = app.preferences().song_gain;
    app.set_locators(1_000.0, 3_000.0, true);
    app.set_snap_options(true, 1, 4, SnapMode::Objects);

    // Engage Bidirectional Sync with auto-push ON.
    app.shell.preferences.live_sync_enabled = true;
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_auto_push_edits = true;
    app.plugins.live_sync.set_test_synced(false);
    app.sync_live_sync_audio_cycle();
    app.poll_live_sync_auto_push();
    assert_eq!(app.effective_audio_cycle(), None, "dawsu-audio cycle must defer to lockstep cycle while synced");
    assert!(app.live_sync_osu_scroll_active());

    // 1. In osu!stable: select circle 0 and press R (Clap=8 -> 10) without saving.
    app.plugins.live_sync.pending_live_selection = Some(LiveSelectionSnapshot { selected: vec![(1000, LiveObjectKind::Circle)] });
    app.plugins.live_sync.pending_live_hitsound_deltas.push(circle_delta(1000, 10, 0));
    app.flush_live_sync_editor_diffs(10_000_000);
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([0]));
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
    app.poll_live_sync_auto_push();
    assert!(app.plugins.live_sync.auto_push_due.is_none(), "osu!-originated edit must not echo back to osu!");

    // 2. Switch to dawsu!: select slider (index 1) and add Finish on its head (2000 ms).
    app.select_song_object(1, false);
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([1]));
    let finish = hit(SampleSet::Soft, Hitsound::Finish);
    app.doc_session.document.as_mut().unwrap().composer.add(2000.0, finish.clone(), 80, 1.0);
    app.poll_live_sync_auto_push();
    assert!(app.plugins.live_sync.auto_push_due.is_some(), "dawsu!-originated edit must arm auto-push");

    // 3. A stale delta must not strip the pending local Finish during a reload.
    app.plugins.live_sync.reload_suppress_until_ns = Some(200_000_000);
    app.plugins.live_sync.pending_live_hitsound_deltas.push(LiveObjectHitsoundDelta {
        start_time_ms: 2000,
        end_time_ms: 2357,
        kind: LiveObjectKind::Slider,
        sound_type: 0,
        sample_set: 0,
        addition_set: 0,
        edge_sounds: vec![LiveEdgeSound { sound_type: 0, sample_set: 0, addition_set: 0 }, LiveEdgeSound { sound_type: 0, sample_set: 0, addition_set: 0 }],
    });
    app.flush_live_sync_editor_diffs(50_000_000);
    let head = app.document().unwrap().composer.hitsounds().find_moment_by_time_and_kind(2000.0, PlaceKind::SliderNode(0), 1.5).unwrap();
    assert!(app.document().unwrap().composer.hitsounds().moment(head).has_hit(&finish), "pending edit tracking must protect dawsu!'s Finish");

    assert!(app.edit_disputed(), "the incoming removal must be surfaced, not silently discarded");
    app.resolve_live_sync_conflicts(false);
    assert!(app.document().unwrap().composer.hitsounds().moment(head).has_hit(&finish));
    // 4. Switch to osu!: change Beat Snap Divisor live 1/4 -> 1/6 -> 1/8 (SnapMode::Objects preserved!).
    for div in [6, 8, 12] {
        app.apply_live_beat_divisor(div);
        assert_eq!(app.document().unwrap().composer.spacing.divisions(), div);
        assert_eq!(app.document().unwrap().composer.snap_mode, SnapMode::Objects);
    }

    // 5. Switch to Song Select -> MapMismatch (with stale diff queued) -> back to Synced; stale diffs never leak.
    app.plugins.live_sync.latest_snapshot = Some(TosuSnapshot { client: TosuClientKind::Stable, in_editor: false, ..TosuSnapshot::default() });
    assert!(app.plugins.live_sync.recompute_status(&app.shell.preferences, app.doc_session.document.as_ref()));
    assert_eq!(app.plugins.live_sync.status, LiveSyncStatus::NotInEditor);

    app.plugins.live_sync.latest_snapshot =
        Some(TosuSnapshot { client: TosuClientKind::Stable, in_editor: true, resolved_path: Some(scratch.path("OtherDiff.osu")), ..TosuSnapshot::default() });
    assert!(app.plugins.live_sync.recompute_status(&app.shell.preferences, app.doc_session.document.as_ref()));
    assert!(matches!(app.plugins.live_sync.status, LiveSyncStatus::MapMismatch { .. }));
    app.plugins.live_sync.pending_live_hitsound_deltas.push(circle_delta(1000, 0, 0));

    app.plugins.live_sync.latest_snapshot =
        Some(TosuSnapshot { client: TosuClientKind::Stable, in_editor: true, resolved_path: Some(map.clone()), ..TosuSnapshot::default() });
    assert!(app.plugins.live_sync.recompute_status(&app.shell.preferences, app.doc_session.document.as_ref()));
    assert_eq!(app.plugins.live_sync.status, LiveSyncStatus::Synced);
    assert!(app.plugins.live_sync.pending_live_hitsound_deltas.is_empty(), "MapMismatch -> Synced must purge stale diffs");

    // 6. Save on disk matching both edits (circle Clap + slider head Finish) -> 3-way merge converges clean!
    std::thread::sleep(Duration::from_millis(35));
    let converged = LIVE_EDIT_MAP
        .replace("256,192,1000,1,2,0:0:0:0:", "256,192,1000,1,10,0:0:0:0:")
        .replace("256,192,2000,2,0,L|356:192,1,100,0|0,0:0|0:0,0:0:0:0:", "256,192,2000,2,0,L|356:192,1,100,4|0,0:0|0:0,0:0:0:0:");
    std::fs::write(&map, converged).unwrap();
    let gen_before = app.document_generation();
    app.spawn_live_sync_disk_parse();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.document_generation() == gen_before {
        app.poll();
        assert!(Instant::now() < deadline, "timed out waiting for converged merge");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(app.live_sync_view().pending_conflict_count, 0);
    assert!(!app.is_dirty(), "converged bidirectional edits must leave dawsu! clean");

    // 7. Turn Sync OFF -> offline editor state (cycle, song gain, scroll mode) restores 100%.
    app.set_live_sync_synced_for_tests(false, false);
    assert!(!app.live_sync_osu_scroll_active());
    assert_eq!(app.effective_audio_cycle(), Some((1_000.0, 3_000.0)));
    assert!((app.playback_song_gain() - original_song_gain).abs() < 1e-6);
}
