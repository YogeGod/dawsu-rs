use super::*;
use std::collections::BTreeMap;

pub(super) const KICK: &str = "Standard|drum-hitnormal25.wav";
pub(super) const SNARE: &str = "Standard|soft-hitclap20.wav";
pub(super) const RIDE: &str = "Standard|normal-hitfinish8.wav";
const EMPTY: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Soft\n[Metadata]\nVersion:HS\n[TimingPoints]\n0,500,4,2,0,100,1,0\n[HitObjects]\n";

pub(super) fn fixture(scratch: &Scratch, clicks: &str, erased: bool) -> (Application, PathBuf) {
    let dir = scratch.path("map");
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("test [HS].osu");
    std::fs::write(&path, EMPTY).unwrap();
    std::fs::write(dir.join("test [Hard].osu"), format!("{EMPTY}256,192,500,1,0,2:0:33:100:\n")).unwrap();
    wav(&dir.join("soft-hitnormal33.wav"), 3000);
    for (key, tone) in [(KICK, 8192), (SNARE, 12288), (RIDE, 16384)] {
        wav(&dir.join(key.split_once('|').unwrap().1), tone);
    }
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Drum clicks", |hits| {
        if erased {
            for t in [4000., 4500.] {
                hits.add_moment(SongTime::from_ms(t), 100);
            }
        }
        let mut moments = BTreeMap::new();
        for row in clicks.lines() {
            let mut fields = row.split(',');
            let t = fields.next().unwrap().parse::<i32>().unwrap();
            let key = match fields.next().unwrap() {
                "Kick R" => KICK,
                "Snare" => SNARE,
                "Ride Bow" => RIDE,
                _ => panic!(),
            };
            let volume = fields.next().unwrap().parse::<i32>().unwrap();
            let id = *moments.entry(t).or_insert_with(|| hits.add_moment(SongTime::from_ms(t as f64), volume));
            hits.add_hit_with_volume(id, project::lane_identity(key).unwrap(), volume);
        }
    });
    (app, path)
}

pub(super) fn voices(app: &Application) -> Vec<(i64, String, i32)> {
    let mut rows = Vec::new();
    for m in app.document().unwrap().composer.hitsounds().moments() {
        for lane in m.hits() {
            rows.push((m.time().ms() as i64, project::lane_key(lane), m.hit_volume(lane)));
        }
    }
    rows.sort();
    rows
}

fn cues(app: &Application) -> Vec<(i64, u32, u32)> {
    let mut rows: Vec<_> =
        app.playback_cues(app.document().unwrap()).0.iter().map(|c| (c.at_ms as i64, c.gain.to_bits(), c.clip.samples[0].to_bits())).collect();
    rows.sort();
    rows
}

#[test]
fn solo_drum_additions_reuse_their_files_and_avoid_real_normals() {
    for shadow in [false, true] {
        let scratch = Scratch::new("hs-kit-compact");
        let (mut app, path) = fixture(&scratch, "1000,Snare,67\n1500,Ride Bow,81", false);
        if shadow {
            wav(&scratch.path("map/soft-hitnormal20.wav"), 2000);
        }
        let expected = voices(&app);
        let before = cues(&app);
        let waves = || std::fs::read_dir(scratch.path("map")).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "wav")).count();
        let initial = waves();
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(waves(), initial + 2);
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(out.contains(":20:67:"), "{out}");
        let blank = if shadow { "map/normal-hitnormal20.wav" } else { "map/soft-hitnormal20.wav" };
        assert_eq!(std::fs::read(scratch.path(blank)).unwrap(), crate::STANDARD_SILENT_WAV);
        assert!(out.contains(":8:81:"), "{out}");
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(waves(), initial + 2);
        drop(app);
        let mut reopened = Application::headless_with_projects(scratch.path("data"));
        open(&mut reopened, path);
        assert_eq!(voices(&reopened), expected);
        assert_eq!(cues(&reopened), before);
    }
}

#[test]
fn single_additions_and_real_normals_reopen_on_their_authored_lanes() {
    let scratch = Scratch::new("hs-single-additions");
    let (mut app, path) =
        fixture(&scratch, "1000,Snare,100\n1500,Ride Bow,70\n2000,Kick R,100\n2500,Snare,35\n2500,Ride Bow,70\n3000,Kick R,80\n3000,Snare,80", false);
    let expected = voices(&app);
    let audio = cues(&app);
    assert_eq!(audio.len(), 7);
    save_through_summary(&mut app, scratch.path("backups"));
    drop(app);
    let mut imported = Application::headless_with_projects(scratch.path("unrelated"));
    open(&mut imported, path.clone());
    let disk = voices(&imported);
    assert!(disk.len() > expected.len());
    drop(imported);
    let mut restored = Application::headless_with_projects(scratch.path("data"));
    open(&mut restored, path.clone());
    assert_eq!(voices(&restored), expected);
    assert_eq!(cues(&restored), audio);
    drop(restored);
    let source = scratch.path("map/soft-hitclap20.wav");
    let original = std::fs::read(&source).unwrap();
    wav(&source, 42);
    let mut changed_sample = Application::headless_with_projects(scratch.path("data"));
    open(&mut changed_sample, path.clone());
    assert_eq!(voices(&changed_sample), disk);
    assert!(changed_sample.warnings().iter().any(|w| w.contains("original sample changed")));
    drop(changed_sample);
    std::fs::write(&source, original).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.extend(b"\r\n// external change\r\n");
    std::fs::write(&path, bytes).unwrap();
    let mut changed = Application::headless_with_projects(scratch.path("data"));
    open(&mut changed, path);
    assert_eq!(voices(&changed), expected, "only a comment changed, so every hit is on its own lane again");
}

