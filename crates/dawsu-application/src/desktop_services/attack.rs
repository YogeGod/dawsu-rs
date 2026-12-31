//! Analysis for a filtered browser query. Only the background worker takes the cache lock.
use crate::media_pool::{MediaSampleEntry, resolve_media_path};
use crate::media_pool_query::MediaQueryRow;
use dawsu_audio::{AudioClip, decode_prefix_with_cancel};
pub use dawsu_sample_analysis::attack_match::AttackWave;
use dawsu_sample_analysis::attack_match::{Attack, measure};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

const MAX_FILES: usize = 512;
const MAX_FRAMES: usize = 480_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackQuery {
    pub root: PathBuf,
    pub anchor: String,
    pub window_ms: u32,
    pub limit_ms: u32,
}

#[derive(Default)]
pub struct AttackReport {
    pub unknown: usize,
    pub skipped: usize,
    pub anchor_unknown: bool,
    pub reference: Option<AttackWave>,
    pub matches: HashMap<usize, AttackWave>,
    pub too_long: usize,
}

#[derive(Default)]
struct Descriptors {
    // Limit and anchor affect ranking only. The enclosing browser query keys both.
    source: Option<(PathBuf, u64, u32)>,
    by_index: HashMap<usize, Option<Attack>>,
}

#[derive(Default, Clone)]
pub struct AttackCache(Arc<Mutex<Descriptors>>);

pub struct CancelAttack(Arc<AtomicBool>);
impl Drop for CancelAttack {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub struct AttackWork {
    cache: AttackCache,
    cancelled: Arc<AtomicBool>,
    query: AttackQuery,
    revision: u64,
    lanes: HashMap<String, Arc<AudioClip>>,
}

impl AttackCache {
    pub fn prepare(&self, query: AttackQuery, revision: u64, lanes: HashMap<String, Arc<AudioClip>>) -> (CancelAttack, AttackWork) {
        let cancelled = Arc::new(AtomicBool::new(false));
        (CancelAttack(cancelled.clone()), AttackWork { cache: self.clone(), cancelled, query, revision, lanes })
    }
}

impl AttackWork {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    fn analyze(&self, entry: &MediaSampleEntry) -> Option<Attack> {
        let clip = if let Some(clip) = self.lanes.get(&entry.rel_path) {
            clip.clone()
        } else {
            if entry.size_bytes == 0 || entry.size_bytes > 32 * 1024 * 1024 || entry.channels > 8 {
                return None;
            }
            let path = resolve_media_path(&self.query.root, &entry.rel_path).ok()?;
            let unchanged = || {
                let meta = std::fs::metadata(&path).ok()?;
                let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i128;
                (meta.len() == entry.size_bytes && modified == entry.mtime_ms).then_some(())
            };
            unchanged()?;
            let clip = decode_prefix_with_cancel(&path, MAX_FRAMES + 1, &|| self.cancelled()).ok()?;
            unchanged()?;
            // A broken stream may stop before the indexed duration.
            if clip.duration_ms() + 1. < entry.duration_ms {
                return None;
            }
            clip
        };
        if clip.samples.len() > MAX_FRAMES * clip.channels.max(1) || self.cancelled() {
            return None;
        }
        measure(&clip, self.query.window_ms)
    }

    /// Run on the query thread, never as part of a synchronous fallback.
    pub fn rank(&self, entries: &[MediaSampleEntry], rows: &mut Vec<MediaQueryRow>) -> AttackReport {
        let mut report = AttackReport::default();
        let mut cache = self.cache.0.lock().unwrap_or_else(|e| e.into_inner());
        if self.cancelled() {
            rows.clear();
            return report;
        }
        let source = Some((self.query.root.clone(), self.revision, self.query.window_ms));
        if cache.source != source {
            *cache = Descriptors { source, ..Default::default() };
        }
        let mut descriptor = |i: usize| {
            if let Some(d) = cache.by_index.get(&i) {
                return d.clone();
            }
            let d = self.analyze(&entries[i]);
            if !self.cancelled() {
                if cache.by_index.len() >= 4096 {
                    cache.by_index.clear();
                }
                cache.by_index.insert(i, d.clone());
            }
            d
        };
        let anchor = entries.iter().position(|e| e.rel_path == self.query.anchor);
        let Some(reference) = anchor.and_then(&mut descriptor) else {
            report.anchor_unknown = true;
            rows.clear();
            return report;
        };
        report.reference = Some(reference.wave.clone());
        rows.retain(|row| Some(row.entry_index) != anchor);
        report.skipped = rows.len().saturating_sub(MAX_FILES);
        rows.truncate(MAX_FILES);
        rows.retain_mut(|row| {
            if self.cancelled() {
                return false;
            }
            let Some(d) = descriptor(row.entry_index) else {
                report.unknown += 1;
                return false;
            };
            if d.wave.duration_ms > f64::from(self.query.limit_ms) {
                report.too_long += 1;
                return false;
            }
            row.similarity = Some(reference.similarity(&d));
            report.matches.insert(row.entry_index, d.wave);
            true
        });
        rows.sort_by(|a, b| b.similarity.partial_cmp(&a.similarity).unwrap_or(std::cmp::Ordering::Equal));
        report
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/desktop_services/attack.rs"]
mod tests;
