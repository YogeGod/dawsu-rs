//! A made-up mapset for the pictures: five difficulties and a hitsound difficulty that stops at
//! 2:30, with copies that are done, slightly off and half done, a background and a song.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

const BEAT: f64 = 60_000.0 / 174.0;
const LENGTH_MS: f64 = 222_000.0;
/// The last hitsound.
const STOP_MS: f64 = 150_000.0;
/// The kiai parts, in ms.
const KIAI: [(f64, f64); 3] = [(51_034.0, 59_310.0), (108_965.0, 125_517.0), (151_034.0, 166_896.0)];

fn kiai(ms: f64) -> bool {
    KIAI.iter().any(|(from, to)| (*from..*to).contains(&ms))
}

/// The hitsounds of the song at beat `i`: osu!'s bits (2 whistle, 4 finish, 8 clap) and a volume.
fn sound(i: usize, ms: f64) -> (u8, u8) {
    let quiet = ms < 16_000.0;
    let clap = i % 4 == 2 && !quiet;
    let whistle = i.is_multiple_of(2);
    let finish = i % 64 == 48 && !quiet;
    let bits = u8::from(whistle) * 2 + u8::from(finish) * 4 + u8::from(clap) * 8;
    (
        bits,
        if quiet {
            35
        } else if kiai(ms) {
            85
        } else {
            60
        },
    )
}

/// How a difficulty differs from the hitsound difficulty.
#[derive(Clone, Copy)]
enum Copied {
    All,
    /// Everything but a few claps too many.
    Nearly,
    /// Up to this time.
    Until(f64),
}

fn objects(every: usize, copied: Option<Copied>) -> String {
    let mut out = String::new();
    let mut i = 0;
    while (i as f64) * BEAT / 2.0 < LENGTH_MS - 4000.0 {
        let ms = i as f64 * BEAT / 2.0;
        // A few breaks, so the rows are not one solid line.
        let pause = (60_000.0..75_000.0).contains(&ms) || (126_000.0..134_000.0).contains(&ms) || (167_000.0..176_000.0).contains(&ms);
        if i % every == 0 && !pause {
            let (mut bits, mut volume) = sound(i / 2, ms);
            if i % 2 == 1 {
                (bits, volume) = (0, volume);
            }
            match copied {
                _ if ms > STOP_MS => (bits, volume) = (0, 60),
                Some(Copied::Until(end)) if ms > end => (bits, volume) = (0, 60),
                Some(Copied::Nearly) if [130, 131, 296].contains(&i) => bits |= 8,
                _ => {}
            }
            let (x, y) = (64 + (i * 37) % 384, 64 + (i * 53) % 256);
            let _ = writeln!(out, "{x},{y},{ms:.0},1,{bits},0:0:0:{volume}:");
        }
        i += 1;
    }
    out
}

fn difficulty(version: &str, objects: &str) -> String {
    let mut lines = format!("0,{BEAT},4,2,1,60,1,0\n");
    for (from, to) in KIAI {
        let _ = write!(lines, "{from},-100,4,2,1,60,0,1\n{to},-100,4,2,1,60,0,0\n");
    }
    let bookmarks = "59310,75000,126000,166896";
    format!(
        "osu file format v14\n\n[General]\nAudioFilename: audio.wav\nPreviewTime: 108965\nSampleSet: Soft\nMode: 0\n\n[Editor]\nBookmarks: {bookmarks}\n\n\
         [Metadata]\nTitle:Paper Lanterns\nTitleUnicode:Paper Lanterns\nArtist:Mizuiro Orchestra\nArtistUnicode:Mizuiro Orchestra\nCreator:Kettlefish\n\
         Version:{version}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n\
         [Events]\n0,0,\"bg.png\",0,0\n\n[TimingPoints]\n{lines}\n[HitObjects]\n{objects}"
    )
}

