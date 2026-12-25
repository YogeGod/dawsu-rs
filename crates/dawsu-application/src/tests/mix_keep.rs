//! Owner Q11 (2026-12-11): Copy, Export and Generate keep an unchanged hit's earlier mix files,
//! as Save does. An older dawsu! wrote tiny mixes (under 25 ms and 1024 bytes) that mastering
//! now pads; a write never re-makes them with a new name, digest or custom index on its own.
#![allow(clippy::disallowed_methods)] // Lists scratch mapset folders.

use super::*;
use dawsu_export::mixdown::encode_wav16;
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::copy::CopyOptions;
use std::fs;

const HEADER: &str = "osu file format v14\n[General]\nMode:0\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n";

/// The sound as dawsu! wrote it before mastering: the 48 kHz stereo frames alone, no padding.
fn earlier(pcm: &[f32]) -> Vec<u8> {
    let bytes = encode_wav16(pcm).unwrap();
    assert!(bytes.len() < 1024, "a tiny legacy mix");
    bytes
}

/// The frames of a mastered mix before its silent padding, checked to be exactly that.
fn unpadded(path: &Path, frames: usize) -> Vec<f32> {
    let samples = dawsu_audio::decode(path).unwrap().samples.to_vec();
    assert!(samples.len() >= 2 * 1200 && samples[frames * 2..].iter().all(|sample| *sample == 0.0), "padded: {}", samples.len());
    samples[..frames * 2].to_vec()
}

fn wait(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

fn names(plan: &crate::output::WritePlan) -> Vec<String> {
    plan.mix_paths().map(|path| path.file_name().unwrap().to_string_lossy().into_owned()).collect()
}

/// Copy: a file-name mix keeps its digest name and bytes, and the target `.osu` stays as it is.
/// A hit that changed is re-made, mastered.
#[test]
fn a_copy_keeps_an_earlier_tiny_mix_of_an_unchanged_hit() {
    let scratch = Scratch::new("mix-keep-copy");
    let mapset = scratch.path("mapset");
    fs::create_dir(&mapset).unwrap();
    let (source_path, target) = (mapset.join("source.osu"), mapset.join("target.osu"));
    let source_map = format!("{HEADER}256,192,1000,1,0,0:0:0:40:one.wav\n300,192,1000,1,0,0:0:0:80:two.wav\n");
    fs::write(&source_path, &source_map).unwrap();
    fs::write(&target, format!("{HEADER}100,100,1000,1,0,0:0:0:0:\n")).unwrap();
    fs::write(mapset.join("one.wav"), encode_wav16(&[0.25; 2]).unwrap()).unwrap();
    fs::write(mapset.join("two.wav"), encode_wav16(&[0.5; 2]).unwrap()).unwrap();
    let backups = scratch.path("backups");
    let copy = |map: &str| {
        fs::write(&source_path, map).unwrap();
        let source = crate::output::Source::from_document(&Document::read(&source_path).unwrap());
        crate::output::copy(&source, std::slice::from_ref(&target), &CopyOptions::default(), &|| false).unwrap()
    };

    copy(&source_map).apply(&backups, &|| false).unwrap();
    let written = fs::read_to_string(&target).unwrap();
    let [mastered] = &names(&copy(&source_map))[..] else { panic!("one mix") };
    let mastered = mastered.clone();
    let pcm = unpadded(&mapset.join(&mastered), 1);
    // An older dawsu! wrote the same two frames unpadded, under their own digest's name.
    let old = earlier(&pcm);
    let old_name = format!("dawsu-mix-{}-1.wav", sha256_hex(&old));
    fs::remove_file(mapset.join(&mastered)).unwrap();
    fs::write(mapset.join(&old_name), &old).unwrap();
    let legacy = written.replace(&mastered, &old_name);
    fs::write(&target, &legacy).unwrap();
    let folder = dawsu_osu_format::list_folder(&mapset).unwrap();

    let plan = copy(&source_map);
    assert_eq!(names(&plan), std::slice::from_ref(&old_name));
    assert!(plan.mixes.iter().all(|mix| mix.is_reused()), "the earlier file is kept");
    plan.apply(&backups, &|| false).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), legacy);
    assert_eq!(fs::read(mapset.join(&old_name)).unwrap(), old, "byte for byte");
    assert_eq!(dawsu_osu_format::list_folder(&mapset).unwrap(), folder, "no new file");

    let changed = copy(&source_map.replace(":80:two.wav", ":60:two.wav"));
    assert!(!names(&changed).contains(&old_name));
    assert!(changed.mixes.iter().all(|mix| !mix.is_reused() && mix.wav_bytes().len() >= 1024), "re-made and mastered");
}

