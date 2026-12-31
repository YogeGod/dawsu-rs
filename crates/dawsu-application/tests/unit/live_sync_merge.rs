use crate::live_sync_live_edits::tests::circle_delta;
use crate::tests::wait;
use crate::{Application, save_document};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::{Decompiled, MomentId, decompile};
use dawsu_live_sync::{MomentHitsSnapshot, SyncAudioRouting};
use dawsu_osu_format::OsuFile;
use dawsu_test_support::Scratch;
use std::time::{Duration, Instant};

const BASE_MAP: &str = "\
osu file format v14

[General]
Mode: 0
SampleSet: Normal

[Metadata]
Title: LiveSyncTest
Artist: Tester
Creator: Mapper
Version: Hard

[Difficulty]
SliderMultiplier: 1.4
SliderTickRate: 1

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,0:0:0:0:
256,192,2000,1,0,0:0:0:0:
";

/// [`BASE_MAP`] with one circle more and a whistle on the last one.
fn external_updated_map() -> String {
    let header = BASE_MAP.split_once("256,192,").unwrap().0;
    format!("{header}256,192,500,1,0,0:0:0:0:\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,2,0:0:0:0:\n")
}

/// Reads the map from the disk and takes over what changed there.
#[track_caller]
fn merge_from_disk(app: &mut Application) {
    let doc = app.document().unwrap();
    let super::DiskParseOutcome::Parsed(parsed) =
        super::parse_disk_osu_worker(app.document_generation(), doc.path.clone(), &doc.last_synced_sha256, &doc.pending)
    else {
        panic!("expected the new disk map");
    };
    app.apply_live_sync_disk_merge(*parsed);
}

#[test]
fn review406_r4_external_speed_change_cannot_mark_local_cutoffs_saved() {
    external_change_with_local_cutoff(false);
}

#[test]
fn review406_r4_keep_my_edits_keeps_the_local_cutoff_dirty() {
    external_change_with_local_cutoff(true);
}

fn external_change_with_local_cutoff(keep: bool) {
    use dawsu_foundation::digest::sha256_hex;
    use dawsu_hitsounding::choke::{Rule, Rules};
    let scratch = Scratch::new("sync-retain-rule");
    let bytes = dawsu_test_support::wav16(48_000, 1, &[8192; 24_000]);
    std::fs::write(scratch.path("open.wav"), &bytes).unwrap();
    std::fs::write(scratch.path("pedal.wav"), &bytes).unwrap();
    let map = crate::tests::sample_osu("Hats", &["256,192,1000,1,0,0:0:0:65:open.wav", "256,192,1100,1,0,0:0:0:85:pedal.wav"]);
    let (mut app, path) = crate::tests::open_text(&scratch, "hat.osu", &map);
    let triggers = [SampleIdentity::File("pedal.wav".into())].into();
    let rules = Rules::from([("open.wav".into(), Rule { digest: sha256_hex(&bytes), triggers })]);
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules.clone()));
    app.refresh_recovery_edit();
    std::fs::write(&path, map.replace("Mode: 0", "Mode: 0\nSamplesMatchPlaybackRate: 1")).unwrap();
    if keep {
        app.doc_session.external_osu_changed = true;
        let generation = app.document_generation();
        app.keep_my_edits();
        crate::tests::until(&mut app, "keep my edits", |a| a.document_generation() != generation);
    } else {
        merge_from_disk(&mut app);
    }
    assert!(app.samples_match_playback_rate());
    assert!(app.has_dirty_beatmap(), "local rule marked clean");
    if !keep {
        app.command("undo");
        assert!(app.samples_match_playback_rate() && !app.is_dirty());
        app.command("redo");
        assert!(app.has_dirty_beatmap());
    }
    let offer = app.write_recovery_copy().unwrap().unwrap();
    drop(app);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.restore_recovery(&offer.id).unwrap();
    wait(&mut app);
    assert_eq!(app.document().unwrap().composer.hitsounds().choke_rules(), &rules);
    assert!(app.samples_match_playback_rate() && app.has_dirty_beatmap());
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        wait(&mut app);
    }
    assert!(!app.is_dirty(), "{:?}", app.error());
    drop(app);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    crate::tests::open(&mut app, path);
    assert_eq!(app.document().unwrap().composer.hitsounds().choke_rules(), &rules);
    assert!(app.samples_match_playback_rate() && !app.is_dirty());
}

