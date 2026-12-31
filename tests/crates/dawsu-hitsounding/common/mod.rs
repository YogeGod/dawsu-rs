//! Set-up that several test files of this crate share. Each of them takes only a part of it.
#![allow(dead_code)]

use dawsu_hitsounding::copy::{CopyOptions, CopyOutcome, TargetOutcome, TargetPlan, copy_hitsounds};
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_osu_format::OsuFile;

pub fn read(bytes: &[u8]) -> OsuFile {
    OsuFile::read(bytes.to_vec()).file
}

/// A map in the Normal set at 60 %, with custom index 1.
pub fn map(objects: &str) -> OsuFile {
    map_with("osu file format v14", "Normal", "0,500,4,2,1,60,1,0", objects)
}

pub fn map_with(header: &str, sample_set: &str, timing: &str, objects: &str) -> OsuFile {
    read(format!("{header}\r\n\r\n[General]\r\nSampleSet: {sample_set}\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n{timing}\r\n\r\n[HitObjects]\r\n{objects}\r\n").as_bytes())
}

/// The hitsounds of a map whose folder holds no samples.
pub fn dec(file: &OsuFile) -> Hitsounds {
    dec_with(file, &[])
}

pub fn dec_with(file: &OsuFile, folder: &[String]) -> Hitsounds {
    match decompile(file, folder, &|| false, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
        other => panic!("expected hitsounds, got {other:?}"),
    }
}

/// The plan of a copy from `source` to one `target`, in a folder without samples.
pub fn plan(source: &OsuFile, target: &OsuFile, options: &CopyOptions) -> TargetPlan {
    plan_in(source, target, &[], options)
}

pub fn plan_in(source: &OsuFile, target: &OsuFile, folder: &[String], options: &CopyOptions) -> TargetPlan {
    plan_hits(&dec_with(source, folder), source, target, folder, options)
}

/// As [`plan_in`], with `hits` in place of what `source` plays.
pub fn plan_hits(hits: &Hitsounds, source: &OsuFile, target: &OsuFile, folder: &[String], options: &CopyOptions) -> TargetPlan {
    match copy_hitsounds(hits, source, std::slice::from_ref(target), folder, options, &|| false, &mut |_, _| {}) {
        CopyOutcome::Targets(mut outcomes) => match outcomes.remove(0) {
            TargetOutcome::Planned(plan) => *plan,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The volume curve of a rasterizer case, by the name of its map in `tests/fixtures/oracle-cases/`.
/// `volume_raster.rs` writes the map with it, and `oracle.rs` compares what lazer plays with it.
pub fn raster_curve(name: &str) -> VolumeEnvelope {
    let pt = |time_ms, volume, curve| VolumePoint { time_ms, volume, curve };
    VolumeEnvelope::new(match name {
        "raster-ramp-circles" => vec![pt(1000, 100, CurveKind::Linear), pt(1700, 40, CurveKind::Step)],
        "raster-slider-tail-mute" => vec![pt(900, 50, CurveKind::Step), pt(2000, 50, CurveKind::Step)],
        "raster-red-in-span" => vec![pt(1000, 100, CurveKind::Linear), pt(1900, 40, CurveKind::Step)],
        "raster-own-volume-circles" => vec![pt(900, 90, CurveKind::Linear), pt(2000, 30, CurveKind::Step)],
        "raster-before-first-red" => vec![pt(400, 30, CurveKind::Linear), pt(1600, 90, CurveKind::Step)],
        other => panic!("no curve for {other}"),
    })
}