#[test]
fn drum_clicks_survive_saves_switches_and_cold_reopens() {
    for erased in [false, true] {
        let scratch = Scratch::new("hs-drum-round-trip");
        let (mut app, path) = fixture(&scratch, include_str!("drum_clicks.csv").split_once('\n').unwrap().1, erased);
        app.plugins.live_sync.pending_beat_divisor = Some(8);
        let expected = voices(&app);
        let audio = cues(&app);
        assert_eq!(expected.len(), 65);
        for (lane, count) in [(KICK, 11), (SNARE, 24), (RIDE, 30)] {
            assert_eq!(expected.iter().filter(|(_, key, _)| key == lane).count(), count);
        }
        assert_eq!(audio.len(), 65);
        let other = scratch.path("other.osu");
        std::fs::write(&other, SLIDER_MAP).unwrap();
        save_through_summary(&mut app, scratch.path("backups"));
        let listing = || {
            let mut files: Vec<_> = std::fs::read_dir(scratch.path("map")).unwrap().map(|e| e.unwrap().file_name()).collect();
            files.sort();
            files
        };
        let original_files = listing();
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(String::from_utf8_lossy(&saved).matches("256,192,").count(), 55);
        assert!(String::from_utf8_lossy(&saved).lines().any(|line| line.replace(' ', "").trim() == "BeatDivisor:8"));
        for _ in 0..2 {
            assert_eq!(voices(&app), expected);
            save_through_summary(&mut app, scratch.path("backups"));
            assert_eq!(std::fs::read(&path).unwrap(), saved);
            assert_eq!(listing(), original_files);
            for away in [scratch.path("map/test [Hard].osu"), other.clone()] {
                open(&mut app, away);
                open(&mut app, path.clone());
                assert_eq!(voices(&app).len(), 65);
                assert_eq!(voices(&app), expected);
                assert_eq!(cues(&app), audio);
            }
            drop(app);
            app = Application::headless_with_projects(scratch.path("data"));
            open(&mut app, path.clone());
            assert_eq!(voices(&app), expected);
            assert_eq!(cues(&app), audio);
        }
    }
}

#[test]
fn divisor_change_keeps_recovery_unwritten_and_links_on_the_same_revision() {
    let scratch = Scratch::new("hs-final-divisor");
    let (mut app, path) = open_left_out_fixture(&scratch, true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Layer and link", |hits| {
        let single = hits.add_moment(SongTime::from_ms(3000.), 70);
        hits.add_hit(single, skin(SampleSet::Soft, Hitsound::Clap));
        let pair = hits.add_moment(SongTime::from_ms(3500.), 80);
        hits.add_hit(pair, skin(SampleSet::Drum, Hitsound::Normal));
        hits.place_sound_set(pair, "test-kit", "version-1", 100, &[("ride".into(), skin(SampleSet::Normal, Hitsound::Finish), 35)]).unwrap();
    });
    let expected = voices(&app);
    app.plugins.live_sync.pending_beat_divisor = Some(8);
    save_through_summary(&mut app, scratch.path("backups"));
    let saved = std::fs::read(&path).unwrap();
    let digest = dawsu_foundation::digest::sha256_hex(&saved);
    let settings = serde_json::to_value(stored(&app)).unwrap();
    for field in ["gain_recovery", "unwritten", "sound_sets"] {
        assert_eq!(settings[field]["current"]["map_digest"], digest, "{field}");
    }
    let mut restarted = reopen(&app, &path);
    assert_eq!(voices(&restarted), expected);
    assert_eq!(restarted.document().unwrap().composer.hitsounds().placements().len(), 1);
    save_through_summary(&mut restarted, scratch.path("backups"));
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

#[test]
fn same_map_different_authored_voices_survive_project_write_failure_and_retry() {
    for staged in [false, true] {
        project_only_retry(staged, false);
        project_only_retry(staged, true);
    }
}

/// [`reopen`] beside a recovery copy that is needed afterwards.
fn reopen_beside_copy(app: &Application, map: &Path) -> Application {
    let mut reopened = Application::headless_with_projects(app.shell.data_root.clone());
    open_beside_copy(&mut reopened, map);
    reopened
}

