//! Listening to a song of the song list without opening its mapset. A worker reads the song and
//! makes its waveform, and it plays from the map's preview point, as osu!'s song select does. One
//! song is in memory at a time; leaving the list stops it and frees it. Nothing here writes a file.

use crate::Application;
use crate::mapset_overview::path_key;
use crate::media_preview::ListenOwner;
use crate::waveform::{self, WaveBin};
use dawsu_audio::AudioClip;
use dawsu_media_pool::wave::WaveLevels;
use dawsu_osu_format::OsuFile;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

/// Without a preview point osu! starts at this share of the song (`PrepareTrackForPreview` in
/// osu!lazer 2026.1026.0, `WorkingBeatmap.cs:134`).
const NO_PREVIEW_POINT: f64 = 0.4;

/// A song the list has read: its waveform as the Song row draws it, and where listening starts.
#[derive(Clone, Debug)]
pub struct ListedSong {
    pub duration_ms: f64,
    pub preview_ms: f64,
    /// The kiai parts of the difficulty the song was read from.
    pub kiai: Vec<(f64, f64)>,
    pub bins: Arc<Vec<WaveBin>>,
    pub levels: Arc<WaveLevels>,
}

/// What the list shows of the open song's sound.
#[derive(Clone, Debug, Default)]
pub struct ListedSongView<'a> {
    pub song: Option<&'a ListedSong>,
    pub loading: bool,
    /// Listen was pressed: it plays, or starts when the song is read.
    pub listening: bool,
    /// Where it plays now.
    pub position_ms: Option<f64>,
    /// Why the song can't be heard, in plain words.
    pub error: Option<&'a str>,
}

struct Read {
    song: ListedSong,
    clip: Arc<AudioClip>,
}

struct Job {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Read, String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The list's one song (a field of `PlaybackState`).
#[derive(Default)]
pub(crate) struct SongListen {
    /// The mapset folder on show, as a path key.
    folder: Option<String>,
    job: Option<Job>,
    read: Option<Read>,
    error: Option<String>,
    /// Play as soon as the song is read.
    wanted: bool,
    /// Without an audio device: when it started, and from where.
    headless: Option<(Instant, f64)>,
}

impl SongListen {
    pub(crate) fn is_active(&self) -> bool {
        self.job.is_some()
    }
}

/// Where listening starts in a song of `duration_ms`.
fn preview_start(preview_ms: Option<f64>, duration_ms: f64) -> f64 {
    preview_ms.filter(|ms| (0.0..=duration_ms).contains(ms)).unwrap_or(duration_ms * NO_PREVIEW_POINT)
}

/// The open map's song: its folder, the name in the map, and the sound.
type OpenSong = (PathBuf, String, Arc<AudioClip>);

/// Reads the song that `map` names. When it is the open map's song, it is not decoded again.
fn read(map: &Path, open: Option<OpenSong>, cancel: &AtomicBool) -> Result<Read, String> {
    let stopped = || cancel.load(Ordering::Relaxed);
    let bytes = std::fs::read(map).map_err(|_| "The difficulty could not be read".to_string())?;
    let file = OsuFile::read(bytes).file;
    let name = file.general("AudioFilename").filter(|name| !name.is_empty()).ok_or("The difficulty names no song file")?;
    let folder = map.parent().ok_or("The difficulty has no folder")?;
    let song = crate::safe_child(folder, &name).map_err(|_| format!("\"{name}\" is not in the mapset's folder"))?;
    let same = |(folder, name, _): &OpenSong| crate::safe_child(folder, name).is_ok_and(|path| path == song);
    let clip = match open.filter(same) {
        Some((_, _, clip)) => clip,
        None => dawsu_audio::decode_with_cancel(&song, &stopped).map_err(|_| format!("\"{name}\" could not be played"))?,
    };
    if stopped() {
        return Err(String::new());
    }
    let duration_ms = clip.duration_ms();
    let kiai = crate::mapset_overview::kiai_intervals(&file.timing_points(), duration_ms);
    let preview_ms = preview_start(file.general("PreviewTime").and_then(|v| v.parse().ok()), duration_ms);
    let bins = Arc::new(waveform::analyse(&clip));
    if stopped() {
        return Err(String::new());
    }
    let levels = Arc::new(WaveLevels::from_samples(&clip.samples, clip.channels, clip.sample_rate));
    Ok(Read { song: ListedSong { duration_ms, preview_ms, kiai, bins, levels }, clip })
}

impl Application {
    /// Called every frame by the song list with a difficulty of the song it has open: reads that
    /// song on a worker. Another song takes over its playback. `None`: no song is open or the list
    /// is closed; it stops and the song is freed.
    pub fn show_listed_song(&mut self, map: Option<&Path>) {
        let folder = map.and_then(Path::parent).map(path_key);
        if self.playback.song_listen.folder == folder {
            return;
        }
        let playing = self.playback.song_listen.wanted || self.is_listed_song_playing();
        self.stop_listed_song();
        self.playback.song_listen = SongListen { folder: folder.clone(), wanted: playing && folder.is_some(), ..SongListen::default() };
        if let Some(map) = map.filter(|_| folder.is_some()) {
            let document = self.doc_session.document.as_ref();
            let named = document.and_then(|d| Some((d.path.parent()?.to_path_buf(), d.file.general("AudioFilename")?)));
            let open = named.zip(self.playback.song.clone()).map(|((folder, name), clip)| (folder, name, clip));
            let cancel = Arc::new(AtomicBool::new(false));
            let (tx, rx) = mpsc::channel();
            let (map, stop) = (map.to_path_buf(), Arc::clone(&cancel));
            let worker = std::thread::Builder::new().name("dawsu-song-list".into()).spawn(move || {
                let _ = tx.send(read(&map, open, &stop));
            });
            match worker {
                Ok(_) => self.playback.song_listen.job = Some(Job { cancel, rx }),
                Err(error) => self.playback.song_listen.error = Some(format!("The song could not be read: {error}")),
            }
        }
        self.bump_view_revision();
    }

