//! Save's mix files follow the osu! Ranking Criteria (owner decisions 2026-12-10): no clipping, the
//! 44-byte blank for silence, each file's own leading silence trimmed, and a warning (never a
//! refusal) for what mastering could not fix.
#![allow(clippy::disallowed_methods)] // Lists scratch mapset folders.

use super::*;
use dawsu_export::mixdown::encode_wav16;
use dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV;

const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

/// A 48 kHz stereo 1 kHz sine of `frames` frames at `level`, after `quiet` frames at 1%.
fn sound(quiet: usize, frames: usize, level: f32) -> Vec<u8> {
    let mut pcm = vec![0.01; quiet * 2];
    pcm.extend((0..frames * 2).map(|i| level * (2.0 * std::f32::consts::PI * (i / 2) as f32 / 48.0).sin()));
    encode_wav16(&pcm).unwrap()
}

fn hitnormal(set: SampleSet) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(3) }
}

/// Opens a copied map whose circle at 1000 ms holds the two hitnormal files, and saves it.
fn save_two_hitnormals(scratch: &Scratch, normal: Vec<u8>, soft: Vec<u8>) -> Application {
    let path = scratch.path("a.osu");
    std::fs::write(&path, MAP).unwrap();
    std::fs::write(scratch.path("normal-hitnormal3.wav"), normal).unwrap();
    std::fs::write(scratch.path("soft-hitnormal3.wav"), soft).unwrap();
    let mut app = Application::headless();
    app.project_root = Some(scratch.path("sessions"));
    open(&mut app, path);
    let layers = [(hitnormal(SampleSet::Normal), 70), (hitnormal(SampleSet::Soft), 70)];
    app.document.as_mut().unwrap().composer.apply("Hits", |hits| hits.set_moment_state(dawsu_hitsounding::MomentId(0), 70, layers.iter().cloned()));
    app.save_with_backups(scratch.path("backups"));
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.error.is_none(), "{:?}", app.error);
    app
}

/// Q2/Q10: a mix whose loudest part is still late after its own silence is trimmed is written,
/// with one warning at the hit that plays it.
#[test]
fn a_save_warns_about_a_late_mix_and_still_writes_it() {
    let scratch = Scratch::new("mix-late-impact-save");
    let app = save_two_hitnormals(&scratch, sound(576, 4800, 0.6), sound(576, 4800, 0.2));
    assert!(!app.is_dirty(), "the Save went through");
    let written = std::fs::read(scratch.path("a.osu")).unwrap();
    assert!(String::from_utf8_lossy(&written).contains(":2:"), "the circle plays the mix at index 2");
    let problems = app.output_problems();
    assert_eq!(problems.len(), 1, "{:?}", problems.iter().map(|p| &p.message).collect::<Vec<_>>());
    assert!(problems[0].message.contains("later than the 5 ms"), "{}", problems[0].message);
    assert_eq!(problems[0].time, 1000.0);
}

/// A role whose sounds are all silent is the official 44-byte blank, and a clipping mix is
/// written under -0.3 dBTP with the volume made up.
#[test]
fn a_save_writes_the_blank_for_silence_and_never_clips() {
    let silent = Scratch::new("mix-silent-save");
    save_two_hitnormals(&silent, encode_wav16(&[0.0; 9600]).unwrap(), STANDARD_SILENT_WAV.to_vec());
    let mixes: Vec<_> = dawsu_osu_format::list_folder(&silent.path("")).unwrap().into_iter().filter(|name| name.contains("hitnormal2")).collect();
    assert_eq!(mixes.len(), 1, "{mixes:?}");
    assert_eq!(std::fs::read(silent.path(&mixes[0])).unwrap(), STANDARD_SILENT_WAV);

    let loud = Scratch::new("mix-loud-save");
    let app = save_two_hitnormals(&loud, sound(0, 4800, 0.8), sound(0, 4800, 0.8));
    let mixes: Vec<_> = dawsu_osu_format::list_folder(&loud.path("")).unwrap().into_iter().filter(|name| name.contains("hitnormal2")).collect();
    let clip = dawsu_audio::decode(&loud.path(&mixes[0])).unwrap();
    let peak = dawsu_export::rc_master::true_peak(&clip.samples);
    assert!(peak <= dawsu_export::rc_master::WAV_CEILING + 1.0e-3, "true peak {peak}");
    let saved = Document::read(&loud.path("a.osu")).unwrap();
    assert_eq!(saved.composer.hitsounds().moments()[0].volume(), 100, "70 / s is over 100, so the volume caps");
    assert!(app.output_problems().iter().any(|p| p.message.contains("turned down")), "the capped volume is noted");
}
