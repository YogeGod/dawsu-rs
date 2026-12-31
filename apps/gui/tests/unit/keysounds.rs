use super::*;

/// Recorded from the originals (lib/midi.js, lib/rollPaint.js, lib/rollSnap.js, lib/keysounds.js)
/// run in Node, 2026-11-30.
fn cases() -> Value {
    serde_json::from_str(include_str!("../../src/cases/keysounds.json")).unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn note(v: &Value) -> Note {
    Note {
        index: v["index"].as_u64().unwrap() as usize,
        start_ms: f(&v["startMs"]),
        end_ms: f(&v["endMs"]),
        pitch: v["pitch"].as_u64().unwrap() as u8,
        velocity: v["velocity"].as_u64().unwrap() as u8,
        ..Note::default()
    }
}

fn roll(v: &Value) -> RollAxis {
    RollAxis {
        top: f(&v["top"]),
        height: f(&v["height"]),
        row_height: f(&v["rowHeight"]),
        scroll_y: f(&v["scrollY"]),
        pitches: v["pitches"].as_array().unwrap().iter().map(|p| p.as_u64().unwrap() as u8).collect(),
    }
}

fn scene(v: &Value) -> SnapScene {
    SnapScene {
        snap: v["snap"].as_bool().unwrap(),
        objects: v["snapMode"] == "objects",
        beats: v["beats"].as_u64().unwrap() as u32,
        divisor: v["divisor"].as_u64().unwrap() as u32,
        sections: v["sections"].as_array().unwrap().iter().map(|s| (f(&s[0]), f(&s[1]))).collect(),
        moments: v["moments"].as_array().unwrap().iter().map(|m| (f(&m[0]), m[2].as_bool().unwrap())).collect(),
    }
}

/// Two payloads are the same action with the same numbers (a JS 1125 equals a Rust 1125.0).
fn same(a: &Option<Value>, b: &Value) -> bool {
    match a {
        None => b.is_null(),
        Some(a) => {
            let (a, b) = (a.as_object().unwrap(), b.as_object().unwrap());
            a.len() == b.len()
                && a.iter().all(|(k, v)| match (v.as_f64(), b[k].as_f64()) {
                    (Some(x), Some(y)) => x == y,
                    _ => *v == b[k],
                })
        }
    }
}

#[test]
fn scales_pitches_and_colours_match_the_js() {
    let c = cases();
    for m in c["masks"].as_array().unwrap() {
        assert_eq!(u64::from(scale_pitch_mask(f(&m[0]), m[1].as_str().unwrap())), m[2].as_u64().unwrap(), "{m}");
    }
    for n in c["names"].as_array().unwrap() {
        let pitch = n[0].as_u64().unwrap() as u8;
        assert_eq!(pitch_name(pitch), n[1].as_str().unwrap());
        assert_eq!(is_black_key(pitch), n[2].as_bool().unwrap());
    }
    for v in c["colours"].as_array().unwrap() {
        assert_eq!(format!("hsl({}, 85%, 62%)", velocity_hue(f(&v[0]))), v[1].as_str().unwrap());
    }
    for v in c["velocityAtY"].as_array().unwrap() {
        assert_eq!(u64::from(velocity_at_y(f(&v[0]), f(&v[1]))), v[2].as_u64().unwrap(), "{v}");
    }
    for w in c["wheels"].as_array().unwrap() {
        let e = &w[0];
        let key = |k: &str| e[k].as_bool().unwrap_or(false);
        assert_eq!(roll_wheel_action(f(&e["deltaY"]), key("ctrlKey"), key("shiftKey"), key("altKey"), key("metaKey")), w[1].as_str(), "{e}");
    }
}

#[test]
fn roll_geometry_matches_the_js() {
    let c = cases();
    let notes: Vec<Note> = c["notes"].as_array().unwrap().iter().map(note).collect();
    let views: Vec<TimeAxis> = c["views"].as_array().unwrap().iter().map(|v| TimeAxis { start: f(&v["start"]), zoom: f(&v["zoom"]) }).collect();
    let rolls: Vec<RollAxis> = c["rolls"].as_array().unwrap().iter().map(roll).collect();
    let at = |v: &Value| (views[v[0].as_u64().unwrap() as usize], &rolls[v[1].as_u64().unwrap() as usize]);
    for r in c["rects"].as_array().unwrap() {
        let (view, roll) = at(r);
        match note_rect(&notes[r[2].as_u64().unwrap() as usize], view, roll) {
            None => assert!(r[3].is_null(), "{r}"),
            Some(b) => assert_eq!([b.x, b.y, b.w, b.h], [f(&r[3]["x"]), f(&r[3]["y"]), f(&r[3]["w"]), f(&r[3]["h"])], "{r}"),
        }
    }
    for p in c["points"].as_array().unwrap() {
        let (view, roll) = at(p);
        let (ms, pitch) = point_at(f(&p[2]), f(&p[3]), view, roll);
        assert_eq!((ms, u64::from(pitch)), (f(&p[4]["ms"]), p[4]["pitch"].as_u64().unwrap()), "{p}");
    }
    for h in c["hits"].as_array().unwrap() {
        let (view, roll) = at(h);
        let want = (!h[4].is_null()).then(|| (h[4][0].as_u64().unwrap() as usize, h[4][1].as_bool().unwrap()));
        assert_eq!(hit_test(&notes, f(&h[2]), f(&h[3]), view, roll), want, "{h}");
    }
    for (roll, r) in rolls.iter().zip(c["rows"].as_array().unwrap()) {
        let (first, last) = visible_rows(roll);
        assert_eq!((first as i64, last, max_scroll_y(roll)), (r[0][0].as_i64().unwrap(), r[0][1].as_i64().unwrap(), f(&r[1])));
    }
}

#[test]
fn snap_and_drags_match_the_js() {
    let c = cases();
    let scenes: std::collections::HashMap<String, SnapScene> = c["scenes"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), scene(v))).collect();
    for p in c["place"].as_array().unwrap() {
        let (start, length) = scenes[p[0].as_str().unwrap()].place_note(f(&p[1]));
        assert_eq!((start, length), (f(&p[2]["startMs"]), f(&p[2]["lengthMs"])), "{p}");
    }
    for p in c["nearest"].as_array().unwrap() {
        assert_eq!(scenes[p[0].as_str().unwrap()].nearest(f(&p[1])), f(&p[2]), "{p}");
    }
    for p in c["minLen"].as_array().unwrap() {
        assert_eq!(scenes[p[0].as_str().unwrap()].min_length(f(&p[1])), f(&p[2]), "{p}");
    }
    for e in c["ends"].as_array().unwrap() {
        let got = scenes[e[0].as_str().unwrap()].draw_end(f(&e[1]), f(&e[2]), f(&e[3]), e[4].as_bool().unwrap());
        assert_eq!(got, f(&e[5]), "{e}");
    }
    let notes: Vec<Note> = c["notes"].as_array().unwrap().iter().map(note).collect();
    let folded = roll(&c["rolls"][1]).pitches;
    for d in c["drags"].as_array().unwrap() {
        let snap = scenes.get(d[0].as_str().unwrap());
        let visible = (d[1] == 1).then_some(folded.as_slice());
        let got = note_drag_payload(7, &notes[d[2].as_u64().unwrap() as usize], d[3] == "resize", f(&d[4]), f(&d[5]), visible, 0.16, 14.0, snap);
        assert!(same(&got, &d[6]), "{d} got {got:?}");
    }
}

