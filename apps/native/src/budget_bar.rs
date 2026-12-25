//! Non-blocking mapset `.osz` size probe and shared Bancho upload-size budget bar (Wave 2 Task 4).
//!
//! Keeps disk traversal strictly off the 60 Hz UI thread (`MapsetBytesProbe` spawns one worker
//! thread per `(folder, revision)` change and polls `try_recv()`).

use dawsu_application::osz_budget::{format_mb, mapset_osz_uncompressed_bytes};
use eframe::egui::{self, Color32, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// Polls uncompressed mapset bytes on a background thread without ever blocking `egui::App::update`.
#[derive(Default)]
pub struct MapsetBytesProbe {
    key: Option<(PathBuf, u64)>,
    bytes: Option<u64>,
    rx: Option<mpsc::Receiver<(PathBuf, u64, u64)>>,
}

impl MapsetBytesProbe {
    /// Returns the latest scanned uncompressed byte total for `folder` at `revision` (`None` while
    /// the initial scan for a folder is still running).
    pub fn poll(&mut self, ctx: &egui::Context, folder: Option<&Path>, revision: u64) -> Option<u64> {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok((path, rev, total)) => {
                    if self.key.as_ref().is_some_and(|(k, r)| *k == path && *r == rev) {
                        self.bytes = Some(total);
                    }
                    self.rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
        }
        let Some(folder) = folder else {
            self.key = None;
            self.bytes = None;
            self.rx = None;
            return None;
        };
        let desired = (folder.to_path_buf(), revision);
        if self.key.as_ref() != Some(&desired) {
            let folder_changed = self.key.as_ref().is_none_or(|(p, _)| p != folder);
            if folder_changed {
                self.bytes = None;
            }
            self.key = Some(desired);
            let scan_path = folder.to_path_buf();
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            std::thread::spawn(move || {
                let total = mapset_osz_uncompressed_bytes(&scan_path);
                let _ = tx.send((scan_path, revision, total));
            });
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        self.bytes
    }

    /// Resets cached state (e.g. when switching mapsets).
    pub fn clear(&mut self) {
        self.key = None;
        self.bytes = None;
        self.rx = None;
    }
}

/// Classifies `total_bytes` against `limit_bytes` for the Bancho budget bar
/// (`>= 85%` caution, `> 100%` over, matching `bounce::budget_tone`).
pub fn budget_status(total_bytes: u64, limit_bytes: u64) -> (&'static str, Color32) {
    let p = crate::theme::palette();
    if limit_bytes == 0 || total_bytes > limit_bytes {
        ("Over Bancho limit", p.error)
    } else if (total_bytes as f64) >= (limit_bytes as f64) * 0.85 {
        ("Near Bancho limit", p.warning)
    } else {
        ("Bancho safe", p.play)
    }
}

/// Renders the shared Bancho `.osz` size budget bar used across Bounce, Export…, and Export .osz….
pub fn show_bancho_budget_bar(ui: &mut egui::Ui, heading: &str, total_bytes: Option<u64>, limit_bytes: u64, secondary_note: Option<&str>) {
    let p = crate::theme::palette();
    let limit = limit_bytes.max(1);
    match total_bytes {
        Some(total) => {
            let (tag, colour) = budget_status(total, limit);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(format!("{heading}: {} / {}", format_mb(total), format_mb(limit))).size(11.5).color(p.text));
                ui.label(RichText::new(tag).size(11.0).color(colour));
            });
            let frac = ((total as f64) / (limit as f64)).clamp(0.0, 1.0) as f32;
            ui.add(egui::ProgressBar::new(frac).fill(colour).desired_height(6.0));
        }
        None => {
            ui.label(RichText::new(format!("{heading}: scanning mapset… (limit {})", format_mb(limit))).size(11.5).color(p.muted));
            ui.add(egui::ProgressBar::new(0.0).fill(p.border).desired_height(6.0));
        }
    }
    if let Some(note) = secondary_note {
        ui.label(RichText::new(note).size(10.5).color(p.muted));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn budget_status_transitions_safe_near_and_over() {
        let limit = 20 * 1024 * 1024;
        assert_eq!(budget_status(10 * 1024 * 1024, limit).0, "Bancho safe");
        assert_eq!(budget_status(16 * 1024 * 1024, limit).0, "Bancho safe"); // 80% < 85%
        assert_eq!(budget_status(17 * 1024 * 1024, limit).0, "Near Bancho limit"); // 85%
        assert_eq!(budget_status(21 * 1024 * 1024, limit).0, "Over Bancho limit");
    }

    #[test]
    fn probe_scans_folder_off_ui_thread_and_excludes_staging() {
        let scratch = Scratch::new("budget-probe-test");
        let root = scratch.path("map");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("song.mp3"), vec![0u8; 4096]).unwrap();
        std::fs::write(root.join(".dawsu-temp"), vec![0u8; 9999]).unwrap();

        let ctx = egui::Context::default();
        let mut probe = MapsetBytesProbe::default();
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        let mut seen = None;
        while std::time::Instant::now() < deadline {
            if let Some(bytes) = probe.poll(&ctx, Some(&root), 1) {
                seen = Some(bytes);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(seen, Some(4096));
    }
}
