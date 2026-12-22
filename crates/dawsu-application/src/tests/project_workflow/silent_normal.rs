use super::*;
use dawsu_hitsounding::{MomentId, Place};
use std::fs;

const MAP: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Soft\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,2,0,80,1,0\n[HitObjects]\n";

#[test]
fn silent_normal_circle_and_slider_tail_survive_restart() {
    for index in [1, 5] {
        let scratch = Scratch::new("silent-normal-reopen");
        let dir = scratch.path("map");
        fs::create_dir(&dir).unwrap();
        let path = dir.join("test [Hard].osu");
        let suffix = if index == 1 { "" } else { "5" };
        let clap = format!("drum-hitclap{suffix}.wav");
        wav(&dir.join(&clap), 4096);
        let blank = dir.join(format!("normal-hitnormal{suffix}.wav"));
        let sibling = format!("{MAP}256,192,500,1,0,2:0:{index}:0:\n");
        fs::write(dir.join("other.osu"), &sibling).unwrap();
        let untouched = "256,192,5000,1,0,0:0:0:0:";
        fs::write(&path, format!("{MAP}186,85,1000,1,0,0:0:0:0:\n256,192,2000,2,0,L|356:192,1,100,0|0,0:0|0:0,0:0:0:0:\n{untouched}\n")).unwrap();
        let lane = dawsu_hitsounding::rules::read_sample_file_name(&clap).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        app.doc_session.document.as_mut().unwrap().composer.apply("Claps", |hits| {
            let tail = hits.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap();
            for id in [0, tail] {
                hits.set_moment_state(MomentId(id), 80, [(lane.clone(), 80)]);
            }
        });
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(fs::read(&blank).unwrap(), crate::STANDARD_SILENT_WAV);
        assert!(!dir.join(format!("soft-hitnormal{suffix}.wav")).exists());
        assert_eq!(fs::read_to_string(dir.join("other.osu")).unwrap(), sibling);
        let bytes = fs::read_to_string(&path).unwrap();
        assert!(bytes.contains(untouched), "{bytes}");
        drop(app);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        let hits = app.document().unwrap().composer.hitsounds();
        let edited: Vec<_> = hits.moments().iter().filter(|m| m.has_hit(&lane)).collect();
        assert_eq!(edited.len(), 2);
        assert!(edited.iter().all(|m| m.hits().count() == 1));
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(fs::read_to_string(path).unwrap(), bytes);
    }
}

#[test]
fn silent_normal_default_preserves_saved_choice() {
    use crate::AdditionOnlyNormal::{Difficulty, Silent};
    assert_eq!(crate::ExportOptions::default().addition_only_normal, Silent);
    let mut choices = crate::ExportChoices::default();
    assert_eq!(choices.addition_only_normal, Silent);
    choices.addition_only_normal = Difficulty;
    let old: crate::ExportChoices = serde_json::from_value(serde_json::to_value(choices).unwrap()).unwrap();
    assert_eq!(old.addition_only_normal, Difficulty);
}

#[test]
fn silent_normal_thrash_circle_reuses_blank_or_avoids_a_full_index() {
    for case in ["free", "reused", "full"] {
        let scratch = Scratch::new("silent-normal-thrash");
        let dir = scratch.path("map");
        fs::create_dir(&dir).unwrap();
        let path = dir.join("test [Hard].osu");
        let blank = dir.join("soft-hitnormal5.wav");
        let clap = "drum-hitclap5.wav";
        wav(&dir.join(clap), 4096);
        wav(&dir.join("drum-hitnormal5.wav"), 4096);
        let expected = if case == "reused" { crate::sample_checks::silent_wav_44(44100, 2) } else { crate::STANDARD_SILENT_WAV.to_vec() };
        if case == "reused" {
            fs::write(&blank, &expected).unwrap();
        }
        if case == "full" {
            wav(&dir.join("SOFT-HITNORMAL5.OGG"), 4096);
            wav(&dir.join("normal-hitnormal5.wav"), 4096);
        }
        let bytes = format!("{}186,85,60039,1,0,3:0:0:0:\n", MAP.replace("4,2,0,80", "4,2,5,80"));
        fs::write(&path, bytes).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        let lane = dawsu_hitsounding::rules::read_sample_file_name(clap).unwrap();
        app.doc_session.document.as_mut().unwrap().composer.apply("Clap", |hits| hits.set_moment_state(MomentId(0), 80, [(lane.clone(), 80)]));
        save_through_summary(&mut app, scratch.path("backups"));
        let out = fs::read_to_string(&path).unwrap();
        if case == "full" {
            assert!(!blank.exists());
            let made = ledger(&app);
            assert!(made.iter().any(|name| name.contains("-hitnormal") && fs::read(dir.join(name)).unwrap() == crate::STANDARD_SILENT_WAV), "{made:?} {out}");
            assert!(made.iter().any(|name| name.contains("-hitclap")));
            continue;
        }
        assert!(out.contains("186,85,60039,1,8,2:3:0:0:"), "{out}");
        assert_eq!(fs::read(&blank).unwrap(), expected);
        assert_eq!(ledger(&app).contains(&"soft-hitnormal5.wav".into()), case == "free");
        let normal = dawsu_hitsounding::rules::read_sample_file_name("drum-hitnormal5.wav").unwrap();
        app.doc_session.document.as_mut().unwrap().composer.apply("Kick", |hits| hits.add_hit(MomentId(0), normal));
        save_through_summary(&mut app, scratch.path("backups"));
        assert!(fs::read_to_string(&path).unwrap().contains("60039,1,8,3:"));
        assert_eq!(blank.exists(), case == "reused");
        assert!(dir.join(clap).exists());
    }
}
