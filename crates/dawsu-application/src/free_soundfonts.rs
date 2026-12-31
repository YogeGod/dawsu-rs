//! Free instruments for Keysounds that dawsu! downloads when the user asks (owner decision,
//! 22 December 2026). All of them are in the public domain (CC0), so their sounds may go into any
//! shared or ranked map. Every address is one fixed release, and a file that differs is refused.
#![cfg_attr(not(feature = "stem-separation"), allow(dead_code))]

use crate::Application;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;

/// One instrument of the FreePats project.
#[derive(Debug, PartialEq)]
pub struct FreeSoundFont {
    pub name: &'static str,
    pub about: &'static str,
    /// The download, its folder and the `.sfz` in it all have this name.
    file: &'static str,
    repository: &'static str,
    sha256: &'static str,
    /// Bytes to download.
    pub size: u64,
}

pub const FREE_SOUNDFONTS: [FreeSoundFont; 4] = [
    FreeSoundFont {
        name: "Upright piano",
        about: "A real Kawai upright piano, soft and loud.",
        file: "UprightPianoKW-20220221",
        repository: "upright-piano-KW",
        sha256: "3d602dcff94bcf9fb9b2d78df8c689814c895fd2776ee104a95b73c44bdc7e18",
        size: 32_413_525,
    },
    FreeSoundFont {
        name: "Glass bells",
        about: "Glasses of water, tuned from A4 to G6.",
        file: "Glass-20191227",
        repository: "glass",
        sha256: "9506bd3f9021f1cbc431c7a6a0ba193fa38e4f3b4f3126b308edcfab56a066ee",
        size: 10_628_855,
    },
    FreeSoundFont {
        name: "Spanish guitar",
        about: "A classical guitar with nylon strings.",
        file: "SpanishClassicalGuitar-20190618",
        repository: "spanish-classical-guitar",
        sha256: "173f775222991061291767724d57c7c21242a3c3254407b266aabd548df23dbb",
        size: 4_943_846,
    },
    FreeSoundFont {
        name: "Synth drums",
        about: "Kicks, snares, hats, toms and claps of an old drum machine, one per key from C3 up.",
        file: "SynthesizerPercussion-20220718",
        repository: "synthesizer-percussion",
        sha256: "07d58651820247ba2b57d0e3cac0b1e0734a9773d92c3bcddc48bbb9f3fcdeb8",
        size: 1_663_420,
    },
];

impl FreeSoundFont {
    /// The project's own page, with the licence.
    pub fn page(&self) -> String {
        format!("https://github.com/freepats/{}", self.repository)
    }

    fn url(&self) -> String {
        format!("{}/releases/download/v1.0.0/{}.zip", self.page(), self.file)
    }

    fn folder(&self, data_root: &Path) -> PathBuf {
        data_root.join("soundfonts").join(self.file)
    }

    fn instrument(&self, data_root: &Path) -> PathBuf {
        self.folder(data_root).join(format!("{}.sfz", self.file))
    }
}

/// The download that runs, for the track that asked for it.
pub(crate) struct FreeSoundFontDownload {
    font: usize,
    track: u64,
    map: Option<PathBuf>,
    got: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    done: mpsc::Receiver<Result<(), String>>,
}

/// Cancelled, or dawsu! closes: the thread stops, and does nothing more when it is finished.
impl Drop for FreeSoundFontDownload {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

/// A finished download: the instrument, and the track to load it on while its map is still open.
#[derive(Debug, PartialEq)]
pub struct DownloadedSoundFont {
    pub name: &'static str,
    pub path: PathBuf,
    pub track: Option<u64>,
}

impl Application {
    /// The instrument on this computer, when it was downloaded before.
    pub fn free_soundfont_file(&self, font: &FreeSoundFont) -> Option<PathBuf> {
        Some(font.instrument(&self.shell.data_root)).filter(|path| path.is_file())
    }

    /// Downloads `FREE_SOUNDFONTS[font]` in the background for the keysound track `track`.
    #[cfg(feature = "stem-separation")]
    pub fn download_free_soundfont(&mut self, font: usize, track: u64) -> Result<(), String> {
        self.fetch_free_soundfont(font, track, |font, folder, got, cancel| {
            dawsu_stems::download_folder_atomic(&font.url(), folder, (font.sha256, font.size), cancel, |bytes, _| got.store(bytes, Ordering::Relaxed))
        })
    }

    #[cfg(not(feature = "stem-separation"))]
    pub fn download_free_soundfont(&mut self, _font: usize, _track: u64) -> Result<(), String> {
        Err("This build of dawsu! cannot download SoundFonts.".into())
    }

    fn fetch_free_soundfont(
        &mut self,
        font: usize,
        track: u64,
        fetch: impl FnOnce(&FreeSoundFont, &Path, &AtomicU64, &AtomicBool) -> Result<(), String> + Send + 'static,
    ) -> Result<(), String> {
        if self.plugins.free_soundfont.is_some() {
            return Err("Another SoundFont is downloading. Wait for it or cancel it.".into());
        }
        let wanted = FREE_SOUNDFONTS.get(font).ok_or("dawsu! does not know this SoundFont.")?;
        let (tell, done) = mpsc::channel();
        let (got, cancel) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let folder = wanted.folder(&self.shell.data_root);
        let (thread_got, thread_cancel) = (got.clone(), cancel.clone());
        std::thread::Builder::new()
            .name("dawsu-soundfont-download".into())
            .spawn(move || {
                let _ = tell.send(fetch(wanted, &folder, &thread_got, &thread_cancel));
            })
            .map_err(|e| format!("Could not start the download: {e}"))?;
        let map = self.document().map(|d| d.path.clone());
        self.plugins.free_soundfont = Some(FreeSoundFontDownload { font, track, map, got, cancel, done });
        Ok(())
    }

    /// Which of `FREE_SOUNDFONTS` downloads now, and how much of it is there (0 to 1).
    pub fn free_soundfont_progress(&self) -> Option<(usize, f32)> {
        let job = self.plugins.free_soundfont.as_ref()?;
        Some((job.font, (job.got.load(Ordering::Relaxed) as f32 / FREE_SOUNDFONTS[job.font].size as f32).min(1.0)))
    }

    /// Stops the download. Nothing of it stays on the disk.
    pub fn cancel_free_soundfont(&mut self) {
        self.plugins.free_soundfont = None;
    }

    /// The download once it is finished.
    pub fn take_free_soundfont(&mut self) -> Option<Result<DownloadedSoundFont, String>> {
        let job = self.plugins.free_soundfont.as_ref()?;
        let result = match job.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("The download stopped unexpectedly.".into()),
        };
        let job = self.plugins.free_soundfont.take()?;
        let font = &FREE_SOUNDFONTS[job.font];
        let same_map = job.map.is_some() && job.map.as_deref() == self.document().map(|d| d.path.as_path());
        Some(result.map_err(|error| format!("{}: {error}", font.name)).map(|()| DownloadedSoundFont {
            name: font.name,
            path: font.instrument(&self.shell.data_root),
            track: same_map.then_some(job.track),
        }))
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/free_soundfonts.rs"]
mod tests;