/// `keysoundsStatus`'s three branches, as the JS reads (a SoundFont track, no instruments, the host).
#[test]
fn the_status_line_follows_the_js_branches() {
    let summary = Summary { sidecar_available: true, ..Summary::default() };
    let font = Track { is_soundfont: true, instrument: "Piano.sf2".into(), ..Track::default() };
    assert_eq!(keysounds_status(&summary, Some(&font), 0), ("SoundFont / SFZ ready · Piano.sf2".to_string(), "ready"));
    assert_eq!(keysounds_status(&summary, None, 0), (NO_PLUGINS.to_string(), "warning"));
    assert_eq!(keysounds_status(&summary, None, 2), ("VST3 host ready · no instrument loaded.".to_string(), "ready"));
    let lost = Summary { sidecar_available: false, ..Summary::default() };
    assert_eq!(keysounds_status(&lost, None, 2), ("VST3 host not found: notes preview with the built-in tone.".to_string(), ""));
}

#[test]
fn musical_typing_matches_the_js() {
    let c = cases();
    let num = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    for x in c["typingPitches"].as_array().unwrap() {
        assert_eq!(pitch_for_code(x[1].as_str().unwrap(), num(&x[0])).map(u64::from), x[2].as_u64(), "{x}");
    }
    for x in c["typingLabels"].as_array().unwrap() {
        assert_eq!(octave_label(num(&x[0])), x[1].as_str().unwrap(), "{x}");
    }
    for x in c["typingReadouts"].as_array().unwrap() {
        let t = Typing { enabled: true, base_pitch: x[0]["basePitch"].as_u64().unwrap_or(60) as u8, velocity: x[0]["velocity"].as_u64().unwrap_or(100) as u8 };
        assert_eq!(typing_readout(&t), x[1].as_str().unwrap(), "{x}");
    }
    for run in c["typingRuns"].as_array().unwrap() {
        let mut state = Typing { enabled: true, ..Typing::default() };
        let mut held = Vec::new();
        for step in run.as_array().unwrap() {
            let code = step[0].as_str().unwrap();
            if step[1] == "up" {
                assert_eq!(typing_key_up(&mut held, code), step[2].as_bool().unwrap(), "{step}");
                continue;
            }
            let key = |k: &str| step[1][k].as_bool().unwrap_or(false);
            let got = typing_key_down(&mut state, &mut held, code, key("ctrlKey"), key("metaKey"), key("altKey"), key("repeat"));
            let want = &step[2];
            let as_js = match got {
                None => ("null".to_string(), None, None, None),
                Some(TypingAction::Off) => ("off".into(), None, None, None),
                Some(TypingAction::Octave(b)) => ("octave".into(), None, None, Some(b)),
                Some(TypingAction::Velocity(v)) => ("velocity".into(), None, Some(v), None),
                Some(TypingAction::Note(p, v)) => ("note".into(), Some(p), Some(v), None),
                Some(TypingAction::Repeat(p, v)) => ("repeat".into(), Some(p), Some(v), None),
            };
            let action = want["action"].as_str().unwrap_or("null").to_string();
            let opt = |k: &str| want[k].as_u64().map(|n| n as u8);
            assert_eq!(as_js, (action, opt("pitch"), opt("velocity"), opt("basePitch")), "{step}");
            let s = &want["state"];
            assert_eq!(
                (state.enabled, u64::from(state.base_pitch), u64::from(state.velocity)),
                (s["enabled"].as_bool().unwrap(), s["basePitch"].as_u64().unwrap(), s["velocity"].as_u64().unwrap()),
                "{step}"
            );
        }
    }
    for x in c["typingRecords"].as_array().unwrap() {
        assert_eq!(typed_note_records(x[0].as_bool().unwrap(), x[1].as_bool().unwrap(), x[2].as_u64()), x[3].as_bool().unwrap(), "{x}");
    }
}