/// Generate with paired samples: the role files keep their custom index and bytes.
#[test]
fn a_paired_generate_keeps_earlier_tiny_role_files_at_their_index() {
    let scratch = Scratch::new("mix-keep-generate-paired");
    let mapset = scratch.path("mapset");
    fs::create_dir(&mapset).unwrap();
    let map = mapset.join("Artist - Song (Mapper) [Hard].osu");
    fs::write(&map, format!("{HEADER}256,192,1000,1,0,1:0:2:50:\n")).unwrap();
    for (name, level) in [("normal-hitnormal2.wav", 0.25), ("soft-hitclap3.wav", 0.125), ("drum-hitfinish4.wav", 0.5)] {
        fs::write(mapset.join(name), encode_wav16(&[level; 2]).unwrap()).unwrap();
    }
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.set_export_settings(ExportSettings { pair_samples: true, ..ExportSettings::default() }).unwrap();
    let document = app.doc_session.document.as_mut().unwrap();
    for (set, sound, index) in [(SampleSet::Soft, Hitsound::Clap, 3), (SampleSet::Drum, Hitsound::Finish, 4)] {
        document.composer.add(1000.0, SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(index) }, 50, 1.0);
    }
    app.generate();
    wait(&mut app);
    let first = names(app.save_export.output_review.as_ref().unwrap());
    assert_eq!(first.len(), 3, "{first:?}");
    app.apply_output_in(scratch.path("backups"));
    wait(&mut app);
    // An older dawsu! wrote each role's one frame unpadded, at the same index.
    let olds: Vec<Vec<u8>> = first.iter().map(|name| earlier(&unpadded(&mapset.join(name), 1))).collect();
    for (name, old) in first.iter().zip(&olds) {
        fs::write(mapset.join(name), old).unwrap();
    }
    let folder = dawsu_osu_format::list_folder(&mapset).unwrap();

    app.generate();
    wait(&mut app);
    let plan = app.save_export.output_review.as_ref().unwrap();
    assert_eq!(names(plan), first, "same names, same custom index");
    assert!(plan.mixes.iter().all(|mix| mix.is_reused()), "the earlier files are kept");
    app.apply_output_in(scratch.path("backups"));
    wait(&mut app);
    for (name, old) in first.iter().zip(&olds) {
        assert_eq!(&fs::read(mapset.join(name)).unwrap(), old, "{name} byte for byte");
    }
    assert_eq!(dawsu_osu_format::list_folder(&mapset).unwrap(), folder, "no new file");
}

/// Generate without paired samples merges per role: the merged hitnormal keeps its custom index
/// and bytes, as on Save.
#[test]
fn a_generate_keeps_an_earlier_tiny_per_role_mix_at_its_index() {
    let scratch = Scratch::new("mix-keep-generate-roles");
    let mapset = scratch.path("mapset");
    fs::create_dir(&mapset).unwrap();
    let map = mapset.join("Artist - Song (Mapper) [Hard].osu");
    fs::write(&map, format!("{HEADER}256,192,1000,1,0,1:0:2:100:\n")).unwrap();
    for (name, level) in [("normal-hitnormal2.wav", 0.25), ("soft-hitnormal3.wav", 0.125), ("soft-hitclap4.wav", 0.5)] {
        fs::write(mapset.join(name), encode_wav16(&[level; 2]).unwrap()).unwrap();
    }
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    let document = app.doc_session.document.as_mut().unwrap();
    for (set, sound, index) in [(SampleSet::Soft, Hitsound::Normal, 3), (SampleSet::Soft, Hitsound::Clap, 4)] {
        document.composer.add(1000.0, SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(index) }, 100, 1.0);
    }
    app.generate();
    wait(&mut app);
    let first = names(app.save_export.output_review.as_ref().unwrap());
    app.apply_output_in(scratch.path("backups"));
    wait(&mut app);
    let merged = first.iter().find(|name| name.contains("hitnormal")).unwrap_or_else(|| panic!("a merged hitnormal: {first:?}"));
    // An older dawsu! wrote the merged frame unpadded, at the same index.
    let old = earlier(&unpadded(&mapset.join(merged), 1));
    fs::write(mapset.join(merged), &old).unwrap();
    let folder = dawsu_osu_format::list_folder(&mapset).unwrap();

    app.generate();
    wait(&mut app);
    let plan = app.save_export.output_review.as_ref().unwrap();
    assert_eq!(names(plan), first, "same names, same custom index");
    assert!(plan.mixes.iter().all(|mix| mix.is_reused()), "the earlier files are kept");
    app.apply_output_in(scratch.path("backups"));
    wait(&mut app);
    assert_eq!(fs::read(mapset.join(merged)).unwrap(), old, "byte for byte");
    assert_eq!(dawsu_osu_format::list_folder(&mapset).unwrap(), folder, "no new file");
}

