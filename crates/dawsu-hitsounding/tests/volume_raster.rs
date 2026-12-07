//! The volume-curve rasterizer on every save-pack map (plan P3-05 § 8.3 S1b): under a fixed test
//! curve each osu!-mode map rasterizes, passes the self-check, and rasterizes again to the same
//! bytes. Taiko, catch and mania maps are refused by design (`RasterError::UnsupportedMode`).

use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};
use dawsu_hitsounding::volume_raster::{Raster, RasterError, rasterize};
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

/// The five hand-made rasterizer oracle cases (plan P3-05 § 8.3 S2): `(name, timing lines, hit
/// objects, curve)`. Their rasterized outputs are committed as `tests/fixtures/oracle-cases/<name>.osu`
/// and checked against osu!lazer in `tests/oracle.rs` (`rasterized_cases_play_curve_volumes_in_lazer`,
/// which repeats each curve).
type RasterCase = (&'static str, &'static [&'static str], &'static [&'static str], VolumeEnvelope);

fn raster_cases() -> Vec<RasterCase> {
    let pt = |time_ms, volume, curve| VolumePoint { time_ms, volume, curve };
    vec![
        (
            "raster-ramp-circles",
            &["1000,500,4,1,0,80,1,0", "1250,-100,4,1,0,80,0,0"],
            &[
                "256,192,1000,1,0,0:0:0:0:",
                "256,192,1100,1,0,0:0:0:0:",
                "256,192,1200,1,0,0:0:0:0:",
                "256,192,1300,1,0,0:0:0:0:",
                "256,192,1400,1,0,0:0:0:0:",
                "256,192,1500,1,0,0:0:0:0:",
                "256,192,1600,1,0,0:0:0:0:",
                "256,192,1700,1,0,0:0:0:0:",
            ],
            VolumeEnvelope::new(vec![pt(1000, 100, CurveKind::Linear), pt(1700, 40, CurveKind::Step)]),
        ),
        (
            "raster-slider-tail-mute",
            &["1000,500,4,1,0,80,1,0", "1350,-100,4,1,0,5,0,0", "1400,-100,4,1,0,80,0,0"],
            &["256,192,1000,2,0,L|356:192,1,100", "256,192,1500,1,0,0:0:0:0:"],
            VolumeEnvelope::new(vec![pt(900, 50, CurveKind::Step), pt(2000, 50, CurveKind::Step)]),
        ),
        (
            "raster-red-in-span",
            &["1000,500,4,1,0,80,1,0", "1500,400,4,1,0,70,1,0"],
            &[
                "256,192,1000,1,0,0:0:0:0:",
                "256,192,1200,1,0,0:0:0:0:",
                "256,192,1400,1,0,0:0:0:0:",
                "256,192,1500,1,0,0:0:0:0:",
                "256,192,1700,1,0,0:0:0:0:",
                "256,192,1900,1,0,0:0:0:0:",
            ],
            VolumeEnvelope::new(vec![pt(1000, 100, CurveKind::Linear), pt(1900, 40, CurveKind::Step)]),
        ),
        (
            "raster-own-volume-circles",
            &["1000,500,4,1,0,80,1,0"],
            &[
                "256,192,1000,1,0,0:0:0:40:",
                "256,192,1200,1,2,1:2:0:70:",
                "256,192,1400,1,0,0:0:0:3:",
                "256,192,1600,1,0,0:0:0:0:",
                "256,192,3000,1,0,0:0:0:40:",
            ],
            VolumeEnvelope::new(vec![pt(900, 90, CurveKind::Linear), pt(2000, 30, CurveKind::Step)]),
        ),
        (
            "raster-before-first-red",
            &["1000,500,4,1,0,80,1,0"],
            &["256,192,500,1,0,0:0:0:0:", "256,192,700,1,0,0:0:0:0:", "256,192,1000,1,0,0:0:0:0:", "256,192,1500,1,0,0:0:0:0:"],
            VolumeEnvelope::new(vec![pt(400, 30, CurveKind::Linear), pt(1600, 90, CurveKind::Step)]),
        ),
    ]
}

/// A small osu!standard v14 map in the style of the other hand-made oracle cases (CRLF).
fn raster_case_input(name: &str, timing: &[&str], objects: &[&str]) -> Vec<u8> {
    format!(
        "osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nSampleSet: Normal\r\nMode: 0\r\n\r\n[Metadata]\r\nTitle:{name}\r\nArtist:dawsu!\r\nCreator:dawsu! tests\r\nVersion:{name}\r\n\r\n[Difficulty]\r\nHPDrainRate:5\r\nCircleSize:4\r\nOverallDifficulty:5\r\nApproachRate:9\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n{}\r\n\r\n[HitObjects]\r\n{}",
        timing.join("\r\n"),
        objects.join("\r\n")
    )
    .into_bytes()
}

/// Re-rasterizing each hand-made input gives the committed oracle input's bytes, and a second run
/// changes nothing. With `DAWSU_WRITE_RASTER_CASES` set it writes the files first (then run the
/// lazer oracle again, see tools/lazer-oracle/README.md).
#[test]
fn rasterizer_output_matches_committed_oracle_inputs() {
    let cases = raster_cases();
    assert_eq!(cases.len(), 5);
    for (name, timing, objects, curve) in cases {
        let input = raster_case_input(name, timing, objects);
        let raster = rasterize(&read(&input), &curve, &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let out = raster.file.to_bytes();
        assert_ne!(out, input, "{name}: the curve changed nothing");
        let path = dawsu_test_support::oracle_cases_dir().join(format!("{name}.osu"));
        if std::env::var_os("DAWSU_WRITE_RASTER_CASES").is_some() {
            std::fs::write(&path, &out).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
        let committed = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(committed == out, "{name}: the rasterizer's output differs from {}", path.display());
        let again = rasterize(&read(&out), &curve, &[]).unwrap_or_else(|e| panic!("{name}: second run: {e}"));
        assert_eq!(again.file.to_bytes(), out, "{name}: a second run changed the output");
    }
}
