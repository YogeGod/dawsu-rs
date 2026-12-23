//! The small backgrounds in the song list, decoded on a worker. The last 128 stay in memory.

use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc;

const MAX_THUMBS: usize = 128;
const MAX_THUMBS_IN_FLIGHT: usize = 32;

struct DecodedThumb {
    folder: String,
    image: Option<(usize, usize, Vec<u8>)>,
}

#[derive(Default)]
pub(super) struct Thumbs {
    /// By folder: when it was last shown, and the picture (`None`: the mapset has none).
    kept: HashMap<String, (u64, Option<egui::TextureHandle>)>,
    tick: u64,
    in_flight: HashSet<String>,
    asks: Option<mpsc::Sender<(String, String)>>,
    answers: Option<mpsc::Receiver<DecodedThumb>>,
}

impl Thumbs {
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.kept.is_empty() && self.in_flight.is_empty() && self.asks.is_none()
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        let mut uploaded = 0usize;
        let mut disconnected = false;
        if let Some(rx) = &self.answers {
            while uploaded < 4 {
                match rx.try_recv() {
                    Ok(decoded) => {
                        self.in_flight.remove(&decoded.folder);
                        let tex = decoded.image.map(|(w, h, rgba)| {
                            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                            ctx.load_texture(format!("bg-{}", decoded.folder), img, egui::TextureOptions::LINEAR)
                        });
                        self.tick = self.tick.wrapping_add(1);
                        self.kept.insert(decoded.folder, (self.tick, tex));
                        while self.kept.len() > MAX_THUMBS {
                            if let Some(oldest) = self.kept.iter().min_by_key(|(_, (tick, _))| *tick).map(|(k, _)| k.clone()) {
                                self.kept.remove(&oldest);
                            } else {
                                break;
                            }
                        }
                        uploaded += 1;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected {
            self.asks = None;
            self.answers = None;
            self.in_flight.clear();
        }
        if uploaded > 0 || !self.in_flight.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    pub(super) fn get(&mut self, folder: &str, sample_osu: &str) -> Option<(egui::TextureId, [usize; 2])> {
        if let Some((tick, handle)) = self.kept.get_mut(folder) {
            self.tick = self.tick.wrapping_add(1);
            *tick = self.tick;
            return handle.as_ref().map(|t| (t.id(), t.size()));
        }
        if sample_osu.is_empty() || self.in_flight.contains(folder) || self.in_flight.len() >= MAX_THUMBS_IN_FLIGHT {
            return None;
        }
        if self.asks.is_none() {
            let (req_tx, req_rx) = mpsc::channel::<(String, String)>();
            let (res_tx, res_rx) = mpsc::channel::<DecodedThumb>();
            std::thread::spawn(move || {
                while let Ok((folder, sample_osu)) = req_rx.recv() {
                    let image = decode_thumb_rgba(&sample_osu);
                    if res_tx.send(DecodedThumb { folder, image }).is_err() {
                        break;
                    }
                }
            });
            self.asks = Some(req_tx);
            self.answers = Some(res_rx);
        }
        if let Some(tx) = &self.asks
            && tx.send((folder.to_string(), sample_osu.to_string())).is_ok()
        {
            self.in_flight.insert(folder.to_string());
        }
        None
    }
}

fn decode_thumb_rgba(sample_osu: &str) -> Option<(usize, usize, Vec<u8>)> {
    if sample_osu.is_empty() {
        return None;
    }
    let bg = dawsu_application::view::resolve_mapset_background_path(std::path::Path::new(sample_osu))?;
    let meta = std::fs::metadata(&bg).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 12 * 1024 * 1024 {
        return None;
    }
    let bytes = std::fs::read(&bg).ok()?;
    let decoded = image::load_from_memory(&bytes).ok()?;
    let small = decoded.thumbnail(320, 180).to_rgba8();
    Some((small.width() as usize, small.height() as usize, small.into_raw()))
}