fn project_only_retry(staged: bool, restart: bool) {
    let scratch = Scratch::new("hs-project-only");
    let (mut original, path) = fixture(&scratch, "1000,Snare,80", false);
    save_through_summary(&mut original, scratch.path("backups"));
    let saved = std::fs::read(&path).unwrap();
    let expected = voices(&original);
    drop(original);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    let mut disk = Application::headless_with_projects(scratch.path("foreign"));
    open(&mut disk, path.clone());
    let decoded = voices(&disk);
    assert_eq!(decoded.len(), 2);
    drop(disk);
    app.doc_session.document.as_mut().unwrap().composer.apply("Choose the compiled pair", |hits| {
        let lanes = decoded.iter().map(|(_, key, v)| (project::lane_identity(key).unwrap(), *v));
        hits.set_moment_state(dawsu_hitsounding::MomentId(0), 80, lanes);
    });
    assert_eq!(voices(&app), decoded);
    app.autosave_recovery_now();
    assert_eq!(app.recovery_offers().unwrap().len(), 1);
    if staged {
        // Simulate interruption after staging the new (native pair) record. On
        // retry staging is a no-op, so only the final promotion hits the fault.
        let project = app.doc_session.project.as_mut().unwrap();
        let mut settings = project.settings.clone();
        let revision = serde_json::from_value(serde_json::json!({
            "map_digest": dawsu_foundation::digest::sha256_hex(&saved), "moments": []
        }))
        .unwrap();
        settings.gain_recovery.as_mut().unwrap().stage(&saved, revision);
        project.save(settings).unwrap();
        assert_eq!(voices(&reopen_beside_copy(&app, &path)), expected);
    }
    let project_path = app.doc_session.project.as_ref().unwrap().path().to_path_buf();
    let old = std::fs::read(&project_path).unwrap();
    let backups = scratch.path("data/projects/backups");
    let parked = scratch.path("prior-backups");
    if backups.exists() {
        std::fs::rename(&backups, &parked).unwrap();
    }
    std::fs::write(&backups, b"blocked").unwrap();
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_some(), "expected project write to fail");
    assert!(app.has_dirty_beatmap());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    assert_eq!(std::fs::read(&project_path).unwrap(), old);
    assert_eq!(voices(&reopen_beside_copy(&app, &path)), expected);
    assert_eq!(app.recovery_offers().unwrap().len(), 1);
    std::fs::remove_file(backups).unwrap();
    if restart {
        // The recovery card must actually restore the new voices even when
        // both project revisions match the same on-disk map digest.
        drop(app);
        app = Application::headless_with_projects(scratch.path("data"));
        let offers = app.recovery_offers().unwrap();
        assert_eq!(offers.len(), 1);
        app.restore_recovery(&offers[0].id).unwrap();
        wait(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert_eq!(voices(&app), decoded);
        assert!(app.has_dirty_beatmap());
    } else {
        app.clear_error();
    }
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    assert_eq!(voices(&reopen(&app, &path)), decoded);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

// Export can bake gain into a WAV and pad its tail. Compare the effective
// stereo PCM at osu! timestamps, ignoring only trailing digital silence.
fn exported_audio(app: &Application) -> Vec<(i64, Vec<i32>)> {
    let mut result = Vec::new();
    for cue in app.playback_cues(app.document().unwrap()).0 {
        assert_eq!(cue.clip.sample_rate, 48000);
        assert!(matches!(cue.clip.channels, 1 | 2));
        let mut pcm: Vec<_> = cue
            .clip
            .samples
            .chunks_exact(cue.clip.channels)
            .flat_map(|frame| [frame[0], frame[frame.len() - 1]])
            .map(|sample| (sample * cue.gain * 32768.).round() as i32)
            .collect();
        while pcm.ends_with(&[0, 0]) {
            pcm.truncate(pcm.len() - 2);
        }
        if !pcm.is_empty() {
            result.push((cue.at_ms.round() as i64, pcm));
        }
    }
    result.sort();
    result
}

pub(super) fn full_audio(app: &Application) -> Vec<(u64, u32, String)> {
    let mut cues: Vec<_> = app
        .playback_cues(app.document().unwrap())
        .0
        .into_iter()
        .map(|cue| {
            let bytes: Vec<_> = cue.clip.samples.iter().flat_map(|x| x.to_le_bytes()).collect();
            (cue.at_ms.to_bits(), cue.gain.to_bits(), dawsu_foundation::digest::sha256_hex(&bytes))
        })
        .collect();
    cues.sort();
    cues
}

#[test]
fn starter_drum_rows_keep_distinct_clips_and_precise_times() {
    for mode in [crate::HsStarterMode::CustomOnly, crate::HsStarterMode::Vst3Kit] {
        starter_round_trip(mode);
    }
}

fn starter_round_trip(mode: crate::HsStarterMode) {
    use crate::drum_view::{DrumMapAction, DrumView};
    let scratch = Scratch::new("hs-starter-audio");
    let folder = scratch.path("map");
    std::fs::create_dir(&folder).unwrap();
    let source = folder.join("Artist - Song (Mapper) [Hard].osu");
    std::fs::write(
        &source,
        format!("{}256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n", EMPTY.replace("Version:HS", "Version:Hard")),
    )
    .unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let path = app.create_hitsound_diff(&source, Some(mode)).unwrap();
    open(&mut app, path.clone());
    let canonical = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::NewMap).unwrap();
    for (row_index, slot) in ["Skin|drum-hitnormal", "Skin|soft-hitclap"].into_iter().enumerate() {
        drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::AssignRow { row_index, lane_key: Some(slot.into()) }).unwrap();
        drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::SetMidiNote { row_index, midi_note: Some(36) }).unwrap();
        drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::SetInputNote { row_index, note: Some(36) }).unwrap();
        let sample = scratch.path(&format!("sound{row_index}.wav"));
        wav(&sample, 0);
        let mut bytes = std::fs::read(&sample).unwrap();
        bytes[4..8].copy_from_slice(&40u32.to_le_bytes());
        bytes[40..44].copy_from_slice(&4u32.to_le_bytes());
        bytes.extend([8000i16, 16000][row_index].to_le_bytes());
        std::fs::write(&sample, bytes).unwrap();
        let lane = project::lane_identity(slot).unwrap();
        app.show_lane(&canonical, &lane).unwrap();
        let row = app.document().unwrap().composer.lanes.iter().position(|l| *l == lane).unwrap();
        app.set_active_lane(row);
        app.replace_lane_sample(&canonical, &lane, &sample).unwrap();
        drums.sync_on_document_open(&mut app);
    }
    let kit = drums.active_map(&app).unwrap().clone();
    let routing = drums.routed_midi_notes(&app);
    let mut targets = Vec::new();
    for row_index in 0..2 {
        let view = drums.build_view(&app, true).unwrap();
        let row = view
            .drum_rows
            .as_ref()
            .unwrap()
            .iter()
            .find(|r| r.drum_row_index == Some(row_index))
            .and_then(|r| r.row)
            .unwrap_or_else(|| panic!("missing row {row_index}: {:?}", view.drum_view.rows[row_index]));
        let lane = app.document().unwrap().composer.lanes[row].clone();
        assert_eq!(routing.get(&lane), Some(&36));
        targets.push(lane.clone());
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let note = crate::midi_record::RecordedMidiNote {
            time_ms: [1000.25, 1500.375][row_index],
            pitch: 36,
            velocity: [68, 69][row_index],
            channel: 9,
            duration_ms: None,
        };
        let count = if row_index == 0 {
            app.set_active_lane(row);
            app.keysound.midi_recorder.armed = true;
            app.keysound.midi_recorder.record_event(
                note.time_ms,
                dawsu_audio_instruments::MidiInputEvent::NoteOn { channel: note.channel, pitch: note.pitch, velocity: note.velocity },
            );
            app.toggle_midi_recording(None, None, None).map(|status| status.committed_notes)
        } else {
            composer.snap_enabled = false;
            // The armed take was also captured by the rolling buffer. Start a
            // separate retrospective take so it tests just the second strike.
            assert_eq!(app.keysound.midi_recorder.take_retrospective().0.len(), 1);
            app.keysound.midi_recorder.retrospective.push_midi_note_on(note);
            let unrelated = composer.lanes.iter().position(|lane| !targets.contains(lane)).unwrap();
            app.set_active_lane(unrelated);
            assert!(app.capture_retrospective(None, None).unwrap_err().contains("shared MIDI note"));
            assert_eq!(app.keysound.midi_recorder.retrospective.midi.len(), 1);
            app.set_active_lane(row);
            app.capture_retrospective(None, None).map(|summary| summary.committed_hits)
        }
        .unwrap();
        assert_eq!(count, 1);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let id = dawsu_hitsounding::MomentId(row_index);
        let moment = composer.hitsounds().moment(id);
        assert!(moment.strike(&lane).is_some(), "row {row_index} {lane:?} {:?} {moment:?}", kit.rows[row_index]);
        assert_eq!(moment.hit_volume(&lane), 54);
        composer.undo();
        assert_eq!(composer.hitsounds().moments().len(), row_index);
        composer.redo();
        composer.apply("Change output level", |hits| hits.set_hit_volume(id, &lane, [80, 70][row_index]));
    }
    // Two hits of the same pitch monitored on different rows in a single pass.
    app.keysound.midi_recorder.armed = true;
    for (i, lane) in targets.iter().enumerate() {
        let row = app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap();
        app.set_active_lane(row);
        app.keysound.midi_recorder.record_event([3000., 3500.][i], dawsu_audio_instruments::MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 69 });
        app.poll();
    }
    assert_eq!(app.toggle_tap_recording().unwrap().committed_taps, 2);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    for (i, lane) in targets.iter().enumerate() {
        assert!(composer.hitsounds().moment(dawsu_hitsounding::MomentId(2 + i)).has_hit(lane), "wrong live row {i}");
    }
    composer.undo();
    assert_eq!(app.capture_retrospective(None, None).unwrap().committed_hits, 2);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    for (i, lane) in targets.iter().enumerate() {
        assert!(composer.hitsounds().moment(dawsu_hitsounding::MomentId(2 + i)).has_hit(lane), "wrong retrospective row {i}");
    }
    composer.undo();
    let mut retry_kit = kit.clone();
    retry_kit.rows.truncate(2);
    let others: Vec<_> = app.document().unwrap().composer.lanes.iter().filter(|l| !targets.contains(l)).take(3).cloned().collect();
    for (i, lane) in others[..2].iter().enumerate() {
        let mut row = kit.rows[i].clone();
        row.id = format!("other{i}");
        row.input_note = Some(38);
        row.lane = Some(project::lane_key(lane));
        retry_kit.rows.push(row);
    }
    let select = |app: &mut Application, lane: &_| {
        app.set_active_lane(app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap());
    };
    select(&mut app, &others[2]);
    app.keysound.midi_recorder.armed = true;
    for (time, pitch) in [(3000., 36), (3200., 38)] {
        app.keysound.midi_recorder.record_event(time, dawsu_audio_instruments::MidiInputEvent::NoteOn { channel: 9, pitch, velocity: 69 });
    }
    app.keysound.tap_recorded_hits.push(crate::midi_record::RecordedTap { time_ms: 3500., lane: targets[1].clone(), volume: 70, strike: None });
    for (lane, pitch) in [(&targets[0], 36), (&others[0], 38)] {
        assert!(app.toggle_midi_recording(None, Some(&retry_kit), None).unwrap_err().contains(&format!("shared MIDI note {pitch}")));
        assert!(app.tap_recording_armed());
        assert_eq!(app.tap_recorded_count(), 1);
        select(&mut app, lane);
    }
    assert_eq!(app.toggle_midi_recording(None, Some(&retry_kit), None).unwrap().committed_notes, 3);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.undo();
    composer.undo();
    assert_eq!(composer.hitsounds().moments().len(), 2);
    for (index, lane) in targets.iter().enumerate() {
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let row = composer.lanes.iter().position(|l| l == lane).unwrap();
        let note = crate::midi_record::RecordedMidiNote { time_ms: 2000., pitch: 36, velocity: [68, 69][index], channel: 9, duration_ms: None };
        assert_eq!(crate::midi_record::record_retrospective(&[note], &[], composer, Some(&kit), None, Some(row)).unwrap(), 1);
        composer.apply("Change layered gain", |hits| hits.set_hit_volume(dawsu_hitsounding::MomentId(2), lane, 80));
    }
    let check_strikes = |app: &Application| {
        let model = app.document().unwrap().composer.hitsounds();
        let routes = targets.iter().cloned().map(|lane| (lane, 36)).collect();
        let plan = dawsu_hitsounding::drums::drum_render_plan(model, &routes);
        for (i, lane) in targets.iter().enumerate() {
            let m = model.moments().iter().find(|m| m.time().ms() == [1000.25, 1500.375][i]).unwrap();
            let strike = m.strike(lane).unwrap();
            assert_eq!(strike.row_id.as_ref(), Some(&kit.rows[i].id));
            assert_eq!(strike.velocity, [68, 69][i]);
            let layered = model.moments().iter().find(|m| m.time().ms() == 2000.).unwrap();
            assert_eq!(layered.strike(lane), Some(strike));
            assert!(plan.iter().any(|hit| hit.time == m.time() && hit.note == 36 && hit.velocity == strike.velocity));
        }
    };
    check_strikes(&app);
    let expected = full_audio(&app);
    assert_eq!(expected.len(), 4);
    assert_ne!(expected[0].2, expected[1].2);
    let rows = app.document().unwrap().drum_map_json.clone().unwrap();
    for _ in 0..3 {
        save_through_summary(&mut app, scratch.path("backups"));
        drop(app);
        app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        let mut reopened = DrumView::for_editor();
        reopened.sync_on_document_open(&mut app);
        assert_eq!(app.document().unwrap().drum_map_json.as_ref(), Some(&rows));
        let notes = reopened.routed_midi_notes(&app);
        for lane in &targets {
            assert_eq!(notes.get(lane), Some(&36));
        }
        assert_eq!(full_audio(&app), expected);
        check_strikes(&app);
    }
    let expected_output = exported_audio(&app);
    let policy = app.document().unwrap().export_choices.as_ref().unwrap().addition_only_normal;
    assert_eq!(policy, dawsu_hitsounding::index_packing::AdditionOnlyNormal::Silent);
    let options = crate::ExportOptions { targets: app.export_targets(), addition_only_normal: policy, ..Default::default() };
    app.request_export_preview(options).unwrap();
    until(&mut app, "the preview", |app| !app.export_status().running && !app.export_status().waiting);
    let status = app.export_status();
    assert_eq!(status.error, None);
    let id = status.preview.unwrap().id;
    app.run_export_in(id, scratch.path("export-backups")).unwrap();
    wait(&mut app);
    assert_eq!(app.export_status().write_error, None);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    if mode == crate::HsStarterMode::CustomOnly
        && let Some(dir) = std::env::var_os("DAWSU_ORACLE_CAPTURE")
    {
        let dir = PathBuf::from(dir);
        std::fs::create_dir(&dir).unwrap();
        std::fs::copy(&source, dir.join("drums.osu")).unwrap();
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            if entry.path().extension().is_some_and(|ext| ext == "wav") {
                std::fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
            }
        }
        eprintln!("oracle input {}", dawsu_foundation::digest::sha256_hex(&std::fs::read(&source).unwrap()));
    }
    let mut imported = Application::headless_with_projects(scratch.path("clean"));
    open(&mut imported, source);
    let audible: Vec<_> = imported
        .playback_cues(imported.document().unwrap())
        .0
        .into_iter()
        .filter(|c| c.clip.samples.iter().any(|v| *v != 0.))
        .map(|c| c.at_ms as i64)
        .collect();
    assert_eq!(audible, [1000, 1500, 2000, 2000]);
    assert_eq!(exported_audio(&imported), expected_output);

    let mut edited = reopen(&app, &path);
    edited.doc_session.document.as_mut().unwrap().composer.apply("Change gain", |hits| {
        hits.set_volume(dawsu_hitsounding::MomentId(0), 33);
    });
    let working = full_audio(&edited);
    edited.refresh_recovery_edit();
    let offer = edited.write_recovery_copy().unwrap().unwrap();
    drop(edited);
    let mut recovered = Application::headless_with_projects(scratch.path("data"));
    recovered.restore_recovery(&offer.id).unwrap();
    wait(&mut recovered);
    assert!(recovered.shell.error.is_none(), "{:?}", recovered.shell.error);
    assert_eq!(full_audio(&recovered), working);
    check_strikes(&recovered);
    drop(recovered);

    // Old records keep the editable voices at decoded times. A corrupt
    // timestamp must reject the entire record, including earlier objects.
    let original = app.doc_session.project.as_ref().unwrap().settings.clone();
    for legacy in [true, false] {
        let mut settings = original.clone();
        let mut record = serde_json::to_value(&settings.gain_recovery).unwrap();
        let moments = record["current"]["moments"].as_array_mut().unwrap();
        if legacy {
            for moment in moments {
                moment.as_object_mut().unwrap().remove("authored_time_bits");
            }
        } else {
            moments[1]["authored_time_bits"] = serde_json::json!(1501f64.to_bits());
        }
        settings.gain_recovery = serde_json::from_value(record).unwrap();
        app.doc_session.project.as_mut().unwrap().save(settings).unwrap();
        let mut recovered = reopen(&app, &path);
        drop_unsaved(&mut recovered);
        let cues = full_audio(&recovered);
        assert!(cues.iter().all(|c| f64::from_bits(c.0).fract() == 0.));
        if legacy {
            let mut rounded = expected.clone();
            for cue in &mut rounded {
                cue.0 = f64::from_bits(cue.0).round().to_bits();
            }
            assert_eq!(cues, rounded);
        } else {
            let mut clean = Application::headless_with_projects(scratch.path("fallback"));
            open(&mut clean, path.clone());
            assert_eq!(cues, full_audio(&clean));
        }
    }
}

