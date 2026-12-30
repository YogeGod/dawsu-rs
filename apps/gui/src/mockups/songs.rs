//! A made-up Songs folder for the pictures of the song list: the `lanterns` mapset and a few
//! simpler ones, some hitsounded, some not, some half.

use super::lanterns;
use dawsu_test_support::osu_db::{DbMap, osu_db};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

struct Song {
    title: &'static str,
    artist: &'static str,
    creator: &'static str,
    seconds: u32,
    /// Hitsounds up to here; 0 without any.
    until: u32,
    difficulties: &'static [&'static str],
    sky: [u8; 3],
    ground: [u8; 3],
}

const SONGS: [Song; 9] = [
    Song {
        title: "Whale Fall",
        artist: "Halcyon Drift",
        creator: "Osprey",
        seconds: 291,
        until: 90,
        difficulties: &["Hitsounds", "Normal", "Hard", "Insane"],
        sky: [30, 96, 110],
        ground: [12, 40, 60],
    },
    Song {
        title: "Last Train to Summer",
        artist: "Hoshino Relay",
        creator: "Kettlefish",
        seconds: 89,
        until: 89,
        difficulties: &["Easy", "Normal", "Hard"],
        sky: [150, 200, 235],
        ground: [90, 150, 90],
    },
    Song {
        title: "Moonlit Ferry",
        artist: "Adelheid Voss",
        creator: "marrowgate",
        seconds: 158,
        until: 142,
        difficulties: &["Easy", "Hard", "Insane"],
        sky: [30, 50, 80],
        ground: [20, 26, 40],
    },
    Song {
        title: "Glass Orchard",
        artist: "Petrichor Club",
        creator: "Junebug",
        seconds: 188,
        until: 0,
        difficulties: &["Easy", "Normal", "Hard", "Insane", "Extra"],
        sky: [170, 215, 225],
        ground: [225, 150, 170],
    },
    Song {
        title: "Comet Observatory",
        artist: "Ada Ward",
        creator: "sollune",
        seconds: 322,
        until: 0,
        difficulties: &["Hard", "Insane"],
        sky: [24, 34, 70],
        ground: [200, 110, 60],
    },
    Song {
        title: "Koi Pond Interlude",
        artist: "Sable & Reed",
        creator: "Osprey",
        seconds: 125,
        until: 125,
        difficulties: &["Easy", "Normal", "Hard"],
        sky: [20, 90, 80],
        ground: [16, 60, 50],
    },
    Song {
        title: "Skyline at Six",
        artist: "Concourse D",
        creator: "marrowgate",
        seconds: 235,
        until: 0,
        difficulties: &["Normal", "Hard", "Insane"],
        sky: [230, 140, 160],
        ground: [70, 50, 110],
    },
    Song {
        title: "Thin Air",
        artist: "Alpenglow",
        creator: "Junebug",
        seconds: 256,
        until: 35,
        difficulties: &["Easy", "Normal", "Hard", "Insane"],
        sky: [90, 150, 200],
        ground: [50, 80, 120],
    },
    Song {
        title: "Night Market",
        artist: "Tangerine Static",
        creator: "sollune",
        seconds: 201,
        until: 201,
        difficulties: &["Hard"],
        sky: [60, 20, 70],
        ground: [220, 90, 60],
    },
];

