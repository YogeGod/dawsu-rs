//! Copies the source's storyboard samples into a target (`CopyOptions::copy_storyboarded_samples`).

use super::{CopyMode, CopyOptions, range};
use crate::lazer::control_points::offset_for;
use crate::model::{Hitsounds, LaneSource};
use dawsu_osu_format::{OsuFile, find_case_insensitive};
use std::collections::HashSet;

/// A sample file as osu! finds it: the folder's file with that name, or with that name and
/// another extension, lower-cased with `/` (old `Canonical`).
fn canonical(folder_files: &[String], path: &str) -> String {
    let stem = |p: &str| {
        let p = p.replace('\\', "/");
        match p.rfind('.') {
            Some(dot) if !p[dot..].contains('/') => p[..dot].to_lowercase(),
            _ => p.to_lowercase(),
        }
    };
    let found = find_case_insensitive(folder_files, path).map(str::to_string).or_else(|| folder_files.iter().find(|f| stem(f) == stem(path)).cloned());
    found.unwrap_or_else(|| path.to_string()).replace('\\', "/").to_lowercase()
}

/// Storyboard samples (old app, Mapping Tools): Overwrite everything removes the target's first;
/// a source sample is skipped when a target moment within the leniency already plays its file (or,
/// stricter, whenever there is one), and never doubled.
pub(super) fn copy(source_file: &OsuFile, file: &mut OsuFile, to: &Hitsounds, target_times: &[f64], folder_files: &[String], o: &CopyOptions) {
    // osu! plays these at the time in the file and the hits of an old file later. Both have to be inside.
    let offset = offset_for(file.format_version()).max(offset_for(source_file.format_version()));
    let inside = |time: f64| range::holds(o.range, time) && range::holds(o.range, time + offset);
    let clear = o.mode == CopyMode::OverwriteEverything;
    let key = |time: f64, layer: &str, path: &str, volume: f32| (time.to_bits(), layer.to_string(), path.to_lowercase(), volume.to_bits());
    let mut existing: HashSet<(u64, String, String, u32)> = HashSet::new();
    for s in file.storyboard_samples() {
        if clear && inside(s.time) {
            let _ = file.remove_storyboard_sample(s.line);
        } else {
            existing.insert(key(s.time, &s.layer, &s.path, s.volume));
        }
    }
    for s in source_file.storyboard_samples().into_iter().filter(|s| inside(s.time)) {
        let near: Vec<usize> = (0..target_times.len()).filter(|&i| (target_times[i] - s.time).abs() <= o.leniency).collect();
        if o.ignore_whenever_hitsound && !near.is_empty() {
            continue;
        }
        if o.ignore_hitsound_satisfied_samples {
            let wanted = canonical(folder_files, &s.path);
            let playing = near.iter().any(|&i| {
                to.moments()[i].hits().any(|h| matches!(to.lane(h).map(|l| &l.source), Some(LaneSource::File(name)) if canonical(folder_files, name) == wanted))
            });
            if playing {
                continue;
            }
        }
        if !existing.insert(key(s.time, &s.layer, &s.path, s.volume)) {
            continue;
        }
        // The path field as the source writes it (old app `HitsoundCopier`), quotes and all.
        file.insert_storyboard_sample(&format!("Sample,{},{},{},{}", number(s.time), s.layer, s.raw_path, number(f64::from(s.volume))));
    }
}

/// A number with at most three decimals and no trailing zeros (.NET `0.###`).
fn number(v: f64) -> String {
    let text = format!("{:.3}", v);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_like_dotnet_s_three_decimals() {
        assert_eq!((number(1500.0), number(12.25), number(0.0004), number(80.0)), ("1500".into(), "12.25".into(), "0".into(), "80".into()));
    }
}