#[test]
fn same_bytes_crash() {
    if let Ok(point) = std::env::var("DAWSU_TEST_CRASH_POINT") {
        let root = PathBuf::from(std::env::var_os("DAWSU_TEST_CRASH_ROOT").unwrap());
        let mut app = Application::headless_with_projects(root.join("data"));
        let offer = app.recovery_offers().unwrap().pop().unwrap();
        app.restore_recovery(&offer.id).unwrap();
        wait(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert!(app.document().unwrap().pending.has_overwrite());
        crate::tests::STOP_SAVE_AT.set(point).unwrap();
        save_through_summary(&mut app, root.join("backups"));
        panic!("save did not reach the interruption point");
    }
    for point in ["before-stage", "after-stage", "before-samples", "after-samples", "before-commit", "after-commit"] {
        eprintln!("checking {point}");
        let scratch = Scratch::new("hs-crash");
        let (mut app, path) = fixture(&scratch, "1000,Snare,80", false);
        save_through_summary(&mut app, scratch.path("backups"));
        let saved = std::fs::read(&path).unwrap();
        let old = voices(&app);
        drop(app);
        let mut disk = Application::headless_with_projects(scratch.path("foreign"));
        open(&mut disk, path.clone());
        let decoded = voices(&disk);
        drop(disk);
        assert_ne!(old, decoded);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        app.doc_session.document.as_mut().unwrap().composer.apply("Native pair", |hits| {
            hits.set_moment_state(dawsu_hitsounding::MomentId(0), 80, decoded.iter().map(|(_, key, v)| (project::lane_identity(key).unwrap(), *v)));
        });
        let path = app.document().unwrap().path.clone();
        // The compiler may allocate another index for an addition-only hit.
        // Overwrite the slot referenced by the compiled pair, not its source.
        let slot = decoded.iter().find_map(|(_, key, _)| key.strip_prefix("Standard|").filter(|name| name.contains("hitclap"))).unwrap();
        let sample = scratch.path("map").join(slot);
        let replacement = scratch.path("replacement.wav");
        wav(&replacement, 4321);
        let original = std::fs::read(&sample).unwrap();
        app.doc_session.document.as_mut().unwrap().pending.replace_in_place(slot, &std::fs::read(&replacement).unwrap()).unwrap();
        assert_eq!(voices(&app), decoded);
        app.autosave_recovery_now();
        drop(app);
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
            .env("DAWSU_TEST_CRASH_POINT", point)
            .env("DAWSU_TEST_CRASH_ROOT", scratch.dir())
            .status()
            .unwrap();
        assert_eq!(result.code(), Some(73));
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        let published = matches!(point, "after-samples" | "before-commit" | "after-commit");
        let expected_sample = if published { std::fs::read(&replacement).unwrap() } else { original };
        assert_eq!(std::fs::read(&sample).unwrap(), expected_sample);
        let mut cold = Application::headless_with_projects(scratch.path("data"));
        open_beside_copy(&mut cold, path.clone());
        let found = voices(&cold);
        assert_eq!(found, if published { decoded.clone() } else { old }, "{point}");
        drop(cold);
        let marker =
            scratch.path("data/mapset-locks").join(crate::pending::mapset_key(&path.parent().unwrap().canonicalize().unwrap())).with_extension("journal");
        let receipt = marker.with_extension("retry");
        let journal = std::fs::read(&marker).unwrap();
        if point == "after-stage" {
            let mut conflict = Application::headless_with_projects(scratch.path("data"));
            let offer = conflict.recovery_offers().unwrap().pop().unwrap();
            std::fs::write(&sample, b"external sample").unwrap();
            conflict.restore_recovery(&offer.id).unwrap();
            wait(&mut conflict);
            assert!(conflict.shell.error.as_deref().is_some_and(|e| e.contains("changed since autosave")));
            assert_eq!(std::fs::read(&sample).unwrap(), b"external sample");
            assert_eq!(std::fs::read(&marker).unwrap(), journal);
            std::fs::write(&sample, &expected_sample).unwrap();
        }
        let mut retry = Application::headless_with_projects(scratch.path("data"));
        if point != "after-commit" {
            let offer = retry.recovery_offers().unwrap().pop().unwrap();
            retry.restore_recovery(&offer.id).unwrap();
            wait(&mut retry);
            assert!(retry.shell.error.is_none(), "{:?}", retry.shell.error);
            assert_eq!(voices(&retry), decoded);
            assert!(retry.document().unwrap().pending.has_overwrite());
            if point == "before-stage" {
                let parked = scratch.path("parked-receipt");
                std::fs::rename(&receipt, &parked).unwrap();
                retry.save_with_backups(scratch.path("backups"));
                wait(&mut retry);
                assert!(retry.shell.error.as_deref().is_some_and(|e| e.contains("Interrupted mapset change")));
                assert_eq!(std::fs::read(&marker).unwrap(), journal);
                assert_eq!(std::fs::read(&sample).unwrap(), expected_sample);
                std::fs::rename(parked, &receipt).unwrap();
                retry.clear_error();
            }
            save_through_summary(&mut retry, scratch.path("backups"));
        } else {
            assert_eq!(found, decoded);
            open(&mut retry, path.clone());
            drop_unsaved(&mut retry);
            assert_eq!(std::fs::read(&sample).unwrap(), expected_sample);
        }
        let bytes = std::fs::read(&replacement).unwrap();
        assert_eq!(std::fs::read(&sample).unwrap(), bytes);
        if point == "after-commit" {
            let external = b"newer external edit";
            std::fs::write(&sample, external).unwrap();
            retry.save_with_backups(scratch.path("backups"));
            wait(&mut retry);
            assert!(retry.shell.error.is_some());
            assert_eq!(std::fs::read(&sample).unwrap(), external);
            std::fs::write(&sample, &bytes).unwrap();
            retry.clear_error();
        }
        save_through_summary(&mut retry, scratch.path("backups"));
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        assert_eq!(voices(&reopen(&retry, &path)), decoded);
        assert_eq!(std::fs::read(sample).unwrap(), bytes);
        assert!(!marker.exists() && !receipt.exists());
    }
}

#[test]
fn workspace_drum_session_survives_switch_and_restart() {
    use dawsu_editor::{tempo::SnapMode, tools::ToolKind};
    let scratch = Scratch::new("hs-workspace");
    let (mut app, path) = fixture(&scratch, "1000,Snare,80", false);
    save_through_summary(&mut app, scratch.path("backups"));
    let lane = project::lane_identity(SNARE).unwrap();
    let idx = app.document().unwrap().composer.lanes.iter().position(|l| *l == lane).unwrap();
    app.set_active_lane(idx);
    app.set_tool(ToolKind::Draw);
    app.set_viewport(320., 0.6, 48.);
    app.set_lane_gain(lane.clone(), 0.67);
    app.doc_session.document.as_mut().unwrap().composer.snap_mode = SnapMode::GridRelative;
    let fx: crate::mixer_fx::MixerFxSession = serde_json::from_value(serde_json::json!({"strips":{"master":[{
        "slot_id":"offline","plugin_path":"missing-test-effect.vst3","name":"Offline","bypassed":true,"wet_dry":0.35
    }]}}))
    .unwrap();
    app.restore_mixer_fx_from_session(Some(fx.clone()));
    app.save_session().unwrap();
    let verify = |app: &Application| {
        assert_eq!(app.editor_view.row_height, 48.);
        assert_eq!(app.editor_view.zoom, 0.6);
        assert_eq!(app.document().unwrap().composer.view_start, 320.);
        assert_eq!(app.document().unwrap().composer.snap_mode, SnapMode::GridRelative);
        assert_eq!(app.plugins.mixer_fx.session(), &fx);
        assert!((app.lane_gain(&lane) - 0.67).abs() < 0.0001);
        assert_eq!((app.active_lane_slot(), app.tool()), (Some(lane.clone()), ToolKind::Draw));
    };
    verify(&app);
    open(&mut app, scratch.path("map/test [Hard].osu"));
    assert!(app.plugins.mixer_fx.session().is_empty());
    app.set_tool(ToolKind::Select);
    open(&mut app, path.clone());
    verify(&app);
    drop(app);
    let mut cold = Application::headless_with_projects(scratch.path("data"));
    open(&mut cold, path);
    verify(&cold);
}

#[test]
fn workspace_drum_legacy_and_missing_settings_use_defaults() {
    let scratch = Scratch::new("hs-workspace-legacy");
    let (mut app, path) = fixture(&scratch, "1000,Snare,80", false);
    save_through_summary(&mut app, scratch.path("backups"));
    let project = app.doc_session.project.as_mut().unwrap();
    let mut settings = project.settings.clone();
    settings.active_slot = None;
    settings.active_tool = None;
    project.save(settings.clone()).unwrap();
    let mut legacy = Application::headless_with_projects(scratch.path("data"));
    open(&mut legacy, path.clone());
    let defaults = (legacy.active_lane_slot(), legacy.tool());
    assert!(defaults.0.is_some());
    drop(legacy);
    settings.active_slot = Some("Standard|soft-hitclap9999.wav".into());
    settings.active_tool = Some("unknownTool".into());
    project.save(settings).unwrap();
    let mut cold = Application::headless_with_projects(scratch.path("data"));
    open(&mut cold, path);
    assert_eq!((cold.active_lane_slot(), cold.tool()), defaults);
}

#[test]
fn active_slot_across_reload_with_new_earlier_sample() {
    let scratch = Scratch::new("hs-reload-slot");
    let path = scratch.path("session.osu");
    std::fs::write(&path, format!("{EMPTY}256,192,1000,1,0,0:0:0:80:b.wav\n")).unwrap();
    wav(&scratch.path("b.wav"), 4321);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    let lane = SampleIdentity::File("b.wav".into());
    let old = app.document().unwrap().composer.lanes.iter().position(|l| *l == lane).unwrap();
    app.set_active_lane(old);
    wav(&scratch.path("a.wav"), 1234);
    std::fs::write(&path, format!("{EMPTY}256,192,500,1,0,0:0:0:80:a.wav\n256,192,1000,1,0,0:0:0:80:b.wav\n")).unwrap();
    app.reload_from_disk();
    wait(&mut app);
    let new = app.document().unwrap().composer.lanes.iter().position(|l| *l == lane).unwrap();
    assert_ne!(old, new);
    assert_eq!(app.active_lane_slot(), Some(lane));
}

#[test]
fn restored_overwrite_rechecks_at_save() {
    let scratch = Scratch::new("hs-restored-race");
    let (mut app, _) = fixture(&scratch, "1000,Kick R,80", false);
    save_through_summary(&mut app, scratch.path("backups"));
    let slot = "drum-hitnormal25.wav";
    let sample = scratch.path("map").join(slot);
    assert!(sample.is_file());
    let replacement = scratch.path("replacement.wav");
    wav(&replacement, 4321);
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.pending.replace_in_place(slot, &std::fs::read(replacement).unwrap()).unwrap();
    doc.composer.apply("Change gain", |hits| {
        hits.set_volume(dawsu_hitsounding::MomentId(0), 33);
    });
    app.autosave_recovery_now();
    drop(app);
    let mut retry = Application::headless_with_projects(scratch.path("data"));
    let offer = retry.recovery_offers().unwrap().pop().unwrap();
    retry.restore_recovery(&offer.id).unwrap();
    wait(&mut retry);
    assert!(retry.document().unwrap().pending.has_overwrite());
    std::fs::write(&sample, b"newer").unwrap();
    retry.doc_session.document.as_mut().unwrap().composer.apply("Another edit", |hits| {
        hits.set_volume(dawsu_hitsounding::MomentId(0), 40);
    });
    retry.autosave_recovery_now();
    let next = retry.recovery_offers().unwrap().into_iter().find(|item| item.id != offer.id).unwrap();
    let copy = crate::recovery::read_copy(&scratch.path("data/recovery").join(next.id)).unwrap();
    assert!(copy.verified_overwrites(&scratch.path("map")).is_err());
    let source = crate::output::Source::from_document(retry.document().unwrap());
    let target = scratch.path("map/test [Hard].osu");
    let original = std::fs::read(&target).unwrap();
    let result = crate::output::copy(&source, std::slice::from_ref(&target), &dawsu_hitsounding::copy::CopyOptions::default(), &|| false);
    assert!(matches!(&result,Err(error) if error.contains("changed since autosave")), "copy error: {:?}", result.err());
    assert_eq!(std::fs::read(target).unwrap(), original);
    retry.save_with_backups(scratch.path("backups"));
    wait(&mut retry);
    assert_eq!(std::fs::read(sample).unwrap(), b"newer");
    assert!(retry.shell.error.is_some());
}

#[test]
fn named_starter_requires_review_then_opens_an_empty_difficulty() {
    let scratch = Scratch::new("hs-named-review");
    let source = scratch.path("Artist - Song (Mapper) [Hard].osu");
    let bytes = format!("{}256,192,1000,1,0,0:0:0:0:\n", EMPTY.replace("Version:HS", "Version:Hard"));
    std::fs::write(&source, &bytes).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, source.clone());
    app.review_hs_starter("HS Garstka Trial".into(), crate::HsStarterMode::CustomOnly, None);
    wait(&mut app);
    let review = app.output_review().expect("protected review");
    let target = review.files[0].path.clone();
    assert!(target.ends_with("Artist - Song (Mapper) [HS Garstka Trial].osu"), "{target:?}");
    assert!(!target.exists());
    app.clear_output_review();
    assert!(!target.exists());
    app.review_hs_starter("HS Garstka Trial".into(), crate::HsStarterMode::CustomOnly, None);
    wait(&mut app);
    app.apply_output();
    wait(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());
    let doc = app.document().unwrap();
    assert_eq!(doc.path, target.canonicalize().unwrap());
    assert_eq!(doc.starter_mode, Some(crate::HsStarterMode::CustomOnly));
    assert!(doc.hs_mode);
    assert!(doc.file.hit_objects().is_empty());
    assert!(doc.composer.hitsounds().moments().is_empty());
    assert_eq!(std::fs::read(&source).unwrap(), bytes.as_bytes());
}

