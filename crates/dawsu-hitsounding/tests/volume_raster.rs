//! The volume-curve rasterizer on every save-pack map (plan P3-05 § 8.3 S1b): under a fixed test
//! curve each osu!-mode map rasterizes, passes the self-check, and rasterizes again to the same
//! bytes. Taiko, catch and mania maps are refused by design (`RasterError::UnsupportedMode`).

use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};
use dawsu_hitsounding::volume_raster::{rasterize, Raster, RasterError};
use dawsu_osu_format::OsuFile;
use dawsu_test_support::save_pack_files;

fn read(bytes: &[u8]) -> OsuFile {
    OsuFile::read(bytes.to_vec()).file
}

/// A ramp 100 -> 30 -> 80 over the middle third of the map's hit objects.
fn test_curve(file: &OsuFile) -> VolumeEnvelope {
    let times: Vec<f64> = file.hit_objects().iter().map(|o| o.time()).collect();
    let first = times.iter().copied().fold(f64::INFINITY, f64::min);
    let last = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !first.is_finite() || !last.is_finite() {
        return VolumeEnvelope::default();
    }
    let at = |k: f64| (first + (last - first) * k).round() as i64;
    let pt = |time_ms, volume, curve| VolumePoint { time_ms, volume, curve };
    VolumeEnvelope::new(vec![pt(at(1.0 / 3.0), 100, CurveKind::Linear), pt(at(0.5), 30, CurveKind::Linear), pt(at(2.0 / 3.0), 80, CurveKind::Step)])
}

/// Every save-pack map with its rasterizer result. Only taiko, catch and mania maps may be refused.
fn rasterized() -> Vec<(String, OsuFile, Result<Raster, RasterError>)> {
    let files = save_pack_files();
    assert!(!files.is_empty(), "the save pack is missing");
    files
        .into_iter()
        .map(|(name, path)| {
            let file = read(&std::fs::read(&path).unwrap_or_else(|e| panic!("{name}: {e}")));
            let result = rasterize(&file, &test_curve(&file), &[]);
            (name, file, result)
        })
        .collect()
}

#[test]
fn every_save_pack_map_rasterizes_and_self_checks() {
    let (mut osu, mut changed, mut objects_written) = (0, 0, 0);
    for (name, file, result) in rasterized() {
        match result {
            Ok(r) => {
                osu += 1;
                objects_written += r.edited_objects;
                if r.file.to_bytes() != file.to_bytes() {
                    changed += 1;
                }
                assert_eq!(r.file.hit_objects().len(), file.hit_objects().len(), "{name}");
            }
            Err(RasterError::UnsupportedMode { mode }) => assert!((1..=3).contains(&mode), "{name}: mode {mode}"),
            Err(e) => panic!("{name}: {e}"),
        }
    }
    assert!(osu > 0, "no osu!-mode map in the save pack");
    assert!(changed > 0, "the test curve changed no save-pack map");
    assert!(objects_written > 0, "the test curve wrote no own-volume object");
}

#[test]
fn every_save_pack_map_rasterizes_twice_to_identical_bytes() {
    for (name, file, result) in rasterized() {
        let Ok(once) = result else { continue };
        let reread = read(&once.file.to_bytes());
        let twice = rasterize(&reread, &test_curve(&file), &[]).unwrap_or_else(|e| panic!("{name}: second run: {e}"));
        assert_eq!(twice.file.to_bytes(), once.file.to_bytes(), "{name}");
        assert_eq!((twice.added, twice.edited_lines, twice.edited_objects), (0, 0, 0), "{name}");
    }
}