#[test]
fn generate_is_off_as_in_the_js() {
    for x in cases()["generateOff"].as_array().unwrap() {
        assert_eq!(generate_is_off(x["anyNotes"].as_bool().unwrap(), x["loading"].as_bool().unwrap()), x["off"].as_bool().unwrap(), "{x}");
    }
}

#[test]
fn velocity_ramps_match_the_js() {
    let c = cases();
    for x in c["rampSamples"].as_array().unwrap() {
        let got = sample_velocity_ramp(f(&x[0]), f(&x[1]), f(&x[2]), f(&x[3]), f(&x[4]), f(&x[5]));
        assert_eq!(got.map(u64::from), x[6].as_u64(), "{x}");
    }
    let key = |e: &Value, k: &str| e[k].as_bool().unwrap_or(false);
    for x in c["rampCurves"].as_array().unwrap() {
        assert_eq!(ramp_curve(key(&x[0], "altKey"), key(&x[0], "ctrlKey"), f(&x[1])), f(&x[2]), "{x}");
    }
    for x in c["rampMoves"].as_array().unwrap() {
        let got = ramp_move(f(&x[0]["curve"]), f(&x[0]["keys"]), key(&x[1], "altKey"), key(&x[1], "ctrlKey"));
        assert_eq!(got, (f(&x[2]["curve"]), f(&x[2]["keys"])), "{x}");
    }
    for x in c["rampBends"].as_array().unwrap() {
        assert_eq!(ramp_bend(f(&x[0]), f(&x[1])), f(&x[2]), "{x}");
    }
}