#[test]
fn sample_rate_matching_sync_adopts_disk_and_keeps_a_local_edit() {
    let scratch = Scratch::new("match-samples-live");
    let map = scratch.path("Hard.osu");
    std::fs::write(&map, BASE_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    crate::tests::open(&mut app, &map);
    let incoming = BASE_MAP.replace("Mode: 0", "Mode: 0\nSamplesMatchPlaybackRate: 1");
    std::fs::write(&map, &incoming).unwrap();
    merge_from_disk(&mut app);
    assert!(app.samples_match_playback_rate() && !app.is_dirty());
    app.set_samples_match_playback_rate(false);
    std::fs::write(&map, incoming.replace("Title: LiveSyncTest", "Title: External")).unwrap();
    merge_from_disk(&mut app);
    assert!(!app.samples_match_playback_rate() && app.is_dirty());
    app.command("undo");
    assert!(app.samples_match_playback_rate() && !app.is_dirty());
    app.command("redo");
    assert!(!app.samples_match_playback_rate() && app.is_dirty());
}

fn hit(sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
}

fn review_conflict(during_review: bool) {
    let scratch = Scratch::new("review-conflict");
    let mut app = pending_fixture(&scratch);
    app.shell.preferences.live_sync_auto_push_edits = false;
    let target = scratch.path("song.dawsuks");
    app.keysound.keysound_history.project_path = Some(target.clone());
    crate::keysound_session::handle(&mut app, &serde_json::json!({"kind":"add_track","name":"Piano"})).unwrap();
    if during_review {
        app.review_save();
        wait(&mut app);
        assert!(app.save_review_pending(), "{:?}", app.shell.error);
    }
    app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 2, 0)]);
    assert!(app.edit_disputed());
    if during_review {
        app.answer_save_review(true);
    } else {
        app.review_save();
    }
    wait(&mut app);
    assert_eq!(std::fs::read_to_string(&app.document().unwrap().path).unwrap(), BASE_MAP);
    assert!(!target.exists() && app.has_dirty_keysounds());
    assert!(!app.save_review_pending() && app.error().is_some_and(|e| e.contains("Pick Take osu! or Keep dawsu!")));
}

#[test]
fn beta21_conflict_before_review() {
    review_conflict(false);
}

#[test]
fn beta21_conflict_during_review() {
    review_conflict(true);
}

#[test]
fn t12_sync_bounds_editor_tempo_without_retiming_playback() {
    let scratch = Scratch::new("sync-extreme-tempo");
    let map = scratch.path("tempo.osu");
    std::fs::write(&map, BASE_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map.clone());
    wait(&mut app);
    let schedule = |app: &Application| {
        let hits = app.document().unwrap().composer.hitsounds();
        let clip = std::sync::Arc::new(dawsu_audio::AudioClip { samples: vec![0.5], channels: 1, sample_rate: 44100 });
        let (sounds, _) = crate::app_playback::cue_schedule::build_cues(app, hits, &[], |_| Some(clip.clone()));
        sounds.into_iter().map(|cue| (cue.at_ms, cue.end_ms, cue.gain)).collect::<Vec<_>>()
    };
    let before = schedule(&app);
    assert!(!before.is_empty());
    let text = BASE_MAP.replace("0,500,4", "0,1e-13,4");
    std::fs::write(&map, &text).unwrap();
    merge_from_disk(&mut app);
    assert_eq!(schedule(&app), before);
    let doc = app.document().unwrap();
    assert_eq!(doc.file.to_bytes(), text.as_bytes());
    assert!(crate::presentation::musical_position_text(&app, 2_000_000_000.).unwrap().contains("10000.0 BPM"));
    let bpm = 60_000. / doc.composer.tempo.sections()[0].beat_length_ms;
    let bytes = crate::midi_import::export_hitsounds_to_midi_bytes(&doc.composer, bpm, None);
    assert_eq!(bytes, crate::midi_import::export_hitsounds_to_midi_bytes(&doc.composer, 10_000., None));
}