/// Copy merges a moment with an addition per role too: the merged hitnormal keeps its custom
/// index and bytes, and the target `.osu` stays as it is.
#[test]
fn a_copy_keeps_an_earlier_tiny_per_role_mix_at_its_index() {
    let scratch = Scratch::new("mix-keep-copy-roles");
    let mapset = scratch.path("mapset");
    fs::create_dir(&mapset).unwrap();
    let (source_path, target) = (mapset.join("source.osu"), mapset.join("target.osu"));
    fs::write(&source_path, format!("{HEADER}256,192,1000,1,0,1:0:2:100:\n")).unwrap();
    fs::write(&target, format!("{HEADER}100,100,1000,1,0,0:0:0:0:\n")).unwrap();
    for (name, level) in [("normal-hitnormal2.wav", 0.25), ("soft-hitnormal3.wav", 0.125), ("soft-hitclap4.wav", 0.5)] {
        fs::write(mapset.join(name), encode_wav16(&[level; 2]).unwrap()).unwrap();
    }
    let mut document = Document::read(&source_path).unwrap();
    for (set, sound, index) in [(SampleSet::Soft, Hitsound::Normal, 3), (SampleSet::Soft, Hitsound::Clap, 4)] {
        document.composer.add(1000.0, SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(index) }, 100, 1.0);
    }
    let source = crate::output::Source::from_document(&document);
    let backups = scratch.path("backups");
    let copy = || crate::output::copy(&source, std::slice::from_ref(&target), &CopyOptions::default(), &|| false).unwrap();

    let plan = copy();
    let first = names(&plan);
    plan.apply(&backups, &|| false).unwrap();
    let written = fs::read_to_string(&target).unwrap();
    let merged = first.iter().find(|name| name.contains("hitnormal")).unwrap_or_else(|| panic!("a merged hitnormal: {first:?}"));
    // An older dawsu! wrote the merged frame unpadded, at the same index.
    let old = earlier(&unpadded(&mapset.join(merged), 1));
    fs::write(mapset.join(merged), &old).unwrap();
    let folder = dawsu_osu_format::list_folder(&mapset).unwrap();

    let plan = copy();
    assert_eq!(names(&plan), first, "same names, same custom index");
    assert!(plan.mixes.iter().all(|mix| mix.is_reused()), "the earlier files are kept");
    plan.apply(&backups, &|| false).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), written);
    assert_eq!(fs::read(mapset.join(merged)).unwrap(), old, "byte for byte");
    assert_eq!(dawsu_osu_format::list_folder(&mapset).unwrap(), folder, "no new file");
}

/// The per-role Copy fixture above: a mapset with a circle at 1000 ms whose hitnormal, soft
/// hitnormal and soft clap (custom index `clap`) Copy merges per role into the target.
fn per_role_copy_source(mapset: &Path, clap: u32) -> crate::output::Source {
    let source_path = mapset.join("source.osu");
    let mut document = Document::read(&source_path).unwrap();
    for (set, sound, index) in [(SampleSet::Soft, Hitsound::Normal, 3), (SampleSet::Soft, Hitsound::Clap, clap)] {
        document.composer.add(1000.0, SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(index) }, 100, 1.0);
    }
    crate::output::Source::from_document(&document)
}

fn per_role_copy_mapset(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let mapset = scratch.path("mapset");
    fs::create_dir(&mapset).unwrap();
    let target = mapset.join("target.osu");
    fs::write(mapset.join("source.osu"), format!("{HEADER}256,192,1000,1,0,1:0:2:100:\n")).unwrap();
    fs::write(&target, format!("{HEADER}100,100,1000,1,0,0:0:0:0:\n")).unwrap();
    for (name, level) in [("normal-hitnormal2.wav", 0.25), ("soft-hitnormal3.wav", 0.125), ("soft-hitclap4.wav", 0.5), ("soft-hitclap5.wav", 0.375)] {
        fs::write(mapset.join(name), encode_wav16(&[level; 2]).unwrap()).unwrap();
    }
    (mapset, target)
}

