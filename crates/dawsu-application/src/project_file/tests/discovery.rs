use super::*;
use crate::working_copies::{Query, scan};
use std::fs;

#[test]
fn mapper_38_titles_keep_distinct_copies_and_skip_invalid() {
    let scratch = Scratch::new("copies-by-title");
    let map = mapset(&scratch);
    let file = scratch.path("final.dawsuhs");
    Computer::new(&scratch, "here").pack(&map, &file).unwrap();
    let copy = scratch.path("final-for-real.dawsuhs");
    fs::copy(&file, &copy).unwrap();
    let bad = scratch.path("broken.dawsuhs");
    let mut data = entries(&file);
    edit(&mut data, MANIFEST, |m| m["open_difficulty"] = json!("gone.osu"));
    write_file(&bad, &data);
    let before = tree(&scratch.path(""));
    let roots = [map, file.clone(), copy, file, bad, scratch.path("gone.osu")];
    let query = Query::Title("sOnG".into());
    let found = scan(&roots, &query, RUN).unwrap();
    assert_eq!(found.rows.len(), 3);
    assert_eq!(found.skipped.len(), 2);
    assert_eq!(before, tree(&scratch.path("")));
    assert!(scan(&roots, &query, &|| true).is_err());
}

#[test]
fn mapper_40_bytes_and_storyboards_survive_renames() {
    let scratch = Scratch::new("copies-by-sound");
    let map = mapset(&scratch);
    let root = map.parent().unwrap();
    let source = scratch.path("snare.wav");
    fs::write(&source, b"original").unwrap();
    fs::write(root.join("snare.wav"), b"replaced").unwrap();
    fs::write(root.join("renamed.wav"), b"original").unwrap();
    fs::write(root.join("unused.wav"), b"original").unwrap();
    fs::write(&map, MAP_TEXT.replace("0:0:0:0:", "0:0:0:0:renamed.wav")).unwrap();
    fs::write(root.join("song.osb"), "[Events]\nSample,500,0,\"renamed.wav\",80\n").unwrap();
    let file = scratch.path("final.dawsuhs");
    Computer::new(&scratch, "here").pack(&map, &file).unwrap();
    let query = Query::Sound(source);
    let found = scan(&[map.clone(), file], &query, RUN).unwrap();
    assert_eq!(found.rows.len(), 3, "{found:?}");
    for row in &found.rows {
        assert_eq!(row.first_ms, Some(500.0), "{row:?}");
        assert!(
            (row.difficulty == "Easy" || row.details.contains("Direct"))
                && row.details.contains("Storyboard")
                && row.details.contains("Unused")
                && row.details.contains("Different"),
            "{row:?}"
        );
    }
    fs::write(root.join("renamed.wav"), b"replaced").unwrap();
    assert_eq!(scan(&[map], &query, RUN).unwrap().rows[0].first_ms, None);
}

#[test]
fn mapper_40_follows_ticks_and_slide_changes() {
    let scratch = Scratch::new("search-slider");
    let map = mapset(&scratch);
    let text = MAP_TEXT
        .replace("0,500,4,1,0,70,1,0", "0,500,4,2,2,80,1,0\r\n1700,-100,4,2,4,40,0,0")
        .replace("256,192,1000,1,0,0:0:0:0:", "256,192,1000,2,0,L|556:192,1,300");
    fs::write(&map, text).unwrap();
    for name in ["soft-sliderslide2.wav", "soft-sliderslide4.wav", "soft-slidertick2.wav"] {
        fs::write(map.with_file_name(name), name).unwrap();
    }
    for (name, time) in [("soft-sliderslide4.wav", 1700.), ("soft-slidertick2.wav", 1500.)] {
        let found = scan(std::slice::from_ref(&map), &Query::Sound(map.with_file_name(name)), RUN).unwrap();
        assert_eq!(found.rows[0].first_ms, Some(time), "{found:?}");
    }
}

