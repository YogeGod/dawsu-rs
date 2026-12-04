//! P3-05 S0 probe: does today's Shared Base "Scale" volume envelope compound when the same map is
//! exported twice? It prints the target's timing-line volumes before and after each Export, for
//! the OD9 follow-up. It is ignored and asserts nothing about compounding.
//!
//! Run: `cargo test -p dawsu-application --lib legacy_envelope_export_twice_compounds -- --ignored --nocapture`

use super::*;
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};

/// A red line at 100 %, a green line at 80 % and four circles; Source and Target are the same map.
const MAP: &str = "osu file format v14\r\n\r\n[General]\r\nMode: 0\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nVersion:DIFF\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n2000,-100,4,1,0,80,0,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,2,0:0:0:0:\r\n256,192,1500,1,0,0:0:0:0:\r\n256,192,2500,1,8,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n";

fn wait_preview(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.poll();
        let status = app.export_status();
        if !status.running && !status.waiting {
            return;
        }
        assert!(Instant::now() < deadline, "preview did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// One Export: preview until current, then write with backups inside the scratch folder.
fn export_once(app: &mut Application, options: &crate::ExportOptions, backups: &Path) {
    for _ in 0..20 {
        app.request_export_preview(options.clone()).unwrap();
        wait_preview(app);
        if !app.export_status().stale {
            break;
        }
    }
    let status = app.export_status();
    assert_eq!(status.error, None);
    let preview = status.preview.expect("a finished preview");
    println!("  review: {:?}", preview.plan.details);
    let id = preview.id;
    app.run_export_in(id, backups.to_path_buf()).unwrap();
    wait(app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(app.export_status().write_error, None);
}

/// The target's timing lines as `time:volume` (`r` red, `g` green) and the circles' own volumes.
fn volumes(path: &Path) -> String {
    let file = dawsu_osu_format::OsuFile::read(std::fs::read(path).unwrap()).file;
    let lines = file
        .timing_points()
        .iter()
        .map(|tp| {
            let kind = if tp.uninherited() { 'r' } else { 'g' };
            format!("{kind}{}:{}", tp.time(), tp.volume().unwrap_or(100))
        })
        .collect::<Vec<_>>()
        .join(" ");
    let own = file
        .hit_objects()
        .iter()
        .map(|obj| format!("{}:{}", obj.time(), obj.hit_sample().map_or(0, |hs| hs.volume)))
        .collect::<Vec<_>>()
        .join(" ");
    format!("lines [{lines}] own [{own}]")
}

#[test]
#[ignore = "probe for P3-05 OD9: prints volumes, run with --ignored --nocapture"]
fn legacy_envelope_export_twice_compounds() {
    let scratch = Scratch::new("volume-curve-probe");
    let source = scratch.path("Source.osu");
    let target = scratch.path("Target.osu");
    std::fs::write(&source, MAP.replace("DIFF", "Source")).unwrap();
    std::fs::write(&target, MAP.replace("DIFF", "Target")).unwrap();
    let source = source.canonicalize().unwrap();
    let target = target.canonicalize().unwrap();

    let mut app = Application::headless();
    // Shared Base, backups and receipts stay in the fixture, never in the real data folder.
    let data = scratch.path("data");
    app.data_root = data.clone();
    app.project_root = Some(data.join("projects"));
    open(&mut app, source.clone());
    let envelope = VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume: 50, curve: CurveKind::Step }]);
    app.shared_base_set_volume_envelope(None, envelope).unwrap();
    assert_eq!(app.shared_base_volume_envelope(None).points.len(), 1);
    assert!(app.export_targets().contains(&target), "{:?}", app.export_targets());

    let options = crate::ExportOptions {
        targets: vec![target.clone()],
        apply_volume_envelope: true,
        ..crate::ExportOptions::default()
    };
    let backups = scratch.path("backups");
    let before = volumes(&target);
    println!("before:   {before}");
    export_once(&mut app, &options, &backups);
    let first = volumes(&target);
    println!("export 1: {first}");
    export_once(&mut app, &options, &backups);
    let second = volumes(&target);
    println!("export 2: {second}");
    // Validity only: the envelope reached the target, so the lists above mean something.
    assert_ne!(first, before, "the first Export did not apply the envelope");
}
