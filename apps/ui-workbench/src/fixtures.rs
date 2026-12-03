//! Deterministic mock mapset fixtures for `apps/ui-workbench` (`UI-INFRA-01`).
//! All files are written into an isolated temporary directory via `safe_write`.

use dawsu_application::Application;
use dawsu_foundation::safe_write;
use dawsu_native::Native;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixtureKind {
    SixDiffMapset,
    ZeroTrackKeysounds,
    TwentyStripMixer,
    LongTitles,
}

impl FixtureKind {
    pub const ALL: [Self; 4] = [
        Self::SixDiffMapset,
        Self::ZeroTrackKeysounds,
        Self::TwentyStripMixer,
        Self::LongTitles,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SixDiffMapset => "6-Diff Mapset",
            Self::ZeroTrackKeysounds => "0-Track Keysounds",
            Self::TwentyStripMixer => "20-Strip Mixer",
            Self::LongTitles => "Long Titles",
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Self::SixDiffMapset => "six-diff",
            Self::ZeroTrackKeysounds => "zero-keysounds",
            Self::TwentyStripMixer => "twenty-mixer",
            Self::LongTitles => "long-titles",
        }
    }
}

/// Builds a fresh `Native` shell loaded with the requested deterministic fixture
/// (zero audio device, zero VST3 scan, zero `%LOCALAPPDATA%` writes).
pub fn load_fixture(root: &Path, kind: FixtureKind) -> Native {
    let case_root = root.join(kind.slug());
    let data_dir = case_root.join("data");
    let map_dir = case_root.join("mapset");
    let _ = fs::create_dir_all(&data_dir);
    let _ = fs::create_dir_all(&map_dir);

    let entry_osu = match kind {
        FixtureKind::SixDiffMapset => write_six_diff_mapset(&map_dir),
        FixtureKind::ZeroTrackKeysounds => write_zero_track_keysounds(&map_dir),
        FixtureKind::TwentyStripMixer => write_twenty_strip_mixer(&map_dir),
        FixtureKind::LongTitles => write_long_titles(&map_dir),
    };

    let mut app = Application::headless_with_projects(data_dir);
    app.request_open(entry_osu);
    app.poll();
    let mut native = Native::new_workbench(app);
    match kind {
        FixtureKind::ZeroTrackKeysounds => native.open_keysounds_mode(),
        FixtureKind::TwentyStripMixer => native.open_mixer(),
        FixtureKind::SixDiffMapset | FixtureKind::LongTitles => {}
    }
    native
}

fn osu_document(artist: &str, title: &str, version: &str, hit_objects: &str) -> String {
    format!(
        "osu file format v14\n\n\
         [General]\n\
         AudioFilename: audio.mp3\n\
         AudioLeadIn: 0\n\
         PreviewTime: 0\n\
         SampleSet: Normal\n\
         Mode: 0\n\n\
         [Metadata]\n\
         Title:{title}\n\
         Artist:{artist}\n\
         Creator:Workbench\n\
         Version:{version}\n\n\
         [Difficulty]\n\
         HPDrainRate:5\n\
         CircleSize:4\n\
         OverallDifficulty:8\n\
         ApproachRate:9\n\
         SliderMultiplier:1.4\n\
         SliderTickRate:1\n\n\
         [TimingPoints]\n\
         0,500,4,1,0,100,1,0\n\n\
         [HitObjects]\n\
         {hit_objects}\n"
    )
}

fn write_osu(dir: &Path, filename: &str, content: &str) -> PathBuf {
    let path = dir.join(filename);
    let _ = safe_write::write_new(&path, content.as_bytes());
    path
}

fn write_six_diff_mapset(dir: &Path) -> PathBuf {
    let diffs = [
        ("Easy", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,8,0:0:0:0:"),
        ("Normal", "256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,2,0:0:0:0:\n256,192,2000,1,8,0:0:0:0:"),
        ("Hard", "256,192,1000,1,0,0:0:0:0:\n256,192,1250,1,2,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:\n256,192,2000,1,4,0:0:0:0:"),
        ("Insane", "256,192,500,1,0,0:0:0:0:\n256,192,1000,1,8,0:0:0:0:\n256,192,1500,1,2,0:0:0:0:\n256,192,2000,1,12,0:0:0:0:"),
        ("Expert", "256,192,500,1,0,0:0:0:0:\n256,192,750,1,2,0:0:0:0:\n256,192,1000,1,8,0:0:0:0:\n256,192,1250,1,4,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:"),
        ("Hitsounds", "256,192,500,1,0,3:3:0:90:\n256,192,1000,1,8,1:2:0:95:\n256,192,1500,1,2,2:2:0:80:\n256,192,2000,1,4,3:3:0:100:"),
    ];
    let mut primary = PathBuf::new();
    for (version, objs) in diffs {
        let name = format!("Workbench - Six Diffs (Fixture) [{version}].osu");
        let path = write_osu(dir, &name, &osu_document("Workbench", "Six Diffs", version, objs));
        if version == "Hitsounds" {
            primary = path;
        }
    }
    primary
}

fn write_zero_track_keysounds(dir: &Path) -> PathBuf {
    let objs = "256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:";
    write_osu(
        dir,
        "Workbench - Empty Keysounds (Fixture) [Normal].osu",
        &osu_document("Workbench", "Empty Keysounds", "Normal", objs),
    )
}

fn write_twenty_strip_mixer(dir: &Path) -> PathBuf {
    let mut objs = String::new();
    for i in 1..=20 {
        let time = i * 250;
        objs.push_str(&format!("256,192,{time},1,0,0:0:0:85:lane_{i:02}.wav\n"));
    }
    write_osu(
        dir,
        "Workbench - Twenty Strips (Fixture) [Mixer Stress].osu",
        &osu_document("Workbench", "Twenty Strips", "Mixer Stress", objs.trim_end()),
    )
}

fn write_long_titles(dir: &Path) -> PathBuf {
    let artist = "Camellia feat. Nanahira & Guests (Extended Remix Ensemble 2026)";
    let title = "Supercalifragilisticexpialidocious Unreasonably Long Beatmap Title 音楽テスト";
    let version = "Extraordinarily Long Difficulty Name With Nested (Parentheses) & Unicode 音楽 v2";
    let objs = "256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:\n256,192,2000,1,4,0:0:0:0:";
    write_osu(
        dir,
        "Workbench - Long Title (Fixture) [Long].osu",
        &osu_document(artist, title, version, objs),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_workbench_fixtures_build_and_open_cleanly() {
        let root = std::env::temp_dir().join(format!("dawsu-workbench-test-{}", std::process::id()));
        for kind in FixtureKind::ALL {
            let _native = load_fixture(&root, kind);
        }
        let _ = fs::remove_dir_all(&root);
    }
}