#[test]
fn mapper_40_staged_overwrite_is_separate_from_exported_audio() {
    let scratch = Scratch::new("search-staged");
    let map = mapset(&scratch);
    let here = Computer::new(&scratch, "here");
    let sha256 = fill_records(&here, &map);
    let sample = map.with_file_name("clap.wav");
    fs::write(&sample, b"old").unwrap();
    fs::write(&map, MAP_TEXT.replace("0:0:0:0:", "0:0:0:0:clap.wav")).unwrap();
    here.save_session(&map, |s| s.pending_samples = Some(vec![crate::pending::PendingSample { name: "clap.wav".into(), sha256: sha256.clone() }]));
    let file = scratch.path("staged.dawsuhs");
    here.pack(&map, &file).unwrap();
    let roots = [file.clone()];
    let found = scan(&roots, &Query::Sound(sample), RUN).unwrap();
    assert_eq!(found.rows[0].first_ms, None);
    assert!(found.rows.iter().any(|r| r.details.contains("Exported file")));
    let query = Query::Sound(here.data.join("pending-samples").join(format!("{sha256}.wav")));
    let found = scan(&roots, &query, RUN).unwrap();
    assert_eq!(found.rows[0].first_ms, Some(1000.));
    assert!(found.rows[0].details.contains("Direct · staged"));
    let mut broken = entries(&file);
    broken.remove(&format!("data/pending/{sha256}.wav"));
    let missing = scratch.path("missing.dawsuhs");
    write_file(&missing, &broken);
    let found = scan(&[missing], &query, RUN).unwrap();
    assert_eq!(found.rows[0].first_ms, None);
    assert!(found.rows[0].details.contains("missing bytes"));
}

#[test]
fn mapper_38_cancel_during_archive_read() {
    let scratch = Scratch::new("search-cancel");
    let file = scratch.path("large.dawsuhs");
    write_file(&file, &BTreeMap::from([("map/large.wav".into(), vec![1; 1024 * 1024])]));
    let mut archive = ProjectArchive::open(&file, OszLimits::default()).unwrap();
    let calls = std::cell::Cell::new(0);
    assert!(
        archive
            .read_cancellable("map/large.wav", 2 << 20, &|| {
                calls.set(calls.get() + 1);
                calls.get() > 2
            })
            .is_err()
    );
    assert_eq!(calls.get(), 3);
}

#[test]
fn mapper_40_mix_requires_both_recorded_source_and_rendered_bytes() {
    use dawsu_foundation::digest::sha256_hex;
    let scratch = Scratch::new("search-layers");
    let map = mapset(&scratch);
    let text = MAP_TEXT.replace("0:0:0:0:", "0:0:0:0:mix.wav");
    fs::write(&map, &text).unwrap();
    let source = map.with_file_name("hat.wav");
    let output = map.with_file_name("mix.wav");
    fs::write(&source, b"hat").unwrap();
    fs::write(&output, b"hat plus clap").unwrap();
    let here = Computer::new(&scratch, "here");
    let record = json!({"current":{"map_digest":sha256_hex(text.as_bytes()),"moments":[{
 "object":0,"node":null,"time_bits":1000f64.to_bits(),"default_volume":70,
 "sources":[{"lane":"File|hat.wav","volume":70,"digest":sha256_hex(b"hat")}],
 "output":[{"lane":"File|mix.wav","volume":70,"digest":sha256_hex(b"hat plus clap")}]
 }] }});
    here.save_session(&map, |s| s.gain_recovery = Some(serde_json::from_value(record).unwrap()));
    let query = Query::Sound(source);
    let inspect = || crate::working_copies::scan_in(std::slice::from_ref(&map), &query, Some(&here.data), RUN).unwrap();
    let found = inspect();
    assert_eq!(found.rows[0].first_ms, Some(1000.), "{found:?}");
    assert!(found.rows[0].details.contains("Layer in mix"));
    let modified = fs::metadata(&output).unwrap().modified().unwrap();
    fs::write(&output, b"new mix bytes").unwrap();
    fs::File::options().write(true).open(&output).unwrap().set_modified(modified).unwrap();
    let found = inspect();
    assert_eq!(found.rows[0].first_ms, None);
    assert!(found.rows[0].details.contains("Unverified layer"));
}

#[test]
fn mapper_38_rejects_case_duplicate_archive_names() {
    let scratch = Scratch::new("search-duplicate");
    let file = scratch.path("duplicate.dawsuhs");
    let map = mapset(&scratch);
    Computer::new(&scratch, "here").pack(&map, &file).unwrap();
    let mut bytes = fs::read(&file).unwrap();
    let old = b"map/easy.osu";
    for i in 0..=bytes.len() - old.len() {
        if bytes[i..].starts_with(old) {
            bytes[i..i + old.len()].copy_from_slice(b"map/HARD.osu");
        }
    }
    fs::write(&file, bytes).unwrap();
    let results = scan(&[file], &Query::Title("Song".into()), RUN).unwrap();
    assert!(results.rows.is_empty());
    assert_eq!(results.skipped.len(), 1);
}

mod skipped;