/// A hit that changed is never kept by the keep rule: after an older dawsu!'s tiny per-role
/// files are on disk, a Copy with another clap sound re-makes the moment at a new index and
/// leaves the earlier files as they are.
#[test]
fn a_copy_re_makes_a_per_role_mix_whose_sound_changed() {
    let scratch = Scratch::new("mix-keep-copy-roles-edited");
    let (mapset, target) = per_role_copy_mapset(&scratch);
    let backups = scratch.path("backups");
    let copy =
        |clap: u32| crate::output::copy(&per_role_copy_source(&mapset, clap), std::slice::from_ref(&target), &CopyOptions::default(), &|| false).unwrap();

    let plan = copy(4);
    let first = names(&plan);
    plan.apply(&backups, &|| false).unwrap();
    let merged = first.iter().find(|name| name.contains("hitnormal")).unwrap_or_else(|| panic!("a merged hitnormal: {first:?}")).clone();
    let old = earlier(&unpadded(&mapset.join(&merged), 1));
    fs::write(mapset.join(&merged), &old).unwrap();

    let changed = copy(5);
    assert!(!names(&changed).contains(&merged), "{:?}", names(&changed));
    assert!(changed.mixes.iter().all(|mix| !mix.is_reused()), "re-made");
    assert_eq!(fs::read(mapset.join(&merged)).unwrap(), old, "the earlier file is not touched by the plan");
}

/// Present behaviour, owner question open (review of 96d965f9, 2026-12-11): a repeat Copy of a
/// per-role moment whose files this dawsu! wrote (mastered, so mastering changes nothing) does
/// not find them at the circle's index, and moves the moment to a new custom index.
#[test]
fn a_repeat_copy_moves_a_mastered_per_role_mix_to_a_new_index() {
    let scratch = Scratch::new("mix-keep-copy-roles-repeat");
    let (mapset, target) = per_role_copy_mapset(&scratch);
    let backups = scratch.path("backups");
    let copy = || crate::output::copy(&per_role_copy_source(&mapset, 4), std::slice::from_ref(&target), &CopyOptions::default(), &|| false).unwrap();

    let plan = copy();
    let first = names(&plan);
    plan.apply(&backups, &|| false).unwrap();

    let repeat = copy();
    assert_ne!(names(&repeat), first, "a new custom index");
    assert!(repeat.mixes.iter().all(|mix| !mix.is_reused()), "the written files are not reused");
}

/// 2.4.0 left 0.5 ms of silence before the hit. A write keeps those files for an unchanged hit, as a
/// file-name mix and per role; a hit that is made anew starts at once.
#[test]
fn a_copy_keeps_the_mixes_2_4_0_wrote_with_half_a_ms_before_the_hit() {
    let late = |level: f32| encode_wav16(&[vec![0.0; 960], vec![level; 2 * 2_400]].concat()).unwrap();
    let silent = |path: &Path| dawsu_audio::decode(path).unwrap().samples.iter().position(|s| *s != 0.0).unwrap() / 2;
    for per_role in [false, true] {
        let scratch = Scratch::new("mix-keep-2-4-0");
        let (mapset, target) = per_role_copy_mapset(&scratch);
        for (name, level) in [("normal-hitnormal2.wav", 0.25), ("soft-hitnormal3.wav", 0.125), ("one.wav", 0.25), ("two.wav", 0.5)] {
            fs::write(mapset.join(name), late(level)).unwrap();
        }
        let source_path = mapset.join("files.osu");
        fs::write(&source_path, format!("{HEADER}256,192,1000,1,0,0:0:0:40:one.wav\n300,192,1000,1,0,0:0:0:80:two.wav\n")).unwrap();
        let source = if per_role { per_role_copy_source(&mapset, 4) } else { crate::output::Source::from_document(&Document::read(&source_path).unwrap()) };
        let copy = || crate::output::copy(&source, std::slice::from_ref(&target), &CopyOptions::default(), &|| false).unwrap();
        let backups = scratch.path("backups");
        let plan = copy();
        let first = names(&plan);
        plan.apply(&backups, &|| false).unwrap();
        let merged = first.iter().find(|name| per_role == name.contains("hitnormal")).unwrap_or_else(|| panic!("{first:?}")).clone();
        assert_eq!(silent(&mapset.join(&merged)), 0, "made anew: no silence before the hit");

        let samples = dawsu_audio::decode(&mapset.join(&merged)).unwrap().samples.to_vec();
        let old = encode_wav16(&[vec![0.0; 48], samples].concat()).unwrap();
        let old_name = if per_role { merged.clone() } else { format!("dawsu-mix-{}-1.wav", sha256_hex(&old)) };
        fs::remove_file(mapset.join(&merged)).unwrap();
        fs::write(mapset.join(&old_name), &old).unwrap();
        fs::write(&target, fs::read_to_string(&target).unwrap().replace(&merged, &old_name)).unwrap();

        let plan = copy();
        assert!(names(&plan).contains(&old_name), "{:?}", names(&plan));
        assert!(plan.mixes.iter().all(|mix| mix.is_reused()), "kept, per role: {per_role}");
    }
}