fn merged_slider(scratch: &Scratch) -> Application {
    let map = scratch.path("slider.osu");
    let text = BASE_MAP.replace("256,192,2000,1,0,0:0:0:0:", "100,100,2000,2,0,L|660:100,1,560,0|0,0:0|0:0,0:0:0:0:");
    std::fs::write(&map, &text).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map.clone());
    wait(&mut app);
    app.set_slider_tick_override(0, 2500., Some((SampleSet::Soft, 3))).unwrap();
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.owned_hs_circles.insert(doc.compile_base.hit_objects()[0].line());
    doc.pending.add("pending.wav", b"sample").unwrap();
    std::fs::write(&map, text.replace("[HitObjects]", "\n[HitObjects]")).unwrap();
    merge_from_disk(&mut app);
    app
}

#[test]
fn beta21_merge_keeps_tick_until_undo() {
    let scratch = Scratch::new("merge-tick");
    let mut app = merged_slider(&scratch);
    assert_eq!(app.slider_tick_override_at(2500.), Some((SampleSet::Soft, 3)));
    assert!(app.is_dirty());
    assert_eq!(crate::tick_sounds::tick_changes(app.document().unwrap()).len(), 1);
    app.command("undo");
    assert_eq!(app.slider_tick_override_at(2500.), None);
    assert!(!app.is_dirty());
    app.command("redo");
    assert_eq!(app.slider_tick_override_at(2500.), Some((SampleSet::Soft, 3)));
}

fn saved_slider(scratch: &Scratch) -> (std::path::PathBuf, String, Application) {
    let map = scratch.path("slider.osu");
    let text = BASE_MAP.replace("256,192,2000,1,0,0:0:0:0:", "100,100,2000,2,0,L|660:100,1,560,0|0,0:0|0:0,0:0:0:0:");
    std::fs::write(&map, &text).unwrap();
    std::fs::write(scratch.path("soft-slidertick3.wav"), dawsu_test_support::wav16(48_000, 1, &[0x4000])).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map.clone());
    wait(&mut app);
    app.set_slider_tick_override(0, 2500., Some((SampleSet::Soft, 3))).unwrap();
    app.save();
    wait(&mut app);
    assert!(app.error().is_none() && !app.is_dirty(), "{:?}", app.error());
    (map, text, app)
}

#[test]
fn beta21_merge_does_not_replay_already_saved_tick_or_dirty_clean_session() {
    let scratch = Scratch::new("merge-saved-tick");
    let (map, text, mut app) = saved_slider(&scratch);
    std::fs::write(&map, text.replace("256,192,1000,1,0,0:0:0:0:", "256,192,1000,1,2,0:0:0:0:")).unwrap();
    merge_from_disk(&mut app);
    assert!(!app.is_dirty());
    assert_eq!(app.slider_tick_override_at(2500.), None);
}

#[test]
fn beta21_merge_keeps_unsaved_clear_of_saved_tick_across_as_written() {
    let scratch = Scratch::new("merge-clear-tick");
    let (map, _, mut app) = saved_slider(&scratch);
    app.set_slider_tick_override(0, 2500., None).unwrap();
    assert!(app.is_dirty());
    let saved = std::fs::read_to_string(&map).unwrap();
    std::fs::write(&map, saved.replace("256,192,1000,1,0,0:0:0:0:", "256,192,1000,1,2,0:0:0:0:")).unwrap();
    merge_from_disk(&mut app);
    assert!(app.is_dirty());
    assert_eq!(app.slider_tick_override_at(2500.), None);
}

#[test]
fn beta21_merge_reanchors_owned_circle() {
    let scratch = Scratch::new("merge-circle");
    let app = merged_slider(&scratch);
    let doc = app.document().unwrap();
    assert_eq!(doc.owned_hs_circles, [doc.compile_base.hit_objects()[0].line()].into_iter().collect());
}

#[test]
fn beta21_merge_keeps_pending_out_of_disk_files() {
    let scratch = Scratch::new("merge-files");
    let app = merged_slider(&scratch);
    let doc = app.document().unwrap();
    assert!(doc.pending.get("pending.wav").is_some());
    assert!(!doc.files.iter().any(|name| name == "pending.wav"));
}

