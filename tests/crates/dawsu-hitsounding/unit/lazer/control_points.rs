use super::*;

fn points(text: &str) -> ControlPoints {
    let read = OsuFile::read(format!("osu file format v14\r\n\r\n[TimingPoints]\r\n{text}").into_bytes());
    ControlPoints::from_file(&read.file)
}

#[test]
fn timing_lines_give_the_speed_volume_and_time_of_lazer() {
    // Before the first green line the velocity is 1.
    let cp = points("1345,375,4,2,1,60,1,0\r\n1345,-166.666666666667,4,2,1,60,0,0\r\n");
    assert_eq!(cp.difficulty_point_at(1002.0).slider_velocity, 1.0);
    assert!((cp.difficulty_point_at(1345.0).slider_velocity - 0.6).abs() < 1e-9, "the green line beside the red line wins");
    assert_eq!(cp.timing_point_at(1002.0).beat_length, 375.0, "the first red line reaches back");

    // A red line sets it back to 1.
    // lazer's own test: osu.Game.Tests/Resources/timingpoint-speedmultiplier-reset.osu
    let cp = points("0,-200,4,1,0,100,0,0\r\n2000,100,1,1,0,100,1,0\r\n");
    assert_eq!(cp.difficulty_point_at(0.0).slider_velocity, 0.5);
    assert_eq!(cp.difficulty_point_at(2000.0).slider_velocity, 1.0);

    // Of two red lines at one time the earlier wins, of two green lines the later.
    let cp = points("0,500,4,1,0,100,1,0\r\n0,250,4,1,0,100,1,0\r\n1000,-50,4,1,0,100,0,0\r\n1000,-200,4,1,0,100,0,0\r\n");
    assert_eq!(cp.timing_point_at(0.0).beat_length, 500.0);
    assert_eq!(cp.difficulty_point_at(1000.0).slider_velocity, 0.5);

    // Volume and sample set.
    let cp = points("0,500,4,2,3,150,1,0\r\n1000,-100,4,7,0,40,0,0\r\n");
    let first = cp.sample_point_at(-50.0).unwrap();
    assert_eq!((first.bank.as_str(), first.volume, first.custom_sample_bank), ("soft", 100, 3));
    assert_eq!(cp.sample_point_at(1000.0).unwrap().bank, "7", "an unknown sample set keeps its number as lazer's bank name");

    // Files before version 5 play 24 ms later.
    let read = OsuFile::read(b"osu file format v4\r\n\r\n[TimingPoints]\r\n100,500\r\n".to_vec());
    let cp = ControlPoints::from_file(&read.file);
    assert_eq!(cp.timing[0].time, 124.0);
}
