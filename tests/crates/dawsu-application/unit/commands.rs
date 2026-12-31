use super::*;
use crate::drum_view::DrumRowGroups;
use dawsu_editor::keys::KeyChord;

#[test]
fn the_down_key_moves_only_hits_on_lanes_that_are_shown() {
    let scratch = dawsu_test_support::Scratch::new("down-key-hidden-lanes");
    let map = scratch.path("map.osu");
    std::fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
    let drums = DrumRowGroups {
        groups: vec![vec![3], vec![1], vec![2]],
        group_of_lane: std::collections::HashMap::from([(3, 0), (1, 1), (2, 2)]),
        ..Default::default()
    };
    // The lanes on the screen, then where the selected hits on lanes 3 and 2 are after Down.
    let cases = [
        ("no lane shown", None, vec![], [vec![3], vec![2]]),
        ("Samples", None, vec![3, 1], [vec![1], vec![2]]),
        ("Drums", Some(drums), vec![3, 1], [vec![1], vec![2]]),
    ];
    let (mut got, mut want) = (Vec::new(), Vec::new());
    for (name, groups, shown, rows) in cases {
        let mut app = Application::headless();
        app.request_open(map.clone());
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        app.set_drum_row_groups(groups);
        let doc = app.doc_session.document.as_mut().unwrap();
        let path = doc.path.clone();
        let keys = [(1500.0, 3), (2000.0, 2)].map(|(ms, row)| {
            let lane = doc.composer.lanes[row].clone();
            doc.composer.add(ms, lane, 80, 5.0);
            doc.composer.selected.primary().unwrap().clone()
        });
        doc.composer.selected.replace(keys);
        app.key_with_lane_view(KeyChord::new(Key::Down, Mods::NONE), path, shown, 5000.0);

        let composer = &app.document().unwrap().composer;
        let moments = composer.hitsounds().moments();
        let rows_at = |ms: f64| -> Vec<usize> {
            let hit = |row: &usize| moments.iter().any(|m| (m.time().ms() - ms).abs() < 1.0 && m.has_hit(&composer.lanes[*row]));
            (0..composer.lanes.len()).filter(hit).collect()
        };
        got.push((name, [rows_at(1500.0), rows_at(2000.0)]));
        want.push((name, rows));
    }
    assert_eq!(got, want);
}
