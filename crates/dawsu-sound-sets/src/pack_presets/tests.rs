use super::*;
use dawsu_hitsounding::drums::read_dawsudrum;

const CREDITS: &str = include_str!("../../hitsound-packs/CREDITS.md");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dawsu-pack-presets-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn preset(samples: &str) -> String {
    format!(
        r#"{{"format":1,"id":"test-pack","name":"Test pack","authors":[{{"name":"Someone"}}],"source":"https://example.com/pack",
        "license":"none stated","redistribution":"not_stated","layout":"kick on drum-hitnormal","roles_from":"file_name","slots_from":"dawsu","drum_map":"Test pack.dawsudrum","samples":[{samples}]}}"#
    )
}

#[test]
fn every_built_in_pack_preset_reads_with_a_unique_id_and_file_name() {
    let presets = built_in_pack_presets();
    assert_eq!(presets.len(), BUILT_IN_PACK_PRESETS.len());
    let mut ids = HashSet::new();
    for ((file, _), p) in BUILT_IN_PACK_PRESETS.iter().zip(&presets) {
        assert_eq!(*file, format!("{}.json", p.id), "a pack preset file is named after its id");
        assert!(ids.insert(p.id.clone()), "{} twice", p.id);
    }
}

#[test]
fn every_pack_drum_map_is_the_text_dawsu_writes_for_its_preset() {
    for ((file, text), p) in BUILT_IN_PACK_DRUM_MAPS.iter().zip(built_in_pack_presets()) {
        assert_eq!(*file, p.drum_map, "{}: drum maps are listed in the presets' order", p.id);
        assert!(!text.contains('\r'), "{file}: LF line endings");
        let map = read_dawsudrum(text).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(format!("{}.dawsudrum", map.name), *file, "a drum map file is named after its map");
        assert!(map.audio.is_empty(), "{file}: pack drum maps carry no audio");
        assert_eq!(p.drum_map_text().unwrap(), *text, "{file}: regenerate it from {}.json", p.id);
    }
}

#[test]
fn credits_name_every_pack_its_authors_source_and_licence() {
    for p in built_in_pack_presets() {
        assert!(CREDITS.contains(&format!("## {}", p.name)), "CREDITS.md has no section for {}", p.name);
        for a in &p.authors {
            assert!(CREDITS.contains(&a.name), "CREDITS.md does not credit {} for {}", a.name, p.name);
        }
        assert!(CREDITS.contains(&p.source), "CREDITS.md has no source link for {}", p.name);
        assert!(CREDITS.contains(p.license.trim()), "CREDITS.md does not give the licence of {}", p.name);
    }
}

#[test]
fn the_pack_folder_holds_no_audio_of_a_pack_that_may_not_be_shared() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("hitsound-packs");
    let mut pending = vec![dir];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                pending.push(path);
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            assert!(!["wav", "ogg", "mp3", "flac"].contains(&ext.as_str()), "{} is audio; pack presets hold only the mapping", path.display());
        }
    }
}