#[test]
fn text_helpers_match_the_js() {
    let c = cases();
    let notes: Vec<Note> = c["notes"].as_array().unwrap().iter().map(note).collect();
    for x in c["finds"].as_array().unwrap() {
        assert_eq!(find_note_index(&notes, f(&x[0]), x[1].as_u64().unwrap() as u8).map(|i| i as u64), x[2].as_u64(), "{x}");
    }
    for x in c["afterDelete"].as_array().unwrap() {
        let deleted: Vec<usize> = x[1].as_array().unwrap().iter().map(|d| d.as_u64().unwrap() as usize).collect();
        assert_eq!(selection_after_delete(x[0].as_u64().map(|s| s as usize), &deleted).map(|s| s as u64), x[2].as_u64(), "{x}");
    }
    for x in c["captions"].as_array().unwrap() {
        let track = (!x[0].is_null()).then(|| Track {
            instrument: x[0]["instrument"].as_str().unwrap_or("").into(),
            note_count: x[0]["noteCount"].as_u64().unwrap_or(0) as usize,
            ..Track::default()
        });
        assert_eq!(track_caption(track.as_ref()), x[1].as_str().unwrap(), "{x}");
    }
    for x in c["hints"].as_array().unwrap() {
        assert_eq!(empty_roll_hint(x[0].as_str().unwrap_or(""), x[1].as_str()), x[2].as_str().unwrap(), "{x}");
    }
    for x in c["sidecars"].as_array().unwrap().iter().skip(1) {
        let summary = Summary {
            sidecar_available: x[0]["sidecarAvailable"].as_bool().unwrap(),
            loaded_plugins: x[0]["loadedPlugins"].as_array().unwrap().clone(),
            ..Summary::default()
        };
        assert_eq!(sidecar_status(&summary), x[1].as_str().unwrap(), "{x}");
    }
}

#[test]
fn is_track_vst3_active_matches_by_uid_or_path() {
    let by_uid = Track { has_vst3: true, vst3_uid: Some("uid-1".into()), vst3_path: Some("/a.vst3".into()), ..Track::default() };
    assert!(is_track_vst3_active(Some(&by_uid), "uid-1", "/other.vst3"));
    assert!(!is_track_vst3_active(Some(&by_uid), "uid-2", "/a.vst3"));

    let by_path = Track { has_vst3: true, vst3_uid: None, vst3_path: Some("/a.vst3".into()), ..Track::default() };
    assert!(is_track_vst3_active(Some(&by_path), "any", "/a.vst3"));
    assert!(!is_track_vst3_active(Some(&by_path), "any", "/b.vst3"));

    let nameless = Track { has_vst3: true, vst3_uid: None, vst3_path: None, ..Track::default() };
    assert!(!is_track_vst3_active(Some(&nameless), "uid-x", ""));

    let unloaded = Track { has_vst3: false, vst3_uid: Some("uid-1".into()), ..Track::default() };
    assert!(!is_track_vst3_active(Some(&unloaded), "uid-1", "/a.vst3"));
    assert!(!is_track_vst3_active(None, "uid-1", "/a.vst3"));
}
