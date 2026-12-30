use crate::{Application, tests::open_text};
use dawsu_foundation::SampleIdentity;
use dawsu_test_support::Scratch;

fn slider_with_loose_hits(scratch: &Scratch, times: &[f64]) -> Application {
    let map = concat!(
        "osu file format v14\n[General]\nMode:0\n",
        "[Difficulty]\nSliderMultiplier:1\nSliderTickRate:1\n",
        "[TimingPoints]\n0,500,4,1,0,80,1,0\n",
        "[HitObjects]\n100,100,1000,2,0,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\n",
    );
    let (mut app, _) = open_text(scratch, "Slider.osu", map);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    for &ms in times {
        composer.add(ms, SampleIdentity::File("loose.wav".into()), 80, 0.);
    }
    app
}

#[test]
fn review406_slider_steps_after_earlier_loose_hits() {
    let scratch = Scratch::new("review406-slider");
    let mut app = slider_with_loose_hits(&scratch, &[200., 300.]);
    assert_eq!(app.select_song_object(0, false), Some(1000.));
    assert_eq!(app.go_to_slider_part(0), Some(1000.));
    assert_eq!(app.slider_part_node(), Some((0, 0)));
    assert_eq!(app.step_slider_part(1), Some(2000.));
    assert_eq!(app.slider_part_node(), Some((0, 1)));
    assert_eq!(app.step_slider_part(-1), Some(1000.));
}

#[test]
fn review406_nearby_mix_hits_finds_loose_hit_appended_after_slider_tail() {
    let scratch = Scratch::new("review406-nearby");
    let app = slider_with_loose_hits(&scratch, &[1500.]);
    let drawn = app.selected_mix_hit().unwrap();
    let nearby = app.nearby_mix_hits(1500.);
    assert_eq!(nearby.len(), 1);
    assert_eq!(nearby[0].ms, 1500.);
    assert_eq!(nearby[0].key, drawn.key);
}

#[test]
fn review406_nearby_window_keeps_collisions_in_id_order_and_refreshes_on_undo() {
    let scratch = Scratch::new("review406-window");
    let mut app = slider_with_loose_hits(&scratch, &[1541., 1540., 1419., 1420., 1500.]);
    let original = app.selected_mix_hit().unwrap().key;
    let before = app.nearby_mix_hits(1500.);
    assert_eq!(before.iter().map(|hit| hit.ms).collect::<Vec<_>>(), [1420., 1500., 1540.]);
    let mut duplicate = original.clone();
    app.doc_session.document.as_mut().unwrap().composer.apply("Same time", |hits| {
        let id = hits.add_moment(dawsu_foundation::SongTime::from_ms(1500.), 80);
        duplicate.moment = id.0;
        hits.add_hit(id, duplicate.lane.clone());
    });
    let keys = |app: &Application| app.nearby_mix_hits(1500.).into_iter().map(|hit| hit.key).collect::<Vec<_>>();
    assert_eq!(keys(&app), [before[0].key.clone(), original, duplicate, before[2].key.clone()]);
    app.doc_session.document.as_mut().unwrap().composer.undo();
    assert_eq!(keys(&app), before.into_iter().map(|hit| hit.key).collect::<Vec<_>>());
}