#[test]
#[ignore = "private kit fixture copied before editing"]
fn default_kit_survives_solo_and_layered_saves_without_duplicate_audio() {
    use crate::drum_view::DrumView;
    use dawsu_foundation::digest::sha256_hex;
    use std::fs;
    let seed = PathBuf::from(std::env::var_os("DAWSU_KIT_SEED").unwrap());
    for layered in [false, true] {
        let scratch = Scratch::new("garstka-save");
        let dir = scratch.path("map");
        fs::create_dir_all(&dir).unwrap();
        for entry in fs::read_dir(seed.join("map")).unwrap().flatten() {
            fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
        }
        let chart = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.to_string_lossy().ends_with("[HS - Matt Garstka].osu"))
            .unwrap()
            .canonicalize()
            .unwrap();
        let other = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with("[Far From All].osu")).unwrap();
        let key = sha256_hex(dawsu_foundation::display_path(&chart).to_lowercase().as_bytes());
        let data = scratch.path("data");
        fs::create_dir_all(data.join("projects")).unwrap();
        fs::copy(seed.join("project.json"), data.join(format!("projects/{key}.json"))).unwrap();
        let mut app = Application::headless_with_projects(data.clone());
        open(&mut app, chart.clone());
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        let rows = drums.build_view(&app, true).unwrap().drum_rows.unwrap();
        assert_eq!(rows.len(), 28);
        if layered {
            app.set_snap(true, 12);
            for line in include_str!("drum_clicks.csv").lines().skip(1) {
                let cols = line.split(',').collect::<Vec<_>>();
                let row = rows.iter().find(|r| r.name.as_deref() == Some(cols[1])).unwrap();
                app.set_insert_volume(cols[2].parse().unwrap());
                assert!(app.toggle_step_hit(row.row.unwrap(), cols[0].parse().unwrap()));
            }
        } else {
            for (i, row) in rows.iter().enumerate() {
                app.set_insert_volume(55 + i as i32);
                assert!(app.toggle_step_hit(row.row.unwrap(), 25000. + i as f64 * 500.));
            }
        }
        let expected = voices(&app);
        let audio = full_audio(&app);
        assert_eq!(expected.len(), if layered { 65 } else { 28 });
        let waves = || {
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|f| f.path())
                .filter(|p| p.extension().is_some_and(|ext| ext == "wav"))
                .map(|p| (p.clone(), sha256_hex(&fs::read(p).unwrap())))
                .collect::<BTreeMap<_, _>>()
        };
        let original = waves();
        save_through_summary(&mut app, scratch.path("backups"));
        let first = waves();
        eprintln!("{} hits, {} WAVs", expected.len(), first.len());
        // Unequal gains on one object require per-role files at one shared
        // index. No new file may exist without a corresponding osu! lookup.
        let saved = dawsu_osu_format::OsuFile::read(fs::read(&chart).unwrap()).file;
        let files = crate::pending::listing(&dir, &app.document().unwrap().pending).unwrap();
        let used = dawsu_hitsounding::rules::played_beatmap_files(&saved, &files);
        for file in first.keys().filter(|p| !original.contains_key(*p)) {
            let name = file.file_name().unwrap().to_str().unwrap();
            assert!(used.contains(name), "unused generated file {name}");
            eprintln!("layer output {name}");
        }
        assert_eq!(original.values().collect::<std::collections::BTreeSet<_>>().len(), 28);
        assert!(original.iter().all(|(p, d)| first.get(p) == Some(d)));
        if !layered {
            assert_eq!(first.len(), 28);
        }
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(waves(), first);
        open(&mut app, other.clone());
        drums.sync_on_document_open(&mut app);
        for restart in [false, true] {
            if restart {
                app = Application::headless_with_projects(data.clone());
                drums = DrumView::for_editor();
            }
            open(&mut app, chart.clone());
            drums.sync_on_document_open(&mut app);
            assert_eq!(voices(&app), expected);
            assert_eq!(full_audio(&app), audio);
            let visible = drums.build_view(&app, true).unwrap().drum_rows.unwrap();
            let extra: Vec<_> =
                visible.iter().filter(|r| r.drum_row_index.is_none()).map(|r| &app.document().unwrap().composer.lanes[r.row.unwrap()]).collect();
            assert_eq!(visible.len(), 28, "extra rows {extra:?}");
            assert!(extra.is_empty());
            for (row, line) in visible.iter().zip(fs::read_to_string(seed.join("kit.csv")).unwrap().lines().skip(1)) {
                let cols = line.split(',').collect::<Vec<_>>();
                assert_eq!(row.name.as_deref(), Some(cols[0]));
                assert_eq!(row.midi_note, Some(cols[1].parse().unwrap()));
                let id = &app.document().unwrap().composer.lanes[row.row.unwrap()];
                assert_eq!(crate::lane_name(id), cols[2].trim_end_matches(".wav"));
            }
        }
        if layered {
            app.command("selectAll");
            app.selection_volume(-5, true);
            let edited = voices(&app);
            assert_ne!(edited, expected);
            // Simulate exit after the worker commits but before the UI can
            // write session settings or start cleanup.
            app.review_save();
            wait(&mut app);
            let pending = app.save_export.pending_save_review.take().unwrap();
            assert!(matches!(pending.finish(&|| false), crate::JobResult::Save { result: Ok(_), .. }));
            for _ in 0..2 {
                app = Application::headless_with_projects(data.clone());
                drums = DrumView::for_editor();
                open(&mut app, chart.clone());
                drums.sync_on_document_open(&mut app);
                assert_eq!(voices(&app), edited);
                let visible = drums.build_view(&app, true).unwrap().drum_rows.unwrap();
                assert_eq!(visible.len(), 28, "retired layer outputs became rows");
                assert!(drums.build_view(&app, true).unwrap().drum_view.rows.iter().all(|row| row.merged_lane_keys.is_empty()));
                save_through_summary(&mut app, scratch.path("backups"));
            }
        }
        assert_eq!(fs::read(&other).unwrap(), fs::read(seed.join("map").join(other.file_name().unwrap())).unwrap());
    }
}