#[test]
fn disk_merge_refreshes_object_snaps_after_insert_move_and_delete() {
    let scratch = Scratch::new("live-sync-snap-refresh");
    let mut app = merge_fixture(&scratch, &external_updated_map().replace("2000,1,2", "2300,1,2").replace("256,192,1000,1,0,0:0:0:0:\n", ""));
    let times = |c: &dawsu_editor_composer::Composer| c.object_times().iter().map(|t| t.ms()).collect::<Vec<_>>();
    assert_eq!(times(&app.document().unwrap().composer), [500.0, 2300.0]);
    app.command("undo");
    assert_eq!(times(&app.document().unwrap().composer), [500.0, 2300.0]);
}

fn merge_fixture(scratch: &Scratch, external: &str) -> Application {
    let map = scratch.path("Sync.osu");
    std::fs::write(&map, BASE_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map.clone());
    wait(&mut app);
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, hit(Hitsound::Clap), 100, 1.0);
    app.autosave_recovery_now();
    assert!(app.recovery.autosave_id.is_some());
    std::fs::write(&map, external).unwrap();
    merge_from_disk(&mut app);
    assert!(app.recovery.autosave_id.is_none(), "the old disk revision must not be offered for recovery");
    app
}

fn assert_merge_recovers(app: &mut Application, scratch: &Scratch) -> Application {
    app.autosave_recovery_now();
    let id = app.recovery.autosave_id.clone().expect("merged edits must be autosaved");
    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    reopened.restore_recovery(&id).unwrap();
    wait(&mut reopened);
    assert!(reopened.error().is_none(), "{:?}", reopened.error());
    let moments = reopened.document().unwrap().composer.hitsounds().moments();
    assert!(moments.iter().any(|m| m.time().ms() == 1000.0 && m.has_hit(&hit(Hitsound::Clap))));
    assert!(moments.iter().any(|m| m.time().ms() == 500.0 && m.place() != dawsu_hitsounding::Place::NoObject));
    reopened
}

#[test]
fn disk_merge_recovers_orphan_and_sound_set_placement_after_deletion() {
    let scratch = Scratch::new("live-sync-restore-orphan");
    let mut app = merge_fixture(&scratch, &external_updated_map().replace("256,192,1000,1,0,0:0:0:0:\n", ""));
    app.doc_session.document.as_mut().unwrap().composer.apply("Place set", |hits| {
        assert_eq!(hits.moment(MomentId(0)).place(), dawsu_hitsounding::Place::NoObject);
        hits.place_sound_set(MomentId(0), "set", "digest", 100, &[("member".into(), hit(Hitsound::Clap), 100)]).unwrap();
    });
    let reopened = assert_merge_recovers(&mut app, &scratch);
    let hits = reopened.document().unwrap().composer.hitsounds();
    let placed = hits.moment(hits.placements()[0].moment);
    assert_eq!(placed.time().ms(), 1000.0);
    assert_eq!(placed.place(), dawsu_hitsounding::Place::NoObject);
}

#[test]
fn disk_merge_recovers_unsaved_edits_against_new_disk_bytes() {
    let scratch = Scratch::new("live-sync-restore-before-save");
    let mut app = merge_fixture(&scratch, &external_updated_map());
    assert_merge_recovers(&mut app, &scratch);
}

#[test]
fn disk_merge_recovers_after_save_and_another_edit() {
    let scratch = Scratch::new("live-sync-restore-after-save");
    let mut app = merge_fixture(&scratch, &external_updated_map());
    app.save();
    wait(&mut app);
    assert!(app.error().is_none() && !app.has_dirty_beatmap(), "{:?}", app.error());
    app.doc_session.document.as_mut().unwrap().composer.add(500.0, hit(Hitsound::Finish), 100, 1.0);
    let reopened = assert_merge_recovers(&mut app, &scratch);
    assert!(reopened.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit(&hit(Hitsound::Finish)));
}

