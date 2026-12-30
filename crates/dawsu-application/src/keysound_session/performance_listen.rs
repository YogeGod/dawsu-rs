use super::*;
use crate::keysound_ops::{scheduled_keysound_cues, settle_cue_clips};
use dawsu_audio::{AudioClip, RtBenchHarness, STRIP_HITSOUNDS, ScheduledSound};
use dawsu_keysounding::{KeysoundNote, SyncTarget, plan_generate_keysounds};

fn cue(at_ms: f64, clip: Arc<AudioClip>) -> ScheduledSound {
    ScheduledSound { at_ms, end_ms: None, clip, gain: 0.8, strip_id: STRIP_HITSOUNDS, shape: Default::default() }
}

fn save(question: &str, name: &str, cues: Vec<ScheduledSound>, seek: f64) {
    let dir = PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap()).join(question);
    std::fs::create_dir_all(&dir).unwrap();
    let mut rt = RtBenchHarness::new(48000, 2);
    let load = rt.prepare_load(None, cues, 1.);
    rt.push_prepared_load(load);
    rt.play(true);
    rt.fill(&mut [0.; 1024]);
    rt.seek(seek);
    let mut out = vec![0.; 112 * 1024];
    for block in out.as_chunks_mut::<1024>().0 {
        rt.fill(block);
    }
    let bytes = crate::sample_checks::encode_pcm16_wav(&out, 48000, 2).unwrap();
    safe_write::write_new(&dir.join(format!("{name}.wav")), &bytes).unwrap();
}

/// At 0.15 s do the three attacks collapse into one? In the separate group
/// comparison, does the first (left key) group contain a high stray voice?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn listen_mapper_keys_293032_groups() {
    let objects = "64,192,1000,1,0,0:0:0:0:\r\n448,192,1000,1,0,0:0:0:0:\r\n";
    let pitches = [48, 55, 60, 76, 83];
    for (question, keys, timing) in [("strum", [0, 0, 0, 1, 1], false), ("group", [0, 0, 1, 0, 1], true)] {
        // Solo each target in turn. The synth itself is dual mono.
        let reference = pitches
            .iter()
            .enumerate()
            .map(|(i, &pitch)| {
                let at = if i < 3 { 1000. + i as f64 * 32. } else { 1550. };
                cue(at, performance::live_clip(pitch, 14400, true))
            })
            .collect();
        save(question, "reference", reference, 850.);
        for (name, columns, keep) in [("new", [0, 0, 0, 1, 1], true), ("broken", keys, timing)] {
            let (_scratch, _, mut app) = super::tests::setup_fixture("listen-keys-groups", "0,500,4,1,0,100,1,0", objects, Application::headless_with_projects);
            let id = app.keysounds_add_track("Strings", None);
            let d = &mut app.keysound.keysounds.document;
            for (pitch, offset) in pitches.into_iter().zip([0., 32., 64., 0., 0.]) {
                d.tracks[0].notes.push(KeysoundNote::new(1000. + offset, 1300. + offset, pitch, 127));
            }
            d.paint_style(id, 900., 1400., true).unwrap();
            handle(&mut app, &json!({"kind":"performance","action":"assign","trackId":id,"indices":[0,1,2,3,4],"keys":columns,"timing":keep})).unwrap();
            let map = &app.document().unwrap().file;
            let plan = plan_generate_keysounds(&app.keysound.keysounds.document, map, "listen.osu", &ExportSettings::default());
            let targets = map.hit_objects().into_iter().map(|o| SyncTarget::Circle { line: o.line() }).collect::<Vec<_>>();
            let job = prepare_keysound_render_job(&mut app, &plan.manifest).unwrap();
            let (clips, _) = render_manifest_clips_standalone(&job, &crate::bounce_plan::BounceCancelToken::new()).unwrap();
            let cues = targets
                .iter()
                .zip([1000., 1550.])
                .map(|(target, at)| {
                    let event = plan.sync.synced.iter().find(|e| &e.target == target).unwrap();
                    let idx = plan.manifest.iter().position(|m| m.filename == event.filename).unwrap();
                    cue(at, Arc::new(AudioClip { samples: clips[idx].clone(), channels: 2, sample_rate: 48000 }))
                })
                .collect();
            save(question, name, cues, 850.);
        }
    }
}

/// After seeking inside the plucked span, does the 0.15 s note sustain like
/// the 0.70 s note instead of dying away quickly?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn listen_mapper_keys_293032_seek() {
    let objects = "64,192,1000,1,0,0:0:0:0:\r\n64,192,1550,1,0,0:0:0:0:\r\n64,192,2100,1,0,0:0:0:0:\r\n";
    save("seek", "reference", vec![cue(1550., performance::live_clip(69, 19200, true)), cue(2100., performance::live_clip(69, 19200, false))], 1400.);
    for (name, end) in [("new", 2100.), ("broken", 1550.)] {
        let (_scratch, _, mut app) = super::tests::setup_fixture("listen-keys-seek", "0,500,4,1,0,100,1,0", objects, Application::headless_with_projects);
        let id = app.keysounds_add_track("Strings", None);
        let d = &mut app.keysound.keysounds.document;
        for at in [1000., 1550., 2100.] {
            d.tracks[0].notes.push(KeysoundNote::new(at, at + 400., 69, 127));
        }
        d.paint_style(id, 1000., end, true).unwrap();
        app.keysound.keysounds_playback = true;
        settle_cue_clips(&app);
        save("seek", name, scheduled_keysound_cues(&app), 1400.);
    }
}
