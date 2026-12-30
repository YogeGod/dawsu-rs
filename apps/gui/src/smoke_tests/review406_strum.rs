use super::*;

#[test]
fn review406_keep_strum_on_second_key_of_chord() {
    let scratch = Scratch::new("review406-strum-target");
    let mut h = setup(&scratch, 29);
    let n = h.state_mut();
    let id = n.roll.track_id().unwrap();
    for i in (1..4).rev() {
        assert!(n.roll.send(&mut n.app, json!({"kind":"move_note","trackId":id,"noteIndex":i,"startMs":1000+i*12})));
    }
    // The first voice is already mapped to the hold, not the simultaneous circle.
    assert!(n.roll.send(&mut n.app, json!({"kind":"performance","trackId":id,"action":"assign","indices":[0],"keys":[1]})));
    n.roll.selected_notes = (0..4).collect();
    h.run_steps(3);
    perform(&mut h, "Keep strum");
    let groups = h.state().roll.summary.as_ref().unwrap().performance["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["key"], 1);
    assert_eq!(groups[0]["notes"], json!([[60, 0., 78, 0, 400.], [64, 12., 64, 1, 365.], [67, 24., 53, 2, 330.], [72, 36., 88, 3, 300.]]));
}

#[test]
fn review406_choose_strum_destination_independently_of_split() {
    let scratch = Scratch::new("review406-strum-choice");
    let mut h = setup(&scratch, 29);
    perform(&mut h, "Key 4");
    perform(&mut h, "Keep strum");
    let groups = h.state().roll.summary.as_ref().unwrap().performance["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["key"], 1);
    assert_eq!(groups[0]["notes"].as_array().unwrap().len(), 4);
}