#[test]
fn live_sync_three_way_merge_preserves_local_adopts_external_undoes_and_saves_cleanly() {
    let scratch = Scratch::new("live-sync-merge-undo-save");
    let map = scratch.path("Tester - LiveSyncTest (Mapper) [Hard].osu");
    std::fs::write(&map, BASE_MAP).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map.clone());
    wait(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());

    // Make a local unsaved hitsound edit at moment A (1000 ms -> Clap).
    let clap = hit(Hitsound::Clap);
    let whistle = hit(Hitsound::Whistle);
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, clap.clone(), 100, 1.0);
    assert!(app.has_dirty_beatmap());

    // Externally write a new circle at 500 ms (shifting LineIds!) + add Whistle at moment B (2000 ms).
    std::thread::sleep(Duration::from_millis(35));
    std::fs::write(&map, external_updated_map()).unwrap();
    let gen_before = app.document_generation();

    // Trigger off-thread Live Sync disk parse and poll until the 3-way merge commits.
    app.spawn_live_sync_disk_parse();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.document_generation() == gen_before {
        app.poll();
        assert!(Instant::now() < deadline, "timed out waiting for live sync merge");
        std::thread::sleep(Duration::from_millis(2));
    }

    // Verify BOTH moment A (local Clap at 1000 ms) and moment B (external Whistle at 2000 ms)
    // plus the newly inserted 500 ms circle are present with zero conflicts.
    assert_eq!(app.live_sync_view().pending_conflict_count, 0);
    {
        let hits = app.document().unwrap().composer.hitsounds();
        assert_eq!(hits.moments().len(), 3);
        let m_a = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
        let m_b = hits.moments().iter().find(|m| (m.time().ms() - 2000.0).abs() < 1.0).unwrap();
        assert!(m_a.has_hit(&clap), "local unsaved Clap at 1000 ms must survive merge");
        assert!(m_b.has_hit(&whistle), "external Whistle at 2000 ms must be adopted");
    }

    // Press Undo ("Sync from osu!"): reverts external Whistle at 2000 ms while keeping local Clap at 1000 ms.
    app.command("undo");
    {
        let hits = app.document().unwrap().composer.hitsounds();
        let m_a = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
        let m_b = hits.moments().iter().find(|m| (m.time().ms() - 2000.0).abs() < 1.0).unwrap();
        assert!(m_a.has_hit(&clap), "local Clap at 1000 ms must remain after undoing Sync from osu!");
        assert!(!m_b.has_hit(&whistle), "external Whistle at 2000 ms should undo cleanly");
        assert_eq!(hits.moment(MomentId(0)).time().ms(), 1000.0);
    }

    // Save (`compile`) onto disk: must succeed with ZERO LineRefused / SaveProblem errors and Clap intact!
    let report = save_document(app.document().unwrap(), scratch.path("backups")).expect("save after undo must compile cleanly");
    assert!(report.problems.is_empty(), "expected zero save problems after reanchored undo, got {:?}", report.problems);
    let saved_file = OsuFile::read(std::fs::read(&map).unwrap()).file;
    let Decompiled::Done(saved_hits) = decompile(&saved_file, &[], &|| false, &mut |_, _| {}) else {
        panic!("saved file failed to decompile");
    };
    assert_eq!(saved_hits.moments().len(), 3, "new 500 ms circle remains in saved file");
    let saved_a = saved_hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
    assert!(saved_a.has_hit(&clap), "saved .osu must retain local Clap at 1000 ms");
}