#[test]
fn a_preset_with_a_bad_slot_duplicate_slot_or_escaping_file_is_refused() {
    let ok = r#"{"file":"Kick.wav","role":"Kick","slot":"drum-hitnormal","midi_note":36}"#;
    assert!(read_pack_preset(&preset(ok)).is_ok());
    for (samples, why) in [
        (r#"{"file":"Kick.wav","role":"Kick","slot":"drum-kick"}"#, "not an osu! sample name"),
        (r#"{"file":"Kick.wav","role":"Kick","slot":"Drum-hitnormal"}"#, "not an osu! sample name"),
        (&format!("{ok},{ok}"), "has two samples"),
        (r#"{"file":"../Kick.wav","role":"Kick","slot":"drum-hitnormal"}"#, "plain name"),
        (r#"{"file":"/Kick.wav","role":"Kick","slot":"drum-hitnormal"}"#, "plain name"),
        (r#"{"file":"","role":"Kick","slot":"drum-hitnormal"}"#, "plain name"),
        (r#"{"file":"Drums\\Kick.wav","role":"Kick","slot":"drum-hitnormal"}"#, "plain name"),
        (r#"{"file":"C:Kick.wav","role":"Kick","slot":"drum-hitnormal"}"#, "plain name"),
        (r#"{"file":"./Kick.wav","role":"Kick","slot":"drum-hitnormal"}"#, "plain name"),
        (r#"{"file":"Drums//Kick.wav","role":"Kick","slot":"drum-hitnormal"}"#, "plain name"),
        (r#"{"file":"Kick/","role":"Kick","slot":"drum-hitnormal"}"#, "plain name"),
        (r#"{"file":"Drums/Rock/Kick.wav","role":"Kick","slot":"drum-hitnormal"}"#, "at most one folder"),
        (r#"{"file":"Kick.wav","role":"Kick","slot":"drum-hitnormal","midi_note":128}"#, "MIDI note of 0-127"),
        (r#"{"file":"Slide.wav","role":"Slide","slot":"soft-sliderslide","midi_note":40}"#, "slider sound, so it gets no MIDI note"),
        (r#"{"file":"Kick.wav","role":" ","slot":"drum-hitnormal"}"#, "needs a role"),
    ] {
        let error = read_pack_preset(&preset(samples)).unwrap_err();
        assert!(error.contains(why), "{samples}: {error}");
    }
    assert!(read_pack_preset(&preset("")).unwrap_err().contains("at least one sample"));
    assert!(read_pack_preset(&preset(ok).replace("\"format\":1", "\"format\":2")).unwrap_err().contains("format 2"));
    assert!(read_pack_preset(&preset(ok).replace("\"layout\"", "\"extra\":1,\"layout\"")).is_err(), "unknown fields are refused");
}

#[test]
fn numbered_and_slider_slots_are_osu_sample_names() {
    for slot in ["soft-hitclap", "drum-hitnormal2", "normal-slidertick", "soft-sliderslide3", "drum-sliderwhistle"] {
        assert!(is_slot(slot), "{slot}");
    }
    for slot in ["soft-hitclap1", "soft-hitclap0", "hitclap", "soft-hitclap.wav", ""] {
        assert!(!is_slot(slot), "{slot}");
    }
}

#[test]
fn the_drum_map_names_each_slot_once_with_fixed_ids() {
    let p = read_pack_preset(&preset(
        r#"{"file":"Kick.wav","role":"Kick","slot":"drum-hitnormal","midi_note":36},{"file":"Melody.wav","role":"Melody","slot":"soft-hitwhistle"},{"file":"Tick.wav","role":"Slider tick","slot":"soft-slidertick"}"#,
    ))
    .unwrap();
    let map = p.drum_map();
    assert!(map.rows.iter().all(|r| r.name != "Slider tick"), "a slider sound has no drum map row");
    assert_eq!(map.name, "Test pack");
    assert_eq!(map.rows.len(), 2);
    assert_eq!(map.rows[0].lane.as_deref(), Some("BeatmapFile|drum-hitnormal.wav"));
    assert_eq!(map.rows[0].slot, map.rows[0].lane);
    assert_eq!((map.rows[0].midi_note, map.rows[1].midi_note), (Some(36), None));
    assert_eq!(p.drum_map(), map, "the same preset gives the same ids");
    assert_ne!(map.rows[0].id, map.rows[1].id);
    read_dawsudrum(&p.drum_map_text().unwrap()).unwrap();
}

#[test]
fn find_files_matches_names_in_any_case_other_extensions_and_one_subfolder() {
    let dir = scratch("find");
    fs::create_dir_all(dir.join("Drums")).unwrap();
    fs::write(dir.join("KICK.WAV"), b"x").unwrap();
    fs::write(dir.join("Drums").join("snare.ogg"), b"x").unwrap();
    let p = read_pack_preset(&preset(
        r#"{"file":"Kick.wav","role":"Kick","slot":"drum-hitnormal"},{"file":"drums/Snare.wav","role":"Snare","slot":"soft-hitclap"},{"file":"Crash.wav","role":"Crash","slot":"soft-hitfinish"}"#,
    ))
    .unwrap();
    let files = p.find_files(&dir);
    assert_eq!(files.found, vec![("drum-hitnormal".to_string(), dir.join("KICK.WAV")), ("soft-hitclap".to_string(), dir.join("Drums").join("snare.ogg"))]);
    assert_eq!(files.missing, vec!["Crash.wav".to_string()]);
    assert_eq!(p.find_files(&dir.join("not-there")).missing.len(), 3, "a missing folder finds nothing");
    let unseen = read_pack_preset(&preset(r#"{"role":"Kick","slot":"drum-hitnormal"},{"role":"Crash","slot":"soft-hitfinish"}"#)).unwrap();
    fs::write(dir.join("Drum-HitNormal.ogg"), b"x").unwrap();
    let files = unseen.find_files(&dir);
    assert_eq!(files.found, vec![("drum-hitnormal".to_string(), dir.join("Drum-HitNormal.ogg"))], "no file name: the slot's own name");
    assert_eq!(files.missing, vec!["soft-hitfinish.wav".to_string()]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn find_files_takes_the_extension_from_the_file_name_not_a_dotted_folder() {
    let dir = scratch("dotted");
    fs::create_dir_all(dir.join("v1.2")).unwrap();
    fs::write(dir.join("v1.2").join("kick.ogg"), b"x").unwrap();
    let p = read_pack_preset(&preset(r#"{"file":"v1.2/Kick","role":"Kick","slot":"drum-hitnormal"}"#)).unwrap();
    let files = p.find_files(&dir);
    assert_eq!(files.found, vec![("drum-hitnormal".to_string(), dir.join("v1.2").join("kick.ogg"))]);
    assert!(files.missing.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn both_lasse_presets_find_every_file_in_his_starter_pack_as_he_ships_it() {
    // The file list of `hitsounding_starter_pack.zip` (March 2020), audio replaced by empty files.
    let dir = scratch("lasse");
    fs::create_dir_all(dir.join("useful defaults")).unwrap();
    for name in ["all purpose clap", "cymbal_a", "cymbal_b", "cymbal_c", "kick_a", "kick_b", "kick_c", "snare_a", "snare_b", "snare_c"] {
        fs::write(dir.join(format!("{name}.wav")), b"").unwrap();
    }
    for name in ["drum-hitclap", "drum-hitfinish", "drum-hitwhistle", "soft-hitfinish", "soft-hitwhistle"] {
        fs::write(dir.join("useful defaults").join(format!("{name}.wav")), b"").unwrap();
    }
    for id in ["lasse-technique-1", "lasse-technique-2"] {
        let p = built_in_pack_presets().into_iter().find(|p| p.id == id).unwrap();
        let files = p.find_files(&dir);
        assert!(files.missing.is_empty(), "{id} misses {:?}", files.missing);
        assert_eq!(files.found.len(), p.samples.len(), "{id}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Writes each pack's drum map from its `.json` file (`hitsound-packs/CREDITS.md`, "Changing a preset").
#[test]
#[ignore = "writes the drum map files; run by hand after editing a pack preset"]
fn write_pack_drum_maps() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("hitsound-packs").join("drum-maps");
    for p in built_in_pack_presets() {
        dawsu_foundation::safe_write::write_new(&dir.join(&p.drum_map), p.drum_map_text().unwrap().as_bytes()).unwrap();
    }
}
