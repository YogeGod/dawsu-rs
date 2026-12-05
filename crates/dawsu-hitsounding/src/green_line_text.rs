//! Text for a green line that dawsu! adds: the slider velocity, meter and effects already in force
//! at its time, and the osu! time format. Shared by compile and the volume-curve rasterizer.
//!
//! `time` is lazer time (raw file time plus `offset`, see `lazer::control_points::offset_for`).

use dawsu_osu_format::{OsuFile, TimingPoint};

/// The parsed timing points at the latest time at or before `time`, ordered red-before-green
/// (preserving file order within each kind, matching osu!lazer R7).
pub(crate) fn points_at_or_before(trial: &OsuFile, offset: f64, time: f64) -> Vec<TimingPoint> {
    let points = trial.timing_points();
    let latest = points
        .iter()
        .map(|t| t.time() + offset)
        .filter(|t| *t <= time)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut at_latest: Vec<_> = points
        .into_iter()
        .filter(|t| t.time() + offset == latest)
        .collect();
    at_latest.sort_by_key(|a| std::cmp::Reverse(a.uninherited()));
    at_latest
}

/// The beat length that keeps the slider velocity in force at `time`: the green line there,
/// or -100 (velocity 1) after a red line or before any line.
pub(crate) fn beat_length_text(trial: &OsuFile, offset: f64, time: f64) -> String {
    let at_latest = points_at_or_before(trial, offset, time);
    at_latest
        .iter()
        .rev()
        .find(|tp| !tp.uninherited())
        .map(|tp| time_text(tp.beat_length()))
        .unwrap_or_else(|| "-100".to_string())
}

pub(crate) fn meter_and_effects(trial: &OsuFile, offset: f64, time: f64) -> (String, String) {
    let at_latest = points_at_or_before(trial, offset, time);
    let last = at_latest.last();
    let meter = last
        .and_then(|tp| tp.meter())
        .unwrap_or(4)
        .to_string();
    let effects = last
        .and_then(|tp| tp.effects())
        .unwrap_or(0)
        .to_string();
    (meter, effects)
}

pub(crate) fn time_text(ms: f64) -> String {
    if ms.fract() == 0.0 && ms.abs() < 1e15 { format!("{}", ms as i64) } else { format!("{ms}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(timing: &str) -> OsuFile {
        let raw = format!(
            "osu file format v14\r\n\r\n[General]\r\nMode: 0\r\n\r\n[TimingPoints]\r\n{timing}\r\n\r\n[HitObjects]\r\n256,192,1500,1,0,0:0:0:0:\r\n"
        );
        OsuFile::read(raw.into_bytes()).file
    }

    /// Builds a green line as compile does: in-force velocity, meter and effects, own volume.
    fn line(trial: &OsuFile, offset: f64, time: f64, volume: i32) -> String {
        let (meter, effects) = meter_and_effects(trial, offset, time);
        format!("{},{},{meter},1,0,{volume},0,{effects}", time_text(time - offset), beat_length_text(trial, offset, time))
    }

    #[test]
    fn green_line_text_copies_meter_effects_and_velocity_in_force() {
        // A 3/4 red line, then a kiai green line at velocity 2 (beat length -50).
        let mut trial = file("0,500,3,1,0,100,1,0\r\n1000,-50,3,1,0,70,0,1");
        assert_eq!(beat_length_text(&trial, 0.0, 1500.0), "-50");
        assert_eq!(meter_and_effects(&trial, 0.0, 1500.0), ("3".to_string(), "1".to_string()));
        let text = line(&trial, 0.0, 1500.0, 40);
        assert_eq!(text, "1500,-50,3,1,0,40,0,1");
        trial.insert_green_line(&text);
        let added = trial.timing_points().into_iter().find(|tp| tp.time() == 1500.0).expect("the added line");
        assert!(!added.uninherited());
        assert_eq!(added.beat_length(), -50.0);
        assert_eq!(added.meter(), Some(3));
        assert_eq!(added.effects(), Some(1));
        assert_eq!(added.volume(), Some(40));

        // After a red line alone: velocity 1, and the red line's meter and effects.
        let red_only = file("0,500,3,1,0,100,1,1");
        assert_eq!(line(&red_only, 0.0, 200.0, 50), "200,-100,3,1,0,50,0,1");
        // Before any line: velocity 1, meter 4, no effects.
        assert_eq!(line(&red_only, 0.0, -10.0, 50), "-10,-100,4,1,0,50,0,0");

        // A red and a green line on one time: the green line is read last, as osu!lazer does.
        let pair = file("0,500,3,1,0,100,1,0\r\n0,-25,5,1,0,80,0,1");
        assert_eq!(beat_length_text(&pair, 0.0, 10.0), "-25");
        assert_eq!(meter_and_effects(&pair, 0.0, 10.0), ("5".to_string(), "1".to_string()));
        // The same pair with the green line listed first: only the red-before-green sort (lazer
        // R7) keeps the green line last, so file order alone cannot pass this case.
        let green_first = file("0,-25,5,1,0,80,0,1\r\n0,500,3,1,0,100,1,0");
        let order: Vec<bool> = points_at_or_before(&green_first, 0.0, 10.0).iter().map(|t| t.uninherited()).collect();
        assert_eq!(order, [true, false], "red before green");
        assert_eq!(beat_length_text(&green_first, 0.0, 10.0), "-25");
        assert_eq!(meter_and_effects(&green_first, 0.0, 10.0), ("5".to_string(), "1".to_string()));

        // The format offset shifts lazer time against raw time in both directions.
        assert_eq!(beat_length_text(&trial, 24.0, 1023.0), "-100", "raw 999 is before the green line");
        assert_eq!(beat_length_text(&trial, 24.0, 1024.0), "-50");
        assert_eq!(line(&trial, 24.0, 1524.0, 40), "1500,-50,3,1,0,40,0,1");
        assert_eq!(time_text(1500.5), "1500.5");
    }
}
