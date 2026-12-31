use super::*;

fn points(text: &str) -> ControlPoints {
    let read = OsuFile::read(format!("osu file format v14\r\n\r\n[TimingPoints]\r\n{text}").into_bytes());
    ControlPoints::from_file(&read.file)
}

#[test]
fn before_the_first_stored_difficulty_point_the_velocity_is_1() {
    let cp = points("1345,375,4,2,1,60,1,0\r\n1345,-166.666666666667,4,2,1,60,0,0\r\n");
    assert_eq!(cp.difficulty_point_at(1002.0).slider_velocity, 1.0);
    assert!((cp.difficulty_point_at(1345.0).slider_velocity - 0.6).abs() < 1e-9, "the green line beside the red line wins");
    assert_eq!(cp.timing_point_at(1002.0).beat_length, 375.0, "the first red line reaches back");
}

#[test]
fn a_red_line_resets_the_velocity_to_1() {
    // lazer's own test: osu.Game.Tests/Resources/timingpoint-speedmultiplier-reset.osu
    let cp = points("0,-200,4,1,0,100,0,0\r\n2000,100,1,1,0,100,1,0\r\n");
    assert_eq!(cp.difficulty_point_at(0.0).slider_velocity, 0.5);
    assert_eq!(cp.difficulty_point_at(2000.0).slider_velocity, 1.0);
}

#[test]
fn of_two_red_lines_at_one_time_the_earlier_wins_and_of_two_green_lines_the_later() {
    let cp = points("0,500,4,1,0,100,1,0\r\n0,250,4,1,0,100,1,0\r\n1000,-50,4,1,0,100,0,0\r\n1000,-200,4,1,0,100,0,0\r\n");
    assert_eq!(cp.timing_point_at(0.0).beat_length, 500.0);
    assert_eq!(cp.difficulty_point_at(1000.0).slider_velocity, 0.5);
}

#[test]
fn sample_points_clamp_their_volume_and_name_their_bank() {
    let cp = points("0,500,4,2,3,150,1,0\r\n1000,-100,4,7,0,40,0,0\r\n");
    let first = cp.sample_point_at(-50.0).unwrap();
    assert_eq!((first.bank.as_str(), first.volume, first.custom_sample_bank), ("soft", 100, 3));
    assert_eq!(cp.sample_point_at(1000.0).unwrap().bank, "7", "an unknown sample set keeps its number as lazer's bank name");
}

#[test]
fn files_before_v5_get_24_ms() {
    let read = OsuFile::read(b"osu file format v4\r\n\r\n[TimingPoints]\r\n100,500\r\n".to_vec());
    let cp = ControlPoints::from_file(&read.file);
    assert_eq!(cp.timing[0].time, 124.0);
}
