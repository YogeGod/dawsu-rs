use crate::mixes::{MixFiles, Pending};
use dawsu_export::mixdown::{encode_wav16, render_role_merge_unmastered};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::{Compiled, Decompiled, MomentId, Placement, compile, compile::merge_roles, decompile, rules::slot_name};
use dawsu_osu_format::FolderIndex;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

const MAP: &str = "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n";

fn hitnormal(set: SampleSet) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(3) }
}

fn sine(level: f32) -> Vec<u8> {
    encode_wav16(&(0..9600).map(|i| level * (2.0 * std::f32::consts::PI * (i / 2) as f32 / 48.0).sin()).collect::<Vec<_>>()).unwrap()
}

/// Generate's role files and slider audio keep what 2.4.0 wrote, in WAV and OGG.
#[test]
fn roles_and_slider_audio_keep_the_files_2_4_0_wrote() {
    let cue = || {
        let samples = [vec![0.0; 960], vec![0.4; 9_600]].concat();
        let clip = std::sync::Arc::new(dawsu_audio::AudioClip { samples, channels: 2, sample_rate: 48_000 });
        vec![dawsu_audio::ScheduledSound { at_ms: 0.0, end_ms: None, clip, gain: 1.0, strip_id: 0, shape: Default::default() }]
    };
    for format in [dawsu_export::MixFormat::Wav16, dawsu_export::MixFormat::OggVorbis] {
        let new = dawsu_export::rc_master::master(cue(), format, &|| false).unwrap();
        let old = new.with_margin.clone().expect("2.4.0 kept 0.5 ms");
        let kept = super::slider_file(cue(), false, format, &|| false, |mix| mix.bytes == old).unwrap();
        assert_eq!(kept.bytes, old);
        let roles = vec![(SampleSet::Soft, Hitsound::Clap, cue(), false)];
        let kept = super::roles(roles.clone(), format, false, &|| false, |roles| roles[0].2.bytes == old).unwrap();
        assert_eq!(kept[0].2.bytes, old);
        let made = super::roles(roles, format, false, &|| false, |_| false).unwrap();
        assert_eq!(made[0].2.bytes, new.bytes, "nothing on disk: made anew");
    }
}

/// One Save's per-role mix of two loud hitnormals at 70, against `expected` (the `.osu` an
/// earlier Save wrote): the staged files and the hit's volume.
fn save_mix(folder: &Path, expected: &str) -> (Vec<(String, Vec<u8>, bool)>, i32) {
    fs::write(folder.join("a.osu"), format!("{MAP}256,192,1000,1,0,0:0:0:0:\n")).unwrap();
    let mut document = crate::Document::read(&folder.join("a.osu")).unwrap();
    let layers = [(hitnormal(SampleSet::Normal), 70), (hitnormal(SampleSet::Soft), 70)];
    document.composer.apply("Hits", |h| h.set_moment_state(MomentId(0), 70, layers.iter().cloned()));
    let hits = document.composer.hitsounds();
    let Compiled::Done { file, problems } = compile(&document.file, hits, Placement::GreenLines, &|| false, &mut |_, _| {}) else { panic!("cancelled") };
    let listing = dawsu_osu_format::list_folder(folder).unwrap();
    let Decompiled::Done(mut target) = decompile(&file, &listing, &|| false, &mut |_, _| {}) else { panic!("decompile") };
    let mut mixes = MixFiles::default();
    mixes
        .prepare_by_role(
            hits,
            &mut target,
            &file,
            &problems,
            folder,
            Path::new(""),
            expected.as_bytes(),
            &Pending::default(),
            &crate::SilentHitnormals::All,
            &|| false,
        )
        .unwrap();
    let staged = mixes.staged.iter().map(|m| (m.path.file_name().unwrap().to_string_lossy().into_owned(), m.wav_bytes().to_vec(), m.is_reused())).collect();
    (staged, target.moments()[0].volume())
}

/// Owner Q11 (2026-12-10): a re-save keeps an unchanged hit's earlier files, byte for byte,
/// and its volume, whether an older dawsu! made them before mastering or this one after.
#[test]
fn a_resave_keeps_the_earlier_mix_files_and_volume() {
    let scratch = dawsu_test_support::Scratch::new("mix-keep-earlier");
    let folder = scratch.path("mapset");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("normal-hitnormal3.wav"), sine(0.8)).unwrap();
    fs::write(folder.join("soft-hitnormal3.wav"), sine(0.8)).unwrap();

    // An older dawsu! raised the volume and clamped the mix; it is on disk at index 2.
    let source = crate::Document::read(&{
        fs::write(folder.join("a.osu"), format!("{MAP}256,192,1000,1,0,0:0:0:0:\n")).unwrap();
        folder.join("a.osu")
    })
    .unwrap();
    let mut hits = source.composer.hitsounds().clone();
    hits.add_folder_samples(&dawsu_osu_format::list_folder(&folder).unwrap());
    let merge = merge_roles(&[(hitnormal(SampleSet::Normal), 70), (hitnormal(SampleSet::Soft), 70)]);
    let resolve = |lane: &dawsu_hitsounding::Lane| match &lane.source {
        dawsu_hitsounding::LaneSource::File(name) => Ok(folder.join(name)),
        dawsu_hitsounding::LaneSource::Skin => Err("skin".to_string()),
    };
    let old = render_role_merge_unmastered(&hits, &hits, &merge, &resolve, &mut HashMap::new(), true, &FolderIndex::new(&[]), &|| false).unwrap();
    let (_, (set, role, _, old_bytes)) = &old.files[0];
    let old_name = format!("{}2.wav", slot_name(*set, *role));
    assert!(old.volume > 70, "the old mix raised the volume: {}", old.volume);

    // No earlier file: the mix is mastered and made up on the volume.
    let (fresh, fresh_volume) = save_mix(&folder, &format!("{MAP}256,192,1000,1,0,0:0:0:0:\n"));
    assert_eq!(fresh.len(), 1);
    assert_ne!(&fresh[0].1, old_bytes, "mastered, not clamped");
    assert!(!fresh[0].2);

    fs::write(folder.join(&old_name), old_bytes).unwrap();
    let (kept, kept_volume) = save_mix(&folder, &format!("{MAP}256,192,1000,1,0,0:0:2:{}:\n", old.volume));
    let summary = |staged: &[(String, Vec<u8>, bool)]| staged.iter().map(|(name, _, reuse)| (name.clone(), *reuse)).collect::<Vec<_>>();
    assert_eq!(summary(&kept), [(old_name.clone(), true)], "the earlier file is kept");
    assert!(kept[0].1 == *old_bytes, "byte for byte");
    assert_eq!(kept_volume, old.volume, "and so is its volume");

    // The mastered file, once written, is kept the same way on the next Save.
    fs::write(folder.join(&fresh[0].0), &fresh[0].1).unwrap();
    let (again, again_volume) = save_mix(&folder, &format!("{MAP}256,192,1000,1,0,0:0:2:{fresh_volume}:\n"));
    assert_eq!(summary(&again), [(fresh[0].0.clone(), true)]);
    assert!(again[0].1 == fresh[0].1, "byte for byte");
    assert_eq!(again_volume, fresh_volume);
}
