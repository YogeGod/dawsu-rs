use super::*;
use crate::smoke_tests::{open_without_window, settle_without_window};
use serde_json::Value;

/// An error is said as one; only a map of another mode gets "osu! and osu!catch maps only".
#[test]
fn an_unreadable_map_says_why_not_standard_only() {
    assert!(matches!(shown(Err("The open difficulty changed.".into())), Err(e) if e == "The open difficulty changed."));
    let unsupported = MapPreviewResult::Unsupported { path: "a.osu".into(), key: 1, unsupported: true };
    assert!(matches!(shown(Ok(unsupported)), Ok(None)));
}

/// Draws the preview once and returns how many objects its model holds.
fn objects_shown(app: &dawsu_application::Application, preview: &mut Preview) -> Option<usize> {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let _ = show(ui, app, preview, 176.0);
    });
    out.textures_delta.clear();
    match &preview.model {
        Some((_, Ok(Some(model)))) => Some(model.objects.len()),
        _ => None,
    }
}

/// The same difficulty read again from disk (File › Revert, here with a second circle in the
/// file) is asked for again, not shown from the model of the first read.
#[test]
fn a_difficulty_read_again_is_previewed_again() {
    let scratch = dawsu_test_support::Scratch::new("native-preview-generation");
    let map = scratch.path("Artist - Song (Me) [Hard].osu");
    let body = |objects: &str| {
        format!(
            "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle: Song\nArtist: Artist\nCreator: Me\nVersion: Hard\n\n\
                 [Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n\
                 [TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{objects}"
        )
    };
    std::fs::write(&map, body("256,192,1000,1,0,0:0:0:0:\n")).unwrap();
    let mut app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
    open_without_window(&mut app, map.clone());
    let generation = app.document_generation();
    let mut preview = Preview::default();
    assert_eq!(objects_shown(&app, &mut preview), Some(1), "first read");
    std::fs::write(&map, body("256,192,1000,1,0,0:0:0:0:\n100,100,2000,1,0,0:0:0:0:\n")).unwrap();
    app.revert_document();
    settle_without_window(&mut app);
    assert_ne!(app.document_generation(), generation, "read again: {:?}", app.error());
    assert_eq!(objects_shown(&app, &mut preview), Some(2), "the second read is shown, not the cached first model");
}

#[test]
fn an_osu_catch_difficulty_has_a_preview_too() {
    let scratch = dawsu_test_support::Scratch::new("native-preview-catch");
    let map = scratch.path("Rain.osu");
    std::fs::write(&map, dawsu_test_support::save_pack_bytes("synthetic/catch-fruits-juice-bananas.osu")).unwrap();
    let mut app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
    open_without_window(&mut app, map);
    let mut preview = Preview::default();
    assert!(objects_shown(&app, &mut preview).is_some_and(|objects| objects > 4), "{:?}", app.error());
    assert!(matches!(&preview.model, Some((_, Ok(Some(model)))) if model.catch));
}

fn close(a: f64, b: &Value) -> bool {
    (a - b.as_f64().unwrap()).abs() < 1e-6
}

fn model_of(v: &Value) -> Model {
    let f = |x: &Value, k: &str| x[k].as_f64().unwrap_or(0.0);
    let list = |x: &Value, k: &str| -> Vec<f64> { x[k].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect()).unwrap_or_default() };
    let objects = v["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| Object {
            kind: o["kind"].as_str().unwrap().into(),
            time: f(o, "time"),
            end: f(o, "end"),
            x: f(o, "x"),
            y: f(o, "y"),
            combo: o["combo"].as_u64().unwrap() as u32,
            colour: o["colour"].as_u64().unwrap() as usize,
            path: list(o, "path"),
            lengths: list(o, "lengths"),
            spans: o["spans"].as_u64().unwrap_or(1) as usize,
            ticks: list(o, "ticks"),
            sounds: true,
        })
        .collect();
    let colours = v["colours"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect();
    Model::new(f(v, "preempt"), f(v, "fadeIn"), f(v, "radius"), colours, objects)
}

#[test]
fn the_preview_equals_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../src/cases/map-preview.json")).unwrap();
    let model = model_of(&c["model"]);
    let point = |got: Option<(f64, f64)>, want: &Value| match got {
        Some((x, y)) => close(x, &want[0]) && close(y, &want[1]),
        None => want.is_null(),
    };
    for frame in c["frames"].as_array().unwrap() {
        let t = frame[0].as_f64().unwrap();
        let shown: Vec<u64> = frame[1].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        assert_eq!(visible(&model, t).iter().map(|&i| i as u64).collect::<Vec<_>>(), shown, "visible {t}");
        for (o, want) in model.objects.iter().zip(frame[2].as_array().unwrap()) {
            match approach(&model, o, t) {
                Some((s, a)) => assert!(close(s, &want[0][0]) && close(a, &want[0][1]), "approach {t}"),
                None => assert!(want[0].is_null(), "approach {t}"),
            }
            assert!(close(snake(&model, o, t), &want[1]), "snake {t}");
            assert!(point(ball(o, t), &want[2]), "ball {t} {:?}", ball(o, t));
            let ticks = ticks_shown(&model, o, t);
            assert_eq!(ticks.len(), want[3].as_array().unwrap().len(), "ticks {t}");
            for (k, w) in ticks.iter().zip(want[3].as_array().unwrap()) {
                assert!(close(k.0, &w[0]) && close(k.1, &w[1]) && close(k.2, &w[2]), "tick {t}");
            }
            let arrows = arrows_shown(&model, o, t);
            assert_eq!(arrows.len(), want[4].as_array().unwrap().len(), "arrows {t}");
            for (k, w) in arrows.iter().zip(want[4].as_array().unwrap()) {
                assert!(close(k.0, &w[0]) && close(k.1, &w[1]) && close(k.2, &w[2]) && close(k.3, &w[3]) && close(k.4, &w[4]), "arrows {t}");
            }
            assert!(close(piece_opacity(&model, o, t, o.time), &want[5]), "piece {t}");
            assert!(close(body_opacity(&model, o, t), &want[6]), "body {t}");
        }
        let (s, e) = follow_point_range(&model.objects, t, model.preempt);
        assert_eq!((s as u64, e as u64), (frame[3][0].as_u64().unwrap(), frame[3][1].as_u64().unwrap()), "follow {t}");
    }
    for (o, cases) in [1, 4, 5].iter().map(|&i| &model.objects[i]).zip(c["points"].as_array().unwrap()) {
        for x in cases.as_array().unwrap() {
            let d = x[0].as_f64().unwrap();
            assert!(point(Some(point_at(o, d)), &x[1]), "pointAt {d}");
            let got = path_to(o, d);
            assert_eq!(got.len(), x[2].as_array().unwrap().len(), "pathTo {d}");
            for (g, w) in got.iter().zip(x[2].as_array().unwrap()) {
                assert!(point(Some(*g), w), "pathTo {d}");
            }
        }
    }
    for x in c["fits"].as_array().unwrap() {
        let (scale, left, top) = fit(x[0].as_f64().unwrap(), x[1].as_f64().unwrap());
        assert!(close(scale, &x[2]["scale"]) && close(left, &x[2]["x"]) && close(top, &x[2]["y"]), "{x}");
    }
    for (o, want) in model.objects.iter().zip(c["colours"].as_array().unwrap()) {
        assert_eq!(combo_colour(&model, o), want.as_str().unwrap());
    }
}