#[test]
fn live_sync_audio_routing_auto_mute_and_pause_bypasses_return_on_stop() {
    let scratch = Scratch::new("live-sync-routing-pause");
    let map = scratch.path("Tester - LiveSyncTest (Mapper) [Hard].osu");
    std::fs::write(&map, BASE_MAP).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    wait(&mut app);

    let user_song_gain = app.preferences().song_gain;
    assert!(user_song_gain > 0.0);

    // Engage Live Sync state (without spawning background sockets) and mark synced + playing.
    app.shell.preferences.live_sync_enabled = true;
    app.plugins.live_sync.set_test_synced(true);
    app.set_simulated_playing_for_tests(Some(true));

    // 1. SongInOsu (default): song bus muted non-destructively, hitsounds full, user pref untouched.
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::SongInOsu;
    assert_eq!(app.playback_song_gain(), 0.0);
    assert!((app.playback_hitsound_gain() - app.preferences().hitsound_gain).abs() < 1e-6);
    assert_eq!(app.preferences().song_gain, user_song_gain);

    // 2. AllInDawsu: song bus plays at full user gain.
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::AllInDawsu;
    assert!((app.playback_song_gain() - user_song_gain).abs() < 1e-6);
    assert!((app.playback_hitsound_gain() - app.preferences().hitsound_gain).abs() < 1e-6);

    // 3. VisualOnly: both buses muted and start_for_live_sync stays silent while moving playhead.
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::VisualOnly;
    assert_eq!(app.playback_song_gain(), 0.0);
    assert_eq!(app.playback_hitsound_gain(), 0.0);
    app.start_for_live_sync(1500.0, 1.0);
    assert!(!app.is_playing(), "VisualOnly must not keep dawsu! audio playing");
    assert!((app.position_ms() - 1500.0).abs() < 1e-3);

    // 4. pause_for_live_sync bypasses preferences.return_on_stop = true.
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::SongInOsu;
    app.shell.preferences.return_on_stop = true;
    app.start_for_live_sync(1000.0, 1.0);
    assert!(app.is_playing());
    app.pause_for_live_sync(1750.0);
    assert!(!app.is_playing());
    assert!((app.position_ms() - 1750.0).abs() < 1e-3, "pause_for_live_sync must land at exact 1750 ms, not return_position 1000 ms");

    // 5. Large positive offset (> HARD_SEEK_MS = 40 ms) applied once, never doubled into a HardSeek thrash loop.
    app.set_live_sync_offset_ms(60.0);
    let offset_ms = f64::from(app.shell.preferences.live_sync_offset_ms);
    app.plugins.live_sync.clock_lock.reset();
    for k in 0..4i64 {
        let step = app.plugins.live_sync.clock_lock.ingest_sample(k * 20_000_000, 3_000.0 + (k as f64) * 20.0);
        for action in step.actions {
            app.apply_live_sync_action(action, offset_ms);
        }
    }
    // StartPlayback landed at 3040 + 60 = 3100 ms; after the 80 ms seek cooldown (t = 140 ms,
    // leader = 3140, target = 3200), evaluating drift against audible = 3000 ms triggers ONE HardSeek
    // to 3200 ms (NOT 3260 ms!).
    let action = app.plugins.live_sync.clock_lock.evaluate_drift(140_000_000, 3_000.0, offset_ms, true);
    app.apply_live_sync_action(action, 0.0);
    assert!((app.position_ms() - 3_200.0).abs() < 1.0, "offset must be applied once (expected ~3200 ms, got {})", app.position_ms());
    let follow = app.plugins.live_sync.clock_lock.evaluate_drift(140_000_000, app.position_ms(), offset_ms, true);
    assert_eq!(follow, dawsu_live_sync::SyncAction::SetRateRatio(1.0), "next frame at settled position must sit in deadband, never re-seek");
}

fn pending_fixture(scratch: &Scratch) -> Application {
    let map = scratch.path("Pending.osu");
    std::fs::write(&map, BASE_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    wait(&mut app);
    app.shell.preferences.live_sync_enabled = true;
    app.shell.preferences.live_sync_direction = dawsu_live_sync::SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_auto_push_edits = true;
    app.plugins.live_sync.set_test_synced(false);
    app.doc_session.document.as_mut().unwrap().composer.add(1000., hit(Hitsound::Clap), 100, 1.);
    app.poll_live_sync_auto_push();
    app
}

#[test]
fn pending_confirmed_clap_can_be_removed_in_stable() {
    let scratch = Scratch::new("pending-ack");
    let mut app = pending_fixture(&scratch);
    app.save();
    wait(&mut app);
    app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 8, 0)]);
    assert!(app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 0, 0)]));
    assert!(app.plugins.live_sync.pending_conflicts.is_empty());
}

