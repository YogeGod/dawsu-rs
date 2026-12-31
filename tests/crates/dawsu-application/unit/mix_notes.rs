use super::*;
use std::path::PathBuf;

#[test]
fn warnings_go_by_time_with_untimed_ones_last_and_equal_times_in_order() {
    let times = [f64::NAN, 3000.0, 1000.0, -f64::NAN, 1000.0, -20.0];
    let mut problems: Vec<_> = (times.iter().enumerate())
        .map(|(i, &time)| OutputProblem { target: PathBuf::new(), timeline: PathBuf::new(), time, message: i.to_string(), next_step: "" })
        .collect();
    sort_by_time(&mut problems);
    let order: Vec<_> = problems.iter().map(|p| p.message.as_str()).collect();
    assert_eq!(order, ["5", "2", "4", "1", "0", "3"]);
}