    /// Plays the list's song from its preview point, or stops it. While the song is still being
    /// read it starts (or not) once it is there. The open map stops playing first.
    pub fn toggle_listed_song(&mut self) {
        if self.is_listed_song_playing() || self.playback.song_listen.wanted {
            self.stop_listed_song();
        } else if self.playback.song_listen.job.is_some() {
            self.playback.song_listen.wanted = true;
        } else if let Some(read) = &self.playback.song_listen.read {
            let from = read.song.preview_ms;
            self.play_listed_song(from);
        }
        self.bump_view_revision();
    }

    /// Plays the list's song from `ms`.
    pub fn play_listed_song(&mut self, ms: f64) {
        let Some(read) = &self.playback.song_listen.read else {
            return;
        };
        let (clip, ms) = (Arc::clone(&read.clip), ms.clamp(0.0, read.song.duration_ms));
        if self.is_playing() {
            self.stop();
        }
        self.stop_media_preview();
        self.playback.listen_owner = ListenOwner::SongList;
        self.playback.song_listen.wanted = false;
        if let Some(audio) = &self.playback.audio {
            let frame = ms * f64::from(clip.sample_rate) / 1000.0;
            audio.listen_from(Some(clip), frame, false);
        } else {
            self.playback.song_listen.headless = Some((Instant::now(), ms));
        }
        self.bump_view_revision();
    }

    /// Stops the list's song; what was read stays.
    pub fn stop_listed_song(&mut self) {
        self.playback.song_listen.wanted = false;
        self.playback.song_listen.headless = None;
        if self.playback.listen_owner == ListenOwner::SongList {
            self.playback.listen_owner = ListenOwner::None;
            if let Some(audio) = &self.playback.audio {
                audio.listen(None);
            }
            self.bump_view_revision();
        }
    }

    pub fn is_listed_song_playing(&self) -> bool {
        self.listed_song_position().is_some()
    }

    fn listed_song_position(&self) -> Option<f64> {
        if self.playback.listen_owner != ListenOwner::SongList {
            return None;
        }
        if let Some(audio) = &self.playback.audio {
            return audio.listen_progress().map(|(at, _)| at);
        }
        let (started, from) = self.playback.song_listen.headless?;
        let at = from + started.elapsed().as_secs_f64() * 1000.0;
        let end = self.playback.song_listen.read.as_ref()?.song.duration_ms;
        (at < end).then_some(at)
    }

    /// The sound of the song the list has open.
    pub fn listed_song(&self) -> ListedSongView<'_> {
        let state = &self.playback.song_listen;
        let position_ms = self.listed_song_position();
        ListedSongView {
            song: state.read.as_ref().map(|read| &read.song),
            loading: state.job.is_some(),
            listening: state.wanted || position_ms.is_some(),
            position_ms,
            error: state.error.as_deref(),
        }
    }

    pub(crate) fn poll_song_listen(&mut self) {
        let state = &mut self.playback.song_listen;
        let answer = match state.job.as_ref().map(|job| job.rx.try_recv()) {
            Some(Ok(answer)) => answer,
            Some(Err(mpsc::TryRecvError::Disconnected)) => Err("The song could not be read".into()),
            Some(Err(mpsc::TryRecvError::Empty)) => return,
            None => {
                if self.playback.listen_owner == ListenOwner::SongList && !self.is_listed_song_playing() {
                    // It played to its end.
                    self.stop_listed_song();
                }
                return;
            }
        };
        state.job = None;
        match answer {
            Ok(read) => {
                let from = read.song.preview_ms;
                state.read = Some(read);
                if state.wanted {
                    self.play_listed_song(from);
                }
            }
            Err(error) => {
                state.error = Some(error);
                state.wanted = false;
            }
        }
        self.bump_view_revision();
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/song_listen/tests.rs"]
mod tests;