#[test]
fn pending_clap_survives_stale_disk_save() {
    let scratch = Scratch::new("pending-clap");
    let mut app = pending_fixture(&scratch);
    app.save();
    wait(&mut app);
    assert!(!app.is_dirty(), "{:?}", app.error());
    std::fs::write(&app.document().unwrap().path, external_updated_map()).unwrap();
    merge_from_disk(&mut app);
    let hits = app.document().unwrap().composer.hitsounds();
    assert!(hits.moments().iter().any(|m| m.time().ms() == 1000. && m.has_hit(&hit(Hitsound::Clap))));
    assert!(hits.moments().iter().any(|m| m.time().ms() == 2000. && m.has_hit(&hit(Hitsound::Whistle))));
    assert!(app.is_dirty());
}

#[test]
fn pending_clap_survives_live_changes_and_conflicts_block_save() {
    let scratch = Scratch::new("pending-live");
    let mut app = pending_fixture(&scratch);
    assert!(app.apply_live_osu_hitsound_deltas(&[circle_delta(2000, 2, 0)]));
    assert!(app.plugins.live_sync.auto_push_due.is_some());
    app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 2, 0)]);
    assert!(app.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit(&hit(Hitsound::Clap)));
    assert_eq!(app.plugins.live_sync.pending_conflicts.len(), 1);
    app.save();
    assert!(!app.is_busy());
}

/// [`pending_fixture`] after a Save, and the question about its first circle: osu! saved `circle` there.
fn question_from_disk(scratch: &Scratch, circle: &str) -> Application {
    let mut app = pending_fixture(scratch);
    app.save();
    wait(&mut app);
    std::fs::write(&app.document().unwrap().path, BASE_MAP.replace("256,192,1000,1,0,0:0:0:0:", circle)).unwrap();
    merge_from_disk(&mut app);
    assert_eq!(app.plugins.live_sync.pending_conflicts.len(), 1);
    app
}

fn first_hit(app: &Application) -> MomentHitsSnapshot {
    MomentHitsSnapshot::from_moment(app.document().unwrap().composer.hitsounds().moment(MomentId(0)))
}

/// Takes osu!'s version, saves, and gives the first hit of the file.
fn first_hit_saved_after_take_osu(app: &mut Application) -> MomentHitsSnapshot {
    app.resolve_live_sync_conflicts(true);
    app.save();
    wait(app);
    assert!(!app.is_dirty(), "{:?}", app.error());
    let file = OsuFile::read(std::fs::read(&app.document().unwrap().path).unwrap()).file;
    let Decompiled::Done(hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!("decompile") };
    MomentHitsSnapshot::from_moment(hits.moment(MomentId(0)))
}

#[test]
fn a_report_from_osu_changes_only_the_open_question() {
    let scratch = Scratch::new("question-first");
    let mut app = question_from_disk(&scratch, "256,192,1000,1,8,2:0:0:35:");
    let ours = first_hit(&app);
    // First the sounds that dawsu! has, at 35 % and not at 100 %, then others.
    for sample_set in [1, 3] {
        app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 8, sample_set)]);
        assert_eq!(first_hit(&app), ours, "sample set {sample_set}");
    }
    let saved = first_hit_saved_after_take_osu(&mut app);
    let drum = |sound| SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(sound), index: CustomIndex::new(0) };
    let hits = [(drum(Hitsound::Normal), 35), (drum(Hitsound::Clap), 35)].into();
    assert_eq!(first_hit(&app), MomentHitsSnapshot { default_volume: 35, hits });
    assert_eq!(saved, first_hit(&app));
}

#[test]
fn a_report_from_osu_starts_from_what_osu_saved() {
    let scratch = Scratch::new("question-file");
    let mut app = question_from_disk(&scratch, "256,192,1000,1,0,0:0:5:85:kick-layer.wav");
    // The file plays instead of the hitnormal. The whistle gets the volume and the number of the circle.
    app.apply_live_osu_hitsound_deltas(&[circle_delta(1000, 2, 0)]);
    let saved = first_hit_saved_after_take_osu(&mut app);
    let whistle = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(5) };
    let hits = [(SampleIdentity::File("kick-layer.wav".into()), 85), (whistle, 85)].into();
    assert_eq!(first_hit(&app), MomentHitsSnapshot { default_volume: 85, hits });
    assert_eq!(saved, first_hit(&app));
}

