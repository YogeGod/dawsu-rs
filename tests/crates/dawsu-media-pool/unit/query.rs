use super::*;

#[test]
fn top_folder_is_the_first_path_component() {
    assert_eq!(top_folder("Drums/Kicks/kick.wav"), "Drums");
    assert_eq!(top_folder("Drums\\Kicks\\kick.wav"), "Drums");
    assert_eq!(top_folder("snare.wav"), "");
    assert_eq!(top_folder("Ü-Pack/ä.wav"), "Ü-Pack");
}

#[test]
fn folder_sort_orders_by_top_folder_then_name() {
    let mut entries = [dated("b-pack/a.wav", 0), dated("root.wav", 0), dated("A-pack/z.wav", 0), dated("A-pack/sub/b.wav", 0)];
    let query = MediaQuery { sort_column: SortColumn::Folder, ..MediaQuery::default() };
    entries.sort_by(|a, b| compare_media_entries(&query, a, b));
    let order: Vec<&str> = entries.iter().map(|e| e.rel_path.as_str()).collect();
    assert_eq!(order, ["root.wav", "A-pack/sub/b.wav", "A-pack/z.wav", "b-pack/a.wav"]);
}

pub(crate) fn dated(rel: &str, mtime_ms: i128) -> MediaSampleEntry {
    MediaSampleEntry {
        title: None,
        rel_path: rel.into(),
        file_name: rel.rsplit(['/', '\\']).next().unwrap().into(),
        size_bytes: 0,
        mtime_ms,
        duration_ms: 0.0,
        sample_rate: 44_100,
        bit_depth: None,
        channels: 1,
        codec: crate::AudioCodec::Wav,
    }
}

#[test]
fn drum_aliases_match_across_kit_and_articulation_without_expanding_globs() {
    let entries = [
        dated("Studio/BD_R.wav", 0),
        dated("Studio/HH-Closed-Tip.wav", 0),
        dated("Studio/SD_Rim.wav", 0),
        dated("Other/kick.wav", 0),
        dated("Studio/shh.wav", 0),
    ];
    let search = |s: &str| {
        let q = MediaQuery { search: s.into(), ..Default::default() };
        matching_media_entries(&entries, &q, 0).map(|(i, _)| i).collect::<Vec<_>>()
    };
    assert_eq!(search("studio kick"), [0]);
    assert_eq!(search("studio hi-hat tip"), [1]);
    assert_eq!(search("snare rim"), [2]);
    assert_eq!(search("bd"), [0, 3]);
    assert_eq!(search("*kick*"), [3]);
    assert!(search("Studio/kick").is_empty());
}

#[test]
fn date_sort_orders_by_modified_time_both_ways_then_name() {
    let entries = [dated("c.wav", 30), dated("b.wav", 10), dated("a.wav", 30)];
    let mut q = MediaQuery { sort_column: SortColumn::Date, ..MediaQuery::default() };
    let mut sorted = entries.clone();
    sorted.sort_by(|a, b| compare_media_entries(&q, a, b));
    assert_eq!(sorted.iter().map(|e| e.file_name.as_str()).collect::<Vec<_>>(), ["b.wav", "a.wav", "c.wav"]);
    q.sort_direction = SortDirection::Desc;
    sorted.sort_by(|a, b| compare_media_entries(&q, a, b));
    assert_eq!(sorted.iter().map(|e| e.file_name.as_str()).collect::<Vec<_>>(), ["c.wav", "a.wav", "b.wav"]);
}

#[test]
fn folder_scope_keeps_the_folder_with_or_without_subfolders() {
    let entries = [dated("Kit/kick.wav", 0), dated("Kit/Sub/snare.wav", 0), dated("Kitchen/pan.wav", 0), dated("root.wav", 0), dated("kit/hat.wav", 0)];
    let names = |q: &MediaQuery| matching_media_entries(&entries, q, 0).map(|(_, e)| e.rel_path.clone()).collect::<Vec<_>>();
    let mut q = MediaQuery { folder: Some("Kit".into()), ..MediaQuery::default() };
    assert_eq!(names(&q), ["Kit/kick.wav", "Kit/Sub/snare.wav", "kit/hat.wav"], "a prefix of another folder name is not inside it");
    q.folder_only = true;
    assert_eq!(names(&q), ["Kit/kick.wav", "kit/hat.wav"]);
    q.folder = Some("/Kit/Sub/".into());
    assert_eq!(names(&q), ["Kit/Sub/snare.wav"], "slashes around the folder are ignored");
    q.folder = Some(String::new());
    assert_eq!(names(&q).len(), 5, "an empty folder is the whole place");
    assert_eq!(q.active_filter_count(), 0, "the folder is navigation, not a filter");
    assert!(in_folder("Ü-Pack\\ä.wav", "Ü-Pack", true), "backslashes and non-ASCII names");
    assert!(!in_folder("Ü", "Ü-Pack", false), "a shorter path never panics");
}

#[test]
fn wildcard_glob_handles_stars_questions_plain_substrings_and_adversarial_input() {
    assert!(wildcard_match("*snare*", "snare_tight_04.wav"));
    assert!(wildcard_match("*SNARE*", "Acoustic_Snare.ogg"));
    assert!(!wildcard_match("*snare*", "kick_01.wav"));
    assert!(wildcard_match("kick_??.wav", "kick_04.wav"));
    assert!(!wildcard_match("kick_??.wav", "kick_4.wav"));
    assert!(wildcard_match("soft-*clap*", "soft-hitclap2.wav"));
    assert!(wildcard_match("snare", "tight_snare_04.wav"));
    // Adversarial repeated stars must finish in microseconds, never exponential.
    let pat = "*a*a*a*a*a*a*a*a*a*a*b";
    let cand = "a".repeat(200);
    assert!(!wildcard_match(pat, &cand));
}