/// A dusk sky with a few round lanterns.
fn background(path: &Path) {
    let (w, h) = (1280u32, 720u32);
    let lanterns = [(560.0, 60.0, 90.0), (760.0, 250.0, 150.0), (1030.0, 190.0, 260.0f32)];
    let picture = image::RgbImage::from_fn(w, h, |x, y| {
        let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
        let mut c = [60.0 + 90.0 * fx, 24.0 + 40.0 * fx * fy, 58.0 + 50.0 * (1.0 - fy)];
        for (cx, cy, r) in lanterns {
            let d = (((x as f32 - cx) / r).powi(2) + ((y as f32 - cy) / (r * 0.94)).powi(2)).sqrt();
            let glow = (1.0 - (d - 1.0) * 1.6).clamp(0.0, 1.0);
            let light = (1.0 - d * 0.8).clamp(0.0, 1.0);
            let warm = [250.0, 130.0 + 110.0 * light, 60.0 + 120.0 * light];
            let k = if d < 1.0 { 0.95 } else { glow * 0.35 };
            for i in 0..3 {
                c[i] = c[i] * (1.0 - k) + warm[i] * k;
            }
        }
        image::Rgb(c.map(|v| v.clamp(0.0, 255.0) as u8))
    });
    picture.save(path).expect("write the background");
}

/// A quiet click on every beat, louder in the kiai parts: enough for a waveform.
fn song(path: &Path) {
    const RATE: usize = 8000;
    let samples = (LENGTH_MS / 1000.0) as usize * RATE;
    let mut wav = Vec::with_capacity(44 + samples);
    wav.extend(b"RIFF");
    wav.extend((36 + samples as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    for (v, long) in [(16u32, true), (1, false), (1, false), (RATE as u32, true), (RATE as u32, true), (1, false), (8, false)] {
        if long {
            wav.extend(v.to_le_bytes());
        } else {
            wav.extend((v as u16).to_le_bytes());
        }
    }
    wav.extend(b"data");
    wav.extend((samples as u32).to_le_bytes());
    for i in 0..samples {
        let ms = i as f64 * 1000.0 / RATE as f64;
        let level = if ms < 16_000.0 || (60_000.0..75_000.0).contains(&ms) {
            0.18
        } else if kiai(ms) {
            0.8
        } else {
            0.5
        };
        let fall = (-(ms % (BEAT / 2.0)) / 70.0).exp();
        let tone = (i as f64 * 0.35).sin() * 0.7 + (i as f64 * 1.9).sin() * 0.3;
        wav.push((128.0 + 120.0 * level * fall * tone).clamp(0.0, 255.0) as u8);
    }
    fs::write(path, wav).expect("write the song");
}

/// The star ratings of the difficulties, for `set_mapset_overview_stars`.
pub(crate) const STARS: [(&str, f64); 5] = [("Afterglow", 6.1), ("Insane", 4.9), ("Hard", 3.6), ("Normal", 2.4), ("Easy", 1.8)];

/// Writes the mapset into `folder` and returns the hitsound difficulty.
pub(crate) fn write(folder: &Path) -> PathBuf {
    fs::create_dir_all(folder).expect("create the mapset folder");
    background(&folder.join("bg.png"));
    song(&folder.join("audio.wav"));
    let file = |version: &str| folder.join(format!("Mizuiro Orchestra - Paper Lanterns (Kettlefish) [{version}].osu"));
    for (version, every, copied) in [
        ("Hitsounds", 1, None),
        ("Afterglow", 1, Some(Copied::All)),
        ("Insane", 1, Some(Copied::Nearly)),
        ("Hard", 2, Some(Copied::Until(110_000.0))),
        ("Normal", 4, Some(Copied::Until(59_000.0))),
        ("Easy", 8, Some(Copied::Until(56_000.0))),
    ] {
        fs::write(file(version), difficulty(version, &objects(every, copied))).expect("write a difficulty");
    }
    file("Hitsounds")
}