impl Song {
    fn write(&self, songs: &Path) -> PathBuf {
        let folder = songs.join(format!("{} - {}", self.artist, self.title));
        std::fs::create_dir_all(&folder).expect("create a mapset folder");
        let mix = |a: u8, b: u8, t: f32| (f32::from(a) * (1.0 - t) + f32::from(b) * t) as u8;
        let picture = image::RgbImage::from_fn(320, 180, |x, y| {
            let hill = 0.62 + 0.12 * (x as f32 * 0.03 + self.seconds as f32).sin();
            let t = y as f32 / 180.0;
            let light = if ((x as f32 - 230.0).powi(2) + (y as f32 - 60.0).powi(2)).sqrt() < 26.0 { 0.75 } else { 0.0 };
            let base = if t > hill { self.ground } else { [0, 1, 2].map(|i| mix(self.sky[i], self.ground[i], t * 0.6)) };
            image::Rgb(base.map(|v| mix(v, 250, light)))
        });
        picture.save(folder.join("bg.png")).expect("write a background");
        let mut first = PathBuf::new();
        for (n, version) in self.difficulties.iter().enumerate() {
            let mut objects = String::new();
            let step = [345, 690, 1035][n % 3];
            let mut ms = 1000;
            while ms < self.seconds * 1000 - 2000 {
                let beat = ms / 345;
                let hitsounded = ms < self.until * 1000;
                let bits = if !hitsounded { 0 } else { [2, 0, 8, 0, 2, 2, 8, 4][(beat % 8) as usize] };
                let volume = [35, 60, 85][(ms / 40_000 % 3) as usize];
                if ms % 50_000 > 6_000 {
                    let _ = writeln!(objects, "{},{},{ms},1,{bits},0:0:0:{volume}:", 64 + beat * 37 % 384, 64 + beat * 53 % 256);
                }
                ms += step;
            }
            let path = folder.join(format!("{} - {} ({}) [{version}].osu", self.artist, self.title, self.creator));
            let osu = format!(
                "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:{}\nArtist:{}\nCreator:{}\nVersion:{version}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[Events]\n0,0,\"bg.png\",0,0\n\n[TimingPoints]\n0,345,4,2,1,60,1,0\n\n[HitObjects]\n{objects}",
                self.title, self.artist, self.creator
            );
            std::fs::write(&path, osu).expect("write a difficulty");
            if n == 0 {
                first = path;
            }
        }
        first
    }
}

/// The stars of a difficulty in osu!.db.
fn stars(version: &str) -> f64 {
    lanterns::STARS.iter().find(|(name, _)| *name == version).map_or(if version == "Extra" { 5.8 } else { 0.0 }, |(_, stars)| *stars)
}

/// osu!.db with every song, next to the Songs folder.
fn write_db(root: &Path) {
    let named =
        |artist: &str, title: &str, creator: &str, version: &str| (format!("{artist} - {title}"), format!("{artist} - {title} ({creator}) [{version}].osu"));
    let lanterns = lanterns::STARS.iter().map(|(version, _)| *version).chain(["Hitsounds"]);
    let lanterns = lanterns.map(|version| ("Mizuiro Orchestra", "Paper Lanterns", "Kettlefish", version, 174.0, 222));
    let others = SONGS.iter().flat_map(|s| s.difficulties.iter().map(move |version| (s.artist, s.title, s.creator, *version, 60_000.0 / 345.0, s.seconds)));
    let all: Vec<_> = lanterns.chain(others).map(|map| (map, named(map.0, map.1, map.2, map.3))).collect();
    let maps: Vec<DbMap<'_>> = all
        .iter()
        .map(|((artist, title, creator, version, bpm, seconds), (folder, file))| DbMap {
            artist,
            title,
            creator,
            version,
            folder,
            file,
            stars: stars(version),
            bpm: *bpm,
            length_ms: (*seconds * 1000).cast_signed(),
        })
        .collect();
    std::fs::write(root.join("osu!.db"), osu_db(&maps)).expect("write osu!.db");
}

/// Writes the Songs folder, and returns it with a map of every song.
pub(crate) fn write(root: &Path) -> (PathBuf, Vec<PathBuf>) {
    let songs = root.join("Songs");
    std::fs::create_dir_all(&songs).expect("create the Songs folder");
    write_db(root);
    let mut maps = vec![lanterns::write(&songs.join("Mizuiro Orchestra - Paper Lanterns"))];
    maps.extend(SONGS.iter().map(|song| song.write(&songs)));
    (songs, maps)
}