#[test]
fn live_sync_auto_push_saves_debounced_edits_to_disk() {
    let scratch = Scratch::new("live-sync-auto-push");
    let map = scratch.path("Tester - LiveSyncTest (Mapper) [Hard].osu");
    std::fs::write(&map, BASE_MAP).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map.clone());
    wait(&mut app);

    app.shell.preferences.live_sync_enabled = true;
    app.shell.preferences.live_sync_direction = dawsu_live_sync::SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_auto_push_edits = true;
    app.set_live_sync_synced_for_tests(true, false);
    app.poll_live_sync_auto_push();

    let clap = hit(Hitsound::Clap);
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, clap.clone(), 100, 1.0);
    assert!(app.is_dirty());

    // First poll arms debounce timer without saving immediately.
    app.poll_live_sync_auto_push();
    assert!(app.plugins.live_sync.auto_push_due.is_some());
    assert!(!app.is_busy(), "auto-push must wait for the 350 ms debounce");

    // Fast-forward debounce timer and verify save runs and writes Clap onto disk.
    let version = app.document().unwrap().composer.history.version();
    app.plugins.live_sync.auto_push_due = Some((version, Instant::now() - Duration::from_secs(2)));
    app.notify_outbound_seek(1100.);
    app.poll_live_sync_auto_push();
    assert!(!app.is_busy(), "a seek still landing must not race a reload");
    assert!(app.plugins.live_sync.auto_push_due.is_some());
    app.plugins.live_sync.seek_landing = None;
    app.plugins.live_sync.clock_lock.reset();
    app.plugins.live_sync.last_outbound_uri_at = None;
    app.poll_live_sync_auto_push();
    assert!(!app.is_busy(), "silence cannot confirm pause");
    let now = dawsu_audio::monotonic_now_ns();
    app.plugins.live_sync.clock_lock.ingest_sample(now - 200_000_000, 1100.);
    app.plugins.live_sync.clock_lock.ingest_sample(now - 10_000_000, 1100.);
    app.poll_live_sync_auto_push();
    assert!(app.is_busy(), "auto-push should trigger background save once debounce elapses");
    wait(&mut app);
    assert!(!app.is_dirty(), "document should be clean after auto-push save");
    assert!(app.plugins.live_sync.outbound_job.is_none());
    assert!(app.live_sync_view().delivery_status.unwrap().contains("Reload"));
    let saved = app.document().unwrap().path.clone();
    assert!(!app.live_reload_on_return());
    app.set_live_reload_on_return(true);
    assert!(!app.live_confirm_reload());
    app.set_live_confirm_reload(true);
    assert!(app.live_confirm_reload());
    app.set_live_reload_on_return(false);
    assert!(!app.live_confirm_reload());
    app.set_live_reload_on_return(true);
    app.plugins.live_sync.latest_snapshot = Some(super::TosuSnapshot { client: super::TosuClientKind::Stable, in_editor: true, ..Default::default() });
    app.on_live_sync_save_finished(&saved, true, version);
    assert!(!app.delivery_status().unwrap().contains("Switch"), "title alone cannot arm reload");
    app.plugins.live_sync.latest_snapshot.as_mut().unwrap().resolved_path = Some(map.clone());
    app.on_live_sync_save_finished(&saved, true, version);
    assert!(app.delivery_status().unwrap().contains("Switch"));
    app.plugins.live_sync.latest_snapshot.as_mut().unwrap().resolved_path = Some(scratch.path("other.osu"));
    app.poll_live_sync_auto_push();
    assert!(!app.delivery_status().unwrap().contains("Switch"));
    app.plugins.live_sync.latest_snapshot.as_mut().unwrap().resolved_path = Some(map.clone());
    app.on_live_sync_save_finished(&saved, true, version);
    assert!(app.delivery_status().unwrap().contains("Switch"));
    app.set_live_sync_auto_push_edits(false);
    assert!(!app.live_reload_on_return());
    assert!(!app.delivery_status().unwrap().contains("Switch"));

    let saved_file = OsuFile::read(std::fs::read(&map).unwrap()).file;
    let Decompiled::Done(saved_hits) = decompile(&saved_file, &[], &|| false, &mut |_, _| {}) else {
        panic!("saved file failed to decompile");
    };
    let m_a = saved_hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
    assert!(m_a.has_hit(&clap), "auto-push save must persist Clap to .osu on disk");
}
